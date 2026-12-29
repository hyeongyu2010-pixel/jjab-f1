//! 견인줄, 견인차, 무적, 사기차.

use super::*;
use crate::jsmath::max;
use crate::rope::{aim, consts, RopeEvent, RopeState};
use crate::tow::{tow_car_setup, TowEvent, TowHost, TowPhase};

/// 고장 상태 (`broken()`): 견인차를 부를 수 있는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broken {
    No,
    Can,
    Towing,
}

impl World {
    // ------------------------------------------------------------- 견인줄

    fn rope_say(&mut self, who: u8, notice: RopeNotice, car: Option<usize>) {
        self.emit_who(
            who,
            EventKind::Rope {
                notice,
                car,
                by: None,
            },
        );
    }

    pub(crate) fn hook_key(&mut self, i: usize) {
        let id = self.cars[i].id;
        let who = self.sw as u8;
        if let Some(rid) = self
            .ropes
            .iter()
            .find(|r| r.rope.v == id)
            .map(|r| r.rope.id)
        {
            self.drop_rope(rid);
            self.rope_say(who, RopeNotice::Off, None);
            return;
        }
        if self.phase != Phase::Race || self.cars[i].hold {
            return self.msg("출발한 뒤에 고리를 걸 수 있어요");
        }
        let Some(target) = aim(&self.cars, &self.cars[i]) else {
            let m = format!("{}m 안에 걸 수 있는 차가 없어요", consts::RANGE);
            return self.emit(EventKind::Msg(m));
        };
        if let Some(k) = self.index_of(target) {
            self.add_rope(i, k);
            self.rope_say(who, RopeNotice::Fire, Some(target));
        }
    }

    pub(crate) fn add_rope(&mut self, v: usize, c: usize) {
        let rope = Rope::new(self.next_rope, &self.cars[v], &self.cars[c]);
        self.next_rope += 1;
        let mine = self.own(rope.v);
        self.ropes.push(RopeSlot {
            rope,
            mine,
            fix: 0.0,
            seen: self.time,
            peer: None,
        });
    }

    /// 번호가 `rid`인 줄을 푼다.
    pub(crate) fn drop_rope(&mut self, rid: usize) {
        let Some(k) = self.ropes.iter().position(|r| r.rope.id == rid) else {
            return;
        };
        let mut r = self.ropes.remove(k);
        match (self.index_of(r.rope.v), self.index_of(r.rope.c)) {
            (Some(v), Some(c)) => {
                let (v, c) = pair(&mut self.cars, v, c);
                r.rope.free(v, c);
            }
            // 한쪽 차가 사라졌다 (온라인)
            (v, c) => {
                if let Some(v) = v {
                    self.cars[v].hook_r = None;
                }
                if let Some(c) = c {
                    self.cars[c].rope = None;
                }
            }
        }
    }

    /// 그 차에 걸렸거나 그 차가 건 줄을 모두 푼다.
    pub(crate) fn unhook(&mut self, id: usize) {
        while let Some(rid) = self
            .ropes
            .iter()
            .find(|r| r.rope.v == id || r.rope.c == id)
            .map(|r| r.rope.id)
        {
            self.drop_rope(rid);
        }
    }

    pub(crate) fn rope_tick(&mut self, h: f64) {
        let ids: Vec<usize> = self.ropes.iter().map(|r| r.rope.id).collect();
        for rid in ids {
            self.rope_tick_one(rid, h);
        }
        if self.tk % 6 == 0 {
            self.update_aim();
        }
    }

    fn rope_tick_one(&mut self, rid: usize, h: f64) {
        let Some(k) = self.ropes.iter().position(|r| r.rope.id == rid) else {
            return;
        };
        let (far, seen, vid, cid) = {
            let r = &self.ropes[k];
            (r.rope.far, r.seen, r.rope.v, r.rope.c)
        };
        let (Some(v), Some(c)) = (self.index_of(vid), self.index_of(cid)) else {
            return self.drop_rope(rid);
        };
        if far && self.time - seen > 2.5 {
            return self.drop_rope(rid);
        }
        let who = self.who(vid);
        let own = self.own(vid);
        let own_c = self.own(cid);
        if !far {
            let (tc, tv) = (&self.cars[c], &self.cars[v]);
            if tc.towed || tc.kin || tv.kin || tc.air == 1 && self.ropes[k].rope.k == RopeState::On
            {
                return self.drop_rope(rid);
            }
        }
        let (a, b) = pair(&mut self.cars, v, c);
        let tick = self.ropes[k].rope.tick(h, a, b, own_c);
        if tick.reset_ai {
            if let Some(d) = self.entries[c].driver.as_mut() {
                d.stuck = 0.0;
                d.rev = 0.0;
            }
        }
        if far {
            return;
        }
        match tick.event {
            Some(e @ (RopeEvent::Miss | RopeEvent::Slip)) => {
                self.drop_rope(rid);
                if own {
                    let notice = if e == RopeEvent::Miss {
                        RopeNotice::Miss
                    } else {
                        RopeNotice::Slip
                    };
                    self.rope_say(who, notice, None);
                }
                return;
            }
            Some(RopeEvent::Hit) => {
                self.cars[c].hit = max(self.cars[c].hit, 1.5);
                if own {
                    self.rope_say(who, RopeNotice::Hit, Some(cid));
                }
            }
            None => {}
        }
        // 끌고 온 고장 차를 피트에 세우면 고쳐 준다
        let car = &self.cars[c];
        if own
            && self.ropes[k].rope.k == RopeState::On
            && self.phase != Phase::Grid
            && !self.own(cid)
            && !car.far
            && (car.damage > 0.02 || car.lost.contains(&true))
            && car.speed < 1.5
            && self.in_pit(c)
        {
            self.ropes[k].fix += h;
            if self.ropes[k].fix > 3.0 {
                self.ropes[k].fix = 0.0;
                self.cars[c].repair();
                self.cars[c].dead = false;
                self.entries[c].out = false;
                self.entries[c].ret = 0.0;
                self.rope_say(who, RopeNotice::Fix, Some(cid));
            }
        } else {
            self.ropes[k].fix = 0.0;
        }
    }

    fn update_aim(&mut self) {
        for n in 0..self.players.len() {
            let p = (self.sw + n) % self.players.len();
            let pl = &self.players[p];
            let car = if n == 0 && pl.mode != PlayerMode::Drive {
                None
            } else {
                pl.car
            };
            let aimed = car.and_then(|id| self.index_of(id)).and_then(|i| {
                let c = &self.cars[i];
                (c.d.hook.is_some()
                    && !self.ropes.iter().any(|r| r.rope.v == c.id)
                    && self.phase != Phase::Grid)
                    .then(|| aim(&self.cars, c))
                    .flatten()
            });
            self.players[p].aim = aimed;
        }
    }

    // ------------------------------------------------------------- 견인차

    /// 지금 견인차를 부를 수 있는 차의 인덱스 (`towable`).
    fn towable(&self) -> Option<usize> {
        if self.tow.is_some() || self.phase != Phase::Race {
            return None;
        }
        let bad = |i: usize| {
            let c = &self.cars[i];
            c.dead || c.lost.contains(&true) || c.damage > 0.6
        };
        if self.player().mode == PlayerMode::Drive {
            return self
                .cur_car()
                .filter(|&i| bad(i) && self.cars[i].speed < 4.0 && !self.in_pit(i));
        }
        let ped = self.player().ped.as_ref()?;
        let mut best = None;
        let mut m = 14.0;
        for (i, c) in self.cars.iter().enumerate() {
            if !bad(i) || c.driver != DriverKind::None || c.far || c.speed > 2.0 || self.in_pit(i) {
                continue;
            }
            let d = Self::flat_dist(c.p, ped.ped.p);
            if d < m {
                m = d;
                best = Some(i);
            }
        }
        best
    }

    pub(crate) fn auto_tow(&mut self, h: f64) {
        if !self.options.auto_tow || self.tow.is_some() || self.phase != Phase::Race {
            return;
        }
        let Some(i) = self.towable() else { return };
        let c = &self.cars[i];
        if (self.player().mode == PlayerMode::Drive || self.last == Some(c.id)) && c.speed < 1.5 {
            self.entries[i].wait += h;
            if self.entries[i].wait > 1.6 {
                self.entries[i].wait = 0.0;
                self.call_tow();
            }
        } else {
            self.entries[i].wait = 0.0;
        }
    }

    /// 견인차를 부른다. 이미 온 견인차가 있으면 연출을 건너뛴다.
    pub fn call_tow(&mut self) -> bool {
        if self.players.len() > 1 && self.player().mode == PlayerMode::Drive {
            if let Some(t) = &self.tow {
                if Some(t.c) != self.cur_car() {
                    self.msg("견인차가 다른 차를 옮기는 중이에요");
                    return false;
                }
            }
        }
        if let Some(t) = &mut self.tow {
            t.skip();
            return true;
        }
        let Some(i) = self.towable() else {
            self.msg("견인차는 크게 부서져 멈춘 차에 부를 수 있어요");
            return false;
        };
        if self.track.roam {
            if self.wanted() > 0 {
                self.msg("수배 중에는 견인차를 부를 수 없어요");
                return false;
            }
            self.unhook(self.cars[i].id);
            self.cars[i].repair();
            self.put_on_road(i);
            self.msg("정비팀이 차를 고쳐 두었습니다");
            return true;
        }
        let car = self.cars[i].id;
        let track = self.track.clone();
        let tow = Tow::new(self, &*track, i);
        let truck = self.cars[tow.v].id;
        self.tow = Some(tow);
        self.emit(EventKind::Tow { truck, car });
        true
    }

    pub fn broken(&self) -> Broken {
        let id = if self.player().mode == PlayerMode::Drive {
            self.player().car
        } else {
            self.last
        };
        let Some(i) = id.and_then(|id| self.index_of(id)) else {
            return Broken::No;
        };
        if self.phase == Phase::Grid || self.entries[i].is_cheat {
            return Broken::No;
        }
        if let Some(t) = self.tow.as_ref().filter(|t| t.c == i) {
            return if t.k == TowPhase::Leave {
                Broken::No
            } else {
                Broken::Towing
            };
        }
        let c = &self.cars[i];
        if c.dead || c.lost.contains(&true) || c.damage > 0.97 {
            Broken::Can
        } else {
            Broken::No
        }
    }

    // ------------------------------------------------------------- 무적, 사기차

    pub fn set_god(&mut self, on: bool) {
        self.options.god = on;
        if !on {
            return;
        }
        for i in 0..self.cars.len() {
            let own = self.own(self.cars[i].id);
            let c = &mut self.cars[i];
            if own && !c.towed && !c.wait_tow && (c.damage > 0.0 || !c.dents.is_empty()) {
                c.repair();
            }
        }
    }

    /// 'ㅇㅇㅇㅇ'. 바뀌거나 새로 생긴 차의 `id`를 돌려준다. 온라인에서는 안 된다.
    pub fn cheat(&mut self) -> Option<usize> {
        if self.net.is_some() {
            self.msg("온라인에서는 대기실에서 입력하세요");
            return None;
        }
        if self.player().mode == PlayerMode::Drive {
            if let Some(i) = self.cur_car() {
                if self.cars[i].kind != VehicleId::F1 {
                    return self.spawn(Some(i));
                }
                let c = &mut self.cars[i];
                c.set_spec(&CHEAT);
                c.soc = 99.0;
                c.repair();
                let (id, tyre) = (c.id, c.tyre);
                self.entries[i].is_cheat = true;
                let prof = self.profile(i, tyre);
                self.pl().prof = prof;
                self.emit(EventKind::Cheat {
                    car: id,
                    spawn: false,
                });
                return Some(id);
            }
        }
        self.spawn(None)
    }

    fn spawn(&mut self, from: Option<usize>) -> Option<usize> {
        let t = self.track.clone();
        let o = match from {
            Some(i) => self.cars[i].loc,
            None => self.player().ped.as_ref()?.ped.go,
        };
        let k = self.add_local_car(CHEAT, TyreId::Soft, VehicleId::F1, None);
        self.entries[k].is_cheat = true;
        self.entries[k].home = Some(self.options.me.clone());
        self.entries[k].grid = Some(99);
        let lim = f64::from(if o.d > 0.0 { t.bl[o.i] } else { t.br[o.i] }) - 2.0;
        let d = clamp(o.d + if o.d > 0.0 { -3.4 } else { 3.4 }, -lim, lim);
        self.cars[k].place(&*t, o.i as f64, d, 0.0);
        self.entries[k].last_i = o.i;
        self.entries[k].raw = 0;
        let id = self.cars[k].id;
        self.emit(EventKind::Cheat {
            car: id,
            spawn: true,
        });
        Some(id)
    }

    /// 경기 중에 생기는 내 차 (견인차, 사기차).
    pub(crate) fn add_local_car(
        &mut self,
        spec: SpecPatch,
        tyre: TyreId,
        kind: VehicleId,
        pilot: Option<Pilot>,
    ) -> usize {
        let i = self.add_car(spec, tyre, kind, pilot);
        if self.net.is_some() {
            self.net_register_local(i);
        }
        i
    }
}

impl TowHost for World {
    fn cars(&self) -> &[Car] {
        &self.cars
    }
    fn cars_mut(&mut self) -> &mut [Car] {
        &mut self.cars
    }
    fn player_car(&self) -> Option<usize> {
        self.cur_car()
    }
    fn add_tow_car(&mut self) -> usize {
        let (spec, tyre) = tow_car_setup();
        self.add_local_car(spec, tyre, VehicleId::Tow, None)
    }
    fn emit(&mut self, e: TowEvent) {
        let kind = match e {
            TowEvent::Message(m) => EventKind::TowMsg(m),
            TowEvent::Beep { p } => EventKind::Beep { p },
            TowEvent::Cut => EventKind::Cut,
        };
        World::emit(self, kind);
    }
    fn moved_to_pit(&mut self, car: usize, from: usize, to: usize, forward_m: f64) -> bool {
        let k = self.cars[car].loc.i;
        let n = self.track.n;
        let e = &mut self.entries[car];
        let redo = e.racer && forward_m > 1500.0;
        if redo {
            e.raw -= i64::from(to > from);
            e.valid = false;
        }
        e.last_i = k;
        e.sec = Some((k as f64 / n as f64 * 3.0).floor() as usize);
        redo
    }
    fn repaired(&mut self, car: usize) {
        self.entries[car].out = false;
    }
}

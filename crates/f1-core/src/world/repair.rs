//! 제자리 수리: 달리던 차를 옮기지 않고 그 자리에서 고친다. 원본에 없는 기능.

use super::*;
use crate::physics::{cross, m, TrackQuery};

impl World {
    /// 고칠 것이 있는 차인지 (HUD 안내용).
    pub fn needs_repair(&self, i: usize) -> bool {
        let c = &self.cars[i];
        c.dead
            || c.damage > 0.0
            || !c.dents.is_empty()
            || c.lost.contains(&true)
            || self.entries[i].out
            || c.r[4] < 0.6
    }

    /// `n`번 선수의 차를 그 자리에서 고친다. 부른 견인차는 돌려보낸다.
    /// 자리와 속력, 방향은 그대로이고, 뒤집혔거나 적재함에 실린 차만 바닥에 세운다.
    /// 마모는 새로 끼우는 바퀴(빠졌던 바퀴)만 새것이 된다.
    pub fn repair_here(&mut self, n: usize) -> bool {
        let Some(p) = self.players.get(n) else {
            return false;
        };
        if p.mode != PlayerMode::Drive {
            return false;
        }
        let Some(i) = p.car.and_then(|id| self.index_of(id)) else {
            return false;
        };
        if self.net.is_some() && !self.net_mine(i) {
            return false;
        }
        let towing = self.tow.as_ref().is_some_and(|t| t.c == i);
        let carried = self.cars[i].towed;
        if !(towing || self.cars[i].wait_tow || self.needs_repair(i)) {
            return false;
        }
        let speed_om = self.cars[i].v_f / self.cars[i].d.rw;
        if towing {
            self.dismiss_tow(i);
        }
        let c = &mut self.cars[i];
        c.towed = false;
        c.wait_tow = false;
        let fresh = c
            .tyre_model
            .sim
            .as_ref()
            .map_or(c.tyre_model.start_temp, |s| s.pit_temp(c.tyre));
        for k in 0..4 {
            let lost = c.lost[k];
            let w = &mut c.wh[k];
            if lost {
                w.wear = 0.0;
                w.temp = fresh;
                w.core = fresh;
            }
            if lost || towing {
                w.om = if carried { 0.0 } else { speed_om };
            }
        }
        c.repair();
        c.hit = 0.0;
        c.asleep = false;
        if carried || c.r[4] < 0.6 {
            self.stand_up(i, carried);
            self.entries[i].valid = false;
        }
        let e = &mut self.entries[i];
        e.out = false;
        e.ret = 0.0;
        e.wait = 0.0;
        let car = self.cars[i].id;
        self.emit_who(n as u8, EventKind::Repair { car });
        true
    }

    /// `i`번 차를 옮기던 견인차를 돌려보내고, 길을 막지 않게 피트 옆에 둔다.
    fn dismiss_tow(&mut self, i: usize) {
        let Some(v) = self.tow.as_ref().map(|t| t.v) else {
            return;
        };
        self.drop_tow();
        let t = self.track.clone();
        for k in 0..8 {
            let at = t.idx(((96.0 + 14.0 * f64::from(k)) / t.ds).round() as i64);
            let d = self.pit_d(at, 3.2);
            let q = t.at(at as f64, d);
            let near = |c: &Car| (c.p[0] - q.x).hypot(c.p[2] - q.z) < 9.0;
            if near(&self.cars[i]) {
                continue;
            }
            self.cars[v].place(&*t, at as f64, d, 0.0);
            self.cars[v].brk = 1.0;
            break;
        }
    }

    /// 지금 x, z에서 바퀴를 아래로 세운다. 방향은 그대로, 높이는 그 자리의 땅.
    fn stand_up(&mut self, i: usize, at_rest: bool) {
        let t = self.track.clone();
        let c = &mut self.cars[i];
        let h = c.hcg();
        let mut o = c.loc;
        TrackQuery::locate(&*t, c.p[0], c.p[2], c.p[1], o.i, &mut o);
        TrackQuery::surface(&*t, &mut o);
        let n = [o.nx, o.ny, o.nz];
        // 뒤쪽 축(r의 셋째 열)의 반대가 앞. 코가 곧추서 있으면 트랙 방향
        let mut ahead = [-c.r[2], 0.0, -c.r[8]];
        if m::hypot2(ahead[0], ahead[2]) < 0.2 {
            ahead = [o.ax, 0.0, o.az];
        }
        let on_ground = |v: [f64; 3]| {
            let along = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
            [0, 1, 2].map(|k| v[k] - n[k] * along)
        };
        let f = on_ground(ahead);
        let l = m::hypot3(f[0], f[1], f[2]);
        let f = f.map(|v| v / l);
        c.from_axes(cross(f, n), n, f.map(|v| -v));
        c.rotm();
        let foot = [c.p[0], o.h, c.p[2]];
        c.p = [0, 1, 2].map(|k| foot[k] + n[k] * h);
        c.v = if at_rest { [0.0; 3] } else { on_ground(c.v) };
        c.w = [0.0; 3];
        if at_rest {
            (c.v_f, c.v_r, c.speed) = (0.0, 0.0, 0.0);
        }
        c.air = 0;
        c.fly = 0.0;
        c.loc = o;
        let (sag_f, sag_r) = (c.sag_f, c.sag_r);
        for w in &mut c.wh {
            w.o.i = o.i;
            w.x = if w.front { sag_f } else { sag_r };
            w.sx = 0.0;
            w.sy = 0.0;
        }
    }
}

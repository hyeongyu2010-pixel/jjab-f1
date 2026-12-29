//! 건물 안의 사람들: 제자리에 있다가 경보가 울리면 문으로 달아난다.

use super::*;
use crate::city::crowd::{Mood, Person};
use crate::city::tower::DECK;
use crate::city::venue::VenueKind;

#[derive(Debug, Clone)]
pub struct Staff {
    pub venue: usize,
    pub who: Person,
    /// 처음 자리 (건물 좌표와 바닥에서 잰 높이).
    home: [f64; 3],
    face: [f64; 2],
    /// 달아나기 시작한 뒤로 지난 시간. 음수면 아직 놀라는 중이다.
    run: Option<f64>,
    /// 다음에 갈 자리.
    leg: usize,
}

const PLACES: [(VenueKind, f64, f64, f64, f64, f64, bool); 27] = [
    (VenueKind::Bank, -8.0, -4.6, 0.0, 0.0, 1.0, false),
    (VenueKind::Bank, 7.0, -4.6, 0.0, 0.0, 1.0, false),
    (VenueKind::Bank, 11.5, -4.6, 0.0, 0.0, 1.0, false),
    (VenueKind::Bank, -7.6, -1.2, 0.0, 0.0, -1.0, false),
    (VenueKind::Bank, 7.4, -1.3, 0.0, 0.0, -1.0, true),
    (VenueKind::Bank, 9.6, 3.0, 0.0, -1.0, 0.4, true),
    (VenueKind::Showroom, -1.2, -15.3, 0.0, 0.0, 1.0, false),
    (VenueKind::Showroom, 1.3, -12.9, 0.0, 0.3, -1.0, true),
    (VenueKind::Showroom, 3.9, 3.0, 0.0, -1.0, 0.5, false),
    (VenueKind::Showroom, -11.0, -4.0, 0.0, -0.6, -1.0, true),
    (VenueKind::Showroom, -10.3, -5.0, 0.0, 0.5, 1.0, false),
    (VenueKind::Tower, -12.0, 8.7, 0.0, 0.0, 1.0, false),
    (VenueKind::Tower, -13.4, 8.7, 0.0, 0.0, 1.0, false),
    (VenueKind::Tower, -11.4, 12.2, 0.0, 0.0, -1.0, true),
    (VenueKind::Tower, 7.0, 13.0, 0.0, -1.0, -0.4, true),
    (VenueKind::Tower, 6.0, 12.5, 0.0, 1.0, 0.5, false),
    (VenueKind::Tower, 11.0, 9.5, 0.0, 1.0, -0.3, true),
    (VenueKind::Tower, 11.6, -5.0, 0.0, 1.0, 0.2, false),
    (VenueKind::Tower, -11.4, -3.0, 0.0, -1.0, -0.2, true),
    (VenueKind::Tower, -3.0, 7.4, 0.0, 0.4, -1.0, false),
    (VenueKind::Tower, 3.0, 16.0, 0.0, 0.0, 1.0, true),
    (VenueKind::Tower, 9.6, 6.0, DECK, 1.0, 0.4, false),
    (VenueKind::Tower, 9.8, 4.8, DECK, 1.0, 0.0, true),
    (VenueKind::Tower, -9.5, 7.0, DECK, -1.0, 0.6, false),
    (VenueKind::Tower, -8.0, -8.4, DECK, -0.4, -1.0, true),
    (VenueKind::Tower, 5.0, -9.8, DECK, 0.2, -1.0, false),
    (VenueKind::Tower, 6.1, -9.7, DECK, 0.0, -1.0, true),
];

impl World {
    pub(crate) fn start_staff(&mut self) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        self.staff.clear();
        for (k, &(kind, x, z, y, fx, fz, phone)) in PLACES.iter().enumerate() {
            let Some(venue) = city.venues.iter().position(|v| v.kind == kind) else {
                continue;
            };
            let v = city.venues[venue];
            let [px, pz] = v.world(x, z);
            let l = hypot(fx, fz);
            let face = v.turn(fx / l, fz / l);
            let look = (k as u32 + 3).wrapping_mul(0x9e37_79b9);
            let mut who = Person::standing([px, v.floor + y, pz], face, look);
            if phone {
                who.mood = Mood::Stand(0.0);
            }
            self.staff.push(Staff {
                venue,
                who,
                home: [x, y, z],
                face,
                run: None,
                leg: 0,
            });
        }
    }

    /// `kind` 건물의 사람들이 달아난다.
    pub(crate) fn panic(&mut self, kind: VenueKind) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        let inside = self
            .staff
            .iter_mut()
            .filter(|s| city.venues[s.venue].kind == kind && s.run.is_none());
        for (k, s) in inside.enumerate() {
            s.run = Some(-0.3 - 0.35 * k as f64);
            s.leg = 0;
        }
    }

    /// `kind` 건물의 사람들을 제자리로 돌려놓는다.
    pub(crate) fn calm_staff(&mut self, kind: VenueKind) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        for s in &mut self.staff {
            let v = &city.venues[s.venue];
            if v.kind == kind && s.run.take().is_some() {
                let [x, z] = v.world(s.home[0], s.home[2]);
                s.who.p = [x, v.floor + s.home[1], z];
                s.who.f = s.face;
                s.who.speed = 0.0;
                s.who.mood = Mood::Walk;
                s.who.on = true;
            }
        }
    }

    pub(crate) fn staff_tick(&mut self, h: f64) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        for (k, s) in self.staff.iter_mut().enumerate() {
            let v = &city.venues[s.venue];
            let q = &mut s.who;
            if !q.on {
                continue;
            }
            if let Some(t) = &mut s.run {
                *t += h;
                if *t < 0.0 {
                    continue;
                }
                let (door, _) = v.door();
                let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                let at = v.local(q.p[0], q.p[2]);
                // 창구 안의 직원은 가운데로 돌아 나온다
                let gate = if v.kind == VenueKind::Bank && s.home[2] < -3.2 {
                    [1.4 * s.home[0].signum(), -4.4]
                } else {
                    at
                };
                let way = [
                    gate,
                    [door, v.half[1] - 1.6],
                    [door, v.half[1] + 3.4],
                    [side * (v.half[0] + 34.0), v.half[1] + 3.8],
                ];
                let to = v.world(way[s.leg][0], way[s.leg][1]);
                let (dx, dz) = (to[0] - q.p[0], to[1] - q.p[2]);
                let d = hypot(dx, dz);
                if d < 0.8 {
                    s.leg += 1;
                    if s.leg == way.len() {
                        q.on = false;
                        continue;
                    }
                }
                q.speed += (4.6 - q.speed) * (h * 4.0).min(1.0);
                q.mood = Mood::Flee(1.0);
                let l = d.max(0.1);
                let turn = (h * 8.0).min(1.0);
                q.f[0] += (dx / l - q.f[0]) * turn;
                q.f[1] += (dz / l - q.f[1]) * turn;
                q.p[0] += dx / l * q.speed * h;
                q.p[2] += dz / l * q.speed * h;
                q.gait += q.speed * h;
                q.p[1] = city.ground(q.p[0], q.p[2], q.p[1]).h;
            }
            // 차에 닿으면 옆으로 비킨다
            for c in &self.cars {
                let (dx, dz) = (q.p[0] - c.p[0], q.p[2] - c.p[2]);
                if dx.abs() > 4.0 || dz.abs() > 4.0 || (c.p[1] - q.p[1]).abs() > 2.0 {
                    continue;
                }
                let f = [-c.r[2], -c.r[8]];
                let along = dx * f[0] + dz * f[1];
                let off = dz * f[0] - dx * f[1];
                let gap = c.d.hw + 0.4;
                if along.abs() < c.d.hl + 0.4 && off.abs() < gap {
                    let push = (gap - off.abs()).min(h * 9.0) * if off < 0.0 { -1.0 } else { 1.0 };
                    q.p[0] -= f[1] * push;
                    q.p[2] += f[0] * push;
                }
            }
        }
    }
}

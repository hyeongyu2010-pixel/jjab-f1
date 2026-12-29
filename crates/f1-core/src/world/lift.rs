//! 해온타워의 승강기.

use super::*;
use crate::city::tower::{at_lift, door_at, CABIN, DECK, FLOORS};
use crate::jsmath::atan2;
use crate::ped::PedState;

/// 오르내리는 데 걸리는 시간.
const RIDE: f64 = 11.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lift {
    pub who: usize,
    /// 전망대로 올라간다.
    pub up: bool,
    pub t: f64,
}

impl Lift {
    /// 로비에서 잰 높이.
    pub fn height(&self) -> f64 {
        let k = smooth(0.0, 1.0, self.t / RIDE);
        DECK * if self.up { k } else { 1.0 - k }
    }

    /// 지금 지나는 층.
    pub fn floor(&self) -> u32 {
        1 + (self.height() / DECK * (FLOORS - 6.0)) as u32
    }
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl World {
    /// `n`번 플레이어가 승강기 앞에 서 있으면, 지금 전망대에 있는지.
    pub fn lift_near(&self, n: usize) -> Option<bool> {
        let p = self.players.get(n)?;
        let q = p.ped.as_ref()?;
        if p.mode != PlayerMode::Foot
            || p.tr.is_some()
            || q.ped.state != PedState::Ground
            || self.lift.is_some()
        {
            return None;
        }
        at_lift(self.track.city.as_ref()?.tower()?, q.ped.p)
    }

    /// 승강기에 탄다.
    pub(crate) fn ride(&mut self) -> bool {
        let who = self.sw;
        let Some(high) = self.lift_near(who) else {
            return false;
        };
        self.lift = Some(Lift {
            who,
            up: !high,
            t: 0.0,
        });
        self.emit(EventKind::Lift);
        true
    }

    pub(crate) fn lift_tick(&mut self, h: f64) {
        let Some(mut t) = self.lift else { return };
        let Some(v) = self.track.city.as_ref().and_then(|c| c.tower().copied()) else {
            return;
        };
        t.t += h;
        let done = t.t >= RIDE;
        let Some(q) = self.players[t.who].ped.as_mut() else {
            self.lift = None;
            return;
        };
        let at = if done { door_at() } else { [0.0, CABIN] };
        let [x, z] = v.world(at[0], at[1]);
        q.ped.p = [x, v.floor + t.height(), z];
        q.ped.v = [0.0; 3];
        let f = v.turn(-0.85, 0.53);
        q.ped.yaw = atan2(-f[0], -f[1]);
        q.ped.state = PedState::Ground;
        self.lift = (!done).then_some(t);
        if done {
            self.emit(EventKind::Lift);
        }
    }
}

//! `main.js` `crew()`: the people standing along the pit wall.

use crate::cars::Garage;
use crate::people::{DriverLook, HumanView, People};
use f1_core::ped::Ped;
use f1_core::people::{DRIVERS, TEAMS};
use f1_core::track::Track;
use f1_render::glam::DVec3;
use f1_render::Renderer;

/// Members further than this are not drawn.
const FAR: f64 = 170.0;
/// Members nearer than this look around.
const LIVE: f64 = 60.0;

struct Member {
    view: HumanView,
    ped: Ped,
    /// Offset of the head's sway.
    phase: f64,
}

#[derive(Default)]
pub struct Crew {
    members: Vec<Member>,
    built: bool,
    time: f64,
}

/// Where member `i` stands and which way they face.
fn stance(t: &Track, i: usize) -> Ped {
    let pit = &t.pit;
    let s = pit.a + 45.0 + i as f64 * 12.0 + (i * 37 % 5) as f64;
    let k = t.idx((s / t.ds).round() as i64);
    let width = if pit.side > 0.0 { &t.wl } else { &t.wr };
    let d = pit.side * (f64::from(width[k]) + pit.off1 - 0.9 + (i % 3) as f64 * 0.3);
    let q = t.at(k as f64, d);
    let mut ped = Ped::new();
    ped.p = [q.x, q.y, q.z];
    ped.yaw = (q.az * pit.side).atan2(-q.ax * pit.side) + ((i % 4) as f64 - 1.5) * 0.35;
    if i % 3 == 1 {
        ped.emote = "cross".into();
    }
    ped
}

fn look(i: usize) -> DriverLook {
    let d = &DRIVERS[(i * 5 + 2) % DRIVERS.len()];
    let team = &TEAMS[i % TEAMS.len()];
    let mut face = DRIVERS[i % 5].face;
    face.skin = d.face.skin;
    face.hc = d.face.hc;
    DriverLook {
        name: String::new(),
        no: 0,
        team_name: team.name.into(),
        colors: team.c.map(str::to_string),
        face,
        helmet: team.c[2].into(),
        cheat: false,
        fine: false,
    }
}

impl Crew {
    /// Queue the crew; `count` is the preset's `npc` (0 removes them).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        r: &mut Renderer,
        people: &mut People,
        garage: &Garage,
        track: &Track,
        count: u32,
        eyes: &[DVec3],
        dt: f64,
    ) {
        if !self.built {
            self.built = true;
            for i in 0..count.min(22) as usize {
                let ped = stance(track, i);
                let mut view = HumanView::new(people, garage, r, &look(i));
                view.helmet_on = i % 4 == 3;
                view.walk(people, &ped, [0.0, 0.0], 0.5);
                self.members.push(Member {
                    view,
                    ped,
                    phase: i as f64 * 0.13,
                });
            }
        }
        self.time += dt;
        for m in &mut self.members {
            let at = DVec3::from_array(m.ped.p);
            let distance = eyes
                .iter()
                .map(|e| (at.x - e.x).hypot(at.z - e.z))
                .fold(f64::INFINITY, f64::min);
            if distance >= FAR {
                continue;
            }
            if distance < LIVE {
                let sway = ((self.time * 0.4 + m.phase * 9.0).sin() * 0.7).clamp(-0.6, 0.6);
                m.view.walk(people, &m.ped, [sway, 0.0], dt);
            }
            m.view.draw(people, r, !0);
        }
    }

    pub(crate) fn clear(&mut self, r: &mut Renderer) {
        for m in self.members.drain(..) {
            m.view.remove(r);
        }
        self.built = false;
        self.time = 0.0;
    }
}

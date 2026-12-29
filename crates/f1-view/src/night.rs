//! Head lamps that light the road at night.

use crate::world::Draw;
use f1_core::world::World;
use f1_render::glam::{DMat4, DVec3};
use f1_render::{Beam, Renderer, MAX_BEAMS};

/// Cars further than this from every camera light nothing.
const FAR: f64 = 130.0;

pub(crate) fn beams(
    r: &mut Renderer,
    world: &World,
    d: &Draw,
    root: impl Fn(usize) -> Option<DMat4>,
) {
    r.beams.clear();
    if r.look.night <= 0. {
        return;
    }
    // the players' cars first, then the nearest
    let mut near: Vec<(f64, usize)> = world
        .cars
        .iter()
        .enumerate()
        .filter_map(|(i, car)| {
            if world.players.iter().any(|p| p.car == Some(car.id)) {
                return Some((-1.0, i));
            }
            let at = DVec3::from_array(car.p);
            let away = |e: &crate::world::Eye| e.camera.position.distance(at);
            let away = d.eyes.iter().map(away).fold(f64::MAX, f64::min);
            (away < FAR && (!car.parked || car.lit)).then_some((away, i))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i) in near.into_iter().take(MAX_BEAMS) {
        let car = &world.cars[i];
        let Some(root) = root(car.id) else { continue };
        let ahead = root.transform_vector3(DVec3::new(0.0, -0.035, -1.0));
        r.beams.push(Beam {
            position: root.transform_point3(DVec3::new(0.0, 0.62, -(car.d.hl - 0.3))),
            direction: ahead.normalize().as_vec3(),
        });
    }
}

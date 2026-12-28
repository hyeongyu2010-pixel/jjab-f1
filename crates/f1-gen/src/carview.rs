//! The model-building half of `carview.js`.

use f1_core::vehicles::VehicleId;

use crate::carmodel::{build_f1, build_road, pilot, Model};
use crate::geom::Geo;
use crate::offcars::build_off;
use crate::roadcars::{build_design, design};

/// The finished model of a vehicle at quality `q` (1 for the near LOD): every
/// part carries `aZ`, `aO` (ambient occlusion) and `aD` (damage).
///
/// The original uses `q = 0.42` (F1) or `0.4` for the far LOD.
pub fn model(id: VehicleId, q: f64) -> Model {
    let kind = id.key();
    let mut m = match kind {
        "f1" => {
            let mut m = build_f1(q);
            m.pilot = Some(pilot(q));
            m
        }
        "dune" | "monster" => build_off(kind, id.def(), q),
        _ if design(kind).is_some() => build_design(kind, id.def(), q),
        _ => build_road(kind, q),
    };
    let h = if m.lm || kind == "f1" { 0.55 } else { 0.8 };
    let optional = [
        &mut m.bed,
        &mut m.front,
        &mut m.rear,
        &mut m.pilot,
        &mut m.inner,
        &mut m.winglet,
    ];
    for g in optional
        .into_iter()
        .flatten()
        .chain([&mut m.body, &mut m.wf, &mut m.wr, &mut m.helm])
    {
        complete(g);
    }
    ground_ao(&mut m.body, h);
    m
}

fn complete(g: &mut Geo) {
    if g.attr("aO").is_none() {
        g.fill("aO", 1.0);
    }
    if g.attr("aD").is_none() {
        g.fill("aD", 0.0);
    }
}

/// Darken faces that look down or sit near the ground.
fn ground_ao(g: &mut Geo, h: f64) {
    let ao: Vec<f32> = (0..g.count())
        .map(|i| {
            let (y, ny) = (g.pos(i).y, g.normal(i).y);
            ((0.62 + 0.38 * ny) * (0.45 + 0.55 * (y / h).clamp(0.0, 1.0)) + 0.18).clamp(0.12, 1.0)
                as f32
        })
        .collect();
    g.set("aO", 1, ao);
}

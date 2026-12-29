//! 해온 시가지 서킷에서 AI가 경기를 끝내는지.

use f1_core::city::street;
use f1_core::physics::PhysicsContext;
use f1_core::vehicles::VehicleId;
use f1_core::world::{EventKind, GameMode, Klass, Rng, World, WorldOptions};

fn race(car: VehicleId, klass: Klass, n_ai: u32) {
    let (track, terrain) = street::build(street::ID).expect("street circuit");
    let options = WorldOptions {
        mode: GameMode::Race,
        n_ai,
        laps: 2,
        grid: n_ai + 1,
        car,
        klass,
        ..Default::default()
    };
    let mut w = World::new(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(3),
    );
    let mut at = [0usize; 12];
    let mut hits = 0;
    let mut t = 0.0;
    while t < 420.0 {
        w.update(1.0 / 60.0);
        t += 1.0 / 60.0;
        for e in w.take_events() {
            if matches!(e.kind, EventKind::Hit { .. }) {
                hits += 1;
            }
        }
        for c in &w.cars {
            if c.hit > 5.0 {
                at[(c.loc.i * 12 / w.track.n).min(11)] += 1;
            }
        }
        let done = w
            .entries
            .iter()
            .filter(|e| e.racer && e.driver.is_some() && e.laps >= 2)
            .count();
        if done == n_ai as usize {
            break;
        }
    }
    let times: Vec<Option<f64>> = w
        .entries
        .iter()
        .filter(|e| e.racer && e.driver.is_some())
        .map(|e| e.best_lap)
        .collect();
    println!("{car:?} {t:.0} s, best {times:.1?}, hits {hits}, walls {at:?}");
    let done = w
        .entries
        .iter()
        .filter(|e| e.racer && e.driver.is_some() && e.laps >= 2)
        .count();
    assert!(done + 1 >= n_ai as usize, "{done} of {n_ai} finished");
}

#[test]
fn formula_cars_finish() {
    race(VehicleId::F1, Klass::Same, 11);
}

#[test]
fn road_cars_finish() {
    race(VehicleId::Gt, Klass::Super, 11);
}

/// How many cars drop out of the first two laps, against a few other circuits.
#[test]
#[ignore = "prints a table"]
fn retirements() {
    let raws = f1_core::track_data::game_raw();
    for id in ["haeon", "monza", "montreal", "suzuka"] {
        let raw = raws.iter().find(|r| r.id == id).unwrap();
        let track = std::sync::Arc::new(f1_core::track::Track::new(
            raw,
            f1_core::circuits::circuit(id).unwrap(),
        ));
        let terrain = std::sync::Arc::new(f1_core::terrain::Terrain::new(&track));
        for seed in [1, 2] {
            let options = WorldOptions {
                n_ai: 19,
                laps: 5,
                grid: 20,
                ..Default::default()
            };
            let mut w = World::new(
                track.clone(),
                terrain.clone(),
                options,
                PhysicsContext::default(),
                Rng::new(seed),
            );
            let mut out = Vec::new();
            for _ in 0..60 * 170 {
                w.update(1.0 / 60.0);
                w.take_events();
                for (c, e) in w.cars.iter().zip(&w.entries) {
                    if e.ret != 0.0 && !out.iter().any(|&(i, _)| i == c.id) {
                        out.push((c.id, w.track.s[c.loc.i] as i32));
                    }
                }
            }
            println!("{id} {seed}: {} out {out:?}", out.len());
        }
    }
}

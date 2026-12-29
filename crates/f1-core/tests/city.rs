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

/// Bumps, damage and gaps of a full grid over the first lap, against Monza.
#[test]
#[ignore = "prints a table"]
fn first_lap() {
    let raws = f1_core::track_data::game_raw();
    for id in ["haeon", "monza", "montreal"] {
        let raw = raws.iter().find(|r| r.id == id).unwrap();
        let track = std::sync::Arc::new(f1_core::track::Track::new(
            raw,
            f1_core::circuits::circuit(id).unwrap(),
        ));
        let terrain = std::sync::Arc::new(f1_core::terrain::Terrain::new(&track));
        for seed in [1, 2, 3] {
            let options = WorldOptions {
                n_ai: 19,
                laps: 3,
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
            let mut was = vec![false; w.cars.len()];
            let mut still = vec![0.0_f64; w.cars.len()];
            let (mut bumps, mut stopped) = (Vec::new(), 0.0_f64);
            for _ in 0..60 * 100 {
                w.update(1.0 / 60.0);
                w.take_events();
                for (k, c) in w.cars.iter().enumerate() {
                    if w.entries[k].driver.is_none() {
                        continue;
                    }
                    let hit = c.hit > 2.0;
                    if hit && !was[k] {
                        bumps.push((w.track.s[c.loc.i] / 100.0) as i32 * 100);
                    }
                    was[k] = hit;
                    still[k] = if c.speed < 2.0 && w.race_t > 8.0 {
                        still[k] + 1.0 / 60.0
                    } else {
                        0.0
                    };
                    stopped = stopped.max(still[k]);
                }
            }
            bumps.sort_unstable();
            let hurt: Vec<i32> = w
                .cars
                .iter()
                .zip(&w.entries)
                .filter(|(c, e)| e.driver.is_some() && c.damage > 0.05)
                .map(|(c, _)| (c.damage * 100.0) as i32)
                .collect();
            println!(
                "{id} {seed}: bumps at {bumps:?}, damage % {hurt:?}, longest stop {stopped:.1} s"
            );
        }
    }
}

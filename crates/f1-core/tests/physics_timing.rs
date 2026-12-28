//! `Car::step` 비용. 목표: 20대를 1 kHz로 돌려도 코어 하나의 25%보다 훨씬 적게.
//! 판정은 최적화 빌드에서만 한다 (`cargo test --release`).

use std::time::Instant;

use f1_core::circuits::circuit;
use f1_core::physics::Car;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{Grip, SpecPatch, TyreId, VehicleId};

#[test]
fn twenty_cars_at_one_khz() {
    const CARS: usize = 20;
    const STEPS: usize = 5000;
    let raw = all_raw().into_iter().find(|r| r.id == "monza").unwrap();
    let track = Track::new(&raw, circuit("monza").unwrap());
    let gp = Grip::from_key("high");
    let mut cars: Vec<Car> = (0..CARS)
        .map(|i| {
            let mut c = Car::new(SpecPatch::EMPTY, TyreId::Soft, VehicleId::F1);
            let fi = (i * track.n / CARS) as f64;
            c.place(&track, fi, 0.0, 150.0);
            c.thr = 0.5;
            c
        })
        .collect();
    let mut seed = 1.0_f64;
    let mut rnd = move || {
        seed = (seed * 9301.0 + 49297.0) % 233_280.0;
        seed / 233_280.0
    };
    let start = Instant::now();
    for k in 0..STEPS {
        for car in &mut cars {
            if k % 8 == 0 {
                car.control(&track, &mut rnd);
            }
            car.step(&track, &gp, 0.001);
        }
    }
    let secs = start.elapsed().as_secs_f64();
    // 시뮬레이션 시간 대비 걸린 시간 = 코어 점유율
    let load = secs / (STEPS as f64 * 0.001);
    println!(
        "Car::step: {:.0} ns per car step, {CARS} cars at 1 kHz use {:.1}% of one core",
        secs / (STEPS * CARS) as f64 * 1e9,
        load * 100.0
    );
    assert!(cars.iter().all(|c| c.p.iter().all(|v| v.is_finite())));
    if !cfg!(debug_assertions) {
        assert!(load < 0.25, "{:.1}%", load * 100.0);
    }
}

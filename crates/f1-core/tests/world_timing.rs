//! 20대 경기의 화면 프레임(1/60 s) 하나를 계산하는 비용. 다른 빌드가 도는
//! 기계에서는 흔들리므로 평소에는 건너뛴다:
//! `cargo test -p f1-core --release --test world_timing -- --ignored --nocapture`

use std::sync::Arc;
use std::time::Instant;

use f1_core::circuits::circuit;
use f1_core::physics::PhysicsContext;
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::world::{Rng, World, WorldOptions};

#[test]
#[ignore = "timing"]
fn twenty_car_race_frame_cost() {
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == "spa").unwrap();
    let track = Arc::new(Track::new(raw, circuit("spa").unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    let mut w = World::new(
        track,
        terrain,
        WorldOptions::default(),
        PhysicsContext::default(),
        Rng::new(1),
    );
    w.fsd_cmd(3);
    // 출발 직후의 붐비는 구간까지 포함해 90초
    let mut times = Vec::new();
    for f in 0..5400 {
        if f == 520 {
            w.fsd_cmd(3);
        }
        let t = Instant::now();
        w.update(1.0 / 60.0);
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        w.take_events();
    }
    let racing = &mut times[600..];
    let mean = racing.iter().sum::<f64>() / racing.len() as f64;
    racing.sort_by(f64::total_cmp);
    let p99 = racing[racing.len() * 99 / 100];
    println!(
        "{} cars: mean {mean:.3} ms, p99 {p99:.3} ms, max {:.3} ms per frame",
        w.cars.len(),
        racing[racing.len() - 1]
    );
    assert!(mean < 4.0, "mean {mean} ms");
}

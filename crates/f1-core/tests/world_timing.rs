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

/// 같은 경기를 두 번 돌려 프레임마다 빠른 쪽을 쓴다. 시뮬레이션은 결정적이므로 World
/// 때문에 느린 프레임은 두 번 다 느리고, 기계의 다른 일 때문이면 사라진다.
/// 평균을 돌려주며 10 ms를 넘긴 프레임은 사건과 함께 보인다.
fn sample(options: WorldOptions, frames: usize) -> (usize, Vec<(f64, Vec<&'static str>)>) {
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == "spa").unwrap();
    let track = Arc::new(Track::new(raw, circuit("spa").unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    let mut w = World::new(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(1),
    );
    w.fsd_cmd(3);
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        if f == 520 {
            w.fsd_cmd(3);
        }
        let t = Instant::now();
        w.update(1.0 / 60.0);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        out.push((ms, w.take_events().iter().map(|e| e.kind.key()).collect()));
    }
    (w.cars.len(), out)
}

fn run(name: &str, options: WorldOptions, frames: usize) -> f64 {
    let (cars, first) = sample(options.clone(), frames);
    let (_, second) = sample(options, frames);
    let skip = 600.min(frames / 2);
    let mut times: Vec<f64> = Vec::new();
    let mut slow = Vec::new();
    for (f, (a, b)) in first.iter().zip(&second).enumerate().skip(skip) {
        let ms = a.0.min(b.0);
        times.push(ms);
        if ms > 10.0 {
            slow.push(format!("frame {f}: {ms:.1} ms {:?}", a.1));
        }
    }
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(f64::total_cmp);
    println!(
        "{name}: {cars} cars, mean {mean:.3} ms, p99 {:.3} ms, max {:.3} ms, {} frames over 10 ms",
        times[times.len() * 99 / 100],
        times[times.len() - 1],
        slow.len()
    );
    for s in slow.iter().take(8) {
        println!("  {s}");
    }
    mean
}

#[test]
#[ignore = "timing"]
fn twenty_car_race_frame_cost() {
    // 출발 직후의 붐비는 구간까지 포함해 12분
    let original = WorldOptions {
        laps: 6,
        ..WorldOptions::default()
    };
    let mean = run("original", original, 43200);
    // 타이어 모델과 웜업 바퀴, 피트 정비까지 포함
    let sim = WorldOptions {
        tyre_sim: true,
        warmup_lap: true,
        laps: 6,
        ..WorldOptions::default()
    };
    let sim_mean = run("tyre_sim + warmup", sim, 43200);
    assert!(mean < 4.0, "mean {mean} ms");
    assert!(sim_mean < 4.0, "mean {sim_mean} ms");
}

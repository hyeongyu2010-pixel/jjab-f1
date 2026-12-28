//! 날씨: 결정성, 바퀴 자국, 날씨별 랩타임, AI 완주.
//! 표를 보려면 `cargo test -p f1-core --release --test weather -- --nocapture`.

use std::sync::Arc;

use f1_core::ai::{Driver, DriverOpts};
use f1_core::circuits::circuit;
use f1_core::physics::{DriverKind, PhysicsContext};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::VehicleId;
use f1_core::weather::{sky, slick_of, Ground, WeatherKind};
use f1_core::world::{Rng, World, WorldOptions};

const DT: f64 = 1.0 / 60.0;
const KINDS: [WeatherKind; 6] = [
    WeatherKind::Clear,
    WeatherKind::Cloudy,
    WeatherKind::Fog,
    WeatherKind::Rain,
    WeatherKind::Snow,
    WeatherKind::Blizzard,
];

fn world(id: &str, weather: WeatherKind, n_ai: u32, seed: u32) -> World {
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == id).unwrap();
    let track = Arc::new(Track::new(raw, circuit(id).unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    let options = WorldOptions {
        weather,
        n_ai,
        laps: 3,
        car: VehicleId::Rally,
        ..WorldOptions::default()
    };
    World::new(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(seed),
    )
}

/// 플레이어 차도 AI가 몰게 한다.
fn give_player_to_ai(w: &mut World) {
    let id = w.players[0].me;
    let i = w.index_of(id).unwrap();
    let opts = DriverOpts {
        skill: Some(0.95),
        seed: Some(99.0),
        use_: None,
    };
    let d = Driver::new(&w.cars[i], &w.track, opts, &w.ctx.grip);
    w.entries[i].driver = Some(d);
    w.cars[i].driver = DriverKind::Ai;
    w.players[0].car = None;
}

fn run(w: &mut World, secs: f64) {
    for _ in 0..(secs / DT) as usize {
        w.update(DT);
        w.take_events();
    }
}

#[test]
fn clear_and_paved_tracks_have_no_weather() {
    assert!(world("canyon", WeatherKind::Clear, 3, 1)
        .weather()
        .is_none());
    assert!(world("monza", WeatherKind::Snow, 3, 1).weather().is_none());
    assert!(world("forest", WeatherKind::Snow, 3, 1).weather().is_some());
    for k in KINDS {
        assert_eq!(WeatherKind::from_key(k.key()), Some(k));
    }
    let w = world("canyon", WeatherKind::Random, 3, 5);
    assert_eq!(
        w.weather().map(|w| w.kind),
        world("canyon", WeatherKind::Random, 3, 5)
            .weather()
            .map(|w| w.kind)
    );
}

#[test]
fn same_seed_same_race_and_smooth_sky() {
    let mut a = world("forest", WeatherKind::Blizzard, 7, 3);
    let mut b = world("forest", WeatherKind::Blizzard, 7, 3);
    run(&mut a, 25.0);
    run(&mut b, 25.0);
    for (x, y) in a.cars.iter().zip(&b.cars) {
        assert_eq!(x.p, y.p);
    }
    for kind in KINDS {
        let mut last = sky(kind, 9, 0.0);
        for k in 1..6000 {
            let s = sky(kind, 9, f64::from(k) * 0.1);
            assert!((s.snow - last.snow).abs() < 0.02);
            assert!((s.rain - last.rain).abs() < 0.02);
            assert!((s.wind[0] - last.wind[0]).abs() < 1.2);
            assert!((s.visibility - last.visibility).abs() < 12.0);
            last = s;
        }
    }
}

#[test]
fn grip_order_and_ruts() {
    let g = |wet, snow, pack, ice, off| {
        1.0 - slick_of(
            Ground {
                wet,
                snow,
                pack,
                ice,
            },
            off,
        )
        .loss
    };
    let dry = g(0.0, 0.0, 0.0, 0.0, 1.0);
    let rain = g(1.0, 0.0, 0.0, 0.0, 1.0);
    let packed = g(1.0, 0.3, 0.0, 0.0, 1.0);
    let loose = g(1.0, 1.0, 0.0, 0.0, 1.0);
    let rutted = g(1.0, 1.0, 1.0, 0.0, 1.0);
    let ice = g(1.0, 1.0, 0.0, 1.0, 1.0);
    println!("rally: dry {dry:.2} rain {rain:.2} packed {packed:.2} loose {loose:.2} rut {rutted:.2} ice {ice:.2}");
    println!(
        "road: rain {:.2} packed {:.2} loose {:.2} ice {:.2}",
        g(1.0, 0.0, 0.0, 0.0, 0.0),
        g(1.0, 0.3, 0.0, 0.0, 0.0),
        g(1.0, 1.0, 0.0, 0.0, 0.0),
        g(1.0, 1.0, 0.0, 1.0, 0.0)
    );
    assert_eq!(dry, 1.0);
    assert!(rain < dry && packed < rain && loose < packed && ice < loose);
    assert!(rutted > loose * 1.3);
    assert!(g(1.0, 1.0, 0.0, 0.0, 0.0) < loose);

    let mut w = world("canyon", WeatherKind::Snow, 7, 3);
    run(&mut w, 60.0);
    let s = w.weather().unwrap();
    let packed = (0..s.rows())
        .filter(|&r| (0..16).any(|b| s.ground(r, b).pack > 0.2))
        .count();
    assert!(packed > s.rows() / 10, "{packed}/{}", s.rows());
}

/// 3랩 경기: `(랩타임 2, 3랩 평균, 완주 수, 차 수, 제자리로 되돌린 횟수)`.
fn race(id: &str, kind: WeatherKind) -> (f64, usize, usize, usize) {
    let mut w = world(id, kind, 11, 2);
    give_player_to_ai(&mut w);
    let cars = w.racers().len();
    let mut jumps = 0;
    let mut last: Vec<[f64; 3]> = w.cars.iter().map(|c| c.p).collect();
    let limit = 3.0 * w.track.len / 9.0 + 60.0;
    let mut t = 0.0;
    while t < limit {
        w.update(DT);
        w.take_events();
        t += DT;
        for (c, p) in w.cars.iter().zip(&mut last) {
            jumps += usize::from((c.p[0] - p[0]).hypot(c.p[2] - p[2]) > 4.0);
            *p = c.p;
        }
        if w.entries
            .iter()
            .all(|e| !e.racer || e.finished != 0 || e.out)
        {
            break;
        }
    }
    let racers = || w.entries.iter().filter(|e| e.racer);
    let times: Vec<f64> = racers()
        .flat_map(|e| e.times.iter().skip(1).copied())
        .collect();
    let lap = times.iter().sum::<f64>() / times.len().max(1) as f64;
    let finished = racers().filter(|e| e.finished != 0).count();
    println!(
        "{id} {}: lap {lap:.1} s, finished {finished}/{cars}, resets {jumps}, race {t:.0} s",
        kind.key()
    );
    (lap, finished, cars, jumps)
}

fn check(id: &str) {
    let r = KINDS.map(|k| race(id, k));
    for (k, x) in KINDS.iter().zip(&r) {
        assert!(x.1 + 1 >= x.2, "{id} {}: {}/{}", k.key(), x.1, x.2);
        assert!(x.3 <= 40, "{id} {}: {} resets", k.key(), x.3);
    }
    let [clear, cloudy, fog, rain, snow, blizzard] = r.map(|x| x.0);
    assert!(clear <= cloudy * 1.02 && cloudy < rain && fog < rain * 1.15);
    assert!(rain < snow && snow < blizzard * 1.02);
}

#[test]
fn ai_finishes_canyon_in_every_weather() {
    check("canyon");
}

#[test]
fn ai_finishes_forest_in_every_weather() {
    check("forest");
}

/// 20대의 틱 시간 (ms): 맑음과 눈보라. 프레임마다 두 번 중 빠른 값을 쓴다.
#[test]
#[ignore = "timing: run alone with --release -- --ignored --nocapture"]
fn tick_cost() {
    let sample = |kind| {
        let mut w = world("canyon", kind, 19, 4);
        run(&mut w, 8.0);
        (0..900)
            .map(|_| {
                let t = std::time::Instant::now();
                w.update(DT);
                w.take_events();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect::<Vec<f64>>()
    };
    let mean = |kind| {
        let (a, b) = (sample(kind), sample(kind));
        a.iter().zip(&b).map(|(x, y)| x.min(*y)).sum::<f64>() / a.len() as f64
    };
    let (clear, snow) = (mean(WeatherKind::Clear), mean(WeatherKind::Blizzard));
    println!("20 cars per frame: clear {clear:.3} ms, blizzard {snow:.3} ms");
    assert!(snow - clear < 0.2);
}

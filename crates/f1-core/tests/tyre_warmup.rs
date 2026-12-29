//! 타이어 온도·마모 모델, AI의 피트 전략, 웜업 바퀴, 피트 안내.
//! 표를 보려면 `cargo test -p f1-core --release --test tyre_warmup -- --nocapture`.

use std::sync::Arc;

use f1_core::ai::{Driver, DriverOpts};
use f1_core::circuits::circuit;
use f1_core::physics::{DriverKind, PhysicsContext};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::tyre::{temp_grip, wear_grip, OPT_TEMP};
use f1_core::vehicles::{TyreId, VehicleId};
use f1_core::world::{EventKind, Phase, Rng, World, WorldOptions};

const DT: f64 = 1.0 / 60.0;

fn world(id: &str, options: WorldOptions, seed: u32) -> World {
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == id).unwrap();
    let track = Arc::new(Track::new(raw, circuit(id).unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    World::new(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(seed),
    )
}

fn sim(laps: u32, n_ai: u32, warmup: bool) -> WorldOptions {
    WorldOptions {
        laps,
        n_ai,
        tyre_sim: true,
        warmup_lap: warmup,
        ..WorldOptions::default()
    }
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

fn run_to_phase(w: &mut World, phase: Phase, limit: f64) -> f64 {
    let mut t = 0.0;
    while w.phase != phase {
        w.update(DT);
        w.take_events();
        t += DT;
        assert!(t < limit, "phase {phase:?} not reached in {limit} s");
    }
    t
}

#[test]
fn grip_curves_are_monotonic() {
    for tyre in TyreId::ALL {
        let opt = OPT_TEMP[tyre as usize];
        let at = |t: f64| temp_grip(t, tyre, 1.0);
        for k in 20..180 {
            let t = f64::from(k);
            if t < opt {
                assert!(at(t + 1.0) >= at(t));
            } else {
                assert!(at(t + 1.0) <= at(t));
            }
        }
        assert_eq!(at(opt), 1.0);
        let cold = 1.0 - at(opt - 40.0);
        assert!((0.12..0.18).contains(&cold), "cold loss {cold}");
    }
    let mut last = 1.0;
    for k in 0..=100 {
        let g = wear_grip(f64::from(k) / 100.0, 1.0);
        assert!(g <= last);
        // 한 번에 뚝 떨어지지 않는다
        assert!(last - g < 0.02);
        last = g;
    }
    assert!((0.25..0.30).contains(&(1.0 - wear_grip(0.8, 1.0))));
    assert!((0.40..0.45).contains(&(1.0 - wear_grip(1.0, 1.0))));
}

struct Report {
    /// 랩마다 `(평균 랩타임, 평균 최대 마모, 피트에 다녀온 차 수)`.
    stops: Vec<u32>,
    finished: usize,
    cars: usize,
}

fn race(id: &str, laps: u32, seed: u32, trace: bool) -> Report {
    let mut w = world(id, sim(laps, 7, false), seed);
    give_player_to_ai(&mut w);
    run_to_phase(&mut w, Phase::Race, 20.0);
    let cars = w.racers().len();
    let mut seen = vec![0u32; w.cars.len()];
    // 랩 번호마다: 시간, 마모, 온도, 접지력, 수
    let mut table = vec![[0.0f64; 5]; laps as usize + 1];
    let limit = f64::from(laps) * w.track.len / 30.0 + 200.0;
    let mut t = 0.0;
    while t < limit {
        w.update(DT);
        w.take_events();
        t += DT;
        for (i, e) in w.entries.iter().enumerate() {
            if e.racer && e.laps > seen[i] && e.laps <= laps {
                seen[i] = e.laps;
                let c = &w.cars[i];
                let row = &mut table[e.laps as usize];
                row[0] += *e.times.last().unwrap();
                row[1] += c.worst_wear().1;
                row[2] += c.wh.iter().map(|w| w.temp).sum::<f64>() / 4.0;
                row[3] += c.tyre_grip();
                row[4] += 1.0;
            }
        }
        if w.entries
            .iter()
            .all(|e| !e.racer || e.finished != 0 || e.out)
        {
            break;
        }
    }
    let racers = || w.entries.iter().filter(|e| e.racer);
    let report = Report {
        stops: racers().map(|e| e.tyre.stops).collect(),
        finished: racers().filter(|e| e.finished != 0).count(),
        cars,
    };
    println!(
        "{id} {laps} laps seed {seed}: finished {}/{}, stops {:?}, {t:.0} s",
        report.finished, report.cars, report.stops
    );
    if trace {
        for (n, r) in table.iter().enumerate().skip(1) {
            let k = r[4].max(1.0);
            println!(
                "  lap {n}: {:.2} s, wear {:.2}, temp {:.0}, grip {:.3}",
                r[0] / k,
                r[1] / k,
                r[2] / k,
                r[3] / k
            );
        }
    }
    report
}

#[test]
fn ai_races_finish_with_sensible_stops() {
    // 짧은 경기: 아무도 들어가지 않아도 된다
    let short = race("monza", 3, 1, true);
    assert_eq!(short.finished, short.cars);
    assert!(short.stops.iter().all(|&s| s == 0));
    for (id, laps, seed) in [("monza", 10, 2), ("spa", 8, 3), ("hungaroring", 12, 4)] {
        let r = race(id, laps, seed, true);
        assert!(r.finished >= r.cars - 1, "{id}: {}/{}", r.finished, r.cars);
        let stopped = r.stops.iter().filter(|&&s| s > 0).count();
        assert!(stopped >= r.cars / 3, "{id}: only {stopped} cars stopped");
        assert!(r.stops.iter().all(|&s| s <= 2), "{id}: {:?}", r.stops);
    }
}

#[test]
fn warm_up_lap_ends_with_every_car_on_its_slot() {
    for id in ["monza", "hungaroring", "spa", "suzuka"] {
        let mut w = world(id, sim(3, 11, true), 5);
        let slots: Vec<[f64; 3]> = w.cars.iter().map(|c| c.p).collect();
        assert_eq!(w.phase, Phase::Warmup);
        give_player_to_ai(&mut w);
        let limit = w.track.len / 15.0 + 61.0;
        let t = run_to_phase(&mut w, Phase::Grid, limit);
        let mut far: f64 = 0.0;
        let mut temp = 0.0;
        let mut n = 0.0;
        for ((c, e), s) in w.cars.iter().zip(&w.entries).zip(&slots) {
            if !e.racer {
                continue;
            }
            far = far.max((c.p[0] - s[0]).hypot(c.p[2] - s[2]));
            assert!(c.hold && e.warm.parked);
            assert_eq!(e.laps, 0);
            assert_eq!(c.damage, 0.0);
            assert!(c.worst_wear().1 < 0.005, "{id}: wear {}", c.worst_wear().1);
            temp += c.wh.iter().map(|w| w.temp).sum::<f64>() / 4.0 - OPT_TEMP[c.tyre as usize];
            n += 1.0;
        }
        println!(
            "{id}: warm-up {t:.0} s, slot error {far:.2} m, temp {:.0} below optimum",
            -temp / n
        );
        assert!(far < 1.0, "{id}: {far}");
        // 시간 초과가 아니라 모두 스스로 도착한다
        assert!(t < w.track.len / 25.0 + 30.0, "{id}: {t}");
        run_to_phase(&mut w, Phase::Race, 20.0);
    }
}

#[test]
fn skipping_the_warm_up_gives_everyone_the_same_temperature() {
    let mut w = world("monza", sim(3, 7, true), 6);
    for _ in 0..600 {
        w.update(DT);
    }
    w.skip_warmup();
    assert_eq!(w.phase, Phase::Grid);
    for (c, e) in w.cars.iter().zip(&w.entries).filter(|(_, e)| e.racer) {
        assert!(e.warm.parked && c.hold);
        for wh in &c.wh {
            assert_eq!(wh.temp, OPT_TEMP[c.tyre as usize] - 15.0);
        }
    }
}

#[test]
fn idle_player_is_moved_to_the_slot_during_warm_up() {
    let mut w = world("monza", sim(3, 5, true), 7);
    let mut told = false;
    for _ in 0..(200.0 / DT) as usize {
        w.update(DT);
        told |= w
            .take_events()
            .iter()
            .any(|e| matches!(&e.kind, EventKind::Msg(m) if m.contains("옮겼")));
        if w.phase != Phase::Warmup {
            break;
        }
    }
    assert!(told);
    assert_ne!(w.phase, Phase::Warmup);
}

fn advice(w: &mut World, secs: f64) -> Vec<EventKind> {
    let mut out = Vec::new();
    for _ in 0..(secs / DT) as usize {
        w.update(DT);
        out.extend(
            w.take_events()
                .into_iter()
                .map(|e| e.kind)
                .filter(|k| matches!(k, EventKind::PitSoon { .. } | EventKind::PitNow { .. })),
        );
    }
    out
}

#[test]
fn pit_advice_has_no_spam_and_stays_quiet_when_useless() {
    let wear = |w: &mut World, v: f64| {
        let i = w.index_of(w.players[0].me).unwrap();
        for wh in &mut w.cars[i].wh {
            wh.wear = v;
        }
    };
    let mut w = world("monza", sim(12, 3, false), 8);
    run_to_phase(&mut w, Phase::Race, 20.0);
    assert!(advice(&mut w, 5.0).is_empty(), "nothing is wrong");
    wear(&mut w, 0.6);
    let soon = advice(&mut w, 5.0);
    assert!(matches!(&soon[..], [EventKind::PitSoon { .. }]), "{soon:?}");
    wear(&mut w, 0.72);
    let now = advice(&mut w, 5.0);
    match &now[..] {
        [EventKind::PitNow { text, .. }] => println!("{text}"),
        other => panic!("{other:?}"),
    }
    assert!(advice(&mut w, 5.0).is_empty());

    // 마지막 랩
    let mut w = world("monza", sim(1, 3, false), 8);
    run_to_phase(&mut w, Phase::Race, 20.0);
    wear(&mut w, 0.75);
    assert!(advice(&mut w, 3.0).is_empty());

    // 끝까지 버틸 수 있음
    let options = WorldOptions {
        tyre: TyreId::Hard,
        ..sim(2, 3, false)
    };
    let mut w = world("monza", options, 8);
    run_to_phase(&mut w, Phase::Race, 20.0);
    wear(&mut w, 0.56);
    assert!(advice(&mut w, 3.0).is_empty());
}

#[test]
fn options_off_leave_the_original_model() {
    let w = world("monza", WorldOptions::default(), 1);
    assert_eq!(w.phase, Phase::Grid);
    assert!(w.cars.iter().all(|c| c.tyre_model.sim.is_none()));
    assert!(w.tyre_hud(w.players[0].me).is_none());
}

#[test]
fn compounds_differ_in_pace_and_wear() {
    // (랩타임 2, 3랩 평균, 랩당 마모)
    let run = |tyre: TyreId| {
        let options = WorldOptions {
            tyre,
            ..sim(10, 0, false)
        };
        let mut w = world("monza", options, 9);
        give_player_to_ai(&mut w);
        run_to_phase(&mut w, Phase::Race, 20.0);
        let mut wear = Vec::new();
        while w.entries.iter().find(|e| e.racer).unwrap().laps < 3 {
            w.update(DT);
            w.take_events();
            let i = w.entries.iter().position(|e| e.racer).unwrap();
            if w.entries[i].laps as usize > wear.len() {
                wear.push(w.cars[i].worst_wear().1);
            }
            assert!(w.time < 600.0);
        }
        let e = w.entries.iter().find(|e| e.racer).unwrap();
        ((e.times[1] + e.times[2]) / 2.0, (wear[2] - wear[0]) / 2.0)
    };
    let [soft, medium, hard] = TyreId::ALL.map(run);
    for (name, r) in [("soft", soft), ("medium", medium), ("hard", hard)] {
        println!(
            "{name}: {:.3} s, {:.3} wear/lap, {:.1} laps of 10",
            r.0,
            r.1,
            0.8 / r.1
        );
    }
    assert!(soft.0 < medium.0 && medium.0 < hard.0);
    assert!(soft.1 > medium.1 && medium.1 > hard.1);
    let gain = (medium.0 - soft.0) / medium.0;
    assert!((0.007..0.018).contains(&gain), "soft gain {gain}");
}

/// 로프에 끌려가는 차(잠긴 바퀴)는 타이어가 닳지 않는다.
#[test]
fn a_dragged_car_keeps_its_tyres() {
    let mut options = sim(3, 1, false);
    options.car = VehicleId::Hook;
    let mut w = world("monza", options, 1);
    let me = w.players[0].me;
    let mi = w.index_of(me).unwrap();
    let v = 1 - mi;
    w.entries[v].driver = None;
    w.cars[v].driver = f1_core::physics::DriverKind::None;
    for _ in 0..500 {
        w.update(1.0 / 60.0);
    }
    let t = w.track.clone();
    let i = t.idx(t.n as i64 - (600.0 / t.ds) as i64) as f64;
    w.cars[mi].place(&*t, i, 0.0, 0.0);
    w.cars[v].place(&*t, i - 20.0 / t.ds, 0.5, 0.0);
    w.skill();
    let start = w.cars[v].p;
    for _ in 0..1500 {
        w.players[0].input.thr = 1.0;
        w.update(1.0 / 60.0);
        w.take_events();
    }
    let c = &w.cars[v];
    assert!(c.rope.is_some());
    assert!((c.p[0] - start[0]).hypot(c.p[2] - start[2]) > 200.0);
    // 줄이 걸리기 전의 아주 작은 값만 남는다
    assert!(c.wh.iter().all(|x| x.wear < 1e-6));
}

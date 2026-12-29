//! 견인 뒤와 제자리 수리 뒤에 차가 땅 위에 그대로 있는지.

use std::sync::Arc;

use f1_core::circuits::circuit;
use f1_core::physics::{Car, PhysicsContext};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::VehicleId;
use f1_core::world::{Phase, Rng, World, WorldOptions};

const DT: f64 = 1.0 / 60.0;

fn world(id: &str) -> World {
    let (track, terrain) = f1_core::city::street::build(id).unwrap_or_else(|| {
        let raws = all_raw();
        let raw = raws.iter().find(|r| r.id == id).unwrap();
        let track = Arc::new(Track::new(raw, circuit(id).unwrap()));
        let terrain = Arc::new(Terrain::new(&track));
        (track, terrain)
    });
    let dirt = track.dirt > 0.0;
    let options = WorldOptions {
        n_ai: 1,
        car: if dirt {
            VehicleId::Rally
        } else {
            VehicleId::F1
        },
        ..WorldOptions::default()
    };
    let mut w = World::new(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(1),
    );
    while w.phase != Phase::Race {
        step(&mut w);
    }
    for _ in 0..120 {
        step(&mut w);
    }
    w
}

fn step(w: &mut World) {
    w.update(DT);
    w.take_events();
}

fn me(w: &World) -> usize {
    w.index_of(w.players[0].me).unwrap()
}

/// 차 바닥 기준점의 트랙 위 높이와 위쪽 벡터의 y.
fn height(w: &World, c: &Car) -> (f64, f64) {
    let h = c.hcg();
    let p = [
        c.p[0] - c.r[1] * h,
        c.p[1] - c.r[4] * h,
        c.p[2] - c.r[7] * h,
    ];
    let mut o = w.track.at(w.track.nearest_index(p[0], p[2]) as f64, 0.0);
    let hint = o.i;
    w.track.locate(p[0], p[2], hint, &mut o);
    w.track.surface(&mut o);
    (p[1] - o.h, c.r[4])
}

/// 트랙의 `frac` 지점에서 부서지고 견인을 받는다.
/// 돌려주는 값: 내려놓은 뒤 3초 동안의 가장 큰 높이 오차와 속력.
fn tow(id: &str, frac: f64, fast: bool) -> (f64, f64) {
    let mut w = world(id);
    let i = me(&w);
    let t = w.track.clone();
    let k = (frac * t.n as f64) as usize;
    w.cars[i].place(&*t, k as f64, 0.0, 0.0);
    for _ in 0..60 {
        step(&mut w);
    }
    w.cars[i].damage = 1.0;
    w.cars[i].dm.e = 1.0;
    w.cars[i].dead = true;
    assert!(w.call_tow(), "{id} {frac}: no tow");
    if fast {
        w.call_tow();
    }
    for f in 0.. {
        step(&mut w);
        if !w.cars[i].towed && !w.cars[i].wait_tow {
            break;
        }
        assert!(f < 60 * 200, "{id} {frac}: tow never ends");
    }
    let (mut off, mut speed) = (0.0_f64, 0.0_f64);
    for _ in 0..180 {
        let (h, up) = height(&w, &w.cars[i]);
        off = off.max(h.abs()).max(if up < 0.9 { 9.0 } else { 0.0 });
        speed = speed.max(w.cars[i].speed);
        step(&mut w);
    }
    (off, speed)
}

#[test]
fn a_towed_car_is_set_down_on_the_ground() {
    let mut bad = Vec::new();
    for id in ["monza", "spa", "canyon", "forest", "haeon", "suzuka"] {
        for k in 0..8 {
            let frac = (f64::from(k) + 0.3) / 8.0;
            let fast = k % 2 == 1;
            let (off, speed) = tow(id, frac, fast);
            println!("{id} {frac:.2} fast {fast}: off {off:.2} m, speed {speed:.1}");
            if off > 0.35 || speed > 2.0 {
                bad.push((id, frac));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// 달리는 중에 뒤집히고 부서진 차: 그 자리, 그 높이에서 바로 고쳐진다.
#[test]
fn repair_on_the_spot() {
    for id in ["monza", "spa", "canyon", "haeon"] {
        let mut w = world(id);
        let i = me(&w);
        let t = w.track.clone();
        assert!(!w.repair_here(0), "{id}: nothing to repair");
        for k in 0..5 {
            let at = (f64::from(k) + 0.4) / 5.0 * t.n as f64;
            w.cars[i].place(&*t, at.floor(), 1.0, 90.0);
            for _ in 0..20 {
                step(&mut w);
            }
            let flipped = k % 2 == 1;
            let c = &mut w.cars[i];
            c.damage = 1.0;
            c.dm.f = 1.0;
            c.dead = true;
            c.lost[0] = true;
            c.wh[0].wear = 1.0;
            c.wh[1].wear = 0.3;
            if flipped {
                let (r, u, b) = (
                    [c.r[0], c.r[3], c.r[6]],
                    [c.r[1], c.r[4], c.r[7]],
                    [c.r[2], c.r[5], c.r[8]],
                );
                c.from_axes(r.map(|v| -v), u.map(|v| -v), b);
                c.rotm();
            }
            let (p, v) = (c.p, c.speed);
            assert!(w.repair_here(0));
            let c = &w.cars[i];
            assert!(!c.dead && c.damage == 0.0 && !c.lost.contains(&true));
            assert_eq!((c.wh[0].wear, c.wh[1].wear), (0.0, 0.3));
            assert!((c.p[0] - p[0]).hypot(c.p[2] - p[2]) < 0.7);
            assert!((c.speed - v).abs() < 1.0);
            let (h, up) = height(&w, c);
            assert!(h.abs() < 0.35 && up > 0.9, "{id} {k}: {h} {up}");
        }
    }
}

/// 견인 중 어느 때 눌러도 견인이 취소되고 땅 위에서 바로 달릴 수 있다.
#[test]
fn repair_cancels_the_tow() {
    for wait in [1, 300, 600, 900, 1200] {
        let mut w = world("spa");
        let i = me(&w);
        w.cars[i].damage = 1.0;
        w.cars[i].dead = true;
        assert!(w.call_tow());
        for _ in 0..wait {
            step(&mut w);
        }
        if w.tow.as_ref().is_none_or(|t| t.c != i) {
            continue;
        }
        w.repair_here(0);
        assert!(w.tow.is_none() && !w.cars[i].towed && !w.cars[i].wait_tow);
        for _ in 0..180 {
            step(&mut w);
        }
        let (h, up) = height(&w, &w.cars[i]);
        assert!(h.abs() < 0.35 && up > 0.9, "{wait}: {h} {up}");
        assert!(w.cars[i].speed < 3.0, "{wait}: {}", w.cars[i].speed);
    }
}

/// 견인 뒤의 R. 오프라인의 새 차는 경기를 새로 만든다.
#[test]
fn reset_after_a_tow_stays_on_the_ground() {
    let mut w = world("canyon");
    let i = me(&w);
    w.cars[i].damage = 1.0;
    w.cars[i].dead = true;
    assert!(w.call_tow());
    w.call_tow();
    for _ in 0..60 * 90 {
        step(&mut w);
    }
    let id = w.cars[i].id;
    w.reset(id);
    for _ in 0..180 {
        step(&mut w);
    }
    let (h, up) = height(&w, &w.cars[i]);
    assert!(h.abs() < 0.35 && up > 0.9, "{h} {up}");
}

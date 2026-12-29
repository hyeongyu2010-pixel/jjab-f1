//! 해온시 자유 주행: 시내 차량, 차 빼앗기, 벽.

use f1_core::city::street::{self, ROAM};
use f1_core::physics::{DriverKind, PhysicsContext};
use f1_core::vehicles::VehicleId;
use f1_core::world::{EventKind, PlayerMode, Rng, World, WorldOptions};

fn world(seed: u32) -> World {
    let (track, terrain) = street::build(ROAM).expect("city");
    let options = WorldOptions {
        car: VehicleId::Gt,
        n_ai: 12,
        ..Default::default()
    };
    World::new(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(seed),
    )
}

fn run(w: &mut World, seconds: f64, mut each: impl FnMut(&mut World)) {
    for _ in 0..(seconds * 60.0) as usize {
        w.update(1.0 / 60.0);
        each(w);
    }
}

fn traffic(w: &World) -> Vec<usize> {
    (0..w.cars.len())
        .filter(|&i| w.cars[i].kin && w.cars[i].p[1] > -400.0)
        .collect()
}

#[test]
fn traffic_drives_by_itself_and_repeats() {
    let sum = |seed| {
        let mut w = world(seed);
        assert_eq!(w.players[0].mode, PlayerMode::Drive);
        assert!(traffic(&w).len() >= 120, "{}", traffic(&w).len());
        let city = w.track.city.clone().expect("city");
        let mut moved = 0.0;
        run(&mut w, 60.0, |w| {
            for i in traffic(w) {
                let c = &w.cars[i];
                moved += c.speed / 60.0;
                let g = city.ground(c.p[0], c.p[2], c.p[1]);
                assert!((c.p[1] - g.h).abs() < 1.2, "{} {:?} {:?}", c.id, c.p, g);
            }
        });
        // 아무도 건드리지 않으면 사고가 나지 않는다
        assert!(traffic(&w).len() >= 120, "{}", traffic(&w).len());
        println!("metres driven {moved:.0}");
        assert!(moved > 5000.0);
        w.cars.iter().map(|c| c.p[0] + c.p[2] * 3.0).sum::<f64>()
    };
    assert_eq!(sum(3).to_bits(), sum(3).to_bits());
}

/// 플레이어를 시내 차량 앞에 세우고 빼앗아 탄 다음 달려 본다.
#[test]
fn a_passing_car_can_be_taken_and_crashed() {
    let mut w = world(5);
    run(&mut w, 2.0, |_| {});
    assert!(w.exit(true));
    let i = traffic(&w)[0];
    let id = w.cars[i].id;
    // 차 앞 12 m에 선다
    let c = &w.cars[i];
    let (p, r) = (c.p, c.r);
    let ped = w.players[0].ped.as_mut().expect("on foot");
    ped.ped.p = [p[0] - r[2] * 14.0, p[1], p[2] - r[8] * 14.0];
    run(&mut w, 9.0, |_| {});
    let c = &w.cars[i];
    println!("speed after waiting {:.2}", c.speed);
    let (p, r) = (c.p, c.r);
    let ped = w.players[0].ped.as_mut().expect("on foot");
    ped.ped.p = [p[0] - r[0] * 1.8, p[1], p[2] - r[6] * 1.8];
    run(&mut w, 0.2, |_| {});
    assert!(w.enter(Some(id)));
    run(&mut w, 1.5, |_| {});
    assert_eq!(w.players[0].car, Some(id));
    let c = &w.cars[i];
    assert!(!c.kin && c.driver != DriverKind::Ai);
    // 그대로 밟으면 어딘가에 부딪히지만 도시를 뚫고 나가지는 않는다
    let city = w.track.city.clone().expect("city");
    let mut top = 0.0_f64;
    let mut hits = 0;
    w.players[0].input.thr = 1.0;
    run(&mut w, 40.0, |w| {
        hits += w
            .take_events()
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Hit { .. }))
            .count();
        let c = &w.cars[i];
        top = top.max(c.speed);
        for b in &city.buildings {
            let inside = (0..4).all(|k| {
                let (a, q) = (b.k[k], b.k[(k + 1) % 4]);
                let s = (q[0] - a[0]) * (c.p[2] - a[1]) - (q[1] - a[1]) * (c.p[0] - a[0]);
                s > 0.0
            }) || (0..4).all(|k| {
                let (a, q) = (b.k[k], b.k[(k + 1) % 4]);
                let s = (q[0] - a[0]) * (c.p[2] - a[1]) - (q[1] - a[1]) * (c.p[0] - a[0]);
                s < 0.0
            });
            assert!(!inside || c.p[1] > b.y + b.h, "in a building {:?}", c.p);
        }
    });
    println!("top {:.0} km/h, bumps {hits}", top * 3.6);
    assert!(top > 15.0);
}

#[test]
fn a_shunted_car_is_let_go_and_comes_back() {
    let mut w = world(9);
    run(&mut w, 1.0, |_| {});
    assert!(w.exit(true));
    // 멀리 있는 차는 받히면 바로 다른 곳에 다시 나타난다
    let me = w.players[0].ped.as_ref().expect("on foot").ped.p;
    let away = |c: &f1_core::physics::Car| (c.p[0] - me[0]).hypot(c.p[2] - me[2]);
    let i = traffic(&w)
        .into_iter()
        .min_by(|&a, &b| away(&w.cars[a]).total_cmp(&away(&w.cars[b])))
        .expect("traffic");
    assert!(away(&w.cars[i]) < 130.0);
    w.cars[i].hit = 3.0;
    w.cars[i].v[0] += 2.0;
    run(&mut w, 0.1, |_| {});
    assert!(!w.cars[i].kin);
    let mut back = false;
    run(&mut w, 25.0, |w| back |= w.cars[i].kin);
    assert!(back);
}

#[test]
fn spare_cars_stand_clear_of_each_other() {
    let w = world(1);
    let parked: Vec<_> = w
        .cars
        .iter()
        .filter(|c| c.parked && c.p[1] > -400.0)
        .collect();
    assert!(parked.len() >= 10);
    let me = w.players[0].me;
    for (k, a) in parked.iter().enumerate() {
        let others = w.cars.iter().filter(|c| c.id != a.id && c.p[1] > -400.0);
        for b in others {
            let d = (a.p[0] - b.p[0]).hypot(a.p[2] - b.p[2]);
            assert!(d > 3.2, "{k}: {d:.1} m from {:?} (mine {me})", b.kind);
        }
    }
}

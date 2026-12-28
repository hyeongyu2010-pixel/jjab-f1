//! 방장과 손님 두 월드가 소켓 없이 상태를 주고받으며 경기한다. 값 단위 비교가
//! 아니라 서로의 차가 제자리에 보이는지, 나가면 정리되는지 확인한다.

use std::collections::HashMap;
use std::sync::Arc;

use f1_core::circuits::circuit;
use f1_core::physics::PhysicsContext;
use f1_core::snapshot::{
    NetConfig, NetFrame, NetPlayer, NetProfile, NetRace, NetSetup, Snapshot, CAR_BYTES,
};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_core::world::{EventKind, GameMode, Klass, Phase, Pilot, Rng, World, WorldOptions};

const START: f64 = 1_000_000.0;

fn profiles() -> HashMap<u32, NetProfile> {
    [1, 2]
        .into_iter()
        .map(|p| {
            let profile = NetProfile {
                pilot: Pilot::new(format!("P{p}"), p),
                car: VehicleId::F1,
                spec: SpecPatch::EMPTY,
                tyre: TyreId::Soft,
                cheat: false,
                col: None,
            };
            (p, profile)
        })
        .collect()
}

fn race() -> NetRace {
    let player = |peer, slot, grid| NetPlayer { peer, slot, grid };
    NetRace {
        id: 7,
        players: vec![player(1, 0, 1), player(2, 1, 2)],
        sd: 0.25,
        go: Some(START + 900.0),
        cfg: NetConfig {
            mode: GameMode::Race,
            ai: 3,
            klass: Some(Klass::Same),
            hc: VehicleId::F1,
            skill: 0.97,
            tun: false,
            tyre_sim: false,
            warmup: false,
            weather: f1_core::weather::WeatherKind::Clear,
        },
    }
}

fn world(me: u32) -> World {
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == "monza").unwrap();
    let track = Arc::new(Track::new(raw, circuit("monza").unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    let setup = NetSetup {
        me,
        host: 1,
        race: race(),
        now: START,
        profiles: profiles(),
        connected: vec![1, 2],
        present: vec![1, 2],
    };
    let options = WorldOptions {
        me: Pilot::new(format!("P{me}"), me),
        ..WorldOptions::default()
    };
    World::new_net(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(me),
        setup,
    )
}

fn frame(now: f64, present: &[u32], packet: Option<(u32, Snapshot)>) -> NetFrame {
    NetFrame {
        now,
        host: 1,
        race: None,
        profiles: Vec::new(),
        connected: present.to_vec(),
        present: present.to_vec(),
        packets: packet.into_iter().collect(),
    }
}

/// `viewer`가 보는 번호 `nid` 차와 `owner`가 계산하는 같은 차의 거리.
fn gap(viewer: &World, owner: &World, nid: u8) -> f64 {
    let at = |w: &World| {
        let n = w.net.as_ref().unwrap();
        w.car(n.by_nid[&nid]).unwrap().p
    };
    let (a, b) = (at(viewer), at(owner));
    (a[0] - b[0]).hypot(a[2] - b[2])
}

#[test]
fn two_worlds_see_each_other_and_clean_up_after_a_leaver() {
    let mut host = world(1);
    let mut guest = world(2);
    assert_eq!(host.cars.len(), guest.cars.len());
    let (mut to_host, mut to_guest) = (None, None);
    let mut now = START;
    let mut worst: f64 = 0.0;
    let mut moved: f64 = 0.0;
    for f in 0..1500 {
        now += 1000.0 / 60.0;
        for w in [&mut host, &mut guest] {
            w.players[0].input.thr = 1.0;
            w.players[0].input.brk = 0.0;
        }
        host.net_update(1.0 / 60.0, frame(now, &[1, 2], to_host.take()));
        guest.net_update(1.0 / 60.0, frame(now, &[1, 2], to_guest.take()));
        host.take_events();
        guest.take_events();
        if f % 2 == 0 {
            let a = host.snap();
            assert_eq!(a.cars.len() % CAR_BYTES, 0);
            to_guest = Some((1, a));
            to_host = Some((2, guest.snap()));
        }
        if f == 800 {
            moved = host.car(host.players[0].me).unwrap().speed;
        }
        // 출발하고 첫 코너 전까지: 사람 차 두 대와 AI 한 대
        if (700..900).contains(&f) {
            worst = worst
                .max(gap(&host, &guest, 1))
                .max(gap(&guest, &host, 0))
                .max(gap(&guest, &host, 8));
        }
    }
    assert!(host.phase == Phase::Race && guest.phase == Phase::Race);
    // 두 월드가 같은 시각에 돌고 상태가 두 프레임마다 오간다
    assert!(worst < 3.0, "remote cars are {worst} m off");
    assert!(moved > 5.0, "host car speed {moved}");

    let before = host.cars.len();
    let mut left = false;
    for _ in 0..3 {
        now += 1000.0 / 60.0;
        host.net_update(1.0 / 60.0, frame(now, &[1], None));
        left |= host
            .take_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::Unview { .. }));
    }
    assert!(left);
    assert_eq!(host.cars.len(), before - 1);
}

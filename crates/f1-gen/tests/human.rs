//! Compares the driver's meshes and poses with the original `human.js`. The
//! fixture comes from `docs-port/golden-models/export-human.mjs`.

mod common;

use common::{nums, part, Report};
use f1_core::ped::{Ledge, Ped, PedState};
use f1_core::people::DRIVERS;
use f1_gen::geom::{DMat4, DQuat, DVec3, Geo};
use f1_gen::human::{self, Rig, Seat, BONES};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/human.json")).unwrap()
}

fn mesh(name: &str) -> Geo {
    match name {
        "body" => human::body_geo(),
        "eyes" => human::eye_geo(),
        "lidU" => human::lid_geo(true),
        "lidD" => human::lid_geo(false),
        "helmet" => human::helmet_geo(),
        _ => {
            let fine = name.ends_with('f');
            let i: usize = name[4..].trim_end_matches('f').parse().unwrap();
            let face = DRIVERS[i].face;
            if name.starts_with("head") {
                human::head_geo(&face, fine)
            } else {
                human::hair_geo(&face, fine).expect("hair")
            }
        }
    }
}

#[test]
fn meshes_match_the_original() {
    let fixture = fixture();
    let mut r = Report::default();
    let meshes = fixture["meshes"].as_object().unwrap();
    for (name, want) in meshes {
        part(&format!("human.{name}"), &mesh(name), want, &mut r);
    }
    println!(
        "{} meshes; max deviation: position {:.6} m, normal {:.6}, other {:.6}; outside: {}",
        meshes.len(),
        r.worst[0],
        r.worst[1],
        r.worst[2],
        r.off
    );
    assert!(
        r.failures.is_empty(),
        "{}",
        r.failures[..r.failures.len().min(40)].join("\n")
    );
}

fn ped(step: &Value) -> Ped {
    let num = |k: &str| step.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let mut p = Ped::new();
    p.p = [1.0, 2.0, 3.0];
    p.yaw = 0.7;
    p.state = match step.get("state").and_then(Value::as_str) {
        Some("air") => PedState::Air,
        Some("climb") => PedState::Climb,
        Some("tumble") => PedState::Tumble,
        Some("getup") => PedState::Getup,
        _ => PedState::Ground,
    };
    p.t = num("t");
    p.phase = num("phase");
    p.sp = num("sp");
    p.crouch = num("crouch");
    p.land = num("land");
    p.lean = num("lean");
    p.rx = num("rx");
    p.air = num("air");
    p.sit = num("sit") > 0.0;
    if let Some(v) = step.get("v") {
        let v = nums(v);
        p.v = [v[0], v[1], v[2]];
    }
    p.emote = step
        .get("emote")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    p.ledge = step.get("ledge").map(|l| Ledge {
        a: [0.0; 3],
        b: [0.0; 3],
        top: 0.0,
        t: l["t"].as_f64().unwrap(),
        d: 0.0,
        d0: [0.0; 2],
    });
    p
}

fn check(rig: &Rig, want: &Value, label: &str, worst: &mut f64) {
    let hips = nums(&want["hips"]);
    let off = (rig.hips - DVec3::new(hips[0], hips[1], hips[2])).length();
    assert!(off < 1e-3, "{label}: hips off by {off}");
    for b in 0..BONES {
        let q = nums(&want["q"][b]);
        let q = DQuat::from_xyzw(q[0], q[1], q[2], q[3]).normalize();
        // q and -q are the same rotation
        let d = rig.rotations[b].dot(q).abs().min(1.0);
        let angle = 2.0 * d.acos();
        assert!(angle < 2e-2, "{label}: bone {b} off by {angle} rad");
        *worst = f64::max(*worst, angle);
    }
}

#[test]
fn poses_match_the_original() {
    let fixture = fixture();
    let mut rig = Rig::new(5.0);
    let mut worst = 0.0;
    for (i, pose) in fixture["poses"].as_array().unwrap().iter().enumerate() {
        rig.update(&ped(&pose["ped"]), [0.3, -0.2], 0.05, || 0.5);
        check(&rig, pose, &format!("pose {i}"), &mut worst);
    }
    rig.seat(
        1.0,
        1.0,
        Seat {
            hands: true,
            ..Seat::default()
        },
    );
    for (left, s) in [(true, -1.0), (false, 1.0)] {
        rig.hand(
            left,
            DVec3::new(s * 0.15, 0.9, -0.4),
            DVec3::new(s * 0.6, 0.5, 0.0),
        );
    }
    check(&rig, &fixture["hands"], "hands", &mut worst);
    println!("max pose deviation {worst:.6} rad");
}

#[test]
fn skin_data_is_consistent() {
    let body = human::body_geo();
    let weights = &body.attr("skinWeight").unwrap().data;
    for w in weights.chunks(4) {
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }
    for m in Rig::new(0.0).skin_matrices() {
        assert!(m.abs_diff_eq(DMat4::IDENTITY, 1e-12));
    }
}

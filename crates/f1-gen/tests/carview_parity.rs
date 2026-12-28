//! Pose, damage and dash screen against the original `CarView`. The fixture
//! comes from `docs-port/golden-models/export-view.mjs`.

use f1_core::physics::{Car, Damage, Dent, DentKind, DriverKind};
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_gen::carview::{self, Anim, Body, DashInfo};
use f1_gen::geom::{DMat3, DMat4, DQuat, DVec3, Geo};
use f1_gen::paint::Color;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/carview.json")).unwrap()
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn car(key: &str) -> Car {
    let id = VehicleId::ALL.into_iter().find(|i| i.key() == key).unwrap();
    let mut c = Car::new(SpecPatch::EMPTY, TyreId::Soft, id);
    c.p = [3.0, 1.2, -5.0];
    c.driver = DriverKind::Ai;
    c
}

fn near(worst: &mut f64, got: f64, want: f64, label: &str) {
    let d = (got - want).abs();
    assert!(d < 1e-3, "{label}: {got} != {want}");
    *worst = worst.max(d);
}

fn rotation(worst: &mut f64, got: DMat3, want: &Value, label: &str) {
    let w = nums(want);
    let want = DMat3::from_quat(DQuat::from_xyzw(w[0], w[1], w[2], w[3]).normalize());
    for (a, b) in got.to_cols_array().iter().zip(want.to_cols_array()) {
        near(worst, *a, b, label);
    }
}

#[test]
fn poses_match() {
    let mut worst = 0.0;
    for want in fixture()["poses"].as_array().unwrap() {
        let key = want["type"].as_str().unwrap();
        let mut c = car(key);
        let m = DMat3::from_rotation_x(0.05)
            * DMat3::from_rotation_y(0.7)
            * DMat3::from_rotation_z(-0.08);
        c.r = m.transpose().to_cols_array();
        (c.steer, c.brk, c.speed, c.aero) = (0.6, 0.8, 60.0, 0.7);
        (c.p_mgu, c.parked, c.air, c.bed_a, c.bed_z) = (-2e4, false, 1, 0.3, 0.4);
        c.dm = Damage {
            f: 0.7,
            r: 0.2,
            l: 0.5,
            k: 0.1,
            e: 0.0,
        };
        for (i, w) in c.wh.iter_mut().enumerate() {
            w.x = if w.front { c.sag_f } else { c.sag_r } + [0.03, -0.04, 0.2, -0.2][i];
            w.rot = 1.0 + i as f64;
            w.fz = 900.0;
        }
        let model = carview::model(c.kind, 0.42);
        let mut anim = Anim::default();
        let distance = DVec3::from_array(c.p).distance(DVec3::new(8.0, 3.0, 4.0));
        let mut pose = None;
        for _ in 0..3 {
            pose = Some(carview::pose(&c, &model, &mut anim, 1.0 / 60.0, distance));
        }
        let pose = pose.unwrap();
        let root: DMat4 = carview::root_matrix(&c);
        for (a, b) in root.to_cols_array().iter().zip(nums(&want["root"])) {
            near(&mut worst, *a, b, key);
        }
        for i in 0..4 {
            let w = &want["wheels"][i];
            let node = pose.wheels[i];
            for (a, b) in node.at.to_array().iter().zip(nums(&w["at"])) {
                near(&mut worst, *a, b, &format!("{key} wheel {i}"));
            }
            rotation(
                &mut worst,
                DMat3::from_mat4(node.matrix()),
                &w["q"],
                &format!("{key} wheel {i} turn"),
            );
            let [pitch, yaw] = pose.spin[i];
            rotation(
                &mut worst,
                DMat3::from_rotation_y(yaw) * DMat3::from_rotation_x(pitch),
                &w["spin"],
                &format!("{key} wheel {i} spin"),
            );
        }
        let [pitch, roll] = pose.helm;
        rotation(
            &mut worst,
            DMat3::from_rotation_x(pitch) * DMat3::from_rotation_z(roll),
            &want["helm"],
            key,
        );
        if !want["flaps"].is_null() {
            for (a, b) in pose.flaps.iter().zip(nums(&want["flaps"])) {
                near(&mut worst, *a, b, "flaps");
            }
        }
        if !want["bed"].is_null() {
            let (a, at) = pose.bed.unwrap();
            for (got, b) in [a, at.x, at.y, at.z].iter().zip(nums(&want["bed"])) {
                near(&mut worst, *got, b, "bed");
            }
        }
        if !want["winglets"].is_null() {
            for (got, w) in pose.winglets.unwrap().iter().zip(0..) {
                for (a, b) in got.iter().zip(nums(&want["winglets"][w])) {
                    near(&mut worst, *a, b, "winglet");
                }
            }
        }
        let l = pose.lights;
        for (a, b) in [l.brake, l.rain, l.heat, l.head]
            .iter()
            .zip(nums(&want["lights"]))
        {
            near(&mut worst, f64::from(*a), b, &format!("{key} lights"));
        }
        assert_eq!(pose.shadow_visible, want["shadow"].as_bool().unwrap());
    }
    println!("pose: max deviation {worst:.6}");
}

fn samples(g: &Geo, name: &str) -> Vec<f64> {
    let a = g.attr(name).unwrap();
    let count = g.count();
    (0..160)
        .flat_map(|j| {
            let i = ((j as f64 + 0.5) * count as f64 / 160.0) as usize;
            (0..a.size).map(move |k| f64::from(a.data[i * a.size + k]))
        })
        .collect()
}

fn dent(v: &Value) -> Dent {
    let n = |k: &str| v[k].as_f64().unwrap();
    Dent {
        kind: match v["kind"].as_str().unwrap() {
            "front" => DentKind::Front,
            "rear" => DentKind::Rear,
            "cornerF" => DentKind::CornerF,
            "cornerR" => DentKind::CornerR,
            "side" => DentKind::Side,
            _ => DentKind::Scrape,
        },
        x: n("x"),
        y: n("y"),
        z: n("z"),
        dx: n("dx"),
        dz: n("dz"),
        s: n("s"),
        vt: 0.0,
        wall: None,
        sd: Some(n("sd")),
    }
}

#[test]
fn damage_matches() {
    let mut worst = 0.0f64;
    let mut off = 0;
    let mut total = 0;
    for want in fixture()["damage"].as_array().unwrap() {
        let key = want["type"].as_str().unwrap();
        let mut c = car(key);
        c.dents = want["dents"].as_array().unwrap().iter().map(dent).collect();
        let model = carview::model(c.kind, 1.2);
        let low = carview::model(c.kind, carview::lod_quality(c.kind, 1.2));
        let mut body = Body::new(&model, &low, c.fixed);
        body.sync(&c, &model, || 0.5);
        for (name, mesh) in [
            ("body", Some(&body.body)),
            ("bodyLo", Some(&body.body_lo)),
            ("front", body.front.as_ref()),
            ("rear", body.rear.as_ref()),
        ] {
            let Some(mesh) = mesh else { continue };
            for attr in ["position", "normal", "aD"] {
                let want = nums(&want[name][attr]);
                for (a, b) in samples(mesh, attr).iter().zip(&want) {
                    let d = (a - b).abs();
                    worst = worst.max(d);
                    total += 1;
                    if d > if attr == "aD" { 2.0 / 255.0 } else { 1e-3 } {
                        off += 1;
                    }
                }
            }
        }
    }
    println!("damage: max deviation {worst:.6}, {off} of {total} values outside tolerance");
    assert_eq!(off, 0, "max deviation {worst}");
}

#[test]
fn dash_matches() {
    let want = &fixture()["dash"];
    let info = DashInfo {
        gear: "3".into(),
        rev: want["info"]["rev"].as_f64().unwrap(),
        lap: "2".into(),
        battery: want["info"]["bat"].as_f64().unwrap(),
        speed_kmh: want["speed"].as_f64().unwrap(),
    };
    let image = carview::dash(&info);
    let byte = |c: &str| {
        let c = Color::parse(c).linear();
        c.map(|v| (f1_srgb(v) * 255.0).round() as i32)
    };
    let close = |x: f64, y: f64, c: &str| {
        let p = image.pixel(x as u32, y as u32);
        let want = byte(c);
        (0..3).all(|i| (i32::from(p[i]) - want[i]).abs() <= 2)
    };
    let mut checked = 0;
    for op in want["ops"].as_array().unwrap() {
        let color = op[1].as_str().unwrap();
        match op[0].as_str().unwrap() {
            "arc" => {
                let (x, y) = (op[2].as_f64().unwrap(), op[3].as_f64().unwrap());
                assert!(close(x, y, color), "led at {x},{y} is not {color}");
            }
            "rect" => {
                let [x, y, w, h] = [2, 3, 4, 5].map(|i| op[i].as_f64().unwrap());
                // background: a corner; bar: its inside and its end
                let (px, py) = if w > 380.0 {
                    (4.0, 215.0)
                } else {
                    (x + w - 4.0, y + h / 2.0)
                };
                assert!(close(px, py, color), "rect at {px},{py} is not {color}");
            }
            _ => {
                let text = op[2].as_str().unwrap();
                let (x, y) = (op[3].as_f64().unwrap(), op[4].as_f64().unwrap());
                // the glyphs differ; some pixel near the anchor has the colour
                let found = (-30..=30).any(|dx| {
                    (-20..=20).any(|dy| close(x + f64::from(dx), y + f64::from(dy), color))
                });
                assert!(found, "no {color} text {text} at {x},{y}");
            }
        }
        checked += 1;
    }
    println!("dash: {checked} draw operations match");
}

fn f1_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

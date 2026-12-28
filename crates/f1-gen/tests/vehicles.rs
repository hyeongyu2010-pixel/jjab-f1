//! Compares every vehicle with the original JavaScript. The fixture comes from
//! `docs-port/golden-models/export.mjs`; when its `out/` dumps exist, every
//! vertex is compared as well as the committed samples.

mod common;

use common::{nums, part, Report};
use f1_core::vehicles::VehicleId;
use f1_gen::carview::model;
use serde_json::Value;

#[test]
fn vehicles_match_the_original() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/vehicles.json")).unwrap();
    let mut r = Report::default();
    let mut seen = 0;
    for id in VehicleId::ALL {
        for q in [1.0, if id.key() == "f1" { 0.42 } else { 0.4 }] {
            let key = format!("{}@{q}", id.key());
            let want = &fixture[&key];
            assert!(want.is_object(), "no fixture for {key}");
            seen += 1;
            let m = model(id, q);
            let parts = [
                ("body", Some(&m.body)),
                ("front", m.front.as_ref()),
                ("rear", m.rear.as_ref()),
                ("wf", Some(&m.wf)),
                ("wr", Some(&m.wr)),
                ("helm", Some(&m.helm)),
                ("pilot", m.pilot.as_ref()),
                ("bed", m.bed.as_ref()),
                ("inner", m.inner.as_ref()),
                ("winglet", m.winglet.as_ref()),
            ];
            for (name, g) in parts {
                match (g, want["parts"].get(name)) {
                    (Some(g), Some(w)) => part(&format!("{key}.{name}"), g, w, &mut r),
                    (None, None) => {}
                    (g, _) => r
                        .failures
                        .push(format!("{key}.{name}: present = {}", g.is_some())),
                }
            }
            for (name, have) in [
                ("eye", Some(m.eye)),
                ("wheelAt", Some(m.wheel_at)),
                ("arch", m.arch),
                ("hp", m.hp),
            ] {
                if let (Some(have), Some(w)) = (have, want.get(name)) {
                    for (a, b) in have.iter().zip(nums(w)) {
                        if (a - b).abs() > 1e-3 {
                            r.failures.push(format!("{key}.{name}: {a} want {b}"));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(seen, fixture.as_object().unwrap().len());
    println!(
        "{seen} models; max deviation: position {:.6} m, normal {:.6}, other {:.6}; \
         components outside tolerance: {}",
        r.worst[0], r.worst[1], r.worst[2], r.off
    );
    assert!(
        r.failures.is_empty(),
        "{} failures:\n{}",
        r.failures.len(),
        r.failures[..r.failures.len().min(40)].join("\n")
    );
}

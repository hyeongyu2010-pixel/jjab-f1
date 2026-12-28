//! Mesh comparison against the fixtures exported from the original.

use std::path::PathBuf;

use f1_gen::geom::Geo;
use serde_json::Value;

fn tolerance(attr: &str) -> f64 {
    if attr == "position" {
        1e-3
    } else if attr == "normal" || attr == "uv" {
        1e-3
    } else {
        2.0 / 255.0
    }
}

pub fn nums(v: &Value) -> Vec<f64> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|x| x.as_f64().expect("number"))
        .collect()
}

#[derive(Default)]
pub struct Report {
    pub worst: [f64; 3],
    pub off: usize,
    pub failures: Vec<String>,
}

fn class(attr: &str) -> usize {
    match attr {
        "position" => 0,
        "normal" => 1,
        _ => 2,
    }
}

pub fn part(key: &str, g: &Geo, want: &Value, r: &mut Report) {
    let count = want["count"].as_u64().unwrap() as usize;
    let indices = want["indices"].as_u64().unwrap() as usize;
    if g.count() != count || g.index_count() != indices {
        r.failures.push(format!(
            "{key}: {} vertices / {} indices, want {count} / {indices}",
            g.count(),
            g.index_count()
        ));
        return;
    }
    let dumps =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs-port/golden-models/out");
    if let Some(tri) = want.get("triangles") {
        let index = g.index.as_deref().unwrap_or_default();
        for (j, v) in nums(tri).iter().enumerate() {
            let i = ((j as f64 + 0.5) * indices as f64 / 24.0) as usize;
            if index.get(i).map(|&x| f64::from(x)) != Some(*v) {
                r.failures.push(format!("{key}: index {i} differs"));
                break;
            }
        }
        if let Ok(bytes) = std::fs::read(dumps.join(format!("{key}.index.u32"))) {
            let same = bytes
                .chunks(4)
                .zip(index)
                .all(|(b, &i)| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == i);
            if !same {
                r.failures.push(format!("{key}: triangles differ"));
            }
        }
    }
    for (name, w) in want["attrs"].as_object().unwrap() {
        let Some(a) = g.attr(name) else {
            r.failures.push(format!("{key}: missing {name}"));
            continue;
        };
        let s = a.size;
        let tol = tolerance(name);
        let mut worst = 0.0f64;
        let (min, max) = (nums(&w["min"]), nums(&w["max"]));
        for k in 0..s {
            let col = a.data.iter().skip(k).step_by(s).map(|&v| f64::from(v));
            let lo = col.clone().fold(f64::INFINITY, f64::min);
            let hi = col.fold(f64::NEG_INFINITY, f64::max);
            worst = worst.max((lo - min[k]).abs()).max((hi - max[k]).abs());
        }
        for (j, v) in nums(&w["sample"]).chunks(s).enumerate() {
            let i = ((j as f64 + 0.5) * count as f64 / 24.0) as usize;
            for k in 0..s {
                worst = worst.max((f64::from(a.data[i * s + k]) - v[k]).abs());
            }
        }
        if let Ok(bytes) = std::fs::read(dumps.join(format!("{key}.{name}.f32"))) {
            let mut off = 0;
            for (x, b) in a.data.iter().zip(bytes.chunks(4)) {
                let d = f64::from((x - f32::from_le_bytes([b[0], b[1], b[2], b[3]])).abs());
                worst = worst.max(d);
                off += usize::from(d > tol);
            }
            r.off += off;
        }
        r.worst[class(name)] = r.worst[class(name)].max(worst);
        if worst > tol {
            r.failures.push(format!("{key}.{name}: off by {worst:.5}"));
        }
    }
}

//! Build scenery and report sizes and times; optionally write textures.
//!
//! `cargo run --release -p f1-scenery --example dump -- [circuit|all] [out dir]`
//! With an out directory, textures are written as PNG (top row first, as the
//! original canvas) and the chunk list as `<circuit>.txt`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::time::Instant;

use f1_core::circuits::circuit;
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_scenery::{build, Detail, Texture};

fn png(t: &Texture) -> Vec<u8> {
    let row = t.width as usize * 4;
    let rgba = if t.canvas {
        t.rgba.chunks_exact(row).rev().flatten().copied().collect()
    } else {
        // Opaque, so that data in the alpha channel does not hide the rest.
        let mut d = t.rgba.clone();
        d.chunks_mut(4).for_each(|p| p[3] = 255);
        d
    };
    f1_gen::paint::Image {
        width: t.width,
        height: t.height,
        rgba,
        srgb: t.srgb,
    }
    .to_png()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let which = args.next().unwrap_or_else(|| "all".into());
    let out = args.next();
    for raw in all_raw() {
        if which != "all" && raw.id != which {
            continue;
        }
        let track = Track::new(&raw, circuit(&raw.id).expect("circuit"));
        let t0 = Instant::now();
        let terrain = Terrain::new(&track);
        let t1 = Instant::now();
        let scene = build(&track, &terrain, Detail::HIGH);
        let time = t1.elapsed();
        let (chunk_tris, inst_tris) = scene.triangles();
        let bytes: usize = scene.textures.iter().map(|t| t.rgba.len()).sum();
        println!(
            "{:12} terrain {:4} ms, scenery {:4} ms, {} chunks {} tris, {} groups {} instances {} tris, {} materials, {} textures {} MB",
            raw.id,
            (t1 - t0).as_millis(),
            time.as_millis(),
            scene.chunks.len(),
            chunk_tris,
            scene.groups.len(),
            scene.instance_count(),
            inst_tris,
            scene.materials.len(),
            scene.textures.len(),
            bytes / 1_000_000,
        );
        let Some(dir) = &out else { continue };
        std::fs::create_dir_all(dir).expect("out dir");
        let mut labels = BTreeMap::<&str, [usize; 3]>::new();
        for c in &scene.chunks {
            let l = labels.entry(c.label).or_default();
            l[0] += 1;
            l[1] += c.mesh.triangles();
        }
        for g in &scene.groups {
            let l = labels.entry(g.label).or_default();
            l[0] += 1;
            l[1] += g.triangles();
            l[2] += g.instances.len();
        }
        let mut text = String::new();
        for (label, [n, tris, inst]) in labels {
            writeln!(text, "{label}: {n} parts, {tris} tris, {inst} instances").expect("string");
        }
        std::fs::write(format!("{dir}/{}.txt", raw.id), text).expect("write");
        for t in &scene.textures {
            std::fs::write(format!("{dir}/{}.png", t.name), png(t)).expect("write");
        }
    }
}

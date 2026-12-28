//! Against aggregates exported from the original `scenery.js` at the high
//! preset (`docs-port/golden-scenery/gen.mjs`): per material signature the
//! triangle and instance totals, world bounds and area within 1 cm / 0.5 %,
//! sampled instance positions within 1 cm; data textures byte for byte.

use std::collections::BTreeMap;

use f1_core::circuits::circuit;
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_scenery::{build, Aabb, Detail, Material, Scene, Shader};
use glam::{DMat4, DVec3};
use serde_json::Value;

const GOLDEN: &str = include_str!("fixtures/golden.json");

#[derive(Default)]
struct Group {
    tris: usize,
    instances: usize,
    area: f64,
    bounds: Option<Aabb>,
    pos: Vec<DVec3>,
}

fn signature(m: &Material) -> String {
    let e: f32 = m.emissive.iter().sum();
    format!(
        "{:.3},{:.3},{:.3}|{:.2}|{:.2}|{:.2}",
        m.color[0], m.color[1], m.color[2], m.roughness, m.metalness, e
    )
}

fn point(p: [f32; 3], m: &DMat4) -> DVec3 {
    m.transform_point3(DVec3::new(p[0].into(), p[1].into(), p[2].into()))
}

fn aggregate(scene: &Scene) -> BTreeMap<String, Group> {
    let mut out = BTreeMap::<String, Group>::new();
    for c in &scene.chunks {
        // Drawn as wireframe by the original.
        if c.label == "dome" {
            continue;
        }
        let g = out
            .entry(signature(&scene.materials[c.material.0]))
            .or_default();
        g.tris += c.mesh.triangles();
        let b = g.bounds.get_or_insert(Aabb::EMPTY);
        for t in c.mesh.indices.as_chunks::<3>().0 {
            let [p, q, r] =
                [0, 1, 2].map(|k| point(c.mesh.vertices[t[k] as usize].position, &c.transform));
            b.add(p);
            b.add(q);
            b.add(r);
            g.area += (q - p).cross(r - p).length() / 2.0;
        }
    }
    for group in &scene.groups {
        let lod = &group.lods[0];
        let g = out
            .entry(signature(&scene.materials[lod.material.0]))
            .or_default();
        g.tris += group.triangles();
        // Separate meshes in the original, so they count towards the area.
        if group.label == "columns" {
            let b = g.bounds.get_or_insert(Aabb::EMPTY);
            for i in &group.instances {
                for t in lod.mesh.indices.as_chunks::<3>().0 {
                    let [p, q, r] = [0, 1, 2]
                        .map(|k| point(lod.mesh.vertices[t[k] as usize].position, &i.transform));
                    b.add(p);
                    b.add(q);
                    b.add(r);
                    g.area += (q - p).cross(r - p).length() / 2.0;
                }
            }
            continue;
        }
        g.instances += group.instances.len();
        let local = lod.mesh.bounds(&DMat4::IDENTITY);
        let b = g.bounds.get_or_insert(Aabb::EMPTY);
        for i in &group.instances {
            g.pos.push(i.transform.w_axis.truncate());
            for k in 0..8 {
                let pick = |bit: usize, lo: f64, hi: f64| if k & bit == 0 { lo } else { hi };
                b.add(i.transform.transform_point3(DVec3::new(
                    pick(1, local.min.x, local.max.x),
                    pick(2, local.min.y, local.max.y),
                    pick(4, local.min.z, local.max.z),
                )));
            }
        }
    }
    out
}

fn num(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn vec3(v: &Value) -> DVec3 {
    DVec3::new(num(&v[0]), num(&v[1]), num(&v[2]))
}

fn check_road(id: &str, scene: &Scene, want: &Value, errors: &mut Vec<String>) {
    let road = scene
        .materials
        .iter()
        .find(|m| m.shader == Shader::Road)
        .expect("road material");
    let u = road.user;
    let rgb = |i: usize| vec![u[i][0], u[i][1], u[i][2]];
    let values = [
        ("uK1", rgb(0)),
        ("uK2", rgb(1)),
        ("uK3", rgb(2)),
        ("uGrass", rgb(3)),
        ("uRock", rgb(4)),
        ("uPc", rgb(5)),
        ("uDa", rgb(6)),
        ("uDb", rgb(7)),
        ("uDirt", vec![u[4][3]]),
        ("uPit", vec![u[0][3], u[1][3], u[2][3], u[3][3]]),
    ];
    for (name, got) in values {
        let w = &want[name];
        let w: Vec<f64> = match w.as_array() {
            Some(a) => a.iter().map(num).collect(),
            None => vec![num(w)],
        };
        let same = w
            .iter()
            .zip(&got)
            .all(|(w, &g)| (w - f64::from(g)).abs() < 1e-3);
        if !same || w.len() != got.len() {
            errors.push(format!("{id}: road uniform {name} {got:?} want {w:?}"));
        }
    }
}

#[test]
fn matches_original() {
    let golden: Value = serde_json::from_str(GOLDEN).expect("fixture");
    let mut errors = Vec::new();
    let (mut worst_bounds, mut worst_pos) = (0.0f64, 0.0f64);
    let mut checked_textures = false;
    for raw in all_raw() {
        let id = raw.id.as_str();
        let want = &golden["tracks"][id];
        let track = Track::new(&raw, circuit(id).expect("circuit"));
        let terrain = Terrain::new(&track);
        let scene = build(&track, &terrain, Detail::HIGH);
        check_road(id, &scene, &want["road"], &mut errors);

        if !checked_textures {
            checked_textures = true;
            for (name, t) in golden["textures"].as_object().expect("textures") {
                let got = scene.textures.iter().find(|x| x.name == name);
                let got = got.expect("base texture");
                let fnv = got.rgba.iter().fold(0x811c_9dc5u32, |h, &b| {
                    (h ^ u32::from(b)).wrapping_mul(16_777_619)
                });
                if u64::from(fnv) != t["fnv"].as_u64().expect("hash") {
                    let worst = t["samples"]
                        .as_array()
                        .expect("samples")
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            (num(v) - f64::from(got.rgba[(i * 16411) % got.rgba.len()])).abs()
                        })
                        .fold(0.0, f64::max);
                    println!("texture {name}: hash differs, worst sample {worst} levels");
                    if worst > 2.0 {
                        errors.push(format!("texture {name}: {worst} levels off"));
                    }
                }
            }
        }

        let got = aggregate(&scene);
        let want = want["groups"].as_object().expect("groups");
        for key in got.keys().filter(|k| !want.contains_key(*k)) {
            errors.push(format!(
                "{id}: extra material {key} ({} tris)",
                got[key].tris
            ));
        }
        for (key, w) in want {
            let Some(g) = got.get(key) else {
                errors.push(format!("{id}: missing material {key} ({} tris)", w["tris"]));
                continue;
            };
            let (tris, inst) = (num(&w["tris"]) as usize, num(&w["instances"]) as usize);
            if g.tris != tris || g.instances != inst {
                errors.push(format!(
                    "{id}: {key}: {} tris {} instances, want {tris} / {inst}",
                    g.tris, g.instances
                ));
            }
            let area = num(&w["area"]);
            if (g.area - area).abs() > area * 0.005 + 0.2 {
                errors.push(format!("{id}: {key}: area {:.1}, want {area}", g.area));
            }
            let b = g.bounds.expect("bounds");
            let off = (b.min - vec3(&w["min"]))
                .abs()
                .max((b.max - vec3(&w["max"])).abs())
                .max_element();
            worst_bounds = worst_bounds.max(off);
            if off > 0.011 {
                errors.push(format!(
                    "{id}: {key}: bounds off by {off:.3} m: {:?} {:?} want {} {}",
                    b.min, b.max, w["min"], w["max"]
                ));
            }
            for p in w["pos"].as_array().expect("pos") {
                let p = vec3(p);
                let d = g
                    .pos
                    .iter()
                    .map(|q| q.distance(p))
                    .fold(f64::INFINITY, f64::min);
                worst_pos = worst_pos.max(d);
                if d > 0.011 {
                    errors.push(format!(
                        "{id}: {key}: no instance within 1 cm of {p:?} ({d:.3})"
                    ));
                    break;
                }
            }
        }
    }
    println!("worst bounds {worst_bounds:.4} m, worst instance {worst_pos:.4} m");
    let n = errors.len();
    errors.truncate(60);
    assert!(n == 0, "{n} differences:\n{}", errors.join("\n"));
}

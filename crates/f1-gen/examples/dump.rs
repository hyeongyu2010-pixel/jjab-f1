//! Writes every vehicle as OBJ and every atlas as PNG for inspection:
//! `cargo run -p f1-gen --example dump -- <output directory>`.

use std::fmt::Write as _;
use std::path::PathBuf;

use f1_core::people::{DRIVERS, TEAMS};
use f1_core::vehicles::VehicleId;
use f1_gen::carmodel::decal;
use f1_gen::carview::model;
use f1_gen::geom::Geo;
use f1_gen::human::{body_geo, hair_geo, head_geo, suit_texture};
use f1_gen::roadcars::{design, draw_atlas};

fn obj(parts: &[(&str, &Geo, [f64; 3])]) -> String {
    let mut out = String::new();
    let mut base = 1;
    for (name, g, at) in parts {
        let _ = writeln!(out, "o {name}");
        for i in 0..g.count() {
            let (p, n) = (g.pos(i), g.normal(i));
            let _ = writeln!(out, "v {} {} {}", p.x + at[0], p.y + at[1], p.z + at[2]);
            let _ = writeln!(out, "vn {} {} {}", n.x, n.y, n.z);
        }
        for t in g.triangles() {
            let [a, b, c] = t.map(|i| i as usize + base);
            let _ = writeln!(out, "f {a}//{a} {b}//{b} {c}//{c}");
        }
        base += g.count();
    }
    out
}

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/f1-gen".into()),
    );
    std::fs::create_dir_all(&dir)?;
    for id in VehicleId::ALL {
        let key = id.key();
        let m = model(id, 1.0);
        let d = id.def();
        let mut parts = vec![("body", &m.body, [0.0; 3]), ("helm", &m.helm, m.wheel_at)];
        for (z, g, x) in [(-d.a, &m.wf, d.tf / 2.0), (d.b, &m.wr, d.tr / 2.0)] {
            parts.push(("wheel_r", g, [x, d.rw, z]));
            parts.push(("wheel_l", g, [-x, d.rw, z]));
        }
        let extra = [
            ("front", &m.front, m.front_at),
            ("rear", &m.rear, m.rear_at),
            ("pilot", &m.pilot, [0.0; 3]),
            ("bed", &m.bed, m.bed_at),
            ("inner", &m.inner, [0.0; 3]),
        ];
        for (name, g, at) in extra {
            if let Some(g) = g {
                parts.push((name, g, at));
            }
        }
        std::fs::write(dir.join(format!("{key}.obj")), obj(&parts))?;
        if let Some(ds) = design(key) {
            let [colour, mask] = draw_atlas(key, d.name, ds.col, 2048, 17, false);
            std::fs::write(dir.join(format!("{key}.png")), colour.to_png())?;
            std::fs::write(dir.join(format!("{key}-mask.png")), mask.to_png())?;
        }
    }
    let driver = &DRIVERS[0];
    let team = &TEAMS[driver.team];
    let sheet = decal(driver.name, driver.no, team.name, team.c, false, false);
    std::fs::write(dir.join("decal.png"), sheet.to_png())?;
    let suit = suit_texture(driver.name, driver.no, team.name, team.c, false);
    std::fs::write(dir.join("suit.png"), suit.to_png())?;
    let head = head_geo(&driver.face, true);
    let hair = hair_geo(&driver.face, true).unwrap_or_default();
    let person = [
        ("body", &body_geo(), [0.0; 3]),
        ("head", &head, [0.0, 1.6, 0.0]),
        ("hair", &hair, [0.0, 1.6, 0.0]),
    ];
    std::fs::write(dir.join("driver.obj"), obj(&person))?;
    Ok(())
}

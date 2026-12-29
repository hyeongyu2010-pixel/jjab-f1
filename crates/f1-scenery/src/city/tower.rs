//! 해온타워: 유리 몸통, 갈라진 꼭대기, 로비와 전망대.

use f1_core::city::tower::{half, rim, CORE, DECK, DECK_H, DOOR, SIDES, TOP};
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};

use super::signs::{board, Board};
use super::venues::{apron, Shell};
use super::{Site, P};
use crate::builder::*;
use crate::canvas::finish;
use crate::types::*;

/// 이음매가 벌어지기 시작하는 높이.
const SPLIT: f64 = 512.0;

pub(super) fn tower(b: &mut Builder, s: &Site) {
    let Some(v) = s.city.tower() else { return };
    let shell = || Shell {
        v,
        m: Mesh::default(),
    };
    let (mut skin, mut out, mut glass) = (shell(), shell(), shell());
    let (mut room, mut floor, mut glow) = (shell(), shell(), shell());
    let lobby = v.h;
    // 몸통
    let mut ys = vec![lobby];
    ys.extend((1..=11).map(|k| lobby + (DECK - 1.0 - lobby) * f64::from(k) / 11.0));
    let above = [DECK + DECK_H, SPLIT, 524.0, 536.0, 546.0, TOP];
    for w in ys.windows(2).chain(above.windows(2)) {
        body(&mut skin, w[0], w[1]);
    }
    // 층 사이의 띠
    for y in [lobby, DECK - 1.0, DECK + DECK_H] {
        ring(&mut out, y - 0.5, y + 0.5, 0.35, hex("#dfe5e8"));
    }
    // 이음매의 가는 빛
    for z in [1.0, -1.0] {
        for w in ys.windows(2) {
            let (a, c) = (half(w[0]) + 0.12, half(w[1]) + 0.12);
            let x = 0.16 * z;
            glow.face(
                [
                    [-x, w[0], a * z],
                    [x, w[0], a * z],
                    [x, w[1], c * z],
                    [-x, w[1], c * z],
                ],
                [1.0; 3],
            );
        }
    }
    // 로비와 전망대의 유리
    for k in 0..SIDES {
        let (a, c) = (
            rim(k, half(4.0) - 0.4),
            rim((k + 1) % SIDES, half(4.0) - 0.4),
        );
        let (d, e) = (
            rim(k, half(DECK) - 0.3),
            rim((k + 1) % SIDES, half(DECK) - 0.3),
        );
        pane(&mut glass, d, e, DECK, DECK + DECK_H);
        if k == 0 {
            let side = if a[0] < c[0] { 1.0 } else { -1.0 };
            let z = a[1];
            pane(&mut glass, a, [-side * DOOR, z], 0.0, lobby);
            pane(&mut glass, [side * DOOR, z], c, 0.0, lobby);
            pane(&mut glass, a, c, 4.5, lobby);
            for x in [-DOOR, DOOR] {
                out.cube([x, z], [0.1, 0.12], [0.0, 4.5], hex("#2a2d31"));
            }
            out.cube([0.0, z], [DOOR + 0.1, 0.12], [4.4, 4.6], hex("#2a2d31"));
        } else {
            pane(&mut glass, a, c, 0.0, lobby);
        }
        let post = rim(k, half(6.0) - 0.3);
        if k > 1 {
            out.cube(post, [0.16, 0.16], [0.0, lobby], hex("#c7ced2"));
        }
        out.cube(
            rim(k, half(DECK) - 0.3),
            [0.07, 0.07],
            [DECK, DECK + DECK_H],
            hex("#c7ced2"),
        );
        // 난간
        let r = half(DECK) - 0.75;
        let (p, q) = (rim(k, r), rim((k + 1) % SIDES, r));
        room.face(
            both([p[0], DECK + 1.0, p[1]], [q[0], DECK + 1.08, q[1]]),
            hex("#6b7880"),
        );
    }
    // 로비 바닥, 천장, 승강기 통
    plate(
        &mut floor,
        half(0.0) - 0.3,
        0.03,
        true,
        hex("#cfd3d5"),
        |_, _| true,
    );
    plate(
        &mut room,
        half(lobby),
        lobby - 0.05,
        false,
        hex("#e6e8e8"),
        |_, _| true,
    );
    let see = |x: f64, z: f64| !(x.abs() > CORE + 1.2 && z.abs() < 3.2);
    plate(
        &mut floor,
        half(DECK) - 0.2,
        DECK + 0.01,
        true,
        hex("#9aa3a8"),
        see,
    );
    plate(
        &mut glass,
        half(DECK) - 0.2,
        DECK + 0.01,
        true,
        [1.0; 3],
        |x, z| !see(x, z),
    );
    plate(
        &mut room,
        half(DECK),
        DECK + DECK_H,
        false,
        hex("#4b545a"),
        |_, _| true,
    );
    for (y0, y1) in [(0.0, lobby), (DECK, DECK + DECK_H)] {
        room.cube([0.0, 0.0], [CORE, CORE], [y0, y1], hex("#d8d3c8"));
        for x in [-2.4, 0.0, 2.4] {
            room.cube([x, CORE], [0.95, 0.06], [y0, y0 + 2.5], hex("#8b9499"));
            room.cube(
                [x, CORE + 0.05],
                [0.02, 0.04],
                [y0, y0 + 2.5],
                hex("#3a4146"),
            );
            glow.face(
                [
                    [x - 0.3, y0 + 2.7, CORE + 0.08],
                    [x + 0.3, y0 + 2.7, CORE + 0.08],
                    [x + 0.3, y0 + 2.86, CORE + 0.08],
                    [x - 0.3, y0 + 2.86, CORE + 0.08],
                ],
                [1.0; 3],
            );
        }
    }
    for (r, y) in [
        (8.0, lobby - 0.1),
        (15.0, lobby - 0.1),
        (8.0, DECK + DECK_H - 0.05),
    ] {
        for k in 0..SIDES {
            let (a, c) = (rim(k, r), rim((k + 1) % SIDES, r));
            let (d, e) = (rim(k, r + 0.35), rim((k + 1) % SIDES, r + 0.35));
            glow.face(
                [
                    [a[0], y, a[1]],
                    [c[0], y, c[1]],
                    [e[0], y, e[1]],
                    [d[0], y, d[1]],
                ],
                [1.0; 3],
            );
        }
    }
    // 안내대와 가게
    room.cube([-12.0, 10.0], [2.6, 0.6], [0.0, 1.05], hex("#2b3a42"));
    room.cube([-12.0, 10.0], [2.7, 0.7], [1.05, 1.12], hex("#c9a45c"));
    for (x, z, c) in [
        (14.0, 8.0, "#c8553d"),
        (15.0, -4.0, "#3d6b5c"),
        (-15.0, -4.0, "#46658a"),
    ] {
        room.cube([x, z], [2.6, 2.6], [2.6, 3.3], hex(c));
        room.cube([x, z], [2.4, 2.4], [0.0, 1.0], hex("#efe9dc"));
        for (i, j) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            room.cube(
                [x + 2.4 * i, z + 2.4 * j],
                [0.08, 0.08],
                [0.0, 2.6],
                hex("#3a4146"),
            );
        }
    }
    // 진열한 물건과 간판
    let shops = [
        (
            [14.0, 8.0],
            "해온커피",
            "#c8553d",
            ["#5a3a28", "#e9dcc4", "#b98a56"],
        ),
        (
            [15.0, -4.0],
            "초록꽃집",
            "#3d6b5c",
            ["#d65a7a", "#e8c547", "#7fae5a"],
        ),
        (
            [-15.0, -4.0],
            "타워 기념품",
            "#46658a",
            ["#e4e8ea", "#d8493a", "#2f7fe0"],
        ),
    ];
    let mut names = Mesh::default();
    for (n, ([x, z], _, _, goods)) in shops.iter().enumerate() {
        for i in 0..24usize {
            let a = f64::from(i as u32 % 6) * 0.7 - 1.75;
            let e = 2.1;
            let (dx, dz) = [(a, e), (e, -a), (-a, -e), (-e, a)][i / 6];
            let tall = 0.16 + f64::from((i * 7 % 5) as u32) * 0.05;
            let c = hex(goods[(i * 5 + n) % 3]);
            room.cube([x + dx, z + dz], [0.17, 0.17], [1.0, 1.0 + tall], c);
        }
        room.cube([*x, *z], [0.7, 0.7], [0.0, 1.9], hex("#d9d4c8"));
        let v0 = 1.0 - (n as f64 + 1.0) / 3.0;
        for (a, c) in [
            ([-1.0, 1.0], [1.0, 1.0]),
            ([1.0, -1.0], [-1.0, -1.0]),
            ([1.0, 1.0], [1.0, -1.0]),
            ([-1.0, -1.0], [-1.0, 1.0]),
        ] {
            let at = |k: [f64; 2]| {
                let out = 2.63;
                v.world(x + k[0] * out, z + k[1] * out)
            };
            board(
                &mut names,
                &Board {
                    a: at(a),
                    b: at(c),
                    y0: v.floor + 2.62,
                    y1: v.floor + 3.28,
                    uv: [0.0, v0, 1.0, v0 + 1.0 / 3.0],
                },
                0.02,
            );
        }
    }
    let stalls = b.tex(stalls(&shops.map(|s| (s.1, s.2))));
    let stalls = b.mat(Material {
        textures: [Some(stalls), None, None, None],
        shader: Shader::Glow,
        user: super::glow(1.5, 0.0),
        emissive: [0.3; 3],
        emissive_map: Some(stalls),
        roughness: 0.6,
        ..Default::default()
    });
    b.add_mesh("tower", names, stalls, glam::DMat4::IDENTITY, (false, true));
    for x in -3..=3 {
        out.cube(
            [f64::from(x) * 1.5, half(4.0) + 2.2],
            [0.11, 0.11],
            [0.0, 0.9],
            hex("#3a4146"),
        );
    }
    apron(&mut out, s);
    // 이름판
    let tex = b.tex(name(v.name));
    let mut plaque = Mesh::default();
    let z = half(6.0) + 0.1;
    board(
        &mut plaque,
        &Board {
            a: v.world(-5.0, z),
            b: v.world(5.0, z),
            y0: v.floor + 5.4,
            y1: v.floor + 7.9,
            uv: [0.0, 0.0, 1.0, 1.0],
        },
        0.2,
    );
    let sign = b.mat(Material {
        textures: [Some(tex), None, None, None],
        shader: Shader::Glow,
        user: super::glow(4.0, 0.0),
        emissive: [0.4; 3],
        emissive_map: Some(tex),
        roughness: 0.5,
        ..Default::default()
    });
    let noise = b.tex_id("noise");
    let wall = b.mat(Material {
        shader: Shader::Facade,
        roughness: 0.8,
        textures: [Some(noise), None, None, None],
        double_sided: true,
        ..Default::default()
    });
    let clear = b.mat(Material {
        color: [0.6, 0.76, 0.82, 0.14],
        roughness: 0.05,
        blend: Blend::Alpha,
        double_sided: true,
        ..Default::default()
    });
    let inner = b.mat(Material {
        roughness: 0.6,
        shader: Shader::Glow,
        user: super::glow(0.0, 0.4),
        emissive: [0.06, 0.06, 0.057],
        double_sided: true,
        ..Default::default()
    });
    let polished = b.mat(Material {
        roughness: 0.18,
        shader: Shader::Glow,
        user: super::glow(0.0, 0.35),
        emissive: [0.02; 3],
        ..Default::default()
    });
    let lamp = b.mat(Material {
        color: [1.0, 0.96, 0.88, 1.0],
        shader: Shader::Glow,
        user: super::glow(1.0, 0.0),
        emissive: [1.5, 1.42, 1.28],
        double_sided: true,
        ..Default::default()
    });
    let vc = b.shared.vc;
    let id = glam::DMat4::IDENTITY;
    b.add_mesh("tower", skin.m, wall, id, BOTH);
    b.add_mesh("tower", out.m, vc, id, BOTH);
    b.add_mesh("tower", room.m, inner, id, (false, true));
    b.add_mesh("tower", floor.m, polished, id, (false, true));
    b.add_mesh("tower", glow.m, lamp, id, (false, false));
    b.add_mesh("tower", plaque, sign, id, (false, true));
    b.add_mesh("tower", glass.m, clear, id, (false, false));
}

fn both(a: [f64; 3], b: [f64; 3]) -> [[f64; 3]; 4] {
    [a, [b[0], a[1], b[2]], b, [a[0], b[1], a[2]]]
}

fn pane(o: &mut Shell, a: [f64; 2], b: [f64; 2], y0: f64, y1: f64) {
    o.face(both([a[0], y0, a[1]], [b[0], y1, b[1]]), [1.0; 3]);
}

/// 창이 있는 몸통 한 단.
fn body(o: &mut Shell, y0: f64, y1: f64) {
    let v = o.v;
    // 꼭대기는 앞뒤의 이음매가 갈수록 벌어진다
    let open = if y0 < SPLIT {
        0
    } else {
        1 + ((y0 - SPLIT) / 14.0) as usize
    };
    for k in 0..SIDES {
        let from = |c: usize| {
            let d = (k + SIDES - c) % SIDES;
            d.min(SIDES - d)
        };
        let near = from(0).min(from(SIDES / 2));
        if open > 0 && near < open {
            continue;
        }
        let seam = near == 0;
        let (p, q) = (
            [k, k + 1].map(|k| rim(k % SIDES, half(y0))),
            [k, k + 1].map(|k| rim(k % SIDES, half(y1))),
        );
        let (dx, dz) = (p[1][0] - p[0][0], p[1][1] - p[0][1]);
        let l = (dx * dx + dz * dz).sqrt();
        let n = v.turn(-dz / l, dx / l);
        // 바깥을 향하게 한다
        let mid = v.turn(p[0][0] + p[1][0], p[0][1] + p[1][1]);
        let sg = if n[0] * mid[0] + n[1] * mid[1] > 0.0 {
            1.0
        } else {
            -1.0
        };
        let c = if seam { hex("#26343c") } else { hex("#a9c3cc") };
        let at = |k: [f64; 2], u: f64, y: f64| {
            let [x, z] = v.world(k[0], k[1]);
            P {
                p: [x, v.floor + y, z],
                n: [n[0] * sg, 0.03, n[1] * sg],
                c,
                x: Extra {
                    a: [u as f32, y as f32, l as f32, 600.0],
                    b: [0.0, 0.31, 0.0, 0.0],
                    ..Default::default()
                },
                ..P::default()
            }
        };
        let quad = [
            at(p[1], 0.0, y0),
            at(p[0], l, y0),
            at(q[0], l, y1),
            at(q[1], 0.0, y1),
        ];
        let flip = [quad[1], quad[0], quad[3], quad[2]];
        o.m.quad(if sg > 0.0 { quad } else { flip });
    }
}

/// 둘레의 띠.
fn ring(o: &mut Shell, y0: f64, y1: f64, over: f64, c: [f32; 3]) {
    let w = half((y0 + y1) * 0.5) + over;
    for k in 0..SIDES {
        let (a, b) = (rim((k + 1) % SIDES, w), rim(k, w));
        let (d, e) = (rim((k + 1) % SIDES, w - 1.0), rim(k, w - 1.0));
        o.face(both([a[0], y0, a[1]], [b[0], y1, b[1]]), c);
        o.face(both([b[0], y0, b[1]], [a[0], y1, a[1]]), c);
        o.face(
            [
                [a[0], y1, a[1]],
                [b[0], y1, b[1]],
                [e[0], y1, e[1]],
                [d[0], y1, d[1]],
            ],
            c,
        );
        o.face(
            [
                [b[0], y0, b[1]],
                [a[0], y0, a[1]],
                [d[0], y0, d[1]],
                [e[0], y0, e[1]],
            ],
            c,
        );
    }
}

/// 승강기 통 둘레의 바닥이나 천장을 1.6 m 칸으로 깐다.
fn plate(o: &mut Shell, w: f64, y: f64, up: bool, c: [f32; 3], on: impl Fn(f64, f64) -> bool) {
    const STEP: f64 = 1.6;
    let n = (w / STEP).ceil() as i32;
    let cut = |x: f64, z: f64| {
        let r = (x.powi(4) + z.powi(4)).sqrt().sqrt();
        let k = if r > w { w / r } else { 1.0 };
        [x * k, y, z * k]
    };
    for i in -n..n {
        for j in -n..n {
            let (x, z) = (f64::from(i) * STEP, f64::from(j) * STEP);
            let (mx, mz) = (x + STEP * 0.5, z + STEP * 0.5);
            if (mx.powi(4) + mz.powi(4)).sqrt().sqrt() > w + STEP || !on(mx, mz) {
                continue;
            }
            let q = [
                cut(x, z + STEP),
                cut(x + STEP, z + STEP),
                cut(x + STEP, z),
                cut(x, z),
            ];
            let tint = if (i + j) % 2 == 0 {
                c
            } else {
                c.map(|v| v * 0.94)
            };
            o.face(if up { q } else { [q[3], q[2], q[1], q[0]] }, tint);
        }
    }
}

fn name(text: &str) -> Texture {
    let mut g = Canvas::new(1024, 256);
    g.fill_style("#10222b");
    g.fill_rect(0.0, 0.0, 1024.0, 256.0);
    g.fill_style("#f3f7f8");
    g.text_align(TextAlign::Center);
    g.text_baseline(TextBaseline::Middle);
    g.font(900, 150.0, false);
    g.fill_text(text, 512.0, 132.0, Some(960.0));
    finish("towersign", g, false, 8)
}

fn stalls(names: &[(&str, &str); 3]) -> Texture {
    let mut g = Canvas::new(1024, 384);
    for (i, (name, back)) in names.iter().enumerate() {
        let y = i as f64 * 128.0;
        g.fill_style(back);
        g.fill_rect(0.0, y, 1024.0, 128.0);
        g.fill_style("#ffffff");
        g.text_align(TextAlign::Center);
        g.text_baseline(TextBaseline::Middle);
        g.font(800, 84.0, false);
        g.fill_text(name, 512.0, y + 66.0, Some(960.0));
    }
    finish("towershops", g, false, 8)
}

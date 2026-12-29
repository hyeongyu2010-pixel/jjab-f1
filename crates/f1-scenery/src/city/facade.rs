//! 건물: 벽은 셰이더가 창과 층을 그리는 사각형이다.

use f1_core::city::{Building, Style, CURB};
use f1_core::jsmath::{cos, sin};
use f1_core::track::hash;

use super::{Layer, Site, P};
use crate::builder::*;
use crate::types::*;

const GLASS: [&str; 6] = [
    "#5f7f8f", "#6b7f86", "#3f5a6b", "#7a8c90", "#4b6a66", "#81746a",
];
const STONE: [&str; 7] = [
    "#c9c1b2", "#b5a999", "#d6d3cb", "#a39c93", "#8f8b86", "#bfae9a", "#cfd2d2",
];
const SHOP: [&str; 8] = [
    "#d8d2c6", "#a9826b", "#e2ded6", "#a8a097", "#c9b18f", "#93a0a6", "#cdbfae", "#86695c",
];
const FLAT: [&str; 4] = ["#e4e1d8", "#ded9cf", "#d5dade", "#e6ddcf"];
const HOUSE: [&str; 6] = [
    "#97705f", "#a98a78", "#cfc4b2", "#85655a", "#d8cdbb", "#b7a48e",
];
const SHED: [&str; 4] = ["#8fa0a8", "#a9aeae", "#6d8796", "#b7a88c"];
/// 옥상 방수 페인트.
const ROOF: [&str; 4] = ["#3f7a55", "#8b8d8a", "#4d7f5d", "#777a78"];

fn pick(list: &[&str], seed: u32) -> [f32; 3] {
    hex(list[(seed >> 8) as usize % list.len()])
}

pub(super) fn colour(b: &Building) -> [f32; 3] {
    let list: &[&str] = match b.style {
        Style::Glass => &GLASS,
        Style::Office | Style::Podium | Style::Dome => &STONE,
        Style::Shop | Style::Kiosk => &SHOP,
        Style::Flat => &FLAT,
        Style::House => &HOUSE,
        Style::Warehouse => &SHED,
    };
    pick(list, b.seed)
}

fn code(s: Style) -> f32 {
    match s {
        Style::Glass => 0.0,
        Style::Office => 1.0,
        Style::Shop => 2.0,
        Style::Flat => 3.0,
        Style::House => 4.0,
        Style::Warehouse => 5.0,
        Style::Podium => 6.0,
        Style::Dome => 7.0,
        Style::Kiosk => 8.0,
    }
}

/// 벽 `i`(꼭짓점 `i`에서 `i + 1`까지)가 길에 닿았는지.
pub(super) fn fronts(b: &Building, i: usize) -> bool {
    b.front[[2, 1, 3, 0][i]]
}

pub(super) fn buildings(b: &mut Builder, s: &Site) {
    let mut walls = Layer::default();
    let mut tops = Layer::default();
    for q in &s.city.buildings {
        if q.style == Style::Dome {
            dome(&mut tops, q);
            continue;
        }
        block(&mut walls, &mut tops, q);
    }
    let noise = b.tex_id("noise");
    let wall = b.mat(Material {
        shader: Shader::Facade,
        roughness: 0.8,
        textures: [Some(noise), None, None, None],
        ..Default::default()
    });
    walls.flush(b, "facade", wall, BOTH);
    let vc = b.shared.vc;
    tops.flush(b, "roofs", vc, BOTH);
}

fn block(walls: &mut Layer, tops: &mut Layer, q: &Building) {
    let c = colour(q);
    let seed = (q.seed & 0xffff) as f32 / 65536.0;
    let base = q.y + CURB;
    let top = q.y + q.h;
    let m = walls.at(q.c[0], q.c[1]);
    for i in 0..4 {
        let (a, b) = (q.k[i], q.k[(i + 1) % 4]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let l = f1_core::jsmath::hypot(dx, dz);
        let front = f32::from(u8::from(fronts(q, i)));
        let p = |k: [f64; 2], u: f64, y: f64| P {
            p: [k[0], y, k[1]],
            n: [dz / l, 0.0, -dx / l],
            c,
            x: Extra {
                a: [u as f32, (y - base) as f32, l as f32, (top - base) as f32],
                b: [code(q.style), (seed + i as f32 * 0.37).fract(), front, 0.0],
                ..Default::default()
            },
            ..P::default()
        };
        let y0 = q.y - 1.2;
        m.quad([p(b, 0.0, y0), p(a, l, y0), p(a, l, top), p(b, 0.0, top)]);
    }
    // 옥상: 난간 안쪽으로 한 단 낮다
    let m = tops.at(q.c[0], q.c[1]);
    let roof = pick(&ROOF, q.seed >> 3);
    let roof = if matches!(q.style, Style::Shop | Style::House) {
        roof
    } else {
        [0.33, 0.33, 0.325]
    };
    let lip = match q.style {
        Style::House | Style::Kiosk => 0.5,
        Style::Warehouse => 0.3,
        _ => 1.0,
    };
    let edge = c.map(|v| v * 0.85);
    let inner = q.k.map(|k| {
        let f = 0.35 / q.half[0].min(q.half[1]);
        [k[0] + (q.c[0] - k[0]) * f, k[1] + (q.c[1] - k[1]) * f]
    });
    let at = |k: [f64; 2], y: f64| [k[0], y, k[1]];
    for i in 0..4 {
        let j = (i + 1) % 4;
        m.face(
            [
                at(q.k[i], top),
                at(inner[i], top),
                at(inner[j], top),
                at(q.k[j], top),
            ],
            edge,
        );
        m.face(
            [
                at(inner[i], top),
                at(inner[i], top - lip),
                at(inner[j], top - lip),
                at(inner[j], top),
            ],
            edge,
        );
    }
    let y = top - lip;
    m.face(
        [
            at(inner[0], y),
            at(inner[3], y),
            at(inner[2], y),
            at(inner[1], y),
        ],
        roof,
    );
    // 옥탑, 물탱크, 실외기
    let n = match q.style {
        Style::Glass | Style::Office => 2,
        Style::Shop | Style::Flat => 2 + (q.seed >> 5) as usize % 3,
        Style::House => 1,
        _ => 0,
    };
    let (sa, ca) = (sin(q.ang), cos(q.ang));
    for k in 0..n {
        let r = |j: usize| hash(f64::from(q.seed & 0xffff) + (k * 7 + j) as f64 * 1.7);
        let big = k == 0;
        let hw = if big { 0.16 + 0.1 * r(0) } else { 0.05 } * q.half[0].min(24.0) * 2.0;
        let hd = if big { 0.16 + 0.1 * r(1) } else { 0.05 } * q.half[1].min(24.0) * 2.0;
        let (hw, hd) = (hw.clamp(0.7, 7.0), hd.clamp(0.7, 7.0));
        let u = (r(2) * 2.0 - 1.0) * (q.half[0] - hw - 1.0).max(0.0);
        let v = (r(3) * 2.0 - 1.0) * (q.half[1] - hd - 1.0).max(0.0);
        let h = if big { 2.6 + 1.6 * r(4) } else { 1.2 + r(4) };
        let tint = if big {
            c.map(|v| v * 0.9)
        } else if r(5) < 0.3 {
            hex("#d6b23c")
        } else {
            [0.55, 0.56, 0.56]
        };
        let o = [q.c[0] + u * ca - v * sa, q.c[1] + u * sa + v * ca];
        cuboid(m, o, q.ang, [hw, hd], y, y + h, tint);
    }
}

/// 바닥 없는 상자.
pub(super) fn cuboid(
    m: &mut Mesh,
    c: [f64; 2],
    ang: f64,
    half: [f64; 2],
    y0: f64,
    y1: f64,
    col: [f32; 3],
) {
    let (s, o) = (sin(ang), cos(ang));
    let k = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[a, b]: [f64; 2]| {
        let (p, q) = (a * half[0], b * half[1]);
        [c[0] + p * o - q * s, c[1] + p * s + q * o]
    });
    let at = |k: [f64; 2], y: f64| [k[0], y, k[1]];
    for i in 0..4 {
        let (a, b) = (k[i], k[(i + 1) % 4]);
        m.face([at(b, y0), at(a, y0), at(a, y1), at(b, y1)], col);
    }
    m.face(
        [at(k[0], y1), at(k[3], y1), at(k[2], y1), at(k[1], y1)],
        col,
    );
}

/// 돔 경기장: 기둥 띠 위에 흰 지붕.
fn dome(l: &mut Layer, q: &Building) {
    let m = l.at(q.c[0], q.c[1]);
    const N: usize = 48;
    const R: usize = 9;
    let r0 = q.half[0].min(q.half[1]);
    let base = q.y;
    let ring = |j: usize| -> (f64, f64) {
        match j {
            0 => (r0 * 0.96, base - 1.0),
            1 => (r0, base + 15.0),
            2 => (r0 * 1.02, base + 16.5),
            _ => {
                let a = (j - 3) as f64 / (R - 3) as f64 * std::f64::consts::FRAC_PI_2;
                (r0 * cos(a), base + 17.0 + (q.h - 17.0) * sin(a))
            }
        }
    };
    for j in 0..R {
        let ((ra, ya), (rb, yb)) = (ring(j), ring(j + 1));
        for i in 0..N {
            let at = |i: usize, r: f64, y: f64| {
                let a = i as f64 / N as f64 * std::f64::consts::TAU;
                [q.c[0] + cos(a) * r, y, q.c[1] + sin(a) * r]
            };
            let c = if j == 0 {
                if i % 2 == 0 {
                    [0.10, 0.13, 0.15]
                } else {
                    [0.52, 0.51, 0.49]
                }
            } else if j < 3 {
                [0.20, 0.33, 0.47]
            } else if (i / 2) % 4 == 0 {
                [0.55, 0.60, 0.64]
            } else {
                [0.72, 0.73, 0.73]
            };
            m.face(
                [
                    at(i + 1, ra, ya),
                    at(i, ra, ya),
                    at(i, rb, yb),
                    at(i + 1, rb, yb),
                ],
                c,
            );
        }
    }
}

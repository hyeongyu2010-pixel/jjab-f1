//! 안에 들어갈 수 있는 건물: 매장, 은행, 경찰서, 도색점. 매장의 유리는 `f1-view`가 그린다.

use f1_core::city::venue::{Venue, VenueKind, APRON, VAULT_WALL};
use f1_core::jsmath::{cos, sin};
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};

use super::facade::cuboid;
use super::signs::{board, Board};
use super::{bank, Site, P};
use crate::builder::*;
use crate::canvas::finish;
use crate::types::*;

/// 종류마다 이름판의 바탕과 글자, 영문 보조 글.
const LOOK: [(VenueKind, &str, &str, &str); 4] = [
    (
        VenueKind::Showroom,
        "#0c0d10",
        "#f4f1ea",
        "SUPERCAR SHOWROOM",
    ),
    (VenueKind::Bank, "#0d3b66", "#ffffff", "BANK"),
    (VenueKind::Police, "#17305c", "#ffffff", "POLICE"),
    (VenueKind::Paint, "#e8552b", "#ffffff", "PAINT SHOP"),
];

fn plates(venues: &[Venue]) -> Texture {
    let mut g = Canvas::new(1024, 512);
    for (i, (kind, bg, fg, sub)) in LOOK.iter().enumerate() {
        let y = i as f64 * 128.0;
        g.fill_style(bg);
        g.fill_rect(0.0, y, 1024.0, 128.0);
        g.fill_style(fg);
        g.text_align(TextAlign::Center);
        g.text_baseline(TextBaseline::Middle);
        g.font(900, 74.0, false);
        let name = venues
            .iter()
            .find(|v| v.kind == *kind)
            .map_or("", |v| v.name);
        g.fill_text(name, 512.0, y + 52.0, Some(960.0));
        g.font(700, 26.0, false);
        g.fill_text(sub, 512.0, y + 106.0, Some(960.0));
    }
    finish("venuesigns", g, false, 8)
}

/// 건물 좌표로 상자와 면을 쌓는다.
pub(super) struct Shell<'a> {
    pub v: &'a Venue,
    pub m: Mesh,
}

impl Shell<'_> {
    /// 가운데 `(x, z)`, 반 크기, 바닥에서 잰 높이.
    pub fn cube(&mut self, at: [f64; 2], half: [f64; 2], y: [f64; 2], c: [f32; 3]) {
        let o = self.v.world(at[0], at[1]);
        let f = self.v.floor;
        cuboid(&mut self.m, o, self.v.ang, half, f + y[0], f + y[1], c);
    }

    /// 건물 좌표의 네 점. 앞에서 보아 반시계 방향.
    pub fn face(&mut self, p: [[f64; 3]; 4], c: [f32; 3]) {
        let q = p.map(|[x, y, z]| {
            let [a, b] = self.v.world(x, z);
            [a, self.v.floor + y, b]
        });
        self.m.face(q, c);
    }

    /// 바닥이나 천장의 원판.
    fn disc(&mut self, at: [f64; 2], r: f64, y: f64, c: [f32; 3]) {
        const N: usize = 40;
        let edge = |i: usize| {
            let a = i as f64 / N as f64 * std::f64::consts::TAU;
            [at[0] + cos(a) * r, y, at[1] + sin(a) * r]
        };
        for i in (0..N).step_by(2) {
            self.face([[at[0], y, at[1]], edge(i + 2), edge(i + 1), edge(i)], c);
        }
    }
}

/// 벽 두께의 반.
const T: f64 = 0.18;

pub(super) fn venues(b: &mut Builder, s: &Site) {
    if s.city.venues.is_empty() {
        return;
    }
    let tex = b.tex(plates(&s.city.venues));
    let sign = b.mat(Material {
        textures: [Some(tex), None, None, None],
        shader: Shader::Glow,
        user: super::glow(4.0, 0.0),
        emissive: [0.35; 3],
        emissive_map: Some(tex),
        roughness: 0.5,
        ..Default::default()
    });
    let lamp = b.mat(Material {
        color: [1.0, 0.96, 0.88, 1.0],
        emissive: [1.6, 1.5, 1.32],
        ..Default::default()
    });
    // 안쪽은 조명을 받은 만큼 조금 밝힌다
    let inner = b.mat(Material {
        roughness: 0.65,
        shader: Shader::Glow,
        user: super::glow(0.0, 0.4),
        emissive: [0.07, 0.068, 0.062],
        ..Default::default()
    });
    let polished = b.mat(Material {
        roughness: 0.16,
        shader: Shader::Glow,
        user: super::glow(0.0, 0.35),
        emissive: [0.03, 0.03, 0.03],
        ..Default::default()
    });
    let vc = b.shared.vc;
    for v in s.city.venues.iter().filter(|v| v.kind != VenueKind::Tower) {
        let [hx, hz] = v.half;
        let h = v.h;
        let mut out = Shell {
            v,
            m: Mesh::default(),
        };
        let mut room = Shell {
            v,
            m: Mesh::default(),
        };
        let mut floor = Shell {
            v,
            m: Mesh::default(),
        };
        let mut glow = Shell {
            v,
            m: Mesh::default(),
        };
        let wall = hex(match v.kind {
            VenueKind::Showroom | VenueKind::Tower => "#26282c",
            VenueKind::Bank => "#cfc6b4",
            VenueKind::Police => "#d9dee3",
            VenueKind::Paint => "#8b8f92",
        });
        let pale = hex(match v.kind {
            VenueKind::Showroom | VenueKind::Tower => "#8f8a82",
            VenueKind::Bank => "#e6dcc8",
            VenueKind::Paint => "#b9bdbf",
            _ => "#dfe1e3",
        });
        // 바깥벽과 지붕
        let top = h + 0.8;
        out.cube([0.0, -hz - T], [hx + 2.0 * T, T], [-3.0, top], wall);
        for x in [-hx - T, hx + T] {
            out.cube([x, 0.0], [T, hz], [-3.0, top], wall);
        }
        out.cube([0.0, 0.0], [hx, hz], [h + 0.35, h + 0.45], hex("#6d7072"));
        out.cube([0.0, hz], [hx + 2.0 * T, 0.3], [h - 1.0, top], wall);
        // 안벽과 천장
        room.face(
            [[-hx, 0.0, -hz], [hx, 0.0, -hz], [hx, h, -hz], [-hx, h, -hz]].map(near),
            pale,
        );
        room.face(
            [[-hx, 0.0, hz], [-hx, 0.0, -hz], [-hx, h, -hz], [-hx, h, hz]].map(near),
            pale,
        );
        room.face(
            [[hx, 0.0, -hz], [hx, 0.0, hz], [hx, h, hz], [hx, h, -hz]].map(near),
            pale,
        );
        let ceil = hex(if v.kind == VenueKind::Showroom {
            "#3a3d42"
        } else {
            "#e9e9e6"
        });
        room.face(
            [[-hx, h, -hz], [hx, h, -hz], [hx, h, hz], [-hx, h, hz]],
            ceil,
        );
        let nx = (hx / 4.0).round().max(1.0) as i32;
        let nz = (hz / 4.0).round().max(1.0) as i32;
        for i in 0..nx {
            for j in 0..nz {
                let x = (f64::from(2 * i + 1) / f64::from(nx) - 1.0) * hx;
                let z = (f64::from(2 * j + 1) / f64::from(nz) - 1.0) * hz;
                let (a, y) = (
                    if v.kind == VenueKind::Showroom {
                        0.45
                    } else {
                        1.0
                    },
                    h - 0.02,
                );
                glow.face(
                    [
                        [x - a, y, z - a],
                        [x + a, y, z - a],
                        [x + a, y, z + a],
                        [x - a, y, z + a],
                    ],
                    [1.0; 3],
                );
            }
        }
        // 바닥
        let tile = hex(match v.kind {
            VenueKind::Showroom | VenueKind::Tower => "#6d6b68",
            VenueKind::Bank => "#b8a88e",
            VenueKind::Police => "#aeb4b8",
            VenueKind::Paint => "#8d9091",
        });
        floor.face(
            [
                [-hx, 0.01, hz],
                [hx, 0.01, hz],
                [hx, 0.01, -hz],
                [-hx, 0.01, -hz],
            ],
            tile,
        );
        apron(&mut out, s);
        front(&mut out, &mut glow, v, wall);
        match v.kind {
            VenueKind::Tower => {}
            VenueKind::Showroom => {
                for p in s.city.pads.iter().filter(|p| p.inside) {
                    let at = v.local(p.p[0], p.p[2]);
                    floor.disc(at, 3.05, 0.014, hex("#d8dce0"));
                    floor.disc(at, 2.85, 0.018, hex("#c3c2be"));
                    glow.cube(at, [1.5, 0.12], [h - 0.12, h - 0.05], [1.0; 3]);
                    glow.cube(at, [0.12, 1.5], [h - 0.12, h - 0.05], [1.0; 3]);
                    room.cube(at, [1.7, 1.7], [h - 0.06, h - 0.03], hex("#17181a"));
                }
                for x in [-12.6, 12.6] {
                    room.cube([x, -2.0], [0.3, 0.3], [0.0, h], hex("#2b2e33"));
                }
                room.cube([0.0, -14.2], [2.1, 0.55], [0.0, 1.05], hex("#1c1e22"));
                room.cube([0.0, -14.2], [2.2, 0.65], [1.05, 1.12], hex("#c9a45c"));
                room.cube([0.0, -hz + 0.12], [8.0, 0.1], [2.3, 4.7], hex("#c9a45c"));
                room.cube([0.0, -hz + 0.2], [7.7, 0.1], [2.45, 4.55], hex("#0c0d10"));
                // 나무 살과 그 사이의 간접 조명
                let wood = hex("#6b4a32");
                for side in [-1.0, 1.0] {
                    for i in 0..14 {
                        let x = side * (9.4 + f64::from(i) * 0.95);
                        room.cube([x, -hz + 0.16], [0.3, 0.1], [0.2, h - 0.6], wood);
                    }
                    for i in 0..5 {
                        let z = -12.5 + f64::from(i) * 5.6;
                        let x = side * (hx - 0.12);
                        room.cube([x, z], [0.08, 2.4], [0.3, h - 0.9], hex("#3a3c40"));
                        glow.cube([x, z + 2.8], [0.06, 0.05], [0.3, h - 0.9], [1.0; 3]);
                    }
                    for z in [-15.2, 14.6] {
                        plant(&mut room, [side * (hx - 1.4), z]);
                    }
                    plant(&mut room, [side * 3.6, -14.4]);
                }
            }
            VenueKind::Bank => {
                let mut glass = Shell {
                    v,
                    m: Mesh::default(),
                };
                bank::inside(&mut room, &mut glow, &mut glass, v);
                let clear = b.mat(Material {
                    color: [0.66, 0.82, 0.86, 0.2],
                    roughness: 0.05,
                    blend: Blend::Alpha,
                    double_sided: true,
                    ..Default::default()
                });
                let id = glam::DMat4::IDENTITY;
                b.add_mesh("venue", glass.m, clear, id, (false, false));
            }
            VenueKind::Police => {
                room.cube([0.0, -6.0], [5.0, 0.5], [0.0, 1.1], hex("#17305c"));
                for x in [-10.0, 10.0] {
                    room.cube([x, 2.0], [2.2, 0.35], [0.0, 0.48], hex("#39444d"));
                }
            }
            VenueKind::Paint => {
                for (k, c) in ["#c8102e", "#f4c20d", "#0e4f8a", "#0f7a5c", "#8a3fb0"]
                    .iter()
                    .enumerate()
                {
                    let z = -7.5 + k as f64 * 2.6;
                    for x in [-hx + 0.6, hx - 0.6] {
                        room.cube([x, z], [0.35, 0.9], [0.0, 1.6], hex(c));
                    }
                }
            }
        }
        // 이름판
        let row = LOOK.iter().position(|l| l.0 == v.kind).unwrap_or(0) as f64;
        let long = (hx * 1.2).min(13.0);
        let high = long / 8.0;
        let mid = h - 0.1;
        let mut plate = Mesh::default();
        board(
            &mut plate,
            &Board {
                a: v.world(-long * 0.5, hz + 0.3),
                b: v.world(long * 0.5, hz + 0.3),
                y0: v.floor + mid - high * 0.5,
                y1: v.floor + mid + high * 0.5,
                uv: [0.0, 1.0 - (row + 1.0) * 0.25, 1.0, 1.0 - row * 0.25],
            },
            0.16,
        );
        // 안쪽 벽의 이름판: 반 너비, 벽의 z, 높이
        let inner_plate = match v.kind {
            VenueKind::Showroom => Some((7.2, -hz + 0.34, 2.6)),
            VenueKind::Bank => Some((5.6, VAULT_WALL + 0.12, 4.05)),
            _ => None,
        };
        if let Some((w, z, y)) = inner_plate {
            board(
                &mut plate,
                &Board {
                    a: v.world(-w, z),
                    b: v.world(w, z),
                    y0: v.floor + y,
                    y1: v.floor + y + w * 0.25,
                    uv: [0.0, 1.0 - (row + 1.0) * 0.25, 1.0, 1.0 - row * 0.25],
                },
                0.03,
            );
        }
        let id = glam::DMat4::IDENTITY;
        b.add_mesh("venue", out.m, vc, id, BOTH);
        b.add_mesh("venue", room.m, inner, id, (false, true));
        b.add_mesh("venue", floor.m, polished, id, (false, true));
        b.add_mesh("venue", glow.m, lamp, id, (false, false));
        b.add_mesh("venue", plate, sign, id, (false, true));
    }
}

/// 화분에 심은 키 큰 풀.
pub(super) fn plant(o: &mut Shell, at: [f64; 2]) {
    o.cube(at, [0.36, 0.36], [0.0, 0.62], hex("#e8e4dc"));
    let [x, z] = at;
    for i in 0..11 {
        let a = f64::from(i) * 2.4;
        let (s, c) = (sin(a), cos(a));
        let r = 0.45 + f64::from(i % 3) * 0.18;
        let y = 1.35 + f64::from(i % 4) * 0.24;
        let green = hex(["#3f6b3a", "#55843f", "#2f5a35"][i as usize % 3]);
        let p = |k: f64, w: f64, y: f64| [x + c * r * k - s * w, y, z + s * r * k + c * w];
        let blade = [
            p(0.1, 0.05, 0.6),
            p(0.1, -0.05, 0.6),
            p(0.7, -0.09, y),
            p(0.7, 0.09, y),
        ];
        let tip = [
            blade[3],
            blade[2],
            p(1.25, -0.01, y - 0.12),
            p(1.25, 0.01, y - 0.12),
        ];
        for q in [blade, tip] {
            o.face(q, green);
            o.face([q[3], q[2], q[1], q[0]], green);
        }
    }
}

/// 안벽을 바깥벽에서 살짝 뗀다.
fn near([x, y, z]: [f64; 3]) -> [f64; 3] {
    [x * 0.999, y, z * 0.999]
}

/// 앞마당과 길까지의 경사로.
pub(super) fn apron(o: &mut Shell, s: &Site) {
    let v = o.v;
    let [hx, hz] = v.half;
    let wide = hx
        + if v.kind == VenueKind::Showroom {
            9.0
        } else {
            0.4
        };
    let col = hex("#9a9c9b");
    let point = |x: f64, z: f64| {
        let [px, pz] = v.world(x, z);
        let g = s.city.ground(px, pz, v.floor);
        let l = 1.0 / (g.dx * g.dx + 1.0 + g.dz * g.dz).sqrt();
        P {
            p: [px, g.h + 0.012, pz],
            n: [-g.dx * l, l, -g.dz * l],
            c: col,
            ..P::default()
        }
    };
    let mut patch = |x0: f64, x1: f64, rows: &[f64]| {
        let n = ((x1 - x0) / 3.0).ceil() as usize;
        let at = |i: usize| x0 + (x1 - x0) * i as f64 / n as f64;
        for z in rows.windows(2) {
            for i in 0..n {
                o.m.quad([
                    point(at(i), z[1]),
                    point(at(i + 1), z[1]),
                    point(at(i + 1), z[0]),
                    point(at(i), z[0]),
                ]);
            }
        }
    };
    let out = |f: f64| hz + 0.5 + (APRON - 0.51) * f;
    // 타워는 모서리가 둥글어서 안쪽부터 깐다
    let start = if v.kind == VenueKind::Tower {
        hz - 14.0
    } else {
        hz
    };
    patch(
        -wide,
        wide,
        &[start, out(0.0), out(0.25), out(0.5), out(0.75), out(1.0)],
    );
    if wide > hx + 1.0 {
        patch(-wide, -hx - 0.3, &[0.05, hz * 0.5, hz]);
        patch(hx + 0.3, wide, &[0.05, hz * 0.5, hz]);
    }
    // 옆마당의 옆면
    for x in [-wide, wide] {
        o.cube([x, hz * 0.5], [0.08, hz * 0.5], [-2.0, 0.0], col);
    }
}

/// 앞면: 문과 창. 매장은 유리 사이의 틀만 세운다.
fn front(o: &mut Shell, glow: &mut Shell, v: &Venue, wall: [f32; 3]) {
    let [hx, hz] = v.half;
    let (door, w) = v.door();
    let lintel = v.h - 1.0;
    let frame = hex("#2a2d31");
    if v.kind == VenueKind::Showroom {
        for x in [-hx, door - w, door + w, hx] {
            o.cube([x, hz], [0.09, 0.09], [0.0, lintel], frame);
        }
        // 처마 밑의 띠 조명
        let (y, z) = (lintel + 0.1, hz + 0.32);
        glow.face(
            [
                [-hx, y, z],
                [hx, y, z],
                [hx, y + 0.12, z],
                [-hx, y + 0.12, z],
            ],
            [1.0; 3],
        );
        // 열린 문은 금빛 틀과 깔개로 알아본다
        let gold = hex("#c9a45c");
        for x in [door - w, door + w] {
            o.cube([x, hz], [0.16, 0.2], [0.0, 3.4], gold);
        }
        o.cube([door, hz], [w + 0.16, 0.2], [3.2, 3.6], gold);
        glow.face(
            [
                [door - w, 3.3, hz + 0.23],
                [door + w, 3.3, hz + 0.23],
                [door + w, 3.48, hz + 0.23],
                [door - w, 3.48, hz + 0.23],
            ],
            [1.0; 3],
        );
        o.cube(
            [door, hz + 1.6],
            [w - 0.4, 1.1],
            [0.0, 0.03],
            hex("#7a1f2b"),
        );
        return;
    }
    let tall = if v.kind == VenueKind::Paint { 4.0 } else { 2.8 };
    let glass = hex("#2f4653");
    for (a, b) in [(-hx, door - w), (door + w, hx)] {
        let (x, half) = ((a + b) * 0.5, (b - a) * 0.5);
        o.cube([x, hz], [half, T], [-3.0, lintel], wall);
        if v.kind != VenueKind::Paint {
            let n = (half / 2.2).floor().max(1.0) as i32;
            for i in 0..n {
                let x = a + (b - a) * (f64::from(i) + 0.5) / f64::from(n);
                o.cube(
                    [x, hz],
                    [half / f64::from(n) * 0.72, T + 0.03],
                    [0.8, 3.2],
                    glass,
                );
            }
        }
    }
    o.cube([door, hz], [w, T], [tall, lintel.max(tall + 0.1)], wall);
    for x in [door - w, door + w] {
        o.cube([x, hz], [0.1, T + 0.05], [0.0, tall], frame);
    }
    if v.kind == VenueKind::Police {
        // 푸른 띠
        o.cube([0.0, hz], [hx + 0.4, 0.34], [4.2, 4.7], hex("#2f7fe0"));
    }
}

//! 거리의 살림: 버스 정류장, 화분, 소화전, 쓰레기통, 입간판, 노천 탁자, 주차 칸, 옥상 광고판.

use f1_core::city::kerb::kerb;
use f1_core::city::{heading, Style, Zone};
use f1_core::jsmath::{atan2, hypot, Lcg};
use f1_core::track::hash;
use f1_gen::geom::{merge, v3, Geo};
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};

use super::facade::fronts;
use super::props::{part, stand, Set};
use super::signs::{board, Board};
use super::{Layer, Site};
use crate::builder::*;
use crate::canvas::finish;
use crate::prims::{bx, cylinder_ex, moved};
use crate::types::*;

fn tube(c: &str, r: f64, h: f64, [x, y, z]: [f64; 3]) -> Geo {
    part(
        c,
        moved(cylinder_ex(r, r, h, 10, 1, false), x, y + h * 0.5, z),
    )
}

/// 정류장: 등이 `+z`, 차도가 `-z`다.
fn shelter() -> Geo {
    let steel = "#4a5157";
    let mut l = vec![
        part("#2b3035", bx(5.6, 0.12, 1.7, 0.0, 2.62, -0.1)),
        part("#1d8a6a", bx(5.6, 0.2, 0.05, 0.0, 2.62, -0.96)),
        part("#a9c0c8", bx(5.3, 1.5, 0.04, 0.0, 1.55, 0.6)),
        part("#8a623c", bx(3.2, 0.07, 0.4, -0.6, 0.46, 0.3)),
        part("#f1efe6", bx(0.9, 1.6, 0.14, 2.2, 1.35, 0.42)),
        part("#1f5f8f", bx(0.8, 0.9, 0.16, 2.2, 1.6, 0.42)),
        part("#1d8a6a", bx(0.5, 0.5, 0.06, -3.4, 2.75, -0.4)),
        part("#f4f4f0", bx(0.34, 0.2, 0.08, -3.4, 2.78, -0.4)),
        part(steel, bx(0.06, 3.0, 0.06, -3.4, 1.5, -0.4)),
    ];
    for x in [-2.65, 2.65] {
        l.push(part(steel, bx(0.09, 2.6, 0.09, x, 1.3, 0.6)));
    }
    for x in [-2.0, 0.8] {
        l.push(part(steel, bx(0.06, 0.44, 0.34, x, 0.22, 0.3)));
    }
    merge(l)
}

fn planter() -> Geo {
    let mut l = vec![part("#b9b2a4", bx(1.7, 0.5, 0.62, 0.0, 0.25, 0.0))];
    let mut rng = Lcg(91);
    for k in 0..26 {
        let mut r = |a: f64, b: f64| a + (b - a) * rng.next_f64();
        let c = [
            "#3f6b3a", "#55843f", "#2f5a35", "#d9486a", "#f1c232", "#e9e4f0",
        ][k % 6];
        let s = r(0.12, 0.26);
        l.push(part(
            c,
            bx(s, s, s, r(-0.72, 0.72), r(0.52, 0.76), r(-0.2, 0.2)),
        ));
    }
    merge(l)
}

fn hydrant() -> Geo {
    let red = "#c8281e";
    merge([
        tube(red, 0.13, 0.62, [0.0, 0.0, 0.0]),
        tube(red, 0.17, 0.07, [0.0, 0.0, 0.0]),
        tube(red, 0.16, 0.08, [0.0, 0.55, 0.0]),
        tube("#a51f17", 0.09, 0.12, [0.0, 0.63, 0.0]),
        part("#d9d6cc", bx(0.42, 0.11, 0.11, 0.0, 0.42, 0.0)),
        part("#d9d6cc", bx(0.13, 0.13, 0.36, 0.0, 0.36, 0.0)),
    ])
}

fn bin() -> Geo {
    merge([
        part("#2f6b4f", bx(0.5, 0.86, 0.5, -0.28, 0.47, 0.0)),
        part("#2a5a86", bx(0.5, 0.86, 0.5, 0.28, 0.47, 0.0)),
        part("#1d2022", bx(1.1, 0.07, 0.56, 0.0, 0.93, 0.0)),
        part("#101213", bx(0.3, 0.1, 0.02, -0.28, 0.76, -0.255)),
        part("#101213", bx(0.3, 0.1, 0.02, 0.28, 0.76, -0.255)),
    ])
}

/// 배전함과 우체통.
fn cabinet() -> Geo {
    merge([
        part("#7d8a86", bx(1.1, 1.25, 0.45, 0.0, 0.66, 0.0)),
        part("#5f6b68", bx(1.16, 0.06, 0.5, 0.0, 1.3, 0.0)),
        part("#d9b73a", bx(0.24, 0.24, 0.01, 0.3, 0.95, -0.23)),
        part("#c8281e", bx(0.5, 0.85, 0.42, 1.25, 0.72, 0.0)),
        part("#a51f17", bx(0.54, 0.1, 0.46, 1.25, 1.18, 0.0)),
        part("#1d2022", bx(0.34, 0.05, 0.02, 1.25, 0.98, -0.215)),
        part("#50565a", bx(0.1, 0.3, 0.1, 1.25, 0.15, 0.0)),
    ])
}

/// 입간판.
fn easel() -> Geo {
    let lean = |g: Geo, a: f64, z: f64| {
        let mut g = g;
        for p in g.attr_mut("position").expect("position").data.chunks_mut(3) {
            p[2] += (z + a * f64::from(p[1])) as f32;
        }
        g
    };
    merge([
        part(
            "#3a2a1e",
            lean(bx(0.62, 1.02, 0.04, 0.0, 0.53, 0.0), 0.24, -0.27),
        ),
        part(
            "#23302b",
            lean(bx(0.5, 0.78, 0.05, 0.0, 0.58, 0.0), 0.24, -0.275),
        ),
        part(
            "#f0ede2",
            lean(bx(0.34, 0.07, 0.056, 0.0, 0.82, 0.0), 0.24, -0.277),
        ),
        part(
            "#ffcf5a",
            lean(bx(0.28, 0.05, 0.056, 0.0, 0.66, 0.0), 0.24, -0.277),
        ),
        part(
            "#e88f8f",
            lean(bx(0.3, 0.05, 0.056, 0.0, 0.52, 0.0), 0.24, -0.277),
        ),
        part(
            "#3a2a1e",
            lean(bx(0.62, 1.02, 0.04, 0.0, 0.53, 0.0), -0.24, 0.27),
        ),
    ])
}

/// 노천 탁자와 파라솔.
fn cafe() -> Geo {
    let mut l = vec![
        tube("#e9e4da", 0.36, 0.04, [0.0, 0.7, 0.0]),
        tube("#50565a", 0.03, 2.3, [0.0, 0.0, 0.0]),
        tube("#50565a", 0.24, 0.05, [0.0, 0.0, 0.0]),
    ];
    for s in [-1.0, 1.0] {
        l.push(part("#8a623c", bx(0.4, 0.05, 0.4, s * 0.72, 0.44, 0.0)));
        l.push(part("#8a623c", bx(0.05, 0.42, 0.4, s * 0.91, 0.66, 0.0)));
        for z in [-0.16, 0.16] {
            l.push(part("#2b3035", bx(0.04, 0.44, 0.04, s * 0.58, 0.22, z)));
            l.push(part("#2b3035", bx(0.04, 0.44, 0.04, s * 0.88, 0.22, z)));
        }
    }
    for (k, c) in ["#c8502a", "#f1ead9"].iter().enumerate() {
        let mut g = cylinder_ex(0.04, 1.25, 0.42, 8, 1, true).to_non_indexed();
        // 여덟 조각을 번갈아 칠한다
        let keep: Vec<bool> = (0..g.count()).map(|i| (i / 6) % 2 == k).collect();
        g = pick(&g, &keep);
        l.push(part(c, moved(g, 0.0, 2.3, 0.0)));
    }
    merge(l)
}

/// `keep`인 꼭짓점만 남긴다.
fn pick(g: &Geo, keep: &[bool]) -> Geo {
    let take = |d: &[f32], n: usize| -> Vec<f32> {
        d.chunks(n)
            .zip(keep)
            .filter(|(_, k)| **k)
            .flat_map(|(v, _)| v.iter().copied())
            .collect()
    };
    crate::prims::build(
        take(g.positions(), 3),
        take(&g.attr("normal").expect("normal").data, 3),
        take(&g.attr("uv").expect("uv").data, 2),
        None,
    )
}

/// 배달 오토바이.
fn scooter() -> Geo {
    let wheel = |z: f64| {
        let mut g = cylinder_ex(0.25, 0.25, 0.1, 12, 1, false);
        for p in g.attr_mut("position").expect("position").data.chunks_mut(3) {
            (p[0], p[1]) = (p[1], p[0]);
        }
        part("#15171a", moved(g, 0.0, 0.25, z))
    };
    merge([
        wheel(-0.62),
        wheel(0.58),
        part("#e3e6e8", bx(0.3, 0.3, 0.7, 0.0, 0.5, 0.35)),
        part("#e3e6e8", bx(0.34, 0.12, 0.6, 0.0, 0.3, -0.1)),
        part("#e3e6e8", bx(0.36, 0.62, 0.1, 0.0, 0.62, -0.46)),
        part("#1b1d20", bx(0.28, 0.1, 0.62, 0.0, 0.7, 0.24)),
        part("#1b1d20", bx(0.62, 0.05, 0.05, 0.0, 1.0, -0.5)),
        part("#d8321f", bx(0.46, 0.44, 0.44, 0.0, 0.98, 0.66)),
        part("#fff1cf", bx(0.14, 0.12, 0.04, 0.0, 0.86, -0.52)),
    ])
}

/// 광고판: 지어낸 이름만 쓴다.
fn ads() -> Texture {
    const LIST: [(&str, &str, &str, &str, &str); 8] = [
        (
            "해온커피",
            "오늘도 한 잔의 여유",
            "#2b2018",
            "#f3e6cf",
            "#c9812f",
        ),
        (
            "물결은행",
            "바다처럼 넓은 약속",
            "#0d3b66",
            "#ffffff",
            "#2fa0d8",
        ),
        (
            "한울 H-01",
            "길 위의 새로운 기준",
            "#101318",
            "#ff7a2a",
            "#5b6570",
        ),
        (
            "달빛 음악제",
            "노을 해변 · 8월",
            "#3a1f6b",
            "#ffe9a6",
            "#e0439a",
        ),
        (
            "초록마루",
            "숲을 담은 아파트",
            "#e7f0df",
            "#2d5a35",
            "#7fb36a",
        ),
        (
            "파도 라면",
            "끓는 순간, 바다",
            "#c4281c",
            "#fff3d0",
            "#ffb52e",
        ),
        (
            "해온타워",
            "555m 위의 도시",
            "#8fc4e8",
            "#0f2f52",
            "#ffffff",
        ),
        (
            "새벽배송 나루",
            "자기 전에 주문하세요",
            "#f4c20d",
            "#1c1c1c",
            "#ffffff",
        ),
    ];
    let mut g = Canvas::new(1024, 1024);
    for (i, (name, line, bg, fg, mark)) in LIST.iter().enumerate() {
        g.save();
        g.translate((i % 2) as f64 * 512.0, (i / 2) as f64 * 256.0);
        g.fill_style(bg);
        g.fill_rect(0.0, 0.0, 512.0, 256.0);
        g.fill_style(mark);
        g.global_alpha(0.75);
        for k in 0..3 {
            let k = f64::from(k);
            g.begin_path();
            g.arc(
                430.0 - 26.0 * k,
                218.0 + 22.0 * k,
                96.0 - 22.0 * k,
                0.0,
                6.2832,
            );
            g.fill();
        }
        g.global_alpha(1.0);
        g.fill_style(fg);
        g.text_align(TextAlign::Left);
        g.text_baseline(TextBaseline::Middle);
        g.font(900, 68.0, false);
        g.fill_text(name, 30.0, 96.0, Some(450.0));
        g.font(700, 31.0, false);
        g.fill_text(line, 32.0, 164.0, Some(380.0));
        g.restore();
    }
    finish("cityads", g, false, 8)
}

pub(super) fn street(b: &mut Builder, s: &Site) {
    if s.race.is_some() {
        return;
    }
    let mut sets: [Set; 8] = Default::default();
    let mut rng = Lcg(0x57ee7);
    let k = kerb();
    for q in &k.stops {
        // 등받이가 보행로 쪽으로 가게 연석에 붙인다
        let n = [-q.f[1], q.f[0]];
        let p = v3(q.p[0] - n[0] * 1.35, q.p[1], q.p[2] - n[1] * 1.35);
        sets[0].add(p, atan2(n[0], n[1]), 1.0, [0.0; 4]);
    }
    let by_stop = |x: f64, z: f64| k.stops.iter().any(|q| hypot(q.p[0] - x, q.p[2] - z) < 6.5);
    for c in &s.city.blocks {
        let busy = matches!(c.zone, Zone::Tower | Zone::Shops | Zone::Plaza);
        if !busy && !matches!(c.zone, Zone::Houses | Zone::Flats | Zone::Park) {
            continue;
        }
        let sides = [
            (true, c.v0, 1.0, c.u0, c.u1, 0.0),
            (true, c.v1, -1.0, c.u0, c.u1, std::f64::consts::PI),
            (false, c.u0, 1.0, c.v0, c.v1, std::f64::consts::FRAC_PI_2),
            (false, c.u1, -1.0, c.v0, c.v1, -std::f64::consts::FRAC_PI_2),
        ];
        for (along, edge, into, a, e, turn) in sides {
            let mut t = a + 14.5 + 5.0 * rng.next_f64();
            while t < e - 14.0 {
                let r = rng.next_f64();
                let set = if busy {
                    match r {
                        r if r < 0.34 => 1,
                        r if r < 0.46 => 3,
                        r if r < 0.54 => 2,
                        r if r < 0.64 => 4,
                        r if r < 0.8 => 7,
                        _ => 0,
                    }
                } else {
                    match r {
                        r if r < 0.12 => 3,
                        r if r < 0.22 => 2,
                        r if r < 0.32 => 4,
                        r if r < 0.44 => 1,
                        r if r < 0.52 => 7,
                        _ => 0,
                    }
                };
                let [u, v] = if along {
                    [t, edge + into * 0.72]
                } else {
                    [edge + into * 0.72, t]
                };
                t += 6.0 + 7.0 * rng.next_f64();
                let [x, z] = f1_core::city::warp(u, v);
                if set == 0 || by_stop(x, z) {
                    continue;
                }
                let yaw = turn - heading(u, v) + if set == 7 { 1.2 } else { 0.0 };
                stand(s, &mut sets[set], u, v, yaw, 1.0, [0.0; 4], 0.3);
            }
        }
    }
    by_shops(s, &mut sets);
    let far = b.q.far;
    let vc = b.shared.vc;
    let kinds: [(&'static str, Geo, f64); 8] = [
        ("bus shelters", shelter(), 420.0),
        ("planters", planter(), 150.0),
        ("hydrants", hydrant(), 110.0),
        ("bins", bin(), 140.0),
        ("cabinets", cabinet(), 160.0),
        ("easels", easel(), 90.0),
        ("cafe tables", cafe(), 170.0),
        ("scooters", scooter(), 130.0),
    ];
    for (set, (label, g, d)) in sets.into_iter().zip(kinds) {
        let lod = Lod {
            mesh: mesh_of(&g),
            material: vc,
            distance: (d * far) as f32,
        };
        set.flush(b, label, &[lod], CAST);
    }
    bays(b, s);
    billboards(b, s);
}

/// 가게 앞의 입간판과 탁자.
fn by_shops(s: &Site, sets: &mut [Set; 8]) {
    for q in &s.city.buildings {
        if !matches!(q.style, Style::Shop | Style::Podium) {
            continue;
        }
        for i in 0..4 {
            if !fronts(q, i) {
                continue;
            }
            let (a, e) = (q.k[(i + 1) % 4], q.k[i]);
            let (dx, dz) = (e[0] - a[0], e[1] - a[1]);
            let w = hypot(dx, dz);
            let n = [-dz / w, dx / w];
            let count = (w / 11.0) as usize;
            for k in 0..count {
                let r = |j: usize| hash(f64::from(q.seed & 0xffff) + (i * 41 + k * 11 + j) as f64);
                let f = (k as f64 + 0.2 + 0.6 * r(0)) / count as f64;
                let (set, d) = if r(1) < 0.3 {
                    (5, 0.62)
                } else if r(1) < 0.5 {
                    (6, 0.98)
                } else {
                    continue;
                };
                let (x, z) = (a[0] + dx * f + n[0] * d, a[1] + dz * f + n[1] * d);
                let [u, v] = f1_core::city::unwarp(x, z);
                let yaw = atan2(-dz, dx) + 0.3 * (r(2) - 0.5);
                stand(s, &mut sets[set], u, v, yaw, 1.0, [0.0; 4], 0.4);
            }
        }
    }
}

/// 길가 주차 칸의 흰 선.
fn bays(b: &mut Builder, s: &Site) {
    let mut l = Layer::default();
    let white = hex("#c9c9c4");
    for q in &kerb().slots {
        let f = q.f;
        let n = [-f[1], f[0]];
        let at = |a: f64, c: f64| {
            let (x, z) = (q.p[0] + f[0] * a + n[0] * c, q.p[2] + f[1] * a + n[1] * c);
            [x, s.city.street_level(x, z).h + 0.012, z]
        };
        let m = l.at(q.p[0], q.p[2]);
        // 차도 쪽 선 하나와 앞뒤의 칸막이
        for [a0, a1, c0, c1] in [
            [-3.2, 3.2, -1.2, -1.1],
            [3.12, 3.24, -1.2, 1.15],
            [-3.24, -3.12, -1.2, 1.15],
        ] {
            m.face([at(a0, c0), at(a0, c1), at(a1, c1), at(a1, c0)], white);
        }
    }
    let m = b.mat(Material {
        roughness: 0.85,
        depth_bias: 2,
        double_sided: true,
        ..Default::default()
    });
    l.flush(b, "parking bays", m, (false, true));
}

/// 옥상 광고판.
fn billboards(b: &mut Builder, s: &Site) {
    let (mut l, mut legs) = (Layer::default(), Layer::default());
    let mut n = 0usize;
    for q in &s.city.buildings {
        let seed = f64::from(q.seed & 0xffff);
        if q.style != Style::Shop || !(12.0..34.0).contains(&q.h) || hash(seed * 0.7) > 0.3 {
            continue;
        }
        let Some(i) = (0..4).find(|&i| fronts(q, i)) else {
            continue;
        };
        let (a, e) = (q.k[(i + 1) % 4], q.k[i]);
        let (dx, dz) = (e[0] - a[0], e[1] - a[1]);
        let w = hypot(dx, dz);
        if w < 11.0 {
            continue;
        }
        let half = (w * 0.42).min(6.5);
        let at = |f: f64, d: f64| {
            [
                a[0] + dx * (0.5 + f / w) + dz / w * d,
                a[1] + dz * (0.5 + f / w) - dx / w * d,
            ]
        };
        let y = q.y + q.h + 0.9;
        n += 1;
        let k = n * 3 % 8;
        let (u, v) = ((k % 2) as f64 * 0.5, 1.0 - (k / 2 + 1) as f64 * 0.25);
        // 앞뒤로 한 장씩
        for (p, r) in [
            (at(-half, 1.2), at(half, 1.2)),
            (at(half, 1.5), at(-half, 1.5)),
        ] {
            board(
                l.at(a[0], a[1]),
                &Board {
                    a: p,
                    b: r,
                    y0: y,
                    y1: y + half,
                    uv: [u, v, u + 0.5, v + 0.25],
                },
                0.12,
            );
        }
        let ang = atan2(dz, dx);
        for f in [-0.8, 0.0, 0.8] {
            let c = at(half * f, 1.8);
            let m = legs.at(a[0], a[1]);
            super::facade::cuboid(m, c, ang, [0.08, 0.08], y - 2.2, y + half, hex("#4a5157"));
        }
    }
    let tex = b.tex(ads());
    let m = b.mat(Material {
        textures: [Some(tex), None, None, None],
        emissive: [0.16; 3],
        emissive_map: Some(tex),
        roughness: 0.5,
        ..Default::default()
    });
    l.flush(b, "billboards", m, BOTH);
    let vc = b.shared.vc;
    legs.flush(b, "billboards", vc, CAST);
}

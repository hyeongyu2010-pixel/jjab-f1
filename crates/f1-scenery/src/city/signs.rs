//! 상가 간판. 이름은 모두 지어낸 것이다.

use f1_core::city::furniture::fronts;
use f1_core::city::{Style, CURB};
use f1_core::jsmath::hypot;
use f1_core::track::hash;
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};

use super::{shopfront, Layer, Site, P};
use crate::builder::*;
use crate::canvas::finish;
use crate::types::*;

/// 이름, 바탕, 글자.
const WIDE: [(&str, &str, &str); 32] = [
    ("해온약국", "#ffffff", "#1a7f45"),
    ("바다김밥", "#f2c230", "#5a2412"),
    ("별빛노래방", "#3a1f6b", "#ffd84a"),
    ("새벽커피", "#2b2018", "#f3e6cf"),
    ("한모금치킨", "#d8321f", "#ffffff"),
    ("도담치과", "#eaf4f8", "#1d6fa5"),
    ("모래톱횟집", "#12446b", "#ffffff"),
    ("느티나무서점", "#2f4a36", "#f4efdf"),
    ("파도PC방", "#101418", "#39d0ff"),
    ("솔향한의원", "#f5f0e2", "#4a5d23"),
    ("단골분식", "#e8552b", "#ffffff"),
    ("푸른안경", "#ffffff", "#17499c"),
    ("갈매기세탁", "#2a86c4", "#ffffff"),
    ("달맞이미용실", "#f7d9df", "#8c2347"),
    ("등대수학학원", "#fff3c4", "#c02020"),
    ("항구철물", "#ef8b1e", "#1c1c1c"),
    ("포근이불", "#f4ece2", "#7a4d2e"),
    ("물결스튜디오", "#16181b", "#ffffff"),
    ("초록꽃집", "#dff0dc", "#256b35"),
    ("온새벽편의점", "#0f7a5c", "#ffffff"),
    ("돌담국밥", "#5b2a1a", "#ffe9c2"),
    ("구름빵집", "#fbe9cc", "#8a4b1a"),
    ("가온부동산", "#ffffff", "#c6271b"),
    ("해온항 수산", "#0b3558", "#f6f1e4"),
    ("미르태권도", "#1f3f94", "#ffffff"),
    ("다솜피아노", "#fdf6ea", "#26221f"),
    ("한걸음신발", "#26221f", "#ffb52e"),
    ("윤슬카페", "#e6ded1", "#33413a"),
    ("나루은행", "#0d5e8c", "#ffffff"),
    ("하늘문구", "#69b7e6", "#ffffff"),
    ("장터만두", "#b8231a", "#ffe27a"),
    ("보람정형외과", "#ffffff", "#0c5fa8"),
];
/// 세로 간판.
const TALL: [(&str, &str, &str); 16] = [
    ("노래방", "#c21f6d", "#ffffff"),
    ("호프치킨", "#e2a31a", "#2a1608"),
    ("당구장", "#0d6b3f", "#ffffff"),
    ("한의원", "#f6f1e3", "#3e5a1f"),
    ("스터디카페", "#1f2a44", "#f5d565"),
    ("치과", "#ffffff", "#1a7ab0"),
    ("피시방", "#111417", "#4fe0ff"),
    ("미용실", "#f6c9d4", "#7e1d42"),
    ("약국", "#ffffff", "#0e8a45"),
    ("찜질방", "#d9481f", "#ffffff"),
    ("횟집", "#0f4f7d", "#ffffff"),
    ("학원", "#ffd83d", "#b01818"),
    ("모텔별채", "#4b2a78", "#ffe9ff"),
    ("커피", "#2b2018", "#f1e3c8"),
    ("국밥", "#7a2a14", "#fff0cf"),
    ("헬스", "#1b1d20", "#ff5a2a"),
];

/// 왼쪽 절반은 가로 간판 2 x 16, 오른쪽 절반은 세로 간판 16.
fn atlas() -> Texture {
    let mut g = Canvas::new(2048, 1024);
    g.text_align(TextAlign::Center);
    g.text_baseline(TextBaseline::Middle);
    for (i, (name, bg, fg)) in WIDE.iter().enumerate() {
        let (x, y) = ((i % 2) as f64 * 512.0, (i / 2) as f64 * 64.0);
        g.fill_style(bg);
        g.fill_rect(x, y, 512.0, 64.0);
        g.fill_style("rgba(0,0,0,.18)");
        g.fill_rect(x, y + 60.0, 512.0, 4.0);
        g.fill_style(fg);
        g.font(800, 46.0, false);
        g.text_align(TextAlign::Center);
        g.text_baseline(TextBaseline::Middle);
        g.fill_text(name, x + 256.0, y + 33.0, Some(480.0));
    }
    for (i, (name, bg, fg)) in TALL.iter().enumerate() {
        let x = 1024.0 + i as f64 * 64.0;
        g.fill_style(bg);
        g.fill_rect(x, 0.0, 64.0, 1024.0);
        g.fill_style(fg);
        g.font(800, 50.0, false);
        g.text_align(TextAlign::Center);
        g.text_baseline(TextBaseline::Middle);
        let n = name.chars().count() as f64;
        for (k, c) in name.chars().enumerate() {
            let y = 512.0 + (k as f64 - (n - 1.0) * 0.5) * (900.0 / n).min(200.0);
            // 세로로 두 배 늘여 붙이므로 글자는 납작하게 그린다
            g.save();
            g.translate(x + 32.0, y);
            g.scale(1.0, 2.0);
            g.fill_text(&c.to_string(), 0.0, 1.0, Some(60.0));
            g.restore();
        }
    }
    finish("citysigns", g, false, 8)
}

/// 벽에 붙는 판. `a`에서 `b`로 벽을 보고 왼쪽부터.
pub(super) struct Board {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub y0: f64,
    pub y1: f64,
    /// `[u0, v0, u1, v1]`
    pub uv: [f64; 4],
}

pub(super) fn board(m: &mut Mesh, q: &Board, thick: f64) {
    let (dx, dz) = (q.b[0] - q.a[0], q.b[1] - q.a[1]);
    let l = hypot(dx, dz);
    // 왼쪽에서 오른쪽으로 볼 때 앞쪽
    let n = [-dz / l, dx / l];
    let at = |k: [f64; 2], y: f64, f: f64| [k[0] + n[0] * f, y, k[1] + n[1] * f];
    let [u0, v0, u1, v1] = q.uv;
    let p = |p: [f64; 3], uv: [f64; 2]| P {
        p,
        n: [n[0], 0.0, n[1]],
        uv,
        ..P::default()
    };
    m.quad([
        p(at(q.a, q.y0, thick), [u0, v0]),
        p(at(q.b, q.y0, thick), [u1, v0]),
        p(at(q.b, q.y1, thick), [u1, v1]),
        p(at(q.a, q.y1, thick), [u0, v1]),
    ]);
    // 옆과 아래위는 바탕색
    let edge = [u0 + (u1 - u0) * 0.01, v0 + (v1 - v0) * 0.9];
    let mut side = |pts: [[f64; 3]; 4], n: [f64; 3]| {
        m.quad(pts.map(|p| P {
            p,
            n,
            uv: edge,
            ..P::default()
        }));
    };
    let t = [dx / l, dz / l];
    side(
        [
            at(q.b, q.y0, thick),
            at(q.b, q.y0, 0.0),
            at(q.b, q.y1, 0.0),
            at(q.b, q.y1, thick),
        ],
        [t[0], 0.0, t[1]],
    );
    side(
        [
            at(q.a, q.y0, 0.0),
            at(q.a, q.y0, thick),
            at(q.a, q.y1, thick),
            at(q.a, q.y1, 0.0),
        ],
        [-t[0], 0.0, -t[1]],
    );
    side(
        [
            at(q.a, q.y1, thick),
            at(q.b, q.y1, thick),
            at(q.b, q.y1, 0.0),
            at(q.a, q.y1, 0.0),
        ],
        [0.0, 1.0, 0.0],
    );
    side(
        [
            at(q.a, q.y0, 0.0),
            at(q.b, q.y0, 0.0),
            at(q.b, q.y0, thick),
            at(q.a, q.y0, thick),
        ],
        [0.0, -1.0, 0.0],
    );
}

pub(super) fn signs(b: &mut Builder, s: &Site) {
    let (mut l, mut glass, mut cloth) = (Layer::default(), Layer::default(), Layer::default());
    let wide = |i: usize| {
        let (c, r) = ((i % 2) as f64, (i / 2) as f64);
        [
            c * 0.25,
            1.0 - (r + 1.0) / 16.0,
            c * 0.25 + 0.25,
            1.0 - r / 16.0,
        ]
    };
    let tall = |i: usize| {
        let u = 0.5 + i as f64 / 32.0;
        [u, 0.0, u + 1.0 / 32.0, 1.0]
    };
    // 차례로 골라 한 블록 안에서는 같은 이름이 되풀이되지 않는다
    let mut names = (0usize.., 0usize..);
    for q in &s.city.buildings {
        if !matches!(q.style, Style::Shop | Style::Podium) {
            continue;
        }
        let y = q.y + CURB;
        let seed = f64::from(q.seed & 0xffff);
        for i in 0..4 {
            if !fronts(q, i) {
                continue;
            }
            // 바깥에서 보아 왼쪽 끝이 다음 꼭짓점이다
            let (a, e) = (q.k[(i + 1) % 4], q.k[i]);
            let (dx, dz) = (e[0] - a[0], e[1] - a[1]);
            let w = hypot(dx, dz);
            let at = |f: f64| [a[0] + dx * f / w, a[1] + dz * f / w];
            let m = l.at(a[0], a[1]);
            let shop = q.style == Style::Shop;
            let n = (w / if shop { 9.2 } else { 15.0 }).round().max(1.0) as usize;
            let part = w / n as f64;
            for k in 0..n {
                let r = |j: usize| hash(seed + (i * 31 + k * 7 + j * 131) as f64 * 1.31);
                let floors = if shop { 1 + (r(0) * 2.6) as usize } else { 1 };
                for f in 0..floors {
                    if f > 0 && y + 5.0 + f as f64 * 3.5 > q.y + q.h - 2.0 {
                        break;
                    }
                    let id = names.0.next().unwrap_or(0) * 13 % 32;
                    let long = (part * 0.86).min(if f == 0 { 8.8 } else { 6.4 });
                    let mid = part * (k as f64 + 0.5);
                    let high = long / 8.0;
                    let base = y + if f == 0 {
                        3.35
                    } else {
                        4.4 + 3.5 * f as f64 - 0.3
                    };
                    board(
                        m,
                        &Board {
                            a: at(mid - long * 0.5),
                            b: at(mid + long * 0.5),
                            y0: base,
                            y1: base + high,
                            uv: wide(id),
                        },
                        0.22,
                    );
                    if f == 0 && s.race.is_none() {
                        shopfront::front(
                            glass.at(a[0], a[1]),
                            cloth.at(a[0], a[1]),
                            id,
                            at(mid - long * 0.5),
                            at(mid + long * 0.5),
                            y,
                        );
                    }
                }
            }
            // 벽에서 튀어나온 세로 간판
            let r = |j: usize| hash(seed * 1.7 + (i * 13 + j) as f64 * 2.3);
            if shop && q.h > 13.0 && r(0) < 0.75 {
                let id = names.1.next().unwrap_or(0) * 5 % 16;
                let f = if r(2) < 0.5 { 0.5 } else { w - 0.5 };
                let out = [-dz / w, dx / w];
                let p = at(f);
                let k = |d: f64| [p[0] + out[0] * d, p[1] + out[1] * d];
                let (y0, y1) = (y + 5.2, (y + 5.2 + 7.2).min(q.y + q.h - 0.5));
                for (a, b) in [(k(0.15), k(1.05)), (k(1.05), k(0.15))] {
                    board(
                        m,
                        &Board {
                            a,
                            b,
                            y0,
                            y1,
                            uv: tall(id),
                        },
                        0.12,
                    );
                }
            }
        }
    }
    let tex = b.tex(atlas());
    let m = b.mat(Material {
        textures: [Some(tex), None, None, None],
        shader: Shader::Glow,
        user: super::glow(14.0, 0.0),
        emissive: [0.10; 3],
        emissive_map: Some(tex),
        roughness: 0.5,
        ..Default::default()
    });
    l.flush(b, "signs", m, BOTH);
    if s.race.is_some() {
        return;
    }
    let tex = b.tex(shopfront::atlas());
    let m = b.mat(Material {
        textures: [Some(tex), None, None, None],
        shader: Shader::Glow,
        user: super::glow(3.4, 0.0),
        emissive: [0.24; 3],
        emissive_map: Some(tex),
        roughness: 0.22,
        ..Default::default()
    });
    glass.flush(b, "shopfronts", m, (false, true));
    let vc = b.shared.vc;
    cloth.flush_near(b, "awnings", vc, BOTH, 420.0);
}

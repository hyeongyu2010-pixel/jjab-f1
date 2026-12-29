//! 상가 1층: 간판의 업종에 맞는 진열창과 차양.

use f1_core::jsmath::{hypot, Lcg};
use f1_gen::paint::Canvas;

use super::P;
use crate::builder::hex;
use crate::canvas::finish;
use crate::types::*;

/// 진열창 그림의 칸: 두 칸씩 여섯 줄.
const W: f64 = 768.0;
const H: f64 = 256.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trade {
    Clinic,
    Food,
    Cafe,
    Night,
    Books,
    Beauty,
    Wear,
    Laundry,
    Flowers,
    Mart,
    Bakery,
    Office,
}
use Trade::*;

const TRADES: [Trade; 12] = [
    Clinic, Food, Cafe, Night, Books, Beauty, Wear, Laundry, Flowers, Mart, Bakery, Office,
];

/// 가로 간판 순서의 업종.
const OF: [Trade; 32] = [
    Clinic, Food, Night, Cafe, Food, Clinic, Food, Books, Night, Clinic, Food, Wear, Laundry,
    Beauty, Office, Office, Wear, Night, Flowers, Mart, Food, Bakery, Office, Food, Office, Office,
    Wear, Cafe, Office, Books, Food, Clinic,
];

/// 안쪽 벽, 틀, 차양의 색.
fn look(t: Trade) -> (&'static str, &'static str, Option<&'static str>) {
    match t {
        Clinic => ("#e9f1ee", "#c9d2d2", None),
        Food => ("#e6b877", "#4a2f20", Some("#b23a26")),
        Cafe => ("#cfa477", "#26201c", Some("#2f4a3c")),
        Night => ("#2b1c4a", "#15161a", None),
        Books => ("#ead9b8", "#2f4a36", Some("#2f4a36")),
        Beauty => ("#f3e3e4", "#d9b7bd", Some("#b0627a")),
        Wear => ("#ece8e1", "#1f2124", None),
        Laundry => ("#d7e8f2", "#2a6d9c", Some("#2a86c4")),
        Flowers => ("#e4edd8", "#3d5a3c", Some("#4c8a4d")),
        Mart => ("#f7f8f4", "#0f7a5c", None),
        Bakery => ("#f0cf99", "#5b3a22", Some("#c98a3a")),
        Office => ("#dfe3e6", "#7d868d", None),
    }
}

pub(super) fn atlas() -> Texture {
    let mut g = Canvas::new(1536, 1536);
    let mut rng = Lcg(0x5409);
    for (i, t) in TRADES.iter().enumerate() {
        g.save();
        g.translate((i % 2) as f64 * W, (i / 2) as f64 * H);
        paint(&mut g, *t, &mut rng);
        g.restore();
    }
    finish("shopfronts", g, false, 8)
}

fn paint(g: &mut Canvas, t: Trade, rng: &mut Lcg) {
    let (wall, frame, _) = look(t);
    let mut r = |a: f64, b: f64| a + (b - a) * rng.next_f64();
    g.fill_style(wall);
    g.fill_rect(0.0, 0.0, W, H);
    // 안쪽 바닥과 천장 등
    g.fill_style("rgba(40,32,26,.45)");
    g.fill_rect(0.0, 196.0, W, 60.0);
    g.fill_style("rgba(255,250,235,.85)");
    for k in 0..6 {
        g.fill_rect(30.0 + 126.0 * f64::from(k), 22.0, 72.0, 7.0);
    }
    let dot = |g: &mut Canvas, x: f64, y: f64, r: f64, c: &str| {
        g.fill_style(c);
        g.begin_path();
        g.arc(x, y, r, 0.0, std::f64::consts::TAU);
        g.fill();
    };
    match t {
        Clinic | Mart | Books | Wear => {
            let colours: &[&str] = match t {
                Books => &["#8a2f2a", "#2d4b73", "#c9a24b", "#3f6b4b", "#ded4c0"],
                Mart => &["#d8321f", "#f2c230", "#2a86c4", "#3f9b57", "#ffffff"],
                Wear => &["#23262b", "#b9a78f", "#7a2f38", "#5e7488", "#e9e4da"],
                _ => &["#ffffff", "#7fc4a4", "#5aa0c8", "#f0c9c4", "#cfd8da"],
            };
            for row in 0..4 {
                let y = 52.0 + 42.0 * f64::from(row);
                g.fill_style("rgba(70,60,50,.55)");
                g.fill_rect(0.0, y + 32.0, W, 5.0);
                let mut x = 4.0;
                while x < W {
                    let w = if t == Books {
                        r(5.0, 11.0)
                    } else {
                        r(9.0, 22.0)
                    };
                    let h = r(17.0, 31.0);
                    g.fill_style(colours[(r(0.0, 4.99)) as usize]);
                    g.fill_rect(x, y + 32.0 - h, w, h);
                    x += w + if t == Books { 0.8 } else { r(1.5, 8.0) };
                }
            }
        }
        Food | Cafe | Bakery => {
            // 매단 등과 식탁, 앉은 손님
            for k in 0..7 {
                let x = 60.0 + 108.0 * f64::from(k);
                g.fill_style("#2a211b");
                g.fill_rect(x - 1.0, 0.0, 2.0, 62.0);
                dot(g, x, 68.0, 12.0, "#ffe6ae");
            }
            if t == Bakery {
                for row in 0..3 {
                    let y = 116.0 + 38.0 * f64::from(row);
                    g.fill_style("#6d4526");
                    g.fill_rect(0.0, y, W, 7.0);
                    let mut x = 14.0;
                    while x < W {
                        let c = ["#c8873c", "#a8622a", "#e0b066", "#8f4d22"][r(0.0, 3.99) as usize];
                        dot(g, x, y - 8.0, r(8.0, 12.0), c);
                        x += r(20.0, 30.0);
                    }
                }
            } else {
                for k in 0..6 {
                    let x = 70.0 + 125.0 * f64::from(k) + r(-14.0, 14.0);
                    for s in [-1.0, 1.0] {
                        if r(0.0, 1.0) < 0.7 {
                            let c =
                                ["#3a4a5e", "#7a3b34", "#4e5a46", "#c9bda8"][r(0.0, 3.99) as usize];
                            g.fill_style(c);
                            g.fill_rect(x + s * 40.0 - 13.0, 142.0, 26.0, 48.0);
                            dot(g, x + s * 40.0, 130.0, 11.0, "#c99a78");
                        }
                    }
                    g.fill_style("#5b3a24");
                    g.fill_rect(x - 32.0, 172.0, 64.0, 7.0);
                    g.fill_rect(x - 3.0, 172.0, 6.0, 40.0);
                }
            }
        }
        Night => {
            for k in 0..10 {
                let c = ["#e0439a", "#39d0ff", "#ffd84a", "#8f5bff"][k % 4];
                g.fill_style(c);
                g.fill_rect(20.0 + 76.0 * k as f64, 60.0, 50.0, 5.0);
                g.fill_style("#0b0d12");
                g.fill_rect(14.0 + 76.0 * k as f64, 118.0, 62.0, 42.0);
                g.fill_style(c);
                g.global_alpha(0.55);
                g.fill_rect(18.0 + 76.0 * k as f64, 122.0, 54.0, 34.0);
                g.global_alpha(1.0);
            }
        }
        Beauty | Laundry => {
            for k in 0..7 {
                let x = 62.0 + 108.0 * f64::from(k);
                if t == Laundry {
                    g.fill_style("#f4f6f7");
                    g.fill_rect(x - 44.0, 96.0, 88.0, 104.0);
                    dot(g, x, 152.0, 32.0, "#9fb0ba");
                    dot(g, x, 152.0, 25.0, "#2f4452");
                } else {
                    g.fill_style("#fff6e4");
                    g.fill_rect(x - 32.0, 58.0, 64.0, 92.0);
                    g.fill_style("#b9cdd3");
                    g.fill_rect(x - 27.0, 63.0, 54.0, 82.0);
                    g.fill_style("#30262a");
                    g.fill_rect(x - 20.0, 158.0, 40.0, 46.0);
                }
            }
        }
        Flowers => {
            for _ in 0..340 {
                let c = [
                    "#d9486a", "#f1c232", "#ffffff", "#8a5bc4", "#e8772e", "#3f7a3c", "#5c9a4c",
                ];
                let (x, y) = (r(0.0, W), r(92.0, 206.0));
                dot(g, x, y, r(5.0, 12.0), c[r(0.0, 6.99) as usize]);
            }
        }
        Office => {
            for k in 0..14 {
                let x = 12.0 + 54.0 * f64::from(k);
                g.fill_style(["#ffffff", "#f8f1d2", "#dcecf7"][k as usize % 3]);
                g.fill_rect(x, 86.0, 42.0, 58.0);
                g.fill_style("#8a9097");
                for j in 0..5 {
                    g.fill_rect(x + 5.0, 94.0 + 9.0 * f64::from(j), r(16.0, 32.0), 3.0);
                }
            }
        }
    }
    // 유리에 비친 하늘
    g.fill_style("rgba(205,225,238,.16)");
    for x in [40.0, 300.0, 560.0] {
        g.begin_path();
        g.move_to(x, H);
        g.line_to(x + 130.0, 0.0);
        g.line_to(x + 220.0, 0.0);
        g.line_to(x + 90.0, H);
        g.close_path();
        g.fill();
    }
    // 틀, 아래 턱, 문
    g.fill_style(frame);
    g.fill_rect(0.0, 0.0, W, 9.0);
    g.fill_rect(0.0, 228.0, W, 28.0);
    for x in [0.0, 178.0, 356.0, 502.0, 640.0, W - 9.0] {
        g.fill_rect(x, 0.0, 9.0, H);
    }
    g.fill_rect(502.0, 40.0, 144.0, 8.0);
    g.fill_rect(570.0, 40.0, 7.0, H);
    g.fill_style("rgba(190,212,222,.55)");
    g.fill_rect(511.0, 226.0, 59.0, 22.0);
    g.fill_rect(577.0, 226.0, 63.0, 22.0);
    g.fill_style("#e4e6e8");
    g.fill_rect(560.0, 124.0, 5.0, 44.0);
    g.fill_rect(582.0, 124.0, 5.0, 44.0);
}

/// 한 가게의 폭 `a`에서 `b`(바깥에서 보아 왼쪽부터)에 진열창과 차양을 단다.
/// `sign`은 가로 간판의 번호.
pub(super) fn front(
    glass: &mut Mesh,
    cloth: &mut Mesh,
    sign: usize,
    a: [f64; 2],
    b: [f64; 2],
    y: f64,
) {
    let t = OF[sign];
    let i = TRADES.iter().position(|k| *k == t).unwrap_or(0);
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l = hypot(dx, dz).max(0.1);
    let n = [-dz / l, dx / l];
    let at = |f: f64, y: f64, d: f64| [a[0] + dx * f + n[0] * d, y, a[1] + dz * f + n[1] * d];
    let (u, v) = ((i % 2) as f64 * 0.5, 1.0 - (i / 2 + 1) as f64 / 6.0);
    let e = 0.002;
    // 짧은 가게는 문이 있는 쪽만 쓴다
    let u0 = u + 0.5 * (1.0 - (l / 8.6).min(1.0)).min(0.6) + e;
    let p = |f: f64, y: f64, uv: [f64; 2]| P {
        p: at(f, y, 0.05),
        n: [n[0], 0.0, n[1]],
        uv,
        ..P::default()
    };
    let top = y + 3.2;
    glass.quad([
        p(0.0, y, [u0, v + e]),
        p(1.0, y, [u + 0.5 - e, v + e]),
        p(1.0, top, [u + 0.5 - e, v + 1.0 / 6.0 - e]),
        p(0.0, top, [u0, v + 1.0 / 6.0 - e]),
    ]);
    let Some(c) = look(t).2 else {
        return;
    };
    let stripes = (l / 0.55).round().max(2.0) as usize;
    let (y0, y1, out) = (y + 2.72, y + 3.24, 1.25);
    for k in 0..stripes {
        let (f0, f1) = (k as f64 / stripes as f64, (k + 1) as f64 / stripes as f64);
        let c = if k % 2 == 0 { hex(c) } else { hex("#efe9dc") };
        cloth.face(
            [
                at(f0, y0, out),
                at(f1, y0, out),
                at(f1, y1, 0.02),
                at(f0, y1, 0.02),
            ],
            c,
        );
        let under = c.map(|v| v * 0.55);
        cloth.face(
            [
                at(f1, y0, out),
                at(f0, y0, out),
                at(f0, y1, 0.02),
                at(f1, y1, 0.02),
            ],
            under,
        );
        let low = y0 - 0.24;
        cloth.face(
            [
                at(f0, low, out),
                at(f1, low, out),
                at(f1, y0, out),
                at(f0, y0, out),
            ],
            c,
        );
        cloth.face(
            [
                at(f1, low, out),
                at(f0, low, out),
                at(f0, y0, out),
                at(f1, y0, out),
            ],
            under,
        );
    }
}

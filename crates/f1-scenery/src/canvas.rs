//! The canvas textures of `tex.js`, `scenery.js` and `offscene.js`, drawn with
//! `f1_gen::paint`. Rows are stored bottom-up (see [`Texture`]). Text uses the
//! original's Pretendard and Saira.

use f1_core::jsmath::{self, Lcg};
use f1_core::people::TEAMS;
use f1_core::track::hash;
use f1_gen::paint::{Canvas, Color, LinearGradient, TextAlign, TextBaseline};

use crate::types::Texture;

/// Fictional sponsors: latin name, background, foreground, icon, Korean name.
pub const BRANDS: [(&str, &str, &str, &str, Option<&str>); 10] = [
    ("MIRINAE", "#0f3f9e", "#ffffff", "star", None),
    ("DALBIT", "#ffd21f", "#b3141a", "moon", Some("달빛라면")),
    ("BARAM AIR", "#ffffff", "#0a6f86", "wing", None),
    ("NAMU BANK", "#0d6b3c", "#ffffff", "leaf", None),
    ("BEONGAE", "#101214", "#f4e12e", "bolt", None),
    ("GUREUM", "#e9eef3", "#1f3354", "cloud", None),
    ("BYEOLBIT", "#c3201b", "#ffffff", "tyre", Some("별빛타이어")),
    ("TOKKI EXPRESS", "#f7f4ef", "#d6336c", "rabbit", None),
    ("HANUL ENERGY", "#0a8a8f", "#ffffff", "sun", None),
    ("DOTORI", "#5a3420", "#f3e3c3", "acorn", Some("도토리커피")),
];
pub const NB: usize = BRANDS.len();

pub(crate) fn finish(name: &'static str, c: Canvas, repeat: bool, anisotropy: u32) -> Texture {
    let img = c.into_image();
    let row = img.width as usize * 4;
    let rgba = img
        .rgba
        .chunks_exact(row)
        .rev()
        .flatten()
        .copied()
        .collect();
    Texture {
        name,
        width: img.width,
        height: img.height,
        rgba,
        srgb: true,
        repeat,
        mipmaps: true,
        anisotropy,
        canvas: true,
    }
}

fn text_style(g: &mut Canvas, weight: u16, px: f64, align: TextAlign) {
    g.font(weight, px, false);
    g.text_align(align);
    g.text_baseline(TextBaseline::Middle);
}

#[allow(clippy::too_many_arguments)]
fn ellipse(g: &mut Canvas, x: f64, y: f64, rx: f64, ry: f64, a0: f64, a1: f64) {
    g.save();
    g.translate(x, y);
    g.scale(rx, ry);
    g.arc(0.0, 0.0, 1.0, a0, a1);
    g.restore();
}

fn icon(g: &mut Canvas, kind: &str, x: f64, y: f64, r: f64, c: &str, bg: &str) {
    g.save();
    g.translate(x, y);
    g.fill_style(c);
    g.stroke_style(c);
    g.line_width(r * 0.22);
    g.round_caps();
    g.round_joins();
    let poly = |g: &mut Canvas, p: &[[f64; 2]]| {
        g.begin_path();
        for (i, q) in p.iter().enumerate() {
            if i == 0 {
                g.move_to(q[0] * r, q[1] * r);
            } else {
                g.line_to(q[0] * r, q[1] * r);
            }
        }
        g.close_path();
        g.fill();
    };
    let dot = |g: &mut Canvas, a: f64, b: f64, q: f64| {
        g.begin_path();
        g.arc(a * r, b * r, q * r, 0.0, 7.0);
        g.fill();
    };
    match kind {
        "star" => {
            #[rustfmt::skip]
            poly(g, &[[0.0, -1.0], [0.22, -0.22], [1.0, 0.0], [0.22, 0.22], [0.0, 1.0], [-0.22, 0.22], [-1.0, 0.0], [-0.22, -0.22]]);
            dot(g, 0.72, -0.7, 0.14);
            dot(g, -0.7, 0.68, 0.1);
        }
        "moon" => {
            dot(g, 0.0, 0.0, 0.95);
            g.fill_style(bg);
            dot(g, 0.38, -0.2, 0.78);
        }
        "wing" => {
            for i in 0..3 {
                let i = f64::from(i);
                g.begin_path();
                g.move_to(-r, (0.5 - i * 0.42) * r);
                g.quadratic_curve_to(
                    0.0,
                    (0.4 - i * 0.5) * r,
                    r * (1.0 - i * 0.18),
                    (-0.35 - i * 0.22) * r,
                );
                g.stroke();
            }
        }
        "leaf" => {
            g.begin_path();
            g.move_to(-0.8 * r, 0.85 * r);
            g.quadratic_curve_to(-0.9 * r, -0.8 * r, 0.9 * r, -0.9 * r);
            g.quadratic_curve_to(0.9 * r, 0.8 * r, -0.8 * r, 0.85 * r);
            g.fill();
            g.stroke_style(bg);
            g.line_width(r * 0.12);
            g.begin_path();
            g.move_to(-0.8 * r, 0.85 * r);
            g.line_to(0.45 * r, -0.45 * r);
            g.stroke();
        }
        "bolt" => {
            #[rustfmt::skip]
            poly(g, &[[0.25, -1.0], [-0.62, 0.16], [-0.06, 0.16], [-0.28, 1.0], [0.66, -0.26], [0.08, -0.26]]);
        }
        "cloud" => {
            dot(g, -0.42, 0.15, 0.44);
            dot(g, 0.1, -0.12, 0.58);
            dot(g, 0.58, 0.2, 0.38);
            g.fill_rect(-0.42 * r, 0.15 * r, r, 0.44 * r);
        }
        "tyre" => {
            dot(g, 0.0, 0.0, 1.0);
            g.fill_style(bg);
            dot(g, 0.0, 0.0, 0.58);
            g.fill_style(c);
            dot(g, 0.0, 0.0, 0.26);
        }
        "rabbit" => {
            for (rot, ex, ey) in [(-0.2, -0.25, -0.5), (0.25, 0.2, -0.52)] {
                g.save();
                g.rotate(rot);
                g.begin_path();
                ellipse(g, ex * r, ey * r, 0.17 * r, 0.52 * r, 0.0, 7.0);
                g.fill();
                g.restore();
            }
            dot(g, 0.0, 0.38, 0.58);
        }
        "sun" => {
            dot(g, 0.0, 0.0, 0.5);
            for i in 0..8 {
                let (s, co) = (f64::from(i) * 0.785).sin_cos();
                g.begin_path();
                g.move_to(co * r * 0.72, s * r * 0.72);
                g.line_to(co * r, s * r);
                g.stroke();
            }
        }
        _ => {
            g.begin_path();
            ellipse(g, 0.0, 0.3 * r, 0.52 * r, 0.68 * r, 0.0, 7.0);
            g.fill();
            g.fill_style(bg);
            g.fill_rect(-0.7 * r, -0.22 * r, 1.4 * r, 0.12 * r);
            g.fill_style(c);
            g.begin_path();
            ellipse(g, 0.0, -0.32 * r, 0.74 * r, 0.36 * r, 3.14, 6.29);
            g.fill();
            g.fill_rect(-0.07 * r, -0.95 * r, 0.14 * r, 0.4 * r);
        }
    }
    g.restore();
}

/// `adTexture`: one brand per row, repeating horizontally.
pub fn ads(aniso: u32) -> Texture {
    let (h, w) = (128.0, 2048.0);
    let mut g = Canvas::new(2048, 128 * NB as u32);
    for (j, b) in BRANDS.iter().enumerate() {
        let y = j as f64 * h;
        g.fill_style(b.1);
        g.fill_rect(0.0, y, w, h);
        for p in 0..2 {
            let x = f64::from(p) * w / 2.0;
            let korean = if p == 1 { b.4 } else { None };
            let (t, px) = match korean {
                Some(k) => {
                    g.font(900, 82.0, false);
                    (k, 82.0)
                }
                None => {
                    g.saira(800, 88.0, true);
                    (b.0, 88.0)
                }
            };
            debug_assert!(px > 0.0);
            g.text_baseline(TextBaseline::Middle);
            g.text_align(TextAlign::Left);
            let tw = g.measure_text(t).min(800.0);
            let x0 = x + (w / 2.0 - tw - 116.0) / 2.0;
            icon(&mut g, b.3, x0 + 44.0, y + h / 2.0, 40.0, b.2, b.1);
            g.fill_style(b.2);
            g.fill_text(t, x0 + 112.0, y + h / 2.0 + 5.0, Some(800.0));
            g.fill_style("rgba(0,0,0,.28)");
            g.fill_rect(x, y, 2.0, h);
            g.fill_rect(x + w / 4.0, y, 1.5, h);
        }
        g.fill_gradient(LinearGradient {
            from: [0.0, y],
            to: [0.0, y + h],
            stops: vec![
                (0.0, Color::parse("rgba(255,255,255,.10)")),
                (0.5, Color::parse("rgba(0,0,0,0)")),
                (1.0, Color::parse("rgba(0,0,0,.22)")),
            ],
        });
        g.fill_rect(0.0, y, w, h);
    }
    finish("ads", g, true, aniso)
}

/// `paintTexture`: white paint ads on grass and run-off. The original scuffs
/// them with `Math.random`; here the scuffs are seeded.
pub fn paint() -> Texture {
    let mut g = Canvas::new(2048, 1024);
    let white = "rgba(240,240,238,.9)";
    for (k, j) in [0usize, 2, 6, 8].into_iter().enumerate() {
        let b = BRANDS[j];
        let (x, y) = ((k % 2) as f64 * 1024.0, (k >> 1) as f64 * 512.0);
        g.saira(800, 190.0, true);
        g.text_align(TextAlign::Center);
        g.text_baseline(TextBaseline::Middle);
        g.fill_style(white);
        g.fill_text(b.0, x + 512.0, y + 350.0, Some(960.0));
        icon(&mut g, b.3, x + 512.0, y + 130.0, 96.0, white, "#4a6a2a");
    }
    g.destination_out(true);
    let mut rng = Lcg(20260728);
    for _ in 0..9000 {
        let a = rng.next_f64() * 0.6;
        g.fill_style(&format!("rgba(0,0,0,{a:.4})"));
        let (x, y) = (rng.next_f64() * 2048.0, rng.next_f64() * 1024.0);
        let (w, h) = (2.0 + rng.next_f64() * 7.0, 2.0 + rng.next_f64() * 3.0);
        g.fill_rect(x, y, w, h);
    }
    finish("paint", g, false, 16)
}

/// `leafTexture`: alpha cards of needles or leaves.
pub fn leaves(name: &'static str, conifer: bool) -> Texture {
    const W: u32 = 512;
    let mut g = Canvas::new(W, W);
    let mut rng = Lcg(999 + 7);
    let mut r = move || rng.next_f64();
    g.round_caps();
    if conifer {
        for b in 0..7 {
            let y0 = 40.0 + f64::from(b) * 70.0;
            let bend = 10.0 + r() * 22.0;
            g.stroke_style("rgb(62,50,38)");
            g.line_width(5.0);
            g.begin_path();
            g.move_to(8.0, y0);
            g.quadratic_curve_to(250.0, y0 - 14.0, 500.0, y0 + bend);
            g.stroke();
            for _ in 0..620 {
                let t = jsmath::pow(r(), 0.85);
                let x = 10.0 + t * 490.0;
                let y = y0 - 14.0 * jsmath::sin(t * 3.0) + t * bend;
                let l = (1.0 - t * 0.62) * (26.0 + r() * 24.0);
                let sg = if r() < 0.5 { -1.0 } else { 1.0 };
                let a = sg * (0.45 + r() * 0.6);
                let v = 34.0 + r() * r() * 88.0 + if sg < 0.0 { 12.0 } else { 0.0 };
                let y2 = r() * 14.0;
                g.stroke_style(&format!(
                    "rgb({},{},{})",
                    (v * 0.62 + y2 * 0.3) as i64,
                    (v * 0.93) as i64,
                    (v * 0.64) as i64
                ));
                g.line_width(1.5 + r() * 1.8);
                g.begin_path();
                g.move_to(x, y);
                g.line_to(x + a.cos() * l, y + a.sin() * l);
                g.stroke();
            }
        }
    } else {
        let k: Vec<[f64; 4]> = (0..15)
            .map(|_| {
                let a = r() * 6.28;
                let q = r().sqrt() * 158.0;
                let size = 46.0 + r() * 44.0;
                [256.0 + a.cos() * q, 256.0 + a.sin() * q, size, r()]
            })
            .collect();
        g.stroke_style("rgb(58,48,38)");
        for c in &k {
            let (x, y) = (c[0], c[1]);
            g.line_width(3.0 + r() * 3.0);
            g.begin_path();
            g.move_to(256.0, 290.0);
            g.quadratic_curve_to(256.0 + (x - 256.0) * 0.4, 300.0 + (y - 290.0) * 0.3, x, y);
            g.stroke();
        }
        const N: usize = 2900;
        for i in 0..N {
            let c = k[i % k.len()];
            let a = r() * 6.28;
            let q = jsmath::pow(r(), 0.6) * c[2];
            let x = c[0] + a.cos() * q * 1.12;
            let y = c[1] + a.sin() * q;
            let dp = i as f64 / N as f64;
            let v = 34.0 + dp * 84.0 + r() * 36.0 + (c[3] - 0.5) * 22.0 - a.sin() * q * 0.22;
            let w2 = r();
            let l = 6.0 + r() * 7.0;
            g.fill_style(&format!(
                "rgb({},{},{})",
                (v * (0.62 + 0.18 * w2)) as i64,
                (v * 0.93) as i64,
                (v * (0.36 + 0.14 * w2)) as i64
            ));
            g.save();
            g.translate(x, y);
            g.rotate(r() * 6.28);
            g.begin_path();
            g.move_to(-l, 0.0);
            g.quadratic_curve_to(-l * 0.1, -l * 0.72, l, 0.0);
            g.quadratic_curve_to(-l * 0.1, l * 0.72, -l, 0.0);
            g.fill();
            g.restore();
        }
    }
    finish(name, g, false, 4)
}

/// Chain-link catch fence.
pub fn fence() -> Texture {
    let mut g = Canvas::new(128, 128);
    g.stroke_style("rgba(150,156,160,1)");
    g.line_width(3.0);
    let mut i = -128.0;
    while i < 256.0 {
        for (a, b) in [(i, i + 128.0), (i + 128.0, i)] {
            g.begin_path();
            g.move_to(a, 0.0);
            g.line_to(b, 128.0);
            g.stroke();
        }
        i += 32.0;
    }
    finish("fence", g, true, 16)
}

/// Stacked tyre barrier face.
pub fn tyres() -> Texture {
    let (w, h) = (256.0, 128.0);
    let mut g = Canvas::new(256, 128);
    g.fill_style("#0c0c0d");
    g.fill_rect(0.0, 0.0, w, h);
    for x in 0..4 {
        for y in 0..4 {
            let (x, y) = (f64::from(x) * 64.0 + 3.0, f64::from(y) * 32.0);
            g.fill_style("#1d1e20");
            g.fill_rect(x, y + 3.0, 58.0, 26.0);
            g.fill_style("#28292c");
            g.fill_rect(x, y + 5.0, 58.0, 4.0);
            g.fill_style("#060606");
            g.fill_rect(x, y + 20.0, 58.0, 7.0);
        }
    }
    g.fill_style("#e9e9e6");
    g.fill_rect(0.0, 36.0, w / 2.0, 26.0);
    g.fill_style("#c41c1c");
    g.fill_rect(w / 2.0, 36.0, w / 2.0, 26.0);
    finish("tyres", g, true, 8)
}

/// Team name boards above the garages.
pub fn team_signs() -> Texture {
    let w = 1024.0;
    let mut g = Canvas::new(1024, 1408);
    for (k, t) in TEAMS.iter().enumerate() {
        let y = k as f64 * 128.0;
        g.fill_style(t.c[0]);
        g.fill_rect(0.0, y, w, 128.0);
        g.fill_style(t.c[1]);
        g.fill_rect(0.0, y + 112.0, w, 16.0);
        let c = Color::hex(t.c[0]).linear();
        let light = f64::from(c[0]) * 0.3 + f64::from(c[1]) * 0.59 + f64::from(c[2]) * 0.11 > 0.25;
        g.fill_style(if light { "#141517" } else { "#ffffff" });
        text_style(&mut g, 800, 82.0, TextAlign::Center);
        g.fill_text(t.name, w / 2.0, y + 60.0, None);
    }
    finish("teams", g, false, 8)
}

/// Circuit name banner on the start gantry.
pub fn banner(name: &str) -> Texture {
    let (w, h) = (1024.0, 96.0);
    let mut g = Canvas::new(1024, 96);
    g.fill_style("#16181b");
    g.fill_rect(0.0, 0.0, w, h);
    g.fill_style("#fff");
    text_style(&mut g, 800, 58.0, TextAlign::Center);
    g.fill_text(name, w / 2.0, h / 2.0 + 3.0, None);
    for x in 0..12 {
        for y in 0..4 {
            g.fill_style(if (x + y) % 2 == 1 { "#fff" } else { "#16181b" });
            let (x, y) = (f64::from(x) * 12.0, f64::from(y) * 24.0);
            g.fill_rect(x, y, 12.0, 24.0);
            g.fill_rect(w - 144.0 + x, y, 12.0, 24.0);
        }
    }
    finish("banner", g, false, 8)
}

/// Guide signs of the city's elevated road and underpass, a row each.
pub fn road_signs() -> Texture {
    const UP: Option<f64> = Some(0.0);
    let mut g = Canvas::new(1024, 1024);
    for (k, (title, sub, arrow)) in [
        ("해안 고가도로", "해온항 · 해안로", UP),
        ("해안 고가도로", "북부대로 · 시청", UP),
        ("시청 지하차도", "높이 제한 4.5 m", None),
        ("해안로 출구", "해온항 800 m", Some(0.7)),
    ]
    .into_iter()
    .enumerate()
    {
        let y = k as f64 * 256.0;
        g.fill_style("#eef1ee");
        g.fill_rect(0.0, y, 1024.0, 256.0);
        g.fill_style(if arrow.is_some() {
            "#0f6a43"
        } else {
            "#17427c"
        });
        g.fill_rect(9.0, y + 9.0, 1006.0, 238.0);
        g.fill_style("#fff");
        let x = if arrow.is_some() { 440.0 } else { 512.0 };
        text_style(&mut g, 800, 104.0, TextAlign::Center);
        g.fill_text(title, x, y + 92.0, None);
        text_style(&mut g, 700, 62.0, TextAlign::Center);
        g.fill_text(sub, x, y + 192.0, None);
        let Some(turn) = arrow else { continue };
        g.save();
        g.translate(910.0, y + 128.0);
        g.rotate(turn);
        g.begin_path();
        g.move_to(0.0, -88.0);
        for [x, y] in [
            [54.0, -26.0],
            [18.0, -26.0],
            [18.0, 88.0],
            [-18.0, 88.0],
            [-18.0, -26.0],
            [-54.0, -26.0],
        ] {
            g.line_to(x, y);
        }
        g.close_path();
        g.fill();
        g.restore();
    }
    finish("roadsigns", g, false, 8)
}

/// The 50 / 100 / 150 m braking boards.
pub fn brake_boards() -> Texture {
    let h = 192.0;
    let mut g = Canvas::new(384, 192);
    for (k, t) in ["50", "100", "150"].into_iter().enumerate() {
        let x = k as f64 * 128.0;
        g.fill_style("#f4f4f2");
        g.fill_rect(x, 0.0, 128.0, h);
        g.fill_style("#111");
        text_style(&mut g, 900, 74.0, TextAlign::Center);
        g.fill_text(t, x + 64.0, h / 2.0, None);
        g.stroke_style("#c4181a");
        g.line_width(8.0);
        g.stroke_rect(x + 4.0, 4.0, 120.0, h - 8.0);
    }
    finish("boards", g, false, 8)
}

/// One leaderboard row.
pub struct BoardRow<'a> {
    pub name: &'a str,
    pub car: &'a str,
    pub ms: f64,
    pub me: bool,
}

/// `setBoard`: the 1024 x 640 trackside screen. Redraw it when records change.
pub fn leaderboard(circuit: &str, rows: &[BoardRow<'_>]) -> Texture {
    let (w, h) = (1024.0, 640.0);
    let time = |ms: f64| {
        let s = ms / 1000.0;
        let m = (s / 60.0).floor();
        let rest = jsmath::to_fixed(s - m * 60.0, 3);
        if m > 0.0 {
            format!("{m}:{rest:0>6}")
        } else {
            format!("{rest:0>5}")
        }
    };
    let mut g = Canvas::new(1024, 640);
    g.fill_style("#080a0d");
    g.fill_rect(0.0, 0.0, w, h);
    g.fill_style("#c8231b");
    g.fill_rect(0.0, 0.0, w, 86.0);
    g.fill_style("#fff");
    text_style(&mut g, 800, 46.0, TextAlign::Left);
    g.fill_text("리더보드", 34.0, 46.0, None);
    text_style(&mut g, 700, 34.0, TextAlign::Right);
    g.fill_text(circuit, w - 34.0, 46.0, Some(600.0));
    if rows.is_empty() {
        text_style(&mut g, 700, 44.0, TextAlign::Center);
        g.fill_style("#aeb6bc");
        g.fill_text(
            "첫 기록의 주인공이 되어 보세요",
            w / 2.0,
            h / 2.0 + 30.0,
            None,
        );
    }
    for (i, r) in rows.iter().take(8).enumerate() {
        let y = 122.0 + i as f64 * 66.0;
        if r.me || i % 2 == 1 {
            g.fill_style(if r.me { "#23405f" } else { "#10141a" });
            g.fill_rect(16.0, y - 31.0, w - 32.0, 62.0);
        }
        text_style(&mut g, 800, 40.0, TextAlign::Center);
        g.fill_style(
            ["#ffcf3a", "#d5dbe0", "#d99355"]
                .get(i)
                .copied()
                .unwrap_or("#8b949b"),
        );
        g.fill_text(&(i + 1).to_string(), 58.0, y, None);
        text_style(&mut g, 700, 38.0, TextAlign::Left);
        g.fill_style("#fff");
        g.fill_text(r.name, 104.0, y, Some(300.0));
        g.fill_style("#9fb0bd");
        g.font(600, 28.0, false);
        g.fill_text(r.car, 424.0, y, Some(300.0));
        text_style(&mut g, 800, 42.0, TextAlign::Right);
        g.fill_style("#ffe27a");
        g.fill_text(&time(r.ms), w - 34.0, y, None);
    }
    finish("leaderboard", g, false, 8)
}

/// Window grid of the distant city blocks.
pub fn windows() -> Texture {
    let (w, h) = (256.0, 512.0);
    let mut g = Canvas::new(256, 512);
    g.fill_style("#cfcac0");
    g.fill_rect(0.0, 0.0, w, h);
    for y in 0..32 {
        for x in 0..12 {
            let v = 40.0 + hash(f64::from(x * 3 + y * 17)) * 70.0;
            g.fill_style(&format!("rgb({},{},{})", v * 0.8, v * 0.95, v * 1.1));
            g.fill_rect(
                f64::from(x) * 21.3 + 4.0,
                f64::from(y) * 16.0 + 4.0,
                13.0,
                9.0,
            );
        }
    }
    finish("windows", g, true, 8)
}

/// Stacked log fence (off-road).
pub fn logs() -> Texture {
    let (w, h) = (256.0, 256.0);
    let mut g = Canvas::new(256, 256);
    for k in 0..3 {
        let y = f64::from(k) * h / 3.0;
        g.fill_gradient(LinearGradient {
            from: [0.0, y],
            to: [0.0, y + h / 3.0],
            stops: vec![
                (0.0, Color::hex("#2a1a0e")),
                (0.35, Color::hex("#7a5534")),
                (0.6, Color::hex("#6a472a")),
                (1.0, Color::hex("#1e120a")),
            ],
        });
        g.fill_rect(0.0, y, w, h / 3.0);
        for i in 0..60 {
            let (fi, fk) = (f64::from(i), f64::from(k));
            let a = 0.12 + hash(f64::from(i + k * 70)) * 0.22;
            let c = if i % 2 == 1 { "25,15,8" } else { "150,112,74" };
            g.fill_style(&format!("rgba({c},{a:.4})"));
            g.fill_rect(
                hash(fi * 3.1 + fk) * w,
                y + hash(fi * 7.7 + fk) * h / 3.0,
                20.0 + hash(fi) * 70.0,
                1.4,
            );
        }
    }
    finish("logs", g, true, 8)
}

/// Red and white course tape.
pub fn tape() -> Texture {
    let mut g = Canvas::new(128, 16);
    g.fill_style("#f3f3ef");
    g.fill_rect(0.0, 0.0, 128.0, 16.0);
    g.fill_style("#d32a20");
    g.fill_rect(0.0, 0.0, 64.0, 16.0);
    finish("tape", g, true, 8)
}

/// Banner along the off-road pit hay bales.
pub fn offroad_banner() -> Texture {
    let (w, h) = (1024.0, 96.0);
    let mut g = Canvas::new(1024, 96);
    g.fill_style("#efeeea");
    g.fill_rect(0.0, 0.0, w, h);
    let cols = ["#c8231b", "#1b2733", "#d99a1c", "#2c6b4a"];
    let words = ["오프로드", "더트 레이스", "흙먼지", "한 바퀴 더"];
    for k in 0..4 {
        let x = k as f64 * 256.0;
        g.fill_style(cols[k]);
        g.fill_rect(x, 0.0, 256.0, h);
        g.fill_style("#fff");
        text_style(&mut g, 800, 52.0, TextAlign::Center);
        g.fill_text(words[k], x + 128.0, h / 2.0 + 3.0, None);
    }
    finish("offbanner", g, true, 8)
}

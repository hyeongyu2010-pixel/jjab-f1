//! A CPU stand-in for the parts of the 2D canvas API the original uses to draw
//! its texture atlases, on top of `tiny-skia`.
//!
//! Text is set in the original's fonts from `f1-fonts`: Pretendard
//! ([`Canvas::font`]) and Saira with Pretendard behind it ([`Canvas::saira`]),
//! both as variable fonts at the requested weight.

use std::f64::consts::PI;

use tiny_skia as sk;
use ttf_parser::{Face, OutlineBuilder, Tag};

use f1_fonts::{PRETENDARD, SAIRA, SAIRA_ITALIC};

/// An RGBA8 texture, top row first, not premultiplied.
///
/// Canvas textures are uploaded by three.js with `flipY`, so a shader that
/// follows the original's UVs samples these at `(u, 1 - v)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Colour data (decode sRGB when sampling) rather than a data mask.
    pub srgb: bool,
}

impl Image {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    pub fn to_png(&self) -> Vec<u8> {
        let size = sk::IntSize::from_wh(self.width, self.height).expect("non-empty image");
        let mut data = self.rgba.clone();
        for p in data.chunks_exact_mut(4) {
            let c = sk::ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply();
            p.copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        sk::Pixmap::from_vec(data, size)
            .expect("matching size")
            .encode_png()
            .expect("png encoding")
    }
}

/// An sRGB colour with straight alpha, components in 0..=1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    /// Parse `#rgb`, `#rrggbb`, `rgb(..)` or `rgba(..)`; anything else is black.
    pub fn parse(s: &str) -> Color {
        let mut c = Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let s = s.trim();
        if let Some(h) = s.strip_prefix('#') {
            let v = u32::from_str_radix(h, 16).unwrap_or(0);
            let (r, g, b) = if h.len() == 3 {
                ((v >> 8 & 15) * 17, (v >> 4 & 15) * 17, (v & 15) * 17)
            } else {
                (v >> 16 & 255, v >> 8 & 255, v & 255)
            };
            c.r = r as f32 / 255.0;
            c.g = g as f32 / 255.0;
            c.b = b as f32 / 255.0;
        } else if let Some(body) = s.split_once('(').map(|x| x.1.trim_end_matches(')')) {
            let v: Vec<f32> = body
                .split(',')
                .map(|x| x.trim().parse().unwrap_or(0.0))
                .collect();
            if v.len() >= 3 {
                c.r = v[0] / 255.0;
                c.g = v[1] / 255.0;
                c.b = v[2] / 255.0;
                c.a = v.get(3).copied().unwrap_or(1.0);
            }
        }
        c
    }

    /// Same as [`Color::parse`]; reads like `new THREE.Color(hex)`.
    pub fn hex(s: &str) -> Color {
        Color::parse(s)
    }

    /// Linear RGB, as three.js stores a `Color`.
    pub fn linear(self) -> [f32; 3] {
        let f = |c: f32| {
            if c < 0.04045 {
                c * 0.077_399_38
            } else {
                (c * 0.947_867_3 + 0.052_132_7).powf(2.4)
            }
        };
        [f(self.r), f(self.g), f(self.b)]
    }

    fn sk(self, alpha: f32) -> sk::Color {
        let c = |v: f32| v.clamp(0.0, 1.0);
        sk::Color::from_rgba(c(self.r), c(self.g), c(self.b), c(self.a * alpha))
            .expect("clamped colour")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextBaseline {
    Alphabetic,
    Middle,
    Top,
}

/// A linear gradient in user space.
#[derive(Clone, Debug)]
pub struct LinearGradient {
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub stops: Vec<(f32, Color)>,
}

#[derive(Clone, Debug)]
enum Style {
    Solid(Color),
    Gradient(LinearGradient),
}

/// Affine transform `[a, b, c, d, e, f]` as in the canvas API.
type Matrix = [f64; 6];

fn apply(m: &Matrix, x: f64, y: f64) -> (f32, f32) {
    (
        (m[0] * x + m[2] * y + m[4]) as f32,
        (m[1] * x + m[3] * y + m[5]) as f32,
    )
}

fn sk_transform(m: &Matrix) -> sk::Transform {
    sk::Transform::from_row(
        m[0] as f32,
        m[1] as f32,
        m[2] as f32,
        m[3] as f32,
        m[4] as f32,
        m[5] as f32,
    )
}

#[derive(Clone)]
struct State {
    m: Matrix,
    fill: Style,
    stroke: Style,
    line_width: f64,
    round_join: bool,
    round_cap: bool,
    alpha: f32,
    cut: bool,
    weight: u16,
    px: f64,
    italic: bool,
    saira: bool,
    align: TextAlign,
    baseline: TextBaseline,
    clip: Option<sk::Mask>,
}

/// The drawing surface.
pub struct Canvas {
    pix: sk::Pixmap,
    path: sk::PathBuilder,
    state: State,
    stack: Vec<State>,
    faces: [Face<'static>; 3],
}

struct Glyph<'a> {
    path: &'a mut sk::PathBuilder,
    m: &'a Matrix,
    origin: (f64, f64),
    scale: (f64, f64),
    skew: f64,
}

impl Glyph<'_> {
    fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        let ux = (f64::from(x) + f64::from(y) * self.skew) * self.scale.0;
        apply(
            self.m,
            self.origin.0 + ux,
            self.origin.1 - f64::from(y) * self.scale.1,
        )
    }
}

impl OutlineBuilder for Glyph<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.path.move_to(p.0, p.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.path.line_to(p.0, p.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, p) = (self.pt(x1, y1), self.pt(x, y));
        self.path.quad_to(a.0, a.1, p.0, p.1);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, p) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        self.path.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Canvas {
        let black = Style::Solid(Color::parse("#000"));
        Canvas {
            pix: sk::Pixmap::new(width, height).expect("non-empty canvas"),
            path: sk::PathBuilder::new(),
            state: State {
                m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                fill: black.clone(),
                stroke: black,
                line_width: 1.0,
                round_join: false,
                round_cap: false,
                alpha: 1.0,
                cut: false,
                weight: 400,
                px: 10.0,
                italic: false,
                saira: false,
                align: TextAlign::Left,
                baseline: TextBaseline::Alphabetic,
                clip: None,
            },
            stack: Vec::new(),
            faces: [PRETENDARD, SAIRA, SAIRA_ITALIC]
                .map(|d| Face::parse(d, 0).expect("bundled font")),
        }
    }

    pub fn save(&mut self) {
        self.stack.push(self.state.clone());
    }
    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.state = s;
        }
    }

    pub fn set_transform(&mut self, m: [f64; 6]) {
        self.state.m = m;
    }
    pub fn transform(&mut self, t: [f64; 6]) {
        let m = self.state.m;
        self.state.m = [
            m[0] * t[0] + m[2] * t[1],
            m[1] * t[0] + m[3] * t[1],
            m[0] * t[2] + m[2] * t[3],
            m[1] * t[2] + m[3] * t[3],
            m[0] * t[4] + m[2] * t[5] + m[4],
            m[1] * t[4] + m[3] * t[5] + m[5],
        ];
    }
    pub fn translate(&mut self, x: f64, y: f64) {
        self.transform([1.0, 0.0, 0.0, 1.0, x, y]);
    }
    pub fn scale(&mut self, x: f64, y: f64) {
        self.transform([x, 0.0, 0.0, y, 0.0, 0.0]);
    }
    pub fn rotate(&mut self, a: f64) {
        let (s, c) = a.sin_cos();
        self.transform([c, s, -s, c, 0.0, 0.0]);
    }

    pub fn fill_style(&mut self, c: &str) {
        self.state.fill = Style::Solid(Color::parse(c));
    }
    pub fn stroke_style(&mut self, c: &str) {
        self.state.stroke = Style::Solid(Color::parse(c));
    }
    pub fn fill_gradient(&mut self, g: LinearGradient) {
        self.state.fill = Style::Gradient(g);
    }
    pub fn stroke_gradient(&mut self, g: LinearGradient) {
        self.state.stroke = Style::Gradient(g);
    }
    pub fn line_width(&mut self, w: f64) {
        self.state.line_width = w;
    }
    pub fn round_joins(&mut self) {
        self.state.round_join = true;
    }
    pub fn round_caps(&mut self) {
        self.state.round_cap = true;
    }
    pub fn global_alpha(&mut self, a: f32) {
        self.state.alpha = a;
    }
    /// `globalCompositeOperation`: `true` for `destination-out`.
    pub fn destination_out(&mut self, on: bool) {
        self.state.cut = on;
    }
    pub fn font(&mut self, weight: u16, px: f64, italic: bool) {
        self.state.weight = weight;
        self.state.px = px;
        self.state.italic = italic;
        self.state.saira = false;
    }
    /// Like [`Self::font`] for a CSS family list that starts with Saira.
    pub fn saira(&mut self, weight: u16, px: f64, italic: bool) {
        self.font(weight, px, italic);
        self.state.saira = true;
    }

    /// Pretendard and the Saira face in use, at the current weight.
    fn weighted(&self) -> [Face<'static>; 2] {
        let st = &self.state;
        let saira = if st.italic { 2 } else { 1 };
        [0, saira].map(|i| {
            let mut f = self.faces[i].clone();
            f.set_variation(Tag::from_bytes(b"wght"), f32::from(st.weight));
            f
        })
    }

    /// The face that draws `c`, and whether its slant has to be faked.
    fn pick<'a>(&self, faces: &'a [Face<'static>; 2], c: char) -> (&'a Face<'static>, bool) {
        match faces[1].glyph_index(c) {
            Some(_) if self.state.saira => (&faces[1], false),
            _ => (&faces[0], self.state.italic),
        }
    }
    pub fn text_align(&mut self, a: TextAlign) {
        self.state.align = a;
    }
    pub fn text_baseline(&mut self, b: TextBaseline) {
        self.state.baseline = b;
    }

    pub fn begin_path(&mut self) {
        self.path = sk::PathBuilder::new();
    }
    pub fn move_to(&mut self, x: f64, y: f64) {
        let p = apply(&self.state.m, x, y);
        self.path.move_to(p.0, p.1);
    }
    pub fn line_to(&mut self, x: f64, y: f64) {
        let p = apply(&self.state.m, x, y);
        if self.path.is_empty() {
            self.path.move_to(p.0, p.1);
        } else {
            self.path.line_to(p.0, p.1);
        }
    }
    pub fn quadratic_curve_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) {
        if self.path.is_empty() {
            self.move_to(cx, cy);
        }
        let (c, p) = (apply(&self.state.m, cx, cy), apply(&self.state.m, x, y));
        self.path.quad_to(c.0, c.1, p.0, p.1);
    }
    pub fn bezier_curve_to(&mut self, ax: f64, ay: f64, bx: f64, by: f64, x: f64, y: f64) {
        if self.path.is_empty() {
            self.move_to(ax, ay);
        }
        let m = &self.state.m;
        let (a, b, p) = (apply(m, ax, ay), apply(m, bx, by), apply(m, x, y));
        self.path.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1);
    }
    pub fn close_path(&mut self) {
        self.path.close();
    }
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close_path();
    }
    pub fn round_rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        self.move_to(x + r, y);
        self.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
        self.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
        self.arc(x + r, y + h - r, r, PI / 2.0, PI);
        self.arc(x + r, y + r, r, PI, PI * 1.5);
        self.close_path();
    }
    /// A clockwise (canvas default) circular arc.
    pub fn arc(&mut self, x: f64, y: f64, r: f64, a0: f64, a1: f64) {
        let sweep = if a1 - a0 >= 2.0 * PI {
            2.0 * PI
        } else {
            (a1 - a0).rem_euclid(2.0 * PI)
        };
        let n = (sweep / (PI / 2.0)).ceil().max(1.0) as usize;
        let d = sweep / n as f64;
        let k = 4.0 / 3.0 * (d / 4.0).tan() * r;
        self.line_to(x + r * a0.cos(), y + r * a0.sin());
        for i in 0..n {
            let (s0, c0) = (a0 + d * i as f64).sin_cos();
            let (s1, c1) = (a0 + d * (i + 1) as f64).sin_cos();
            self.bezier_curve_to(
                x + r * c0 - k * s0,
                y + r * s0 + k * c0,
                x + r * c1 + k * s1,
                y + r * s1 - k * c1,
                x + r * c1,
                y + r * s1,
            );
        }
    }

    fn paint(
        style: &Style,
        state: &State,
        gradient_transform: sk::Transform,
    ) -> sk::Paint<'static> {
        let mut p = sk::Paint {
            anti_alias: true,
            ..sk::Paint::default()
        };
        if state.cut {
            p.blend_mode = sk::BlendMode::DestinationOut;
        }
        match style {
            Style::Solid(c) => p.set_color(c.sk(state.alpha)),
            Style::Gradient(g) => {
                let stops = g
                    .stops
                    .iter()
                    .map(|&(t, c)| sk::GradientStop::new(t, c.sk(state.alpha)))
                    .collect();
                if let Some(shader) = sk::LinearGradient::new(
                    sk::Point::from_xy(g.from[0] as f32, g.from[1] as f32),
                    sk::Point::from_xy(g.to[0] as f32, g.to[1] as f32),
                    stops,
                    sk::SpreadMode::Pad,
                    gradient_transform,
                ) {
                    p.shader = shader;
                }
            }
        }
        p
    }

    fn fill_device(&mut self, path: &sk::Path) {
        let s = &self.state;
        let paint = Self::paint(&s.fill, s, sk_transform(&s.m));
        self.pix.fill_path(
            path,
            &paint,
            sk::FillRule::Winding,
            sk::Transform::identity(),
            s.clip.as_ref(),
        );
    }

    /// Stroke a device-space path with a pen of `width` user units.
    fn stroke_device(&mut self, path: sk::Path, style: &Style, width: f64, round_join: bool) {
        let s = &self.state;
        let t = sk_transform(&s.m);
        let Some(user) = t.invert().and_then(|i| path.transform(i)) else {
            return;
        };
        let paint = Self::paint(style, s, sk::Transform::identity());
        let stroke = sk::Stroke {
            width: width as f32,
            line_join: if round_join {
                sk::LineJoin::Round
            } else {
                sk::LineJoin::Miter
            },
            line_cap: if s.round_cap {
                sk::LineCap::Round
            } else {
                sk::LineCap::Butt
            },
            miter_limit: 10.0,
            dash: None,
        };
        self.pix
            .stroke_path(&user, &paint, &stroke, t, s.clip.as_ref());
    }

    pub fn fill(&mut self) {
        if let Some(p) = self.path.clone().finish() {
            self.fill_device(&p);
        }
    }
    pub fn stroke(&mut self) {
        if let Some(p) = self.path.clone().finish() {
            let style = self.state.stroke.clone();
            self.stroke_device(p, &style, self.state.line_width, self.state.round_join);
        }
    }
    /// Intersect the clip region with the current path.
    pub fn clip(&mut self) {
        let (w, h) = (self.pix.width(), self.pix.height());
        let path = self.path.clone().finish();
        let id = sk::Transform::identity();
        match (&mut self.state.clip, path) {
            (Some(m), Some(p)) => m.intersect_path(&p, sk::FillRule::Winding, true, id),
            (Some(m), None) => m.clear(),
            (slot @ None, p) => {
                let mut m = sk::Mask::new(w, h).expect("non-empty canvas");
                if let Some(p) = p {
                    m.fill_path(&p, sk::FillRule::Winding, true, id);
                }
                *slot = Some(m);
            }
        }
    }

    fn rect_path(&self, x: f64, y: f64, w: f64, h: f64) -> Option<sk::Path> {
        let m = &self.state.m;
        let mut p = sk::PathBuilder::new();
        let a = apply(m, x, y);
        p.move_to(a.0, a.1);
        for (px, py) in [(x + w, y), (x + w, y + h), (x, y + h)] {
            let q = apply(m, px, py);
            p.line_to(q.0, q.1);
        }
        p.close();
        p.finish()
    }
    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if let Some(p) = self.rect_path(x, y, w, h) {
            self.fill_device(&p);
        }
    }
    pub fn stroke_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if let Some(p) = self.rect_path(x, y, w, h) {
            let style = self.state.stroke.clone();
            self.stroke_device(p, &style, self.state.line_width, self.state.round_join);
        }
    }
    pub fn clear_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if let Some(path) = self.rect_path(x, y, w, h) {
            let paint = sk::Paint {
                blend_mode: sk::BlendMode::Clear,
                anti_alias: true,
                ..sk::Paint::default()
            };
            self.pix.fill_path(
                &path,
                &paint,
                sk::FillRule::Winding,
                sk::Transform::identity(),
                self.state.clip.as_ref(),
            );
        }
    }

    fn advance(&self, text: &str) -> f64 {
        let faces = self.weighted();
        text.chars()
            .map(|c| {
                let (face, _) = self.pick(&faces, c);
                let s = self.state.px / f64::from(face.units_per_em());
                let id = face.glyph_index(c).unwrap_or_default();
                f64::from(face.glyph_hor_advance(id).unwrap_or(0)) * s
            })
            .sum()
    }

    /// Width of `text` in user units with the current font.
    pub fn measure_text(&self, text: &str) -> f64 {
        self.advance(text)
    }

    fn text_path(&self, text: &str, x: f64, y: f64, max_width: Option<f64>) -> Option<sk::Path> {
        let st = &self.state;
        let natural = self.advance(text);
        if natural <= 0.0 {
            return None;
        }
        let squeeze = max_width.map_or(1.0, |w| (w / natural).min(1.0));
        let width = natural * squeeze;
        let mut pen = x - match st.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => width / 2.0,
            TextAlign::Right => width,
        };
        let faces = self.weighted();
        let first = &faces[usize::from(st.saira)];
        let asc = f64::from(first.ascender());
        let desc = -f64::from(first.descender());
        let em_asc = st.px * asc / (asc + desc);
        let base = y + match st.baseline {
            TextBaseline::Alphabetic => 0.0,
            TextBaseline::Middle => em_asc - st.px / 2.0,
            TextBaseline::Top => em_asc,
        };
        let mut path = sk::PathBuilder::new();
        for c in text.chars() {
            let (face, slant) = self.pick(&faces, c);
            let s = st.px / f64::from(face.units_per_em());
            let id = face.glyph_index(c).unwrap_or_default();
            let mut g = Glyph {
                path: &mut path,
                m: &st.m,
                origin: (pen, base),
                scale: (s * squeeze, s),
                skew: if slant { 0.2 } else { 0.0 },
            };
            face.outline_glyph(id, &mut g);
            pen += f64::from(face.glyph_hor_advance(id).unwrap_or(0)) * s * squeeze;
        }
        path.finish()
    }

    pub fn fill_text(&mut self, text: &str, x: f64, y: f64, max_width: Option<f64>) {
        let Some(p) = self.text_path(text, x, y, max_width) else {
            return;
        };
        self.fill_device(&p);
    }

    pub fn stroke_text(&mut self, text: &str, x: f64, y: f64, max_width: Option<f64>) {
        if let Some(p) = self.text_path(text, x, y, max_width) {
            let style = self.state.stroke.clone();
            self.stroke_device(p, &style, self.state.line_width, self.state.round_join);
        }
    }

    pub fn into_image(self) -> Image {
        let (width, height) = (self.pix.width(), self.pix.height());
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for p in self.pix.pixels() {
            let c = p.demultiply();
            rgba.extend([c.red(), c.green(), c.blue(), c.alpha()]);
        }
        Image {
            width,
            height,
            rgba,
            srgb: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_clip_and_korean_text() {
        let mut c = Canvas::new(64, 64);
        c.fill_style("#f00");
        c.fill_rect(0.0, 0.0, 32.0, 64.0);
        c.save();
        c.begin_path();
        c.rect(32.0, 0.0, 32.0, 32.0);
        c.clip();
        c.fill_style("rgba(0,0,255,1)");
        c.fill_rect(0.0, 0.0, 64.0, 64.0);
        c.restore();
        c.fill_style("#fff");
        c.font(900, 30.0, false);
        c.text_align(TextAlign::Center);
        c.text_baseline(TextBaseline::Middle);
        c.fill_text("한", 16.0, 48.0, None);
        let img = c.into_image();
        assert_eq!(img.pixel(8, 8), [255, 0, 0, 255]);
        assert_eq!(img.pixel(48, 8), [0, 0, 255, 255]);
        assert_eq!(img.pixel(48, 48), [0, 0, 0, 0]);
        let lit = (32..64)
            .flat_map(|y| (0..32).map(move |x| (x, y)))
            .filter(|&(x, y)| img.pixel(x, y)[1] > 200)
            .count();
        assert!(lit > 40, "glyph not drawn: {lit}");
    }
}

//! Colors of `game.css` and small drawing helpers on the canvas.
use crate::font::{saira_has, Fonts};
use f1_render::{Canvas2d, Color, FontId, LineCap, LineJoin, Paint, PathBuilder, Vec2};

pub const INK: Color = rgb(0x15171a);
pub const MUTE: Color = rgb(0x5b6168);
pub const LINE: Color = rgb(0xdcdfe2);
pub const SOFT: Color = rgb(0xf0f2f3);
pub const RED: Color = rgb(0xcf2318);
pub const REDD: Color = rgb(0xa81a11);
pub const WHITE: Color = Color::WHITE;
pub const ASPH: Color = rgba(22, 24, 27, 0.82);
pub const FIELD: Color = rgb(0xb8bdc3);
pub const PICK: Color = rgb(0xfdf3f2);

pub const fn rgb(v: u32) -> Color {
    Color([
        ((v >> 16) & 255) as f32 / 255.,
        ((v >> 8) & 255) as f32 / 255.,
        (v & 255) as f32 / 255.,
        1.,
    ])
}

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color([r as f32 / 255., g as f32 / 255., b as f32 / 255., a])
}

/// `#rrggbb` or `#rgb`; grey when it is neither.
pub fn css(s: &str) -> Color {
    let h = s.trim_start_matches('#');
    match (h.len(), u32::from_str_radix(h, 16)) {
        (6, Ok(v)) => rgb(v),
        (3, Ok(v)) => rgb(((v >> 8) & 15) * 0x110000 + ((v >> 4) & 15) * 0x1100 + (v & 15) * 0x11),
        _ => rgb(0xcccccc),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn pos(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
    pub fn size(self) -> Vec2 {
        Vec2::new(self.w, self.h)
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn cx(self) -> f32 {
        self.x + self.w / 2.
    }
    pub fn cy(self) -> f32 {
        self.y + self.h / 2.
    }
    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    pub fn inset(self, d: f32) -> Rect {
        rect(self.x + d, self.y + d, self.w - 2. * d, self.h - 2. * d)
    }
    pub fn pad(self, x: f32, y: f32) -> Rect {
        rect(self.x + x, self.y + y, self.w - 2. * x, self.h - 2. * y)
    }
    pub fn intersect(self, o: Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(
            x,
            y,
            (self.right().min(o.right()) - x).max(0.),
            (self.bottom().min(o.bottom()) - y).max(0.),
        )
    }
    /// `n` equal columns with a gap.
    pub fn columns(self, n: usize, gap: f32) -> impl Iterator<Item = Rect> {
        let w = (self.w - gap * (n as f32 - 1.)) / n as f32;
        (0..n).map(move |i| rect(self.x + i as f32 * (w + gap), self.y, w, self.h))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A text style: em size, weight, color, line height in em and shadow.
#[derive(Clone, Copy)]
pub struct Style {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
    pub lh: f32,
    /// Letter spacing in em.
    pub spacing: f32,
    /// `text-shadow: 0 1px 2px` with this alpha.
    pub shadow: f32,
    /// Set in `--num` (Saira) instead of `--kr`.
    pub num: bool,
}

pub const fn style(size: f32, weight: u16, color: Color) -> Style {
    Style {
        size,
        weight,
        color,
        lh: 1.5,
        spacing: 0.,
        shadow: 0.,
        num: false,
    }
}

impl Style {
    pub const fn lh(mut self, lh: f32) -> Style {
        self.lh = lh;
        self
    }
    pub const fn tight(mut self) -> Style {
        self.spacing = -0.02;
        self
    }
    pub const fn num(mut self) -> Style {
        self.num = true;
        self
    }
    pub const fn shadowed(mut self) -> Style {
        self.shadow = 0.45;
        self
    }
    pub fn color(mut self, c: Color) -> Style {
        self.color = c;
        self
    }
    pub fn height(&self) -> f32 {
        self.size * self.lh
    }
}

/// The canvas with the fonts.
pub struct Painter<'a> {
    pub cv: &'a mut Canvas2d,
    pub fonts: Fonts,
}

impl Painter<'_> {
    pub fn fill(&mut self, r: Rect, radius: f32, paint: impl Into<Paint>) {
        if r.w > 0. && r.h > 0. {
            self.cv.round_rect(r.pos(), r.size(), radius, paint);
        }
    }

    /// A border drawn inside the rectangle, as CSS borders are.
    pub fn border(&mut self, r: Rect, radius: f32, width: f32, color: Color) {
        let h = width / 2.;
        self.cv.stroke_rect(
            r.inset(h).pos(),
            r.inset(h).size(),
            (radius - h).max(0.),
            width,
            color,
        );
    }

    /// An approximation of `box-shadow: 0 y blur color`.
    pub fn shadow(&mut self, r: Rect, radius: f32, y: f32, blur: f32, alpha: f32) {
        const N: usize = 6;
        for i in 0..N {
            let d = blur * ((i as f32 + 0.5) / N as f32 - 0.5);
            let s = rect(r.x - d, r.y - d + y, r.w + 2. * d, r.h + 2. * d);
            self.fill(s, radius + d.max(0.), rgba(0, 0, 0, alpha / N as f32 * 1.1));
        }
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, c: Color) {
        self.cv.circle(Vec2::new(x, y), r, c);
    }

    pub fn line(&mut self, pts: &[Vec2], width: f32, color: Color, closed: bool) {
        let mut p = PathBuilder::default();
        for (i, &q) in pts.iter().enumerate() {
            if i == 0 {
                p.move_to(q);
            } else {
                p.line_to(q);
            }
        }
        if closed {
            p.close();
        }
        self.cv
            .stroke_path(&p, width, LineCap::Round, LineJoin::Round, color);
    }

    pub fn polygon(&mut self, pts: &[Vec2], color: Color) {
        let mut p = PathBuilder::default();
        for (i, &q) in pts.iter().enumerate() {
            if i == 0 {
                p.move_to(q);
            } else {
                p.line_to(q);
            }
        }
        p.close();
        self.cv.fill_path(&p, color);
    }

    /// `text` cut into runs that one font draws.
    fn runs<'t>(&self, s: Style, text: &'t str) -> Vec<(FontId, &'t str)> {
        if !s.num {
            return vec![(self.fonts.id(s.weight, false), text)];
        }
        let mut out = Vec::new();
        let mut start = 0;
        let mut current = None;
        for (i, c) in text.char_indices() {
            let num = saira_has(c);
            if let Some(was) = current.filter(|&w| w != num) {
                out.push((self.fonts.id(s.weight, was), &text[start..i]));
                start = i;
            }
            current = Some(num);
        }
        if let Some(num) = current {
            out.push((self.fonts.id(s.weight, num), &text[start..]));
        }
        out
    }

    /// Width of a pad button in a text.
    fn glyph_width(s: Style, n: u8) -> f32 {
        let wide = matches!(n, 4 | 5 | 14 | 15);
        s.size * if wide { 1.75 } else { 1.35 } + 2.
    }

    pub fn measure(&self, s: Style, text: &str) -> f32 {
        if let Some((i, c, n)) = text
            .char_indices()
            .find_map(|(i, c)| crate::pad::code(c).map(|n| (i, c, n)))
        {
            let rest = &text[i + c.len_utf8()..];
            return self.measure(s, &text[..i]) + Self::glyph_width(s, n) + self.measure(s, rest);
        }
        let w: f32 = self
            .runs(s, text)
            .into_iter()
            .map(|(font, t)| self.cv.measure(font, s.size, t))
            .sum();
        w + s.spacing * s.size * text.chars().count() as f32
    }

    /// One pad button, its left edge at `x`.
    fn glyph(&mut self, s: Style, x: f32, base: f32, n: u8) {
        let w = Self::glyph_width(s, n) - 2.;
        let c = Vec2::new(x + 1. + w / 2., base - s.size * 0.36);
        let r = s.size * 0.66;
        let dark = rgb(0x2f353b);
        let font = self.fonts.id(700, false);
        let label = |cv: &mut Canvas2d, text: &str, size: f32, color: Color| {
            let tw = cv.measure(font, size, text);
            let at = Vec2::new(c.x - tw / 2., c.y + size * 0.36);
            cv.text(font, size, at, text, color);
        };
        match n {
            0..=3 => {
                let color = rgb([0x2f9e44, 0xd6332b, 0x1f6fd0, 0xc98f00][usize::from(n)]);
                self.circle(c.x, c.y, r, color);
                label(
                    self.cv,
                    ["A", "B", "X", "Y"][usize::from(n)],
                    s.size * 0.9,
                    WHITE,
                );
            }
            4 | 5 | 14 | 15 => {
                self.fill(
                    rect(c.x - w / 2., c.y - r * 0.85, w, r * 1.7),
                    r * 0.45,
                    dark,
                );
                let text = match n {
                    4 => "LB",
                    5 => "RB",
                    14 => "LT",
                    _ => "RT",
                };
                label(self.cv, text, s.size * 0.78, WHITE);
            }
            6 => {
                self.circle(c.x, c.y, r, dark);
                let d = r * 0.62;
                self.border(
                    rect(c.x - d * 0.75, c.y - d * 0.7, d, d * 0.8),
                    1.,
                    1.2,
                    WHITE,
                );
                self.fill(rect(c.x - d * 0.25, c.y - d * 0.2, d, d * 0.8), 1., dark);
                self.border(
                    rect(c.x - d * 0.25, c.y - d * 0.2, d, d * 0.8),
                    1.,
                    1.2,
                    WHITE,
                );
            }
            7 => {
                self.circle(c.x, c.y, r, dark);
                for k in [-1., 0., 1.] {
                    self.fill(
                        rect(c.x - r * 0.5, c.y + k * r * 0.36 - 0.8, r, 1.6),
                        0.,
                        WHITE,
                    );
                }
            }
            10..=13 => {
                let (long, thick) = (r * 2., r * 0.7);
                self.fill(
                    rect(c.x - long / 2., c.y - thick / 2., long, thick),
                    2.,
                    dark,
                );
                self.fill(
                    rect(c.x - thick / 2., c.y - long / 2., thick, long),
                    2.,
                    dark,
                );
                let arm = [(0., -1.), (0., 1.), (-1., 0.), (1., 0.)][usize::from(n - 10)];
                let lit = Vec2::new(c.x + arm.0 * r * 0.66, c.y + arm.1 * r * 0.66);
                self.fill(
                    rect(lit.x - thick / 2., lit.y - thick / 2., thick, thick),
                    2.,
                    rgb(0xffd23c),
                );
            }
            _ => {
                self.circle(c.x, c.y, r, WHITE);
                self.circle(c.x, c.y, r - 1.5, dark);
                let text = match n {
                    8 => "LS",
                    9 => "RS",
                    16 => "L",
                    _ => "R",
                };
                label(self.cv, text, s.size * 0.72, WHITE);
            }
        }
    }

    fn raw(&mut self, s: Style, x: f32, base: f32, text: &str, color: Color) {
        if let Some((i, c, n)) = text
            .char_indices()
            .find_map(|(i, c)| crate::pad::code(c).map(|n| (i, c, n)))
        {
            let before = &text[..i];
            self.raw(s, x, base, before, color);
            let at = x + self.measure(s, before);
            // A text's shadow has no buttons of its own.
            if color == s.color {
                self.glyph(s, at, base, n);
            }
            let after = at + Self::glyph_width(s, n);
            self.raw(s, after, base, &text[i + c.len_utf8()..], color);
            return;
        }
        let mut pen = x;
        let mut buf = [0; 4];
        for (font, run) in self.runs(s, text) {
            if s.spacing == 0. {
                self.cv.text(font, s.size, Vec2::new(pen, base), run, color);
                pen += self.cv.measure(font, s.size, run);
            } else {
                for c in run.chars() {
                    let t = c.encode_utf8(&mut buf);
                    self.cv.text(font, s.size, Vec2::new(pen, base), t, color);
                    pen += self.cv.measure(font, s.size, t) + s.spacing * s.size;
                }
            }
        }
    }

    /// One line in a line box starting at `top`; `x` is the anchor of `align`.
    /// Returns the width.
    pub fn text(&mut self, s: Style, x: f32, top: f32, align: Align, text: &str) -> f32 {
        let w = self.measure(s, text);
        let x = match align {
            Align::Left => x,
            Align::Center => x - w / 2.,
            Align::Right => x - w,
        };
        let base = top + s.height() / 2. + s.size * 0.36;
        if s.shadow > 0. {
            self.raw(s, x, base + 1., text, rgba(0, 0, 0, s.shadow));
        }
        self.raw(s, x, base, text, s.color);
        w
    }

    /// Text centred in a box.
    pub fn center(&mut self, s: Style, r: Rect, text: &str) {
        self.text(s, r.cx(), r.cy() - s.height() / 2., Align::Center, text);
    }

    /// One line cut with an ellipsis to fit `width`.
    pub fn clipped(&mut self, s: Style, x: f32, top: f32, width: f32, text: &str) {
        if self.measure(s, text) <= width {
            self.text(s, x, top, Align::Left, text);
            return;
        }
        let mut t: String = text.into();
        while !t.is_empty() && self.measure(s, &format!("{t}…")) > width {
            t.pop();
        }
        self.text(s, x, top, Align::Left, &format!("{t}…"));
    }

    pub fn wrap(&self, s: Style, width: f32, text: &str) -> Vec<String> {
        wrap(text, width, |t| self.measure(s, t))
    }

    /// Wrapped text; returns the height used.
    pub fn paragraph(
        &mut self,
        s: Style,
        x: f32,
        top: f32,
        w: f32,
        align: Align,
        text: &str,
    ) -> f32 {
        let lines = self.wrap(s, w, text);
        let ax = match align {
            Align::Left => x,
            Align::Center => x + w / 2.,
            Align::Right => x + w,
        };
        for (i, l) in lines.iter().enumerate() {
            self.text(s, ax, top + i as f32 * s.height(), align, l);
        }
        lines.len() as f32 * s.height()
    }
}

/// Line breaking as a browser does it: at spaces, and anywhere between Hangul
/// syllables; `\n` always breaks.
pub fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let breakable = |c: char| ('\u{ac00}'..='\u{d7a3}').contains(&c);
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        let mut word = String::new();
        let chars: Vec<char> = para.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            word.push(c);
            let end = c == ' '
                || i + 1 == chars.len()
                || breakable(c) && chars[i + 1] != ' ' && !".,)%".contains(chars[i + 1])
                || breakable(chars[i + 1]) && !"(".contains(c);
            if !end {
                continue;
            }
            if !line.is_empty() && measure(&format!("{line}{}", word.trim_end())) > width {
                out.push(line.trim_end().to_string());
                line.clear();
            }
            line.push_str(&word);
            word.clear();
        }
        out.push(line.trim_end().to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_maths() {
        let cols: Vec<_> = rect(10., 0., 100., 5.).columns(3, 5.).collect();
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0].w, 30.);
        assert_eq!(cols[2].right(), 110.);
        let i = rect(0., 0., 10., 10.).intersect(rect(5., 5., 10., 10.));
        assert_eq!(i, rect(5., 5., 5., 5.));
        assert_eq!(css("#fff"), WHITE);
        assert_eq!(css("#cf2318"), RED);
    }

    #[test]
    fn wraps_words_and_hangul() {
        let m = |t: &str| t.chars().count() as f32;
        assert_eq!(wrap("aaa bbb ccc", 7., m), ["aaa bbb", "ccc"]);
        assert_eq!(wrap("가나다라마", 3., m), ["가나다", "라마"]);
        assert_eq!(wrap("a\nb", 9., m), ["a", "b"]);
    }
}

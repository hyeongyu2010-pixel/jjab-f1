//! Fonts: the original's `--kr` (Pretendard) and `--num` (Saira, then
//! Pretendard). The canvas takes static font files, so instances of the
//! variable fonts are built here for the weights the CSS uses.
use f1_fonts::{PRETENDARD, SAIRA};
use f1_render::{Canvas2d, FontId};
use std::sync::OnceLock;

/// The CSS weights in use.
pub const WEIGHTS: [u16; 5] = [400, 500, 600, 700, 800];

#[derive(Clone, Copy, Debug)]
pub struct Fonts {
    kr: [FontId; 5],
    num: [FontId; 5],
}

impl Fonts {
    /// Instance and register every weight. Call once per canvas.
    pub fn load(canvas: &mut Canvas2d) -> Result<Self, String> {
        let mut load = |data: &[u8]| -> Result<[FontId; 5], String> {
            let mut ids = Vec::new();
            for w in WEIGHTS {
                ids.push(canvas.add_font(instance(data, f32::from(w))?)?);
            }
            Ok(std::array::from_fn(|i| ids[i]))
        };
        Ok(Self {
            kr: load(PRETENDARD)?,
            num: load(SAIRA)?,
        })
    }

    /// Pretendard, or Saira when `num` is set.
    pub fn id(&self, weight: u16, num: bool) -> FontId {
        let i = WEIGHTS.iter().position(|w| *w >= weight).unwrap_or(4);
        if num {
            self.num[i]
        } else {
            self.kr[i]
        }
    }
}

/// Whether Saira draws `c`; the rest of a `--num` line falls to Pretendard.
pub fn saira_has(c: char) -> bool {
    static FACE: OnceLock<Option<ttf_parser::Face<'static>>> = OnceLock::new();
    let face = FACE.get_or_init(|| ttf_parser::Face::parse(SAIRA, 0).ok());
    c < '\u{3000}' && face.as_ref().is_some_and(|f| f.glyph_index(c).is_some())
}

fn wanted() -> impl Iterator<Item = char> {
    let ranges = [
        0x20..=0x7e,
        0xa0..=0xff,
        0x2013..=0x2027,
        0x2190..=0x2193,
        0x2212..=0x2212,
        0x25b2..=0x25bf,
        0x3131..=0x318e,
        0xac00..=0xd7a3,
    ];
    ranges.into_iter().flatten().filter_map(char::from_u32)
}

#[derive(Default)]
struct Outline {
    /// Points with their on-curve flag.
    points: Vec<(i16, i16, bool)>,
    ends: Vec<u16>,
    start: usize,
}

impl Outline {
    fn push(&mut self, x: f32, y: f32, on: bool) {
        self.points.push((x.round() as i16, y.round() as i16, on));
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.points.len();
        self.push(x, y, true);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(x, y, true);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.push(x1, y1, false);
        self.push(x, y, true);
    }
    fn curve_to(&mut self, _: f32, _: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.quad_to(x2, y2, x, y);
    }
    fn close(&mut self) {
        if self.points.len() > self.start {
            self.ends.push(self.points.len() as u16 - 1);
        }
    }
}

fn be16(out: &mut Vec<u8>, v: u16) {
    out.extend(v.to_be_bytes());
}
fn be32(out: &mut Vec<u8>, v: u32) {
    out.extend(v.to_be_bytes());
}

/// A static TrueType font (only the tables a rasterizer reads) at one weight.
pub fn instance(data: &[u8], weight: f32) -> Result<Vec<u8>, String> {
    let mut face = ttf_parser::Face::parse(data, 0).map_err(|e| e.to_string())?;
    face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), weight)
        .ok_or("font has no weight axis")?;

    let (mut glyf, mut loca, mut hmtx) = (Vec::new(), vec![0u8; 4], Vec::new());
    let mut map: Vec<(u32, u32)> = Vec::new();
    // Glyph 0 is the empty missing glyph.
    be16(&mut hmtx, 500);
    be16(&mut hmtx, 0);
    be32(&mut loca, 0);
    let mut count = 1u32;
    for c in wanted() {
        let Some(id) = face.glyph_index(c) else {
            continue;
        };
        let mut o = Outline::default();
        let bbox = face.outline_glyph(id, &mut o);
        let advance = face.glyph_hor_advance(id).unwrap_or(0);
        let mut lsb = 0;
        if let (Some(_), false) = (bbox, o.ends.is_empty()) {
            let xs = o.points.iter().map(|p| p.0);
            let ys = o.points.iter().map(|p| p.1);
            lsb = xs.clone().min().unwrap_or(0);
            be16(&mut glyf, o.ends.len() as u16);
            be16(&mut glyf, lsb as u16);
            be16(&mut glyf, ys.clone().min().unwrap_or(0) as u16);
            be16(&mut glyf, xs.max().unwrap_or(0) as u16);
            be16(&mut glyf, ys.max().unwrap_or(0) as u16);
            for &e in &o.ends {
                be16(&mut glyf, e);
            }
            be16(&mut glyf, 0);
            glyf.extend(o.points.iter().map(|p| u8::from(p.2)));
            for axis in 0..2 {
                let mut last = 0i16;
                for p in &o.points {
                    let v = if axis == 0 { p.0 } else { p.1 };
                    be16(&mut glyf, v.wrapping_sub(last) as u16);
                    last = v;
                }
            }
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
        be32(&mut loca, glyf.len() as u32);
        be16(&mut hmtx, advance);
        be16(&mut hmtx, lsb as u16);
        map.push((c as u32, count));
        count += 1;
    }

    let mut head = Vec::new();
    for v in [0x0001_0000u32, 0x0001_0000, 0, 0x5f0f_3cf5] {
        be32(&mut head, v);
    }
    be16(&mut head, 3);
    be16(&mut head, face.units_per_em());
    head.resize(36, 0);
    let b = face.global_bounding_box();
    for v in [b.x_min, b.y_min, b.x_max, b.y_max, 0, 8, 2, 1, 0] {
        be16(&mut head, v as u16);
    }

    let mut hhea = Vec::new();
    be32(&mut hhea, 0x0001_0000);
    for v in [face.ascender(), face.descender(), 0] {
        be16(&mut hhea, v as u16);
    }
    hhea.resize(34, 0);
    be16(&mut hhea, count as u16);

    let mut maxp = Vec::new();
    be32(&mut maxp, 0x0000_5000);
    be16(&mut maxp, count as u16);

    // cmap format 12, runs of consecutive codes and glyphs.
    let mut groups: Vec<(u32, u32, u32)> = Vec::new();
    for &(c, g) in &map {
        match groups.last_mut() {
            Some(last) if c == last.1 + 1 && g == last.2 + (c - last.0) => last.1 = c,
            _ => groups.push((c, c, g)),
        }
    }
    let mut cmap = Vec::new();
    for v in [0u16, 1, 3, 10] {
        be16(&mut cmap, v);
    }
    be32(&mut cmap, 12);
    be16(&mut cmap, 12);
    be16(&mut cmap, 0);
    be32(&mut cmap, 16 + groups.len() as u32 * 12);
    be32(&mut cmap, 0);
    be32(&mut cmap, groups.len() as u32);
    for (a, b, g) in groups {
        be32(&mut cmap, a);
        be32(&mut cmap, b);
        be32(&mut cmap, g);
    }

    let tables: [(&[u8; 4], Vec<u8>); 7] = [
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    let mut out = Vec::new();
    be32(&mut out, 0x0001_0000);
    be16(&mut out, tables.len() as u16);
    for v in [64, 2, 48] {
        be16(&mut out, v);
    }
    let mut offset = 12 + 16 * tables.len() as u32;
    for (tag, data) in &tables {
        out.extend(*tag);
        be32(&mut out, 0);
        be32(&mut out, offset);
        be32(&mut out, data.len() as u32);
        offset += (data.len() as u32 + 3) & !3;
    }
    for (_, data) in tables {
        out.extend(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_load_and_get_heavier() {
        let mut c = Canvas2d::default();
        let regular = instance(PRETENDARD, 400.).expect("regular");
        let heavy = instance(PRETENDARD, 800.).expect("heavy");
        let a = c.add_font(regular).expect("load");
        let b = c.add_font(heavy).expect("load");
        for s in ["F1 서킷 레이서", "minimum speed"] {
            assert!(c.measure(a, 20., s) > 60.);
            // Hangul keeps its advance, so allow for rounding.
            assert!(c.measure(b, 20., s) >= c.measure(a, 20., s) - 0.5);
        }
    }
}

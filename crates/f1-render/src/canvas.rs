//! GPU 2D drawing for menus and the HUD: rounded rectangles, gradients,
//! paths, images and text, blended in sRGB space like a browser canvas.
//!
//! Coordinates are logical units with the origin at the top left; see
//! [`Canvas2d::set_scale`].
use ab_glyph::{Font, FontArc, GlyphId, PxScale, ScaleFont};
use bytemuck::{Pod, Zeroable};
use glam::{Affine2, Vec2};
use lyon_tessellation::geom::point;
use lyon_tessellation::path::{iterator::PathIterator, Path, PathEvent};
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, StrokeOptions, StrokeTessellator,
    StrokeVertex, VertexBuffers,
};
use std::collections::HashMap;

pub use lyon_tessellation::{LineCap, LineJoin};

/// Straight alpha sRGB, as a CSS color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub [f32; 4]);

impl Color {
    pub const WHITE: Self = Self([1.; 4]);
    pub const BLACK: Self = Self([0., 0., 0., 1.]);

    pub fn hex(rgb: u32) -> Self {
        let c = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.;
        Self([c(16), c(8), c(0), 1.])
    }

    pub fn alpha(self, a: f32) -> Self {
        Self([self.0[0], self.0[1], self.0[2], a])
    }
}

#[derive(Clone, Debug)]
pub enum Paint {
    Solid(Color),
    /// Stops are `(offset 0..=1, color)` in ascending order.
    Linear {
        from: Vec2,
        to: Vec2,
        stops: Vec<(f32, Color)>,
    },
    Radial {
        center: Vec2,
        inner: f32,
        outer: f32,
        stops: Vec<(f32, Color)>,
    },
}

impl From<Color> for Paint {
    fn from(c: Color) -> Self {
        Self::Solid(c)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageId(usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(usize);

/// A vector path in logical units.
#[derive(Clone, Default)]
pub struct PathBuilder {
    events: Vec<PathOp>,
}

#[derive(Clone, Copy)]
enum PathOp {
    Move(Vec2),
    Line(Vec2),
    Quad(Vec2, Vec2),
    Cubic(Vec2, Vec2, Vec2),
    Close,
}

impl PathBuilder {
    pub fn move_to(&mut self, p: Vec2) -> &mut Self {
        self.events.push(PathOp::Move(p));
        self
    }
    pub fn line_to(&mut self, p: Vec2) -> &mut Self {
        self.events.push(PathOp::Line(p));
        self
    }
    pub fn quad_to(&mut self, control: Vec2, p: Vec2) -> &mut Self {
        self.events.push(PathOp::Quad(control, p));
        self
    }
    pub fn cubic_to(&mut self, a: Vec2, b: Vec2, p: Vec2) -> &mut Self {
        self.events.push(PathOp::Cubic(a, b, p));
        self
    }
    pub fn close(&mut self) -> &mut Self {
        self.events.push(PathOp::Close);
        self
    }
    /// An arc from angle `from` to `to` in radians, clockwise on screen.
    pub fn arc(&mut self, center: Vec2, radius: f32, from: f32, to: f32) -> &mut Self {
        let steps = (((to - from).abs() * radius.sqrt() * 2.) as usize).clamp(4, 256);
        for i in 0..=steps {
            let a = from + (to - from) * i as f32 / steps as f32;
            let p = center + Vec2::new(a.cos(), a.sin()) * radius;
            if i == 0 && self.events.is_empty() {
                self.move_to(p);
            } else {
                self.line_to(p);
            }
        }
        self
    }

    /// Lyon path in device pixels.
    fn build(&self, m: Affine2) -> Path {
        let at = |p: Vec2| {
            let q = m.transform_point2(p);
            point(q.x, q.y)
        };
        let mut builder = Path::builder();
        let mut open = false;
        for &op in &self.events {
            if let PathOp::Move(p) = op {
                if open {
                    builder.end(false);
                }
                builder.begin(at(p));
                open = true;
                continue;
            }
            if let PathOp::Close = op {
                if open {
                    builder.end(true);
                    open = false;
                }
                continue;
            }
            let end = match op {
                PathOp::Line(p) | PathOp::Quad(_, p) | PathOp::Cubic(_, _, p) => p,
                PathOp::Move(_) | PathOp::Close => unreachable!(),
            };
            if !open {
                builder.begin(at(end));
                open = true;
                continue;
            }
            match op {
                PathOp::Quad(c, p) => {
                    builder.quadratic_bezier_to(at(c), at(p));
                }
                PathOp::Cubic(a, b, p) => {
                    builder.cubic_bezier_to(at(a), at(b), at(p));
                }
                _ => {
                    builder.line_to(at(end));
                }
            }
        }
        if open {
            builder.end(false);
        }
        builder.build()
    }
}

const SOLID: u32 = 0;
const RAMP: u32 = 1;
const RADIAL: u32 = 2;
const GLYPH: u32 = 3;
const IMAGE: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CanvasVertex {
    position: [f32; 2],
    local: [f32; 2],
    color: [f32; 4],
    /// Rounded box half size, radius and stroke width; unused if half size is 0.
    shape: [f32; 4],
    /// Gradient, atlas or image coordinates.
    uv: [f32; 2],
    /// Clip rectangle in pixels.
    clip: [f32; 4],
    clip_radius: f32,
    mode: u32,
    /// Ramp row.
    row: u32,
}

struct Batch {
    image: Option<ImageId>,
    start: u32,
    end: u32,
}

const ATLAS: u32 = 2048;
const RAMPS: u32 = 256;

#[derive(Clone, Copy)]
struct Glyph {
    /// Atlas rectangle, pixels.
    at: [u32; 2],
    size: [u32; 2],
    /// Offset from the pen position to the top left, pixels.
    offset: Vec2,
}

struct Atlas {
    pixels: Vec<u8>,
    cursor: [u32; 2],
    row_height: u32,
    glyphs: HashMap<(usize, u16, u32), Option<Glyph>>,
    dirty: bool,
}

impl Default for Atlas {
    fn default() -> Self {
        Self {
            pixels: vec![0; (ATLAS * ATLAS) as usize],
            cursor: [1, 1],
            row_height: 0,
            glyphs: HashMap::new(),
            dirty: true,
        }
    }
}

impl Atlas {
    fn glyph(&mut self, font: &FontArc, index: usize, id: GlyphId, px: u32) -> Option<Glyph> {
        if let Some(g) = self.glyphs.get(&(index, id.0, px)) {
            return *g;
        }
        let glyph = id.with_scale(PxScale::from(px as f32));
        let outline = font.outline_glyph(glyph);
        let value = outline.and_then(|o| {
            let bounds = o.px_bounds();
            let (w, h) = (bounds.width() as u32 + 1, bounds.height() as u32 + 1);
            if self.cursor[0] + w + 1 > ATLAS {
                self.cursor = [1, self.cursor[1] + self.row_height + 1];
                self.row_height = 0;
            }
            if self.cursor[1] + h + 1 > ATLAS || w + 2 > ATLAS {
                return None;
            }
            let at = self.cursor;
            o.draw(|x, y, c| {
                if x < w && y < h {
                    self.pixels[((at[1] + y) * ATLAS + at[0] + x) as usize] =
                        (c.clamp(0., 1.) * 255. + 0.5) as u8;
                }
            });
            self.cursor[0] += w + 1;
            self.row_height = self.row_height.max(h);
            self.dirty = true;
            Some(Glyph {
                at,
                size: [w, h],
                offset: Vec2::new(bounds.min.x, bounds.min.y),
            })
        });
        self.glyphs.insert((index, id.0, px), value);
        value
    }

    /// Start over when the next frame might not fit.
    fn trim(&mut self) {
        if self.cursor[1] > ATLAS * 3 / 4 {
            *self = Self::default();
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    transform: Affine2,
    clip: [f32; 4],
    clip_radius: f32,
    alpha: f32,
}

/// The 2D draw list. Draw every frame after [`Canvas2d::clear`].
pub struct Canvas2d {
    scale: f32,
    state: State,
    stack: Vec<State>,
    vertices: Vec<CanvasVertex>,
    batches: Vec<Batch>,
    ramps: Vec<u8>,
    fonts: Vec<FontArc>,
    atlas: Atlas,
    /// Pixels waiting for upload, by image index.
    images: Vec<Option<(u32, u32, Vec<u8>)>>,
    image_count: usize,
}

const UNCLIPPED: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

impl Default for Canvas2d {
    fn default() -> Self {
        Self {
            scale: 1.,
            state: State {
                transform: Affine2::IDENTITY,
                clip: UNCLIPPED,
                clip_radius: 0.,
                alpha: 1.,
            },
            stack: Vec::new(),
            vertices: Vec::new(),
            batches: Vec::new(),
            ramps: Vec::new(),
            fonts: Vec::new(),
            atlas: Atlas::default(),
            images: Vec::new(),
            image_count: 0,
        }
    }
}

impl Canvas2d {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.batches.clear();
        self.ramps.clear();
        self.stack.clear();
        self.atlas.trim();
        self.state = State {
            transform: Affine2::from_scale(Vec2::splat(self.scale)),
            clip: UNCLIPPED,
            clip_radius: 0.,
            alpha: 1.,
        };
    }

    /// Physical pixels per logical unit. Takes effect at the next `clear`.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// TrueType or OpenType font data.
    pub fn add_font(&mut self, data: Vec<u8>) -> Result<FontId, String> {
        let font = FontArc::try_from_vec(data).map_err(|e| e.to_string())?;
        self.fonts.push(font);
        Ok(FontId(self.fonts.len() - 1))
    }

    /// Straight alpha sRGB pixels.
    pub fn add_image(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> ImageId {
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        self.images.push(Some((width, height, rgba)));
        self.image_count += 1;
        ImageId(self.image_count - 1)
    }

    pub fn save(&mut self) {
        self.stack.push(self.state);
    }

    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.state = s;
        }
    }

    pub fn translate(&mut self, v: Vec2) {
        self.state.transform *= Affine2::from_translation(v);
    }

    pub fn rotate(&mut self, radians: f32) {
        self.state.transform *= Affine2::from_angle(radians);
    }

    pub fn scale(&mut self, s: Vec2) {
        self.state.transform *= Affine2::from_scale(s);
    }

    /// Multiplies with the current alpha.
    pub fn global_alpha(&mut self, a: f32) {
        self.state.alpha *= a;
    }

    /// Clip to a rounded rectangle (under translation and scale only).
    pub fn clip_rect(&mut self, position: Vec2, size: Vec2, radius: f32) {
        let a = self.state.transform.transform_point2(position);
        let b = self.state.transform.transform_point2(position + size);
        let old = self.state.clip;
        let min = a.min(b).max(Vec2::new(old[0], old[1]));
        let max = a.max(b).min(Vec2::new(old[2], old[3])).max(min);
        self.state.clip = [min.x, min.y, max.x, max.y];
        self.state.clip_radius = radius * self.pixel_scale();
    }

    fn pixel_scale(&self) -> f32 {
        self.state.transform.matrix2.determinant().abs().sqrt()
    }

    fn batch(&mut self, image: Option<ImageId>) {
        let at = self.vertices.len() as u32;
        match self.batches.last_mut() {
            Some(b) if image.is_none() || b.image == image || b.image.is_none() => {
                b.image = b.image.or(image);
            }
            _ => self.batches.push(Batch {
                image,
                start: at,
                end: at,
            }),
        }
    }

    /// Add a gradient ramp row; `None` if the frame has too many.
    fn ramp(&mut self, stops: &[(f32, Color)]) -> Option<u32> {
        let row = (self.ramps.len() / (256 * 4)) as u32;
        if row >= RAMPS || stops.is_empty() {
            return None;
        }
        for i in 0..256 {
            let t = i as f32 / 255.;
            let next = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len());
            let color = if next == 0 {
                stops[0].1 .0
            } else if next == stops.len() {
                stops[next - 1].1 .0
            } else {
                let (a, b) = (stops[next - 1], stops[next]);
                let k = (t - a.0) / (b.0 - a.0).max(1e-6);
                std::array::from_fn(|c| a.1 .0[c] + (b.1 .0[c] - a.1 .0[c]) * k)
            };
            self.ramps
                .extend(color.map(|c| (c.clamp(0., 1.) * 255. + 0.5) as u8));
        }
        Some(row)
    }

    /// The vertex fields that depend on the paint. `uv` for gradients is a
    /// linear function of the logical position, so interpolation is exact.
    fn painted(&mut self, paint: &Paint) -> impl Fn(Vec2) -> CanvasVertex {
        let (color, mode, row, frame) = match paint {
            Paint::Solid(c) => (c.0, SOLID, 0, [Vec2::ZERO, Vec2::ZERO]),
            Paint::Linear { from, to, stops } => {
                let d = *to - *from;
                let d = d / d.length_squared().max(1e-6);
                match self.ramp(stops) {
                    Some(row) => ([1.; 4], RAMP, row, [*from, d]),
                    None => (stops[0].1 .0, SOLID, 0, [Vec2::ZERO, Vec2::ZERO]),
                }
            }
            Paint::Radial {
                center,
                inner,
                outer,
                stops,
            } => match self.ramp(stops) {
                Some(row) => (
                    [1., 1., 1., 1.],
                    RADIAL,
                    row,
                    [*center, Vec2::new(*inner, (*outer - *inner).max(1e-3))],
                ),
                None => (stops[0].1 .0, SOLID, 0, [Vec2::ZERO, Vec2::ZERO]),
            },
        };
        let State {
            clip,
            clip_radius,
            alpha,
            ..
        } = self.state;
        move |p: Vec2| {
            let uv = match mode {
                RAMP => Vec2::new((p - frame[0]).dot(frame[1]), 0.),
                // Distance from the inner radius in units of the span.
                RADIAL => (p - frame[0]) / frame[1].y,
                _ => Vec2::ZERO,
            };
            let shape = if mode == RADIAL {
                [0., 0., frame[1].x / frame[1].y, 0.]
            } else {
                [0.; 4]
            };
            CanvasVertex {
                position: [0.; 2],
                local: p.into(),
                color: [color[0], color[1], color[2], color[3] * alpha],
                shape,
                uv: uv.into(),
                clip,
                clip_radius,
                mode,
                row,
            }
        }
    }

    fn quad(&mut self, corners: [Vec2; 4], make: impl Fn(usize, Vec2) -> CanvasVertex) {
        let m = self.state.transform;
        for i in [0, 1, 2, 0, 2, 3] {
            let mut v = make(i, corners[i]);
            v.position = m.transform_point2(corners[i]).into();
            self.vertices.push(v);
        }
        let end = self.vertices.len() as u32;
        if let Some(b) = self.batches.last_mut() {
            b.end = end;
        }
    }

    fn rounded(&mut self, position: Vec2, size: Vec2, radius: f32, stroke: f32, paint: &Paint) {
        self.batch(None);
        let half = size * 0.5;
        let center = position + half;
        let pad = stroke * 0.5 + 1.5 / self.pixel_scale().max(1e-3);
        let e = half + pad;
        let corners = [
            center + Vec2::new(-e.x, -e.y),
            center + Vec2::new(e.x, -e.y),
            center + Vec2::new(e.x, e.y),
            center + Vec2::new(-e.x, e.y),
        ];
        let base = self.painted(paint);
        let radius = radius.min(half.x).min(half.y).max(0.);
        self.quad(corners, |_, p| {
            let mut v = base(p);
            v.local = (p - center).into();
            // Radial paints keep their inner radius in shape.z, so they are
            // drawn without the box distance.
            if v.mode != RADIAL {
                v.shape = [half.x, half.y, radius, stroke];
            }
            v
        });
    }

    pub fn fill_rect(&mut self, position: Vec2, size: Vec2, paint: impl Into<Paint>) {
        self.round_rect(position, size, 0., paint);
    }

    pub fn round_rect(&mut self, position: Vec2, size: Vec2, radius: f32, paint: impl Into<Paint>) {
        let paint = paint.into();
        if let Paint::Radial { .. } = paint {
            let mut path = PathBuilder::default();
            let (p, s) = (position, size);
            let k = radius.min(s.x / 2.).min(s.y / 2.).max(0.);
            let quarter = std::f32::consts::FRAC_PI_2;
            for (i, corner) in [
                p + Vec2::new(s.x - k, k),
                p + s - Vec2::splat(k),
                p + Vec2::new(k, s.y - k),
                p + Vec2::splat(k),
            ]
            .into_iter()
            .enumerate()
            {
                let from = (i as f32 - 1.) * quarter;
                path.arc(corner, k, from, from + quarter);
            }
            path.close();
            self.fill_path(&path, paint);
        } else {
            self.rounded(position, size, radius, 0., &paint);
        }
    }

    pub fn stroke_rect(
        &mut self,
        position: Vec2,
        size: Vec2,
        radius: f32,
        width: f32,
        color: Color,
    ) {
        self.rounded(position, size, radius, width, &Paint::Solid(color));
    }

    pub fn circle(&mut self, center: Vec2, radius: f32, color: Color) {
        self.round_rect(
            center - Vec2::splat(radius),
            Vec2::splat(radius * 2.),
            radius,
            color,
        );
    }

    fn triangles(&mut self, mesh: &VertexBuffers<Vec2, u32>, paint: &Paint) {
        self.batch(None);
        let base = self.painted(paint);
        let inverse = self.state.transform.inverse();
        for &i in &mesh.indices {
            let p = mesh.vertices[i as usize];
            let mut v = base(inverse.transform_point2(p));
            v.position = p.into();
            self.vertices.push(v);
        }
        let end = self.vertices.len() as u32;
        if let Some(b) = self.batches.last_mut() {
            b.end = end;
        }
    }

    pub fn fill_path(&mut self, path: &PathBuilder, paint: impl Into<Paint>) {
        let paint = paint.into();
        let path = path.build(self.state.transform);
        let mut mesh: VertexBuffers<Vec2, u32> = VertexBuffers::new();
        let result = FillTessellator::new().tessellate_path(
            &path,
            &FillOptions::tolerance(0.2),
            &mut BuffersBuilder::new(&mut mesh, |v: FillVertex| {
                Vec2::new(v.position().x, v.position().y)
            }),
        );
        if result.is_err() {
            return;
        }
        self.triangles(&mesh, &paint);
        self.fringe(&path, &paint);
    }

    /// A one pixel fading edge around filled contours.
    fn fringe(&mut self, path: &Path, paint: &Paint) {
        let mut contours: Vec<Vec<Vec2>> = Vec::new();
        for event in path.iter().flattened(0.2) {
            match event {
                PathEvent::Begin { at } => contours.push(vec![Vec2::new(at.x, at.y)]),
                PathEvent::Line { to, .. } => {
                    if let Some(c) = contours.last_mut() {
                        c.push(Vec2::new(to.x, to.y));
                    }
                }
                _ => {}
            }
        }
        for mut c in contours {
            c.dedup_by(|a, b| a.distance_squared(*b) < 1e-4);
            if c.len() > 1 && c[0].distance_squared(c[c.len() - 1]) < 1e-4 {
                c.pop();
            }
            let n = c.len();
            if n < 3 {
                continue;
            }
            let area: f32 = (0..n).map(|i| c[i].perp_dot(c[(i + 1) % n])).sum();
            let side = if area > 0. { 1. } else { -1. };
            let normal = |a: Vec2, b: Vec2| (b - a).perp().normalize_or_zero() * -side;
            let outer: Vec<Vec2> = (0..n)
                .map(|i| {
                    let a = normal(c[(i + n - 1) % n], c[i]);
                    let b = normal(c[i], c[(i + 1) % n]);
                    let m = (a + b).normalize_or_zero();
                    c[i] + m / m.dot(b).max(0.35)
                })
                .collect();
            let start = self.vertices.len();
            let mut mesh: VertexBuffers<Vec2, u32> = VertexBuffers::new();
            let mut faded = Vec::new();
            for i in 0..n {
                let j = (i + 1) % n;
                for (p, edge) in [
                    (c[i], false),
                    (outer[i], true),
                    (outer[j], true),
                    (c[i], false),
                    (outer[j], true),
                    (c[j], false),
                ] {
                    mesh.indices.push(mesh.vertices.len() as u32);
                    mesh.vertices.push(p);
                    faded.push(edge);
                }
            }
            self.triangles(&mesh, paint);
            for (v, edge) in self.vertices[start..].iter_mut().zip(faded) {
                if edge {
                    // Ramp colors come from the texture; scale the alpha.
                    v.color[3] = 0.;
                }
            }
        }
    }

    pub fn stroke_path(
        &mut self,
        path: &PathBuilder,
        width: f32,
        cap: LineCap,
        join: LineJoin,
        paint: impl Into<Paint>,
    ) {
        let paint = paint.into();
        let path = path.build(self.state.transform);
        let mut mesh: VertexBuffers<Vec2, u32> = VertexBuffers::new();
        let options = StrokeOptions::tolerance(0.2)
            .with_line_width(width * self.pixel_scale())
            .with_line_cap(cap)
            .with_line_join(join);
        let result = StrokeTessellator::new().tessellate_path(
            &path,
            &options,
            &mut BuffersBuilder::new(&mut mesh, |v: StrokeVertex| {
                Vec2::new(v.position().x, v.position().y)
            }),
        );
        if result.is_ok() {
            self.triangles(&mesh, &paint);
        }
    }

    pub fn image(&mut self, image: ImageId, position: Vec2, size: Vec2, alpha: f32) {
        self.image_part(image, [0., 0., 1., 1.], position, size, alpha);
    }

    /// Draw the normalized source rectangle `[u0, v0, u1, v1]`.
    pub fn image_part(
        &mut self,
        image: ImageId,
        source: [f32; 4],
        position: Vec2,
        size: Vec2,
        alpha: f32,
    ) {
        self.batch(Some(image));
        let [u0, v0, u1, v1] = source;
        let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
        let p = position;
        let corners = [
            p,
            p + Vec2::new(size.x, 0.),
            p + size,
            p + Vec2::new(0., size.y),
        ];
        let base = self.painted(&Paint::Solid(Color::WHITE.alpha(alpha)));
        self.quad(corners, |i, q| {
            let mut v = base(q);
            v.mode = IMAGE;
            v.uv = uv[i];
            v
        });
    }

    /// Advance width of a line of text.
    pub fn measure(&self, font: FontId, size: f32, text: &str) -> f32 {
        let Some(f) = self.fonts.get(font.0) else {
            return 0.;
        };
        // CSS sizes are em sizes; ab_glyph scales are line heights.
        let scaled = f.as_scaled(em_scale(f, size));
        let mut width = 0.;
        let mut previous = None;
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            if let Some(p) = previous {
                width += scaled.kern(p, id);
            }
            width += scaled.h_advance(id);
            previous = Some(id);
        }
        width
    }

    /// Draw one line with its baseline starting at `position`. `size` is the em
    /// size, as in CSS.
    pub fn text(
        &mut self,
        font: FontId,
        size: f32,
        position: Vec2,
        text: &str,
        paint: impl Into<Paint>,
    ) {
        let Some(f) = self.fonts.get(font.0).cloned() else {
            return;
        };
        let pixels = self.pixel_scale().max(1e-3);
        let px = (em_scale(&f, size) * pixels).round().clamp(4., 256.) as u32;
        // Logical units per rasterized pixel.
        let unit = em_scale(&f, size) / px as f32;
        let scaled = f.as_scaled(em_scale(&f, size));
        self.batch(None);
        let base = self.painted(&paint.into());
        let mut pen = position;
        let mut previous = None;
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            if let Some(p) = previous {
                pen.x += scaled.kern(p, id);
            }
            previous = Some(id);
            if let Some(g) = self.atlas.glyph(&f, font.0, id, px) {
                let size = Vec2::new(g.size[0] as f32, g.size[1] as f32);
                let p = pen + g.offset * unit;
                let s = size * unit;
                let corners = [p, p + Vec2::new(s.x, 0.), p + s, p + Vec2::new(0., s.y)];
                let at = Vec2::new(g.at[0] as f32, g.at[1] as f32);
                let uv = [
                    at,
                    at + Vec2::new(size.x, 0.),
                    at + size,
                    at + Vec2::new(0., size.y),
                ];
                self.quad(corners, |i, q| {
                    let mut v = base(q);
                    // Gradient text keeps its ramp coordinate in `local`.
                    v.local = v.uv;
                    v.row |= v.mode << 16;
                    v.mode = GLYPH;
                    v.uv = (uv[i] / ATLAS as f32).into();
                    v
                });
            }
            pen.x += scaled.h_advance(id);
        }
    }
}

fn em_scale(font: &FontArc, size: f32) -> f32 {
    let units = font.units_per_em().unwrap_or(1000.);
    size * font.height_unscaled() / units
}

const SHADER: &str = include_str!("shaders/canvas.wgsl");

/// Device objects of the canvas.
pub(crate) struct CanvasGpu {
    pub format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    atlas: wgpu::Texture,
    ramps: wgpu::Texture,
    sampler: wgpu::Sampler,
    images: Vec<Option<wgpu::TextureView>>,
    vertices: Option<wgpu::Buffer>,
}

fn texture(device: &wgpu::Device, size: [u32; 2], format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("canvas texture"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, data: &[u8], row: u32, rows: u32) {
    queue.write_texture(
        texture.as_image_copy(),
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: texture.width(),
            height: rows,
            depth_or_array_layers: 1,
        },
    );
}

impl CanvasGpu {
    /// `format` is the linear (non sRGB) format of the layer drawn onto.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let tex = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("canvas"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, tex),
                entry(2, tex),
                entry(3, tex),
                entry(
                    4,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("canvas"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("canvas"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4,
            4 => Float32x2, 5 => Float32x4, 6 => Float32, 7 => Uint32, 8 => Uint32
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("canvas"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<CanvasVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            format,
            layout,
            pipeline,
            screen: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("canvas screen"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            atlas: texture(device, [ATLAS, ATLAS], wgpu::TextureFormat::R8Unorm),
            ramps: texture(device, [256, RAMPS], wgpu::TextureFormat::Rgba8Unorm),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            images: Vec::new(),
            vertices: None,
        }
    }

    /// Draw the list onto `target`, a view holding sRGB encoded values.
    pub fn render(
        &mut self,
        canvas: &mut Canvas2d,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: [u32; 2],
    ) {
        if canvas.is_empty() {
            return;
        }
        queue.write_buffer(
            &self.screen,
            0,
            bytemuck::cast_slice(&[size[0] as f32, size[1] as f32, 0., 0.]),
        );
        if canvas.atlas.dirty {
            write(queue, &self.atlas, &canvas.atlas.pixels, ATLAS, ATLAS);
            canvas.atlas.dirty = false;
        }
        if !canvas.ramps.is_empty() {
            let rows = (canvas.ramps.len() / 1024) as u32;
            write(queue, &self.ramps, &canvas.ramps, 1024, rows);
        }
        self.images.resize_with(canvas.images.len(), || None);
        for (view, pending) in self.images.iter_mut().zip(&mut canvas.images) {
            if let Some((w, h, rgba)) = pending.take() {
                let t = texture(device, [w, h], wgpu::TextureFormat::Rgba8Unorm);
                write(queue, &t, &rgba, w * 4, h);
                *view = Some(t.create_view(&Default::default()));
            }
        }
        let bytes: &[u8] = bytemuck::cast_slice(&canvas.vertices);
        if self
            .vertices
            .as_ref()
            .is_none_or(|b| b.size() < bytes.len() as u64)
        {
            self.vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("canvas vertices"),
                size: (bytes.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let vertices = self.vertices.as_ref().expect("vertex buffer");
        queue.write_buffer(vertices, 0, bytes);

        let atlas = self.atlas.create_view(&Default::default());
        let ramps = self.ramps.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("canvas"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, vertices.slice(..));
        for batch in &canvas.batches {
            if batch.end <= batch.start {
                continue;
            }
            let image = batch
                .image
                .and_then(|i| self.images.get(i.0)?.as_ref())
                .unwrap_or(&ramps);
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("canvas"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.screen.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&atlas),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&ramps),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(image),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(batch.start..batch.end, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_become_batched_triangles() {
        let mut c = Canvas2d::default();
        c.fill_rect(Vec2::ZERO, Vec2::splat(10.), Color::WHITE);
        let image = c.add_image(1, 1, vec![0; 4]);
        c.image(image, Vec2::ZERO, Vec2::splat(4.), 1.);
        let mut path = PathBuilder::default();
        path.move_to(Vec2::ZERO)
            .line_to(Vec2::new(10., 0.))
            .line_to(Vec2::new(0., 10.))
            .close();
        c.fill_path(&path, Color::BLACK);
        assert_eq!(c.batches.len(), 1);
        // Two quads, one triangle and its three edge quads.
        assert_eq!(c.vertices.len(), 6 + 6 + 3 + 18);
        c.clear();
        assert!(c.is_empty());
    }

    #[test]
    fn shader_is_valid() {
        crate::shaders::validate(SHADER);
    }
}

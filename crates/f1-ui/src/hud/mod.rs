//! `ui.js` `Hud`: the in-race overlay, one per player view.
mod bigmap;
mod events;
pub mod state;

use crate::paint::*;
use f1_core::city::outer::CHANNEL;
use f1_core::city::plan::{PROMENADE, SHORE};
use f1_core::city::{city, warp, Zone};
use f1_core::track::Track;
use f1_core::tyre::TempState;
use f1_render::{Color, LineCap, LineJoin, PathBuilder, Vec2};

pub use bigmap::{BigMap, MapPad};
pub use events::Outcome;
pub use state::*;

/// The circuit outline in map units, built once per track.
#[derive(Clone, Debug)]
pub struct MapShape {
    pub(crate) pts: Vec<Vec2>,
    pub(crate) k: f32,
    pub(crate) off: Vec2,
    /// Start line: position and tangent in world units.
    pub(crate) start: (Vec2, Vec2),
    /// Road width in map pixels (big map).
    pub(crate) road: f32,
    /// Streets of the open city, in world units with their half widths.
    pub(crate) streets: Vec<(Vec<Vec2>, f32, bool)>,
    /// Land under the streets: sea first, then beach, parks and districts.
    pub(crate) land: Vec<(Vec<Vec2>, Color)>,
}

impl MapShape {
    /// Fit the track into `fit` pixels centred on `center`.
    pub fn new(t: &Track, fit: Vec2, center: Vec2, every: usize) -> MapShape {
        let (mut lo, mut hi) = (Vec2::splat(1e9), Vec2::splat(-1e9));
        let world = |p: &[f64; 2]| Vec2::new(p[0] as f32, p[1] as f32);
        let mut streets = Vec::new();
        let mut land = Vec::new();
        if t.roam {
            for s in &f1_core::city::roads::roads().streets {
                let pts: Vec<Vec2> = s.pts.iter().map(world).collect();
                for &p in &pts {
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                streets.push((pts, s.half as f32, s.strip.is_some()));
            }
            for c in t.city.iter().flat_map(|c| &c.circuits) {
                let q = &c.track;
                let mut pts: Vec<Vec2> = (0..q.n)
                    .step_by(6)
                    .map(|i| Vec2::new(q.px[i], q.pz[i]))
                    .collect();
                pts.push(pts[0]);
                for &p in &pts {
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                streets.push((pts, q.wl[0] * 1.6, false));
            }
            // Elevated roads cross over the streets.
            streets.sort_by_key(|s| s.2);
            land = city_land();
        }
        for i in 0..t.n {
            let p = Vec2::new(t.px[i], t.pz[i]);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let size = (hi - lo).max(Vec2::ONE);
        let k = (fit.x / size.x).min(fit.y / size.y);
        let off = center - (lo + hi) / 2. * k;
        MapShape {
            pts: (0..t.n)
                .step_by(every)
                .map(|i| Vec2::new(t.px[i], t.pz[i]) * k + off)
                .collect(),
            k,
            off,
            start: (Vec2::new(t.px[0], t.pz[0]), Vec2::new(t.tx[0], t.tz[0])),
            road: (t.wl[0] * 2. * k).max(9.),
            streets,
            land,
        }
    }

    pub(crate) fn map(&self, x: f64, z: f64) -> Vec2 {
        Vec2::new(x as f32, z as f32) * self.k + self.off
    }

    /// The minimap of the HUD (360 px canvas).
    pub fn mini(t: &Track) -> MapShape {
        MapShape::new(t, Vec2::splat(330.), Vec2::splat(180.), 3)
    }
}

/// The coloured areas of the city map, in world units.
fn city_land() -> Vec<(Vec<Vec2>, Color)> {
    let area = |u0: f64, v0: f64, u1: f64, v1: f64| {
        let q = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
        let mut out = Vec::new();
        for (i, a) in q.iter().enumerate() {
            let b = q[(i + 1) % 4];
            let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 60.).ceil().max(1.);
            for k in 0..n as usize {
                let f = k as f64 / n;
                let p = warp(a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f);
                out.push(Vec2::new(p[0] as f32, p[1] as f32));
            }
        }
        out
    };
    let [mid, half, end] = CHANNEL;
    let mut out = vec![
        (area(-7500., PROMENADE, 7500., SHORE), rgb(0xb7a883)),
        (area(-7500., SHORE, 7500., 4000.), rgb(0x2f5f78)),
        (area(mid - half, end, mid + half, SHORE), rgb(0x2f5f78)),
    ];
    for b in &city().blocks {
        let c = match b.zone {
            Zone::Park => rgb(0x4c7a45),
            Zone::Tower | Zone::Plaza | Zone::Dome => rgb(0x5c646c),
            Zone::Shops => rgb(0x545b61),
            Zone::Harbour => rgb(0x5a554d),
            Zone::Waterfront => rgb(0x66705f),
            Zone::Flats | Zone::Houses => rgb(0x4a5250),
        };
        out.push((area(b.u0, b.v0, b.u1, b.v1), c));
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sector {
    #[default]
    None,
    Personal,
    Slower,
}

/// A name above a car, at a screen position the caller projected.
#[derive(Clone, Debug)]
pub struct NameTag {
    pub pos: Vec2,
    pub color: String,
    pub name: String,
    pub extra: String,
}

/// Where this HUD is drawn.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub area: Rect,
    /// Size of the whole window (the CSS media queries).
    pub window: Vec2,
    pub split: bool,
}

impl View {
    pub fn full(window: Vec2) -> View {
        View {
            area: rect(0., 0., window.x, window.y),
            window,
            split: false,
        }
    }

    /// The two views of split screen, `lr` or `tb`.
    pub fn split(window: Vec2, lr: bool) -> [View; 2] {
        let (w, h) = (window.x, window.y);
        let areas = if lr {
            [rect(0., 0., w / 2., h), rect(w / 2., 0., w / 2., h)]
        } else {
            [rect(0., 0., w, h / 2.), rect(0., h / 2., w, h / 2.)]
        };
        areas.map(|area| View {
            area,
            window,
            split: true,
        })
    }

    /// The line between the two views.
    pub fn divider(p: &mut Painter, window: Vec2, lr: bool) {
        let r = if lr {
            rect(window.x / 2., 0., 3., window.y)
        } else {
            rect(0., window.y / 2., window.x, 3.)
        };
        p.fill(r, 0., rgb(0x101214));
    }
}

/// Buttons of the prompt row that were clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HudClick {
    Tow,
    Again,
}

#[derive(Default)]
pub struct Hud {
    msg: String,
    msg_t: f32,
    /// Lit lamps and seconds left on screen.
    pub(crate) lights: Option<(u32, f32)>,
    pub(crate) sectors: [Sector; 3],
    /// Seconds until the results show.
    pub(crate) ending: Option<f32>,
    pub(crate) lost_seen: (usize, u32),
    drift_over: Option<(f32, u64, bool)>,
    pit_level: u8,
    pub hints: Hints,
}

impl Hud {
    pub fn message(&mut self, text: &str, seconds: f32) {
        self.msg = text.into();
        self.msg_t = seconds;
    }

    pub fn current_message(&self) -> &str {
        &self.msg
    }

    pub fn drift_end(&mut self, points: u64, best: bool) {
        self.drift_over = Some((1.7, points, best));
    }

    /// Advise a stop once at each step of wear or damage.
    pub(crate) fn pit_advice(&mut self, wear: f64, damage: f64) -> Option<&'static str> {
        let level = if wear > 0.8 {
            3
        } else if damage > 0.5 {
            2
        } else {
            u8::from(wear > 0.6)
        };
        let up = level > self.pit_level;
        self.pit_level = level;
        up.then_some(match level {
            3 => "타이어가 거의 다 닳았어요. 이번 바퀴에 피트로 들어오세요",
            2 => "차가 많이 상했어요. 피트에 들어와 수리하세요",
            _ => "타이어가 많이 닳았어요. 피트에 들어갈 때예요",
        })
    }

    /// Advance timers; true once when the results should open.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.msg_t > 0. {
            self.msg_t -= dt;
            if self.msg_t <= 0. {
                self.msg.clear();
            }
        }
        if let Some(l) = &mut self.lights {
            l.1 -= dt;
            if l.1 <= 0. {
                self.lights = None;
            }
        }
        if let Some(d) = &mut self.drift_over {
            d.0 -= dt;
            if d.0 <= 0. {
                self.drift_over = None;
            }
        }
        if let Some(e) = &mut self.ending {
            *e -= dt;
            if *e <= 0. {
                self.ending = None;
                return true;
            }
        }
        false
    }

    /// Draw the HUD. `click` is the pointer position of a new press.
    pub fn draw(
        &self,
        p: &mut Painter,
        state: &HudState,
        map: Option<&MapShape>,
        view: View,
        click: Option<Vec2>,
    ) -> Option<HudClick> {
        let a = view.area;
        let narrow = view.window.x <= 820.;
        let short = view.window.y <= 620.;
        let split = view.split;
        p.cv.save();
        p.cv.clip_rect(a.pos(), a.size(), 0.);
        board(p, state, a, narrow, short, split);
        let below = lap(p, state, &self.sectors, a, narrow, split);
        if let Some(m) = map {
            let r = if split {
                rect(a.x + 10., a.bottom() - 130., 120., 120.)
            } else if narrow {
                rect(a.x + 8., a.y + 230., 110., 110.)
            } else {
                rect(a.x + 16., a.bottom() - 206., 190., 190.)
            };
            match state.center.filter(|_| !m.streets.is_empty()) {
                Some(at) => radar(p, m, state, at, r),
                None => minimap(p, m, &state.dots, r),
            }
        }
        if let Some(q) = &state.wanted {
            wanted(p, q, a, split);
        }
        if let Some(f) = state.bag {
            bag_ring(p, Vec2::new(a.cx(), a.cy()), f);
        }
        if let Some((sum, loot)) = state.money {
            let s = style(if split { 15. } else { 20. }, 800, WHITE).shadowed();
            let y = below.map_or(a.y + if split { 14. } else { 18. }, |y| y + 10.);
            let x = a.right() - 18.;
            p.text(s, x, y, Align::Right, &state::won(sum));
            if loot > 0 {
                let t = format!("훔친 돈 {} (따돌리면 내 돈)", state::won(loot));
                let small = style(if split { 12. } else { 15. }, 700, rgb(0xffd23c)).shadowed();
                p.text(small, x, y + s.height() + 8., Align::Right, &t);
            }
        }
        dash(p, state, a, narrow, split);
        if let Some(d) = &state.damage {
            if split {
                damage(p, d, rect(a.right() - 268., a.bottom() - 110., 60., 100.));
            } else if !narrow {
                damage(p, d, rect(a.right() - 370., a.bottom() - 160., 84., 140.));
            }
        }
        if let Some((lit, _)) = self.lights {
            lights(p, lit, a, split);
        }
        self.drift(p, state, a, split);
        if !self.msg.is_empty() {
            let (size, top) = if split {
                (20., 0.26)
            } else if narrow {
                (20., 0.23)
            } else {
                (26., 0.23)
            };
            let w = (a.w * 0.9).min(720.);
            let s = style(size, 800, WHITE).lh(1.25).shadowed();
            p.paragraph(
                s,
                a.cx() - w / 2.,
                a.y + a.h * top,
                w,
                Align::Center,
                &self.msg,
            );
        }
        let clicked = prompts(p, state, a, split, click);
        if let Some(v) = state.steer {
            let y = a.bottom()
                - if split && a.w < view.window.x {
                    140.
                } else if narrow {
                    308.
                } else {
                    34.
                };
            let bar = rect(a.cx() - 100., y, 200., 8.);
            p.fill(bar, 4., ASPH);
            p.fill(
                rect(a.cx() - 1., y - 5., 2., 18.),
                0.,
                rgba(255, 255, 255, 0.7),
            );
            let x = a.cx() + v * 100.;
            p.circle(x, y + 4., 8., RED);
            p.circle(x, y + 4., 5., WHITE);
        }
        p.cv.restore();
        clicked
    }

    fn drift(&self, p: &mut Painter, state: &HudState, a: Rect, split: bool) {
        let live = state.drift.as_ref();
        let over = self.drift_over;
        // The final score stays up unless a new slide is under way.
        let big_live = live.is_some_and(|d| d.nitro);
        let (big, small, color, level, nitro, charge) = match (over, live) {
            (Some((_, points, best)), _) if !big_live => {
                let big = if points > 0 {
                    format!("+{}", crate::menu::thousands(points as f64))
                } else {
                    "충돌".into()
                };
                let small = if points == 0 {
                    "부스터와 점수 무효"
                } else if best {
                    "드리프트 최고 기록"
                } else {
                    "드리프트 점수"
                };
                let color = if points > 0 {
                    rgb(0xffd23c)
                } else {
                    rgb(0xff6a55)
                };
                (big, small.to_string(), color, 0, false, None)
            }
            (_, Some(d)) => {
                let color =
                    [WHITE, rgb(0x7cc4ff), rgb(0xffb04d), rgb(0xdc9bff)][d.level.min(3) as usize];
                (
                    d.big.clone(),
                    d.small.clone(),
                    color,
                    d.level,
                    d.nitro,
                    d.charge,
                )
            }
            _ => return,
        };
        let _ = level;
        let size = match (split, nitro) {
            (true, _) => 32.,
            (false, true) => 54.,
            _ => 44.,
        };
        let y = a.y + a.h * if split { 0.12 } else { 0.15 };
        let b = style(size, 800, color).lh(1.1).shadowed();
        p.text(b, a.cx(), y, Align::Center, &big);
        let s = style(if split { 14. } else { 17. }, 700, WHITE)
            .lh(1.1)
            .shadowed();
        p.text(s, a.cx(), y + b.height(), Align::Center, &small);
        if let Some(c) = charge {
            const L: [f64; 4] = [0., 0.7, 1.6, 2.7];
            let colors = [rgb(0x4aa8ff), rgb(0xff9a2e), rgb(0xc86bff)];
            let y = y + b.height() + s.height() + 7.;
            for (k, color) in colors.into_iter().enumerate() {
                let r = rect(a.cx() - 97. + k as f32 * 66., y, 62., 9.);
                p.fill(r.inset(-1.), 4., rgba(255, 255, 255, 0.35));
                p.fill(r, 3., rgba(16, 18, 21, 0.85));
                let f = ((c - L[k]) / (L[k + 1] - L[k])).clamp(0., 1.) as f32;
                p.fill(rect(r.x, r.y, r.w * f, r.h), 3., color);
            }
        }
    }

    /// Name tags over cars (LAN).
    pub fn names(p: &mut Painter, tags: &[NameTag]) {
        for t in tags {
            let s = style(14., 600, WHITE).lh(1.4);
            let extra = style(13., 500, rgb(0xcdd2d6)).lh(1.4);
            let ew = if t.extra.is_empty() {
                0.
            } else {
                p.measure(extra, &t.extra) + 6.
            };
            let w = p.measure(s, &t.name) + ew + 9. + 6. + 16.;
            let r = rect(t.pos.x - w / 2., t.pos.y - 23.6, w, 23.6);
            p.fill(r, 5., rgba(22, 24, 27, 0.74));
            p.circle(r.x + 11.5, r.cy(), 6., WHITE);
            p.circle(r.x + 11.5, r.cy(), 4.5, css(&t.color));
            let nw = p.text(s, r.x + 22., r.y + 2., Align::Left, &t.name);
            if !t.extra.is_empty() {
                p.text(extra, r.x + 28. + nw, r.y + 2.7, Align::Left, &t.extra);
            }
        }
    }

    /// The chat feed of a LAN race; `lines` are (name, text, mine).
    pub fn feed(p: &mut Painter, view: View, lines: &[(String, String, bool)]) {
        let s = style(15., 400, WHITE);
        let b = style(15., 700, rgb(0xffd23c));
        let w = (view.window.x * 0.7).min(340.);
        let mut y = view.area.bottom() - 210.;
        for (name, text, mine) in lines.iter().rev() {
            let nw = p.measure(b, name) + 8.;
            let body = p.wrap(s, w - 22. - nw, text);
            let h = body.len() as f32 * s.height() + 8.;
            y -= h + 4.;
            let tw = body.iter().map(|l| p.measure(s, l)).fold(0., f32::max);
            p.fill(rect(view.area.x + 16., y, tw + nw + 22., h), 6., ASPH);
            let x = view.area.x + 27.;
            p.text(
                b.color(if *mine { WHITE } else { b.color }),
                x,
                y + 4.,
                Align::Left,
                name,
            );
            for (i, l) in body.iter().enumerate() {
                p.text(s, x + nw, y + 4. + i as f32 * s.height(), Align::Left, l);
            }
        }
    }
}

fn board(p: &mut Painter, state: &HudState, a: Rect, narrow: bool, short: bool, split: bool) {
    if state.board.is_empty() {
        return;
    }
    let (x, y, w, font, row, cols, gap, pad) = if split {
        (10., 10., 172., 12.5, 20.75, [20., 4.], 5., (4., 8.))
    } else if narrow {
        (8., 8., 168., 13., 23.5, [26., 5.], 7., (6., 10.))
    } else {
        (16., 16., 214., 14., 25., [26., 5.], 7., (6., 10.))
    };
    let limit = if narrow {
        8
    } else if short {
        10
    } else {
        usize::MAX
    };
    let rows: Vec<&BoardRow> = state.board.iter().take(limit).collect();
    let r = rect(a.x + x, a.y + y, w, rows.len() as f32 * row + 12.);
    p.fill(r, 6., ASPH);
    for (i, q) in rows.iter().enumerate() {
        let line = rect(r.x, r.y + 6. + i as f32 * row, w, row);
        let ink = if q.me { INK } else { WHITE };
        if q.me {
            p.fill(line, 0., WHITE);
        }
        let mut s = style(font, 400, ink);
        if !q.me {
            s = s.shadowed();
        }
        let alpha = if q.out { 0.5 } else { 1. };
        p.cv.save();
        p.cv.global_alpha(alpha);
        let top = line.cy() - s.height() / 2.;
        let mut x = line.x + pad.0;
        let mut bold = s;
        bold.weight = 700;
        p.text(bold, x + cols[0], top, Align::Right, &q.pos.to_string());
        x += cols[0] + gap;
        p.fill(rect(x, line.cy() - 7.5, cols[1], 15.), 1., css(&q.color));
        x += cols[1] + gap;
        let mut em = s.color(if q.me { rgb(0x444444) } else { rgb(0xcdd2d6) });
        em.weight = 500;
        em.size = font - 1.;
        let right = line.right() - pad.1;
        let ew = p.text(
            em,
            right,
            line.cy() - em.height() / 2.,
            Align::Right,
            &q.right,
        );
        p.clipped(s, x, top, right - ew - gap - x, &q.name);
        p.cv.restore();
    }
}

/// The lap panel. Returns its lower edge.
fn lap(
    p: &mut Painter,
    state: &HudState,
    sectors: &[Sector; 3],
    a: Rect,
    narrow: bool,
    split: bool,
) -> Option<f32> {
    let l = state.lap.as_ref()?;
    let (m, padx, pady, min, big, small, bar) = if split {
        (10., 10., 7., 130., 20., 12., 34.)
    } else if narrow {
        (8., 10., 7., 0., 20., 14., 44.)
    } else {
        (16., 14., 10., 180., 27., 14., 44.)
    };
    let s = style(small, 400, rgb(0xd5d9dc)).lh(1.35).shadowed();
    let b = style(big, 700, WHITE).lh(1.1).shadowed().num();
    let mut lines = vec![];
    if l.invalid {
        lines.push("트랙 이탈: 기록 무효".to_string());
    }
    lines.push(l.best.clone());
    lines.extend(l.pole.clone());
    if let Some((time, name)) = &l.leader {
        lines.extend([time.clone(), name.clone()]);
    }
    let widest = lines
        .iter()
        .chain([&l.head])
        .map(|t| p.measure(s, t))
        .fold(p.measure(b, &l.time).max(bar * 3. + 8.), f32::max);
    let w = (widest + 2. * padx).max(min);
    let h = 2. * pady + s.height() * (1 + lines.len()) as f32 + b.height() + 12.;
    let r = rect(a.right() - m - w, a.y + m, w, h);
    p.fill(r, 6., ASPH);
    let x = r.right() - padx;
    let mut y = r.y + pady;
    p.text(s, x, y, Align::Right, &l.head);
    y += s.height();
    p.text(b, x, y, Align::Right, &l.time);
    y += b.height();
    for t in &lines {
        p.text(s, x, y, Align::Right, t);
        y += s.height();
    }
    y += 6.;
    for (i, sec) in sectors.iter().enumerate() {
        let c = match sec {
            Sector::None => rgb(0x5d6368),
            Sector::Personal => rgb(0x35b85a),
            Sector::Slower => rgb(0xe8c025),
        };
        let bx = x - (3 - i) as f32 * (bar + 4.) + 4.;
        p.fill(rect(bx, y, bar, 6.), 2., c);
    }
    Some(r.bottom())
}

/// The streets around the player, north up.
fn radar(p: &mut Painter, m: &MapShape, state: &HudState, at: [f64; 2], r: Rect) {
    const SPAN: f32 = 640.;
    let k = r.w / SPAN;
    let center = Vec2::new(at[0] as f32, at[1] as f32);
    let mid = r.pos() + r.size() / 2.;
    let to = |v: Vec2| mid + (v - center) * k;
    let world = |x: f64, z: f64| Vec2::new(x as f32, z as f32);
    p.cv.save();
    p.cv.clip_rect(r.pos(), r.size(), 12.);
    p.fill(r, 12., rgba(23, 29, 33, 0.86));
    let near = |v: &[Vec2]| {
        let (lo, hi) = v
            .iter()
            .fold((Vec2::splat(1e9), Vec2::splat(-1e9)), |(a, b), &p| {
                (a.min(p), b.max(p))
            });
        let reach = Vec2::splat(SPAN * 0.5 + 20.);
        (lo - reach).cmple(center).all() && (hi + reach).cmpge(center).all()
    };
    for (pts, c) in &m.land {
        if near(pts) {
            let area: Vec<Vec2> = pts.iter().map(|&v| to(v)).collect();
            let [cr, cg, cb, _] = c.0;
            p.polygon(&area, Color([cr, cg, cb, 0.75]));
        }
    }
    for (pts, half, strip) in &m.streets {
        if near(pts) {
            let line: Vec<Vec2> = pts.iter().map(|&v| to(v)).collect();
            let w = (half * 2. * k).max(2.2);
            if *strip {
                p.line(&line, w + 2., rgb(0x171d21), false);
            }
            let c = if *strip { rgb(0xc8a45c) } else { rgb(0xa3adb4) };
            p.line(&line, w, c, false);
        }
    }
    if let Some((q, r)) = state.wanted.and_then(|q| q.search) {
        let c = to(world(q[0], q[1]));
        p.circle(c.x, c.y, r as f32 * k, rgba(47, 127, 224, 0.28));
    }
    if state.route.len() > 1 {
        let line: Vec<Vec2> = state.route.iter().map(|q| to(world(q[0], q[1]))).collect();
        p.line(&line, 4., rgb(0x3d95ff), false);
    }
    for d in &state.dots {
        let c = to(world(d.x, d.z));
        // Points outside stay on the edge.
        let e = r.size() / 2. - Vec2::splat(8.);
        let c = mid + (c - mid).clamp(-e, e);
        p.circle(c.x, c.y, d.r * 0.62 + 1.2, css(d.edge));
        p.circle(c.x, c.y, d.r * 0.62 - 0.6, css(&d.fill));
    }
    p.cv.restore();
}

/// Stars of the chase, under the top edge.
fn wanted(p: &mut Painter, q: &state::WantedState, a: Rect, split: bool) {
    let r = if split { 11. } else { 16. };
    let (x, y) = (a.cx(), a.y + if split { 26. } else { 40. });
    let back = rect(x - r * 4.6, y - r * 1.5, r * 9.2, r * 3.);
    p.fill(back, 10., rgba(15, 17, 19, 0.55));
    // Blinks without a clock of its own: the search circle grows steadily.
    let on = q.search.is_none_or(|(_, r)| (r / 6.) as i64 % 2 == 0);
    for i in 0..3u8 {
        let mid = Vec2::new(x + (f32::from(i) - 1.) * r * 2.7, y);
        let c = match (i < q.stars, on) {
            (true, true) => rgb(0xffd23c),
            (true, false) => rgb(0x9aa3aa),
            _ => rgba(255, 255, 255, 0.16),
        };
        // Five triangles and the middle: the polygon filler wants convex shapes.
        let at = |k: usize, r: f32| {
            let t = k as f32 * std::f32::consts::PI / 5. - std::f32::consts::FRAC_PI_2;
            mid + Vec2::new(t.cos(), t.sin()) * r
        };
        for k in 0..5 {
            let tip = [
                mid,
                at(2 * k + 9, r * 0.42),
                at(2 * k, r),
                at(2 * k + 1, r * 0.42),
            ];
            p.polygon(&tip, c);
        }
    }
    if q.caught > 0.02 {
        let bar = rect(back.x, back.bottom() + 6., back.w, 6.);
        p.fill(bar, 3., rgba(15, 17, 19, 0.6));
        p.fill(rect(bar.x, bar.y, bar.w * q.caught.min(1.), bar.h), 3., RED);
    }
}

fn minimap(p: &mut Painter, m: &MapShape, dots: &[Dot], r: Rect) {
    let k = r.w / 360.;
    let to = |v: Vec2| r.pos() + v * k;
    let pts: Vec<Vec2> = m.pts.iter().map(|&v| to(v)).collect();
    p.line(&pts, 15. * k, rgba(16, 18, 20, 0.85), true);
    p.line(&pts, 6. * k, WHITE, true);
    let (s, t) = m.start;
    let normal = Vec2::new(t.y, -t.x) * 40.;
    let end = |v: Vec2| to(v * m.k + m.off);
    p.line(&[end(s + normal), end(s - normal)], 5. * k, RED, false);
    for d in dots {
        let c = to(m.map(d.x, d.z));
        p.circle(c.x, c.y, (d.r + 1.25) * k, css(d.edge));
        p.circle(c.x, c.y, (d.r - 1.25) * k, css(&d.fill));
    }
}

fn dash(p: &mut Painter, state: &HudState, a: Rect, narrow: bool, split: bool) {
    let Some(d) = &state.dash else { return };
    let (w, padx, pady, gear, spd) = if split {
        (190., 12., 8., 46., 36.)
    } else if narrow {
        (160., 10., 8., 40., 32.)
    } else {
        (250., 16., 12., 68., 52.)
    };
    let inner = w - 2. * padx;
    // Tags wrap in rows.
    let ts = style(13., 600, WHITE);
    let mut placed = Vec::new();
    let (mut tx, mut row) = (0., 0);
    for (t, k) in &state.tags {
        let tw = p.measure(ts, t) + 14.;
        if tx + tw > inner && tx > 0. {
            tx = 0.;
            row += 1;
        }
        placed.push((t, *k, tx, row, tw));
        tx += tw + 4.;
    }
    let tags_h = (row as f32 * 25.5 + 21.5).max(22.);
    let row_h = gear * 0.95;
    let h = 2. * pady + 9. + 6. + row_h + if d.ers.is_some() { 18. } else { 0. } + 8. + tags_h;
    let (x, y) = if split {
        (a.right() - w - 10., a.bottom() - h - 10.)
    } else if narrow {
        (a.cx() - w / 2., a.bottom() - h - 10.)
    } else {
        (a.right() - w - 20., a.bottom() - h - 20.)
    };
    p.fill(rect(x, y, w, h), 10., ASPH);
    let (x, mut y) = (x + padx, y + pady);
    let lamp = (inner - 14. * 3.) / 15.;
    for i in 0..15 {
        let c = if i >= d.revs {
            rgb(0x454a4f)
        } else if i < 6 {
            rgb(0x34c25c)
        } else if i < 11 {
            rgb(0xff3524)
        } else {
            rgb(0x3f7dff)
        };
        p.fill(rect(x + i as f32 * (lamp + 3.), y, lamp, 9.), 2., c);
    }
    y += 15.;
    let g = style(gear, 800, WHITE).lh(0.95).shadowed().num();
    p.text(g, x, y, Align::Left, &d.gear);
    let unit = style(14., 400, rgb(0xcdd2d6)).lh(1.).shadowed();
    let v = style(spd, 700, WHITE).lh(0.95).shadowed().num();
    p.text(
        v,
        x + inner,
        y + row_h - 14. - v.height(),
        Align::Right,
        &d.kmh.to_string(),
    );
    p.text(unit, x + inner, y + row_h - 14., Align::Right, "km/h");
    y += row_h;
    if let Some((fill, bright, flight)) = d.ers {
        y += 8.;
        p.fill(rect(x, y, inner, 10.), 3., rgb(0x454a4f));
        let c = if bright {
            WHITE
        } else if flight {
            rgb(0x4fe0c4)
        } else {
            rgb(0xffd21f)
        };
        p.fill(rect(x, y, inner * fill.clamp(0., 1.), 10.), 3., c);
        y += 10.;
    }
    y += 8.;
    for (t, k, tx, row, tw) in placed {
        let r = rect(x + tx, y + row as f32 * 25.5, tw, 21.5);
        let (bg, fg) = match k {
            Tag::Plain => (rgb(0x454a4f), WHITE),
            Tag::On => (WHITE, INK),
            Tag::Bad => (RED, WHITE),
        };
        p.fill(r, 3., bg);
        p.center(ts.color(fg), r, t);
    }
}

/// `dmgMap`: the car from above on a 180x300 canvas.
fn damage(p: &mut Painter, d: &DamageState, mut r: Rect) {
    let k = r.w / 180.;
    // The tyre model needs a column of figures on each side of the car.
    let side = if d.tyres.is_some() { r.w * 0.36 } else { 0. };
    r.x -= side;
    let at = |x: f32, y: f32, w: f32, h: f32| rect(r.x + x * k, r.y + y * k, w * k, h * k);
    p.fill(rect(r.x - side, r.y, r.w + 2. * side, r.h), 16. * k, ASPH);
    let color = |v: f64| {
        if v < 0.04 {
            return rgb(0xe9ecee);
        }
        // hsl(52-52t 92% 52%)
        let h = (52. - 52. * (v * 1.3).min(1.)) as f32;
        let (s, l) = (0.92f32, 0.52f32);
        let f = |n: f32| {
            let q = (n + h / 30.) % 12.;
            l - s * l.min(1. - l) * (q - 3.).min(9. - q).clamp(-1., 1.)
        };
        f1_render::Color([f(0.), f(8.), f(4.), 1.])
    };
    let [front, rear, left, right, engine] = d.parts;
    let mut part = |x, y, w, h, v, radius: f32| p.fill(at(x, y, w, h), radius * k, color(v));
    if d.f1 {
        part(40., 20., 100., 13., front, 5.);
        part(82., 36., 16., 50., front * 0.8, 5.);
        part(54., 128., 20., 76., left, 5.);
        part(106., 128., 20., 76., right, 5.);
        part(77., 90., 26., 116., engine, 5.);
        part(52., 266., 76., 16., rear, 5.);
        part(80., 210., 20., 52., rear * 0.8, 5.);
    } else {
        part(52., 24., 76., 50., front, 20.);
        part(52., 80., 16., 140., left, 5.);
        part(112., 80., 16., 140., right, 5.);
        part(72., 80., 36., 140., engine, 5.);
        part(52., 226., 76., 50., rear, 14.);
    }
    for (i, w) in d.wheels.iter().enumerate() {
        let x = if i % 2 == 1 { 136. } else { 20. };
        let y = if w.front { 52. } else { 204. };
        let sim = d.tyres.map(|t| t[i]);
        let c = if w.lost {
            rgb(0x3a3f43)
        } else if let Some(t) = sim {
            match t.state {
                TempState::Cold => rgb(0x5aa7e8),
                TempState::Ok => rgb(0x39b75f),
                TempState::Hot => rgb(0xe0352b),
            }
        } else if w.temp < 70. {
            rgb(0x5aa7e8)
        } else if w.temp < 118. {
            rgb(0x39b75f)
        } else if w.temp < 138. {
            rgb(0xe9b21d)
        } else {
            rgb(0xe0352b)
        };
        p.fill(at(x, y, 24., 50.), 6. * k, c);
        p.fill(
            at(x, y, 24., 50. * w.wear.clamp(0., 1.) as f32),
            0.,
            rgba(0, 0, 0, 0.45),
        );
        if let Some(t) = sim.filter(|_| !w.lost) {
            let size = (side * 0.42).clamp(9., 12.);
            let (x, align) = if i % 2 == 1 {
                (r.right() + side - 4., Align::Right)
            } else {
                (r.x - side + 4., Align::Left)
            };
            let y = r.y + y * k + 2.;
            let worn = if t.wear > 0.6 { rgb(0xe0352b) } else { WHITE };
            p.text(
                style(size, 700, WHITE),
                x,
                y,
                align,
                &format!("{:.0}°", t.temp),
            );
            p.text(
                style(size, 400, worn),
                x,
                y + size + 3.,
                align,
                &format!("{:.0}%", t.wear * 100.),
            );
        }
    }
}

fn lights(p: &mut Painter, lit: u32, a: Rect, split: bool) {
    let (size, gap, px, py, top) = if split {
        (30., 8., 12., 8., 0.18)
    } else {
        (46., 12., 18., 12., 0.12)
    };
    let w = 5. * size + 4. * gap + 2. * px;
    let r = rect(a.cx() - w / 2., a.y + a.h * top, w, size + 2. * py);
    p.fill(r, 10., rgb(0x101214));
    for i in 0..5 {
        let x = r.x + px + i as f32 * (size + gap) + size / 2.;
        if i < lit {
            for (grow, alpha) in [(13., 0.08), (8., 0.14), (4., 0.25)] {
                p.circle(x, r.cy(), size / 2. + grow, rgba(255, 36, 19, alpha));
            }
            p.circle(x, r.cy(), size / 2., rgb(0xff2413));
        } else {
            p.circle(x, r.cy(), size / 2., rgb(0x2b0f0d));
        }
    }
}

fn prompts(
    p: &mut Painter,
    state: &HudState,
    a: Rect,
    split: bool,
    click: Option<Vec2>,
) -> Option<HudClick> {
    let font = if split { 14. } else { 15. };
    let kbd = style(15., 700, INK).lh(1.3).num();
    let text = style(font, 600, WHITE);
    let max = a.w * 0.9;
    // (prompt, key width, width)
    let items: Vec<_> = state
        .prompts
        .iter()
        .map(|q| {
            let kw = p.measure(kbd, &q.key) + 18.;
            let w = kw + p.measure(text, &q.text) + 8. + 8. + 13.;
            (q, kw, w)
        })
        .collect();
    let mut rows: Vec<(Vec<usize>, f32)> = Vec::new();
    for (i, (_, _, w)) in items.iter().enumerate() {
        match rows.last_mut() {
            Some(r) if r.1 + 8. + w <= max => {
                r.0.push(i);
                r.1 += 8. + w;
            }
            _ => rows.push((vec![i], *w)),
        }
    }
    let bottom = a.bottom() - a.h * if split { 0.30 } else { 0.27 };
    let total = rows.len() as f32 * 52. - 8.;
    let mut hit = None;
    for (j, (row, width)) in rows.iter().enumerate() {
        let mut x = a.cx() - width / 2.;
        let y = bottom - total + j as f32 * 52.;
        for &i in row {
            let (q, kw, w) = items[i];
            let button = q.kind != PromptKind::Hint;
            let r = rect(x, y, w, 44.);
            let (bg, fg, kbg, kfg) = match q.kind {
                PromptKind::Hint => (ASPH, WHITE, WHITE, INK),
                PromptKind::Tow => (WHITE, INK, INK, WHITE),
                PromptKind::Again => (RED, WHITE, WHITE, RED),
            };
            p.fill(r, 7., bg);
            let key = rect(r.x + 8., r.cy() - 11.5, kw, 23.);
            p.fill(key, 4., kbg);
            p.center(kbd.color(kfg), key, &q.key);
            let mut s = text.color(fg);
            if button {
                s.weight = 700;
            }
            p.text(
                s,
                key.right() + 8.,
                r.cy() - s.height() / 2.,
                Align::Left,
                &q.text,
            );
            if button && click.is_some_and(|c| r.contains(c)) {
                hit = Some(if q.kind == PromptKind::Tow {
                    HudClick::Tow
                } else {
                    HudClick::Again
                });
            }
            x += w + 8.;
        }
    }
    hit
}

/// 돈가방이 차는 고리.
fn bag_ring(p: &mut Painter, c: Vec2, fill: f32) {
    const R: f32 = 34.;
    p.circle(c.x, c.y, R + 8., ASPH);
    let mut arc = |to: f32, color| {
        let mut path = PathBuilder::default();
        let n = (to * 48.).ceil().max(1.) as usize;
        for i in 0..=n {
            let t = to * i as f32 / n as f32 * std::f32::consts::TAU;
            let q = c + Vec2::new(t.sin(), -t.cos()) * R;
            if i == 0 {
                path.move_to(q);
            } else {
                path.line_to(q);
            }
        }
        p.cv.stroke_path(&path, 7., LineCap::Round, LineJoin::Round, color);
    };
    arc(1., rgb(0x4a4f55));
    arc(fill.clamp(0.01, 1.), rgb(0xffc93c));
    let s = style(17., 800, WHITE).num();
    let at = rect(c.x - R, c.y - 12., R * 2., 24.);
    p.center(s, at, &format!("{}%", (fill * 100.).round()));
}

/// A filled map pin with its tip at `tip` (big map destination).
pub(crate) fn pin(p: &mut Painter, tip: Vec2, k: f32) {
    let at = |x: f32, y: f32| tip + Vec2::new(x, y) * k;
    let mut path = PathBuilder::default();
    path.move_to(tip);
    path.cubic_to(at(-24., -26.), at(-16., -50.), at(0., -50.));
    path.cubic_to(at(16., -50.), at(24., -26.), tip);
    path.close();
    p.cv.fill_path(&path, rgb(0x1f7bff));
    p.cv.stroke_path(&path, 3. * k, LineCap::Round, LineJoin::Round, WHITE);
    let c = at(0., -31.);
    p.circle(c.x, c.y, 7. * k, WHITE);
}

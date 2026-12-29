//! `bigmap.js`: the whole circuit; with autopilot a click sets the target.
use super::{pin, MapShape};
use crate::gui::{id, Gui, Kind};
use crate::paint::*;
use f1_core::city::{plan::PLACES, warp};
use f1_core::track::Track;
use f1_core::world::{PlayerMode, World};
use f1_render::Vec2;

/// The map canvas of the original.
const W: f32 = 1100.;
const H: f32 = 820.;
/// Half the width of the city with its motorway.
const TOWN: f32 = 2260.;

/// What a pad does on the map this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct MapPad {
    /// The left stick, x right and y down.
    pub stick: Vec2,
    /// A: pick the point under the cursor.
    pub pick: bool,
    /// B.
    pub close: bool,
    /// LB shows the whole world, RB the town.
    pub town: Option<bool>,
    pub dt: f32,
}

#[derive(Default)]
pub struct BigMap {
    pub on: bool,
    /// The pad's cursor, from the middle of the map canvas.
    cursor: Vec2,
    pub pad: Option<MapPad>,
    /// The town of the open city fills the map; it opens with the whole world.
    close: bool,
    shape: Option<(String, MapShape)>,
}

impl BigMap {
    pub fn toggle(&mut self) {
        self.on = !self.on;
        self.close = false;
        self.cursor = Vec2::ZERO;
    }

    fn shape(&mut self, t: &Track) -> MapShape {
        if self.shape.as_ref().is_none_or(|s| s.0 != t.id) {
            let s = MapShape::new(t, Vec2::new(1000., 720.), Vec2::new(550., 410.), 2);
            self.shape = Some((t.id.clone(), s));
        }
        self.shape
            .as_ref()
            .map(|s| s.1.clone())
            .unwrap_or_else(|| unreachable!())
    }

    /// Draw it; returns a picked world position `(x, z)`.
    pub fn draw(&mut self, g: &mut Gui, p: &mut Painter, w: &World) -> Option<(f64, f64)> {
        if !self.on {
            return None;
        }
        let mut m = self.shape(&w.track);
        let size = g.size;
        g.layer = 1;
        p.fill(rect(0., 0., size.x, size.y), 0., rgba(15, 17, 19, 0.6));
        // The canvas takes the card's width and at most 86% of the window's
        // height; the circuit is fitted into the middle of it.
        let width = (size.x * 0.94).min(1000.);
        let canvas = Vec2::new(
            width - 28.,
            ((width - 28.) * H / W).min(size.y * 0.86 - 70.),
        );
        let k = (canvas.x / W).min(canvas.y / H);
        let card = rect(
            (size.x - width) / 2.,
            (size.y - canvas.y - 72.) / 2.,
            width,
            canvas.y + 72.,
        );
        p.fill(card, 12., rgb(0x171b1f));
        let name = style(20., 800, WHITE);
        let nw = p.text(
            name,
            card.x + 16.,
            card.y + 13.,
            Align::Left,
            w.track.meta.name,
        );
        let close = rect(card.right() - 82., card.y + 8., 68., 44.);
        if g.button(p, id("mapClose"), close, "닫기", Kind::Soft) {
            self.on = false;
        }
        let player = w.player();
        let car = player
            .car
            .filter(|_| player.mode == PlayerMode::Drive)
            .and_then(|i| w.index_of(i));
        let me = match (&player.ped, car) {
            (Some(q), None) => Some((q.ped.p[0], q.ped.p[2])),
            (_, Some(i)) => Some((w.cars[i].p[0], w.cars[i].p[2])),
            _ => None,
        };
        let close = w.track.roam && self.close;
        if w.track.roam {
            let r = rect(card.right() - 192., card.y + 8., 104., 44.);
            let text = if close {
                "전체 보기"
            } else {
                "시내 보기"
            };
            if g.button(p, id("mapZoom"), r, text, Kind::Soft) {
                self.close = !close;
            }
        }
        if close {
            m.k = (1000. / (2. * TOWN)).max(m.k);
            m.off = Vec2::new(550., 410.) - Vec2::new(0., -950.) * m.k;
        }
        let ap = w
            .fsd_car()
            .and_then(|id| w.index_of(id))
            .and_then(|i| w.entries[i].ap.as_ref().map(|a| (i, a)));
        let hint = match ap {
            _ if w.track.roam => match &w.guide {
                None => "가고 싶은 곳을 누르면 길을 알려 드립니다".into(),
                Some(g) if g.left >= 1000. => format!("목적지까지 {:.1}km", g.left / 1000.),
                Some(g) => format!("목적지까지 {:.0}m", g.left),
            },
            None => String::new(),
            Some((i, a)) => match a.dest {
                None => "가고 싶은 곳을 누르세요".into(),
                Some(_) if a.arr => "도착했습니다. 다른 곳을 누르면 다시 출발합니다".into(),
                Some(d) => {
                    let n = w.track.n;
                    let left = ((d.i + n - w.cars[i].loc.i) % n) as f64 * w.track.ds;
                    if left >= 1000. {
                        format!("목적지까지 {:.1}km", left / 1000.)
                    } else {
                        format!("목적지까지 {left:.0}m")
                    }
                }
            },
        };
        let s = style(15., 400, rgb(0xc0c6ca));
        let room = if w.track.roam { 230. } else { 120. };
        p.clipped(s, card.x + 28. + nw, card.y + 17., width - nw - room, &hint);

        let area = rect(card.x + 14., card.y + 58., canvas.x, canvas.y);
        let origin = area.pos() + (canvas - Vec2::new(W, H) * k) / 2.;
        p.fill(area, 8., rgb(0x39463a));
        p.cv.save();
        p.cv.clip_rect(area.pos(), area.size(), 0.);
        let to = |v: Vec2| origin + v * k;
        for (area, c) in &m.land {
            let area: Vec<Vec2> = area.iter().map(|&v| to(v * m.k + m.off)).collect();
            p.polygon(&area, *c);
        }
        for (line, half, strip) in &m.streets {
            let line: Vec<Vec2> = line.iter().map(|&v| to(v * m.k + m.off)).collect();
            let c = if *strip { rgb(0xd8b266) } else { rgb(0xdfe4e7) };
            p.line(&line, (half * 2. * m.k).max(5.) * k, c, false);
        }
        if let Some(g) = &w.guide {
            let at = |q: &[f64; 2]| to(m.map(q[0], q[1]));
            let line: Vec<Vec2> = g.route.iter().map(at).collect();
            if line.len() > 1 {
                p.line(&line, 6. * k, rgb(0x1f7bff), false);
            }
            pin(p, at(&g.to), k);
        }
        // The open city shows its streets instead of a circuit.
        let pts: Vec<Vec2> = m.pts.iter().map(|&v| to(v)).collect();
        if !w.track.roam {
            p.line(&pts, (m.road + 8.) * k, rgb(0x000000), true);
            p.line(&pts, m.road * k, rgb(0xe9ecef), true);
            let (s0, t) = m.start;
            let normal = Vec2::new(t.y, -t.x) * (14. / m.k);
            p.line(
                &[
                    to((s0 - normal) * m.k + m.off),
                    to((s0 + normal) * m.k + m.off),
                ],
                6. * k,
                RED,
                false,
            );
        }
        if let Some((i, a)) = ap {
            if let Some(d) = a.dest.filter(|_| !a.arr) {
                let n = w.track.n;
                let i0 = w.cars[i].loc.i;
                let len = (d.i + n - i0) % n;
                let route: Vec<Vec2> = (0..=len)
                    .step_by(2)
                    .map(|q| {
                        let j = (i0 + q) % n;
                        to(Vec2::new(w.track.px[j], w.track.pz[j]) * m.k + m.off)
                    })
                    .collect();
                p.line(&route, (m.road * 0.5).max(5.) * k, rgb(0x1f7bff), false);
            }
        }
        let dot = |p: &mut Painter, at: Vec2, r: f32, c| {
            p.circle(at.x, at.y, (r + 1.5) * k, WHITE);
            p.circle(at.x, at.y, (r - 1.5) * k, c);
        };
        for (i, c) in w.cars.iter().enumerate() {
            if Some(i) != car && !w.track.roam && (w.entries[i].driver.is_some() || c.speed > 1.) {
                dot(p, to(m.map(c.p[0], c.p[2])), 7., rgb(0x6b747b));
            }
        }
        if let Some((x, z)) = me {
            dot(p, to(m.map(x, z)), 11., RED);
        }
        if w.track.roam {
            let s = style((17. * k).clamp(11., 16.), 700, WHITE);
            let edge = s.color(rgba(15, 17, 19, 0.8));
            // A name that would cover an earlier one moves up or down.
            let mut taken: Vec<Rect> = vec![];
            let mut name = |p: &mut Painter, x: f32, y: f32, text: &str| {
                let (w, h) = (p.measure(s, text), s.height());
                let y = [0., 1., -1., 2., -2.]
                    .map(|i| y + i * h)
                    .into_iter()
                    .find(|&y| {
                        let free = |r: &Rect| {
                            x > r.right() || x + w < r.x || y >= r.bottom() || y + h <= r.y
                        };
                        taken.iter().all(free)
                    })
                    .unwrap_or(y);
                taken.push(rect(x, y, w, h));
                for (dx, dy) in [(-1.2, 0.), (1.2, 0.), (0., -1.2), (0., 1.2)] {
                    p.text(edge, x + dx, y + dy, Align::Left, text);
                }
                p.text(s, x, y, Align::Left, text);
            };
            for v in w.track.city.iter().flat_map(|c| &c.venues) {
                let q = to(m.map(v.c[0], v.c[1]));
                dot(p, q, 9., css(super::state::venue_colour(v.kind)));
                if close {
                    name(p, q.x + 12. * k, q.y - s.height() / 2., v.name);
                }
            }
            let places = PLACES.iter().map(|&(name, u, v)| (name, warp(u, v)));
            let circuits = w.track.city.iter().flat_map(|c| &c.circuits).map(|c| {
                let r = c.rect;
                (c.track.meta.name, [(r[0] + r[2]) / 2., (r[1] + r[3]) / 2.])
            });
            // From afar only what helps to find the way to a circuit.
            let places = places
                .enumerate()
                .filter(|&(i, (name, _))| close || i == 0 || name.ends_with("나들목"))
                .map(|q| q.1);
            for (text, q) in circuits.chain(places) {
                let q = to(m.map(q[0], q[1]));
                let x = q.x - p.measure(s, text) / 2.;
                name(p, x, q.y - s.height() / 2., text);
            }
        }
        if let Some(d) = ap.and_then(|(_, a)| a.dest) {
            pin(p, to(m.map(d.x, d.z)), k);
        }
        p.cv.restore();

        if let Some(pad) = self.pad {
            let half = Vec2::new(W, H) / 2.;
            self.cursor = (self.cursor + pad.stick * (600. * pad.dt)).clamp(-half, half);
            let at = origin + (half + self.cursor) * k;
            for (dx, dy) in [(1., 0.), (0., 1.)] {
                let arm = Vec2::new(dx, dy) * 14.;
                p.line(&[at - arm, at + arm], 4., rgba(15, 17, 19, 0.8), false);
                p.line(&[at - arm, at + arm], 2., WHITE, false);
            }
            let help = format!(
                "{} 커서   {} 목적지   {} 전체   {} 시내   {} 닫기",
                crate::pad::left_stick(),
                crate::pad::button(0),
                crate::pad::button(4),
                crate::pad::button(5),
                crate::pad::button(1),
            );
            let s = style(14., 600, WHITE).shadowed();
            p.text(s, area.cx(), area.bottom() - 28., Align::Center, &help);
            if let Some(town) = pad.town {
                self.close = town;
            }
            if pad.close {
                self.on = false;
            }
            if pad.pick {
                let q = ((at - origin) / k - m.off) / m.k;
                return Some((f64::from(q.x), f64::from(q.y)));
            }
        }
        if g.ptr.pressed && g.over(area) {
            let q = ((g.ptr.pos - origin) / k - m.off) / m.k;
            return Some((f64::from(q.x), f64::from(q.y)));
        }
        if g.ptr.pressed && !card.contains(g.ptr.pos) {
            self.on = false;
        }
        None
    }
}

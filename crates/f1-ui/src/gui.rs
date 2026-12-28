//! Immediate mode widgets styled after `game.css`: pointer, keyboard and pad
//! focus, scrolling, text fields with a Korean IME, pop-ups.
use crate::hangul::{key_edit, Edit, Editor};
use crate::input::*;
use crate::paint::*;
use f1_render::{Paint, Vec2};
use std::collections::HashMap;

pub type Id = u64;

pub fn id(s: &str) -> Id {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

pub fn idx(s: &str, i: usize) -> Id {
    id(s).wrapping_mul(31).wrapping_add(i as u64 + 1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Next,
    Prev,
    Activate,
    Back,
    TabNext,
    TabPrev,
}

#[derive(Clone, Copy)]
struct Node {
    id: Id,
    rect: Rect,
    layer: u8,
    /// Left and right change the value instead of moving.
    adjust: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Scroll {
    pub off: f32,
    max: f32,
    view: Rect,
    layer: u8,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Resp {
    pub hover: bool,
    /// Held by the pointer.
    pub active: bool,
    /// Show the keyboard focus ring.
    pub ring: bool,
    pub clicked: bool,
    /// Left/right steps from keys or pad.
    pub step: i32,
}

enum Popup {
    Select {
        owner: Id,
        at: Rect,
        items: Vec<String>,
        sel: usize,
    },
    Color {
        owner: Id,
        hsv: [f32; 3],
    },
}

/// The on-screen keyboard is for pad users.
struct Edited {
    id: Id,
    ed: Editor,
    pad: bool,
    shift: bool,
}

#[derive(Default)]
pub struct Gui {
    pub focus: Option<Id>,
    ring: bool,
    /// The last input came from the keyboard or a pad, not the pointer.
    by_keys: bool,
    active: Option<Id>,
    nodes: Vec<Node>,
    prev: Vec<Node>,
    /// Layer new widgets belong to: page 0, dialog 1, pop-up 2.
    pub layer: u8,
    top: u8,
    clips: Vec<Rect>,
    scroll_stack: Vec<(Id, f32)>,
    scrolls: HashMap<Id, Scroll>,
    drag: Option<(Id, f32, f32, bool)>,
    activate: Option<Id>,
    step: Option<(Id, i32)>,
    reveal: Option<Id>,
    edit: Option<Edited>,
    korean: bool,
    popup: Option<Popup>,
    picked: Option<(Id, usize)>,
    color: Option<(Id, String)>,
    /// The pointer is over something clickable.
    pub hand: bool,
    pub size: Vec2,
    /// Seconds, for the caret blink.
    pub time: f32,
    repeat: Option<(u16, f32)>,
    keys_now: Vec<u16>,
    /// Raw events of this frame, copied so widgets need no access to devices.
    pub ptr: Pointer,
    presses: Vec<Press>,
    device: Device,
    shift: bool,
}

fn key_nav(hid: u16, shift: bool) -> Option<Nav> {
    Some(match code_name(hid).as_str() {
        "ArrowUp" => Nav::Up,
        "ArrowDown" => Nav::Down,
        "ArrowLeft" => Nav::Left,
        "ArrowRight" => Nav::Right,
        "Tab" if shift => Nav::Prev,
        "Tab" => Nav::Next,
        "Enter" | "Space" | "NumpadEnter" => Nav::Activate,
        "Escape" => Nav::Back,
        "PageUp" => Nav::TabPrev,
        "PageDown" => Nav::TabNext,
        _ => return None,
    })
}

fn pad_nav(p: Press) -> Option<Nav> {
    Some(match p {
        Press::Pad(_, PAD_UP) | Press::Axis(_, AXIS_LY, 1) => Nav::Up,
        Press::Pad(_, PAD_DOWN) | Press::Axis(_, AXIS_LY, -1) => Nav::Down,
        Press::Pad(_, PAD_LEFT) | Press::Axis(_, AXIS_LX, -1) => Nav::Left,
        Press::Pad(_, PAD_RIGHT) | Press::Axis(_, AXIS_LX, 1) => Nav::Right,
        Press::Pad(_, PAD_A) => Nav::Activate,
        Press::Pad(_, PAD_B) => Nav::Back,
        Press::Pad(_, PAD_LB) => Nav::TabPrev,
        Press::Pad(_, PAD_RB) => Nav::TabNext,
        _ => return None,
    })
}

impl Gui {
    pub fn editing(&self) -> Option<Id> {
        self.edit.as_ref().map(|e| e.id)
    }

    pub fn popup_open(&self) -> bool {
        self.popup.is_some()
    }

    pub fn reset_focus(&mut self) {
        self.focus = None;
        self.edit = None;
        self.popup = None;
        self.active = None;
    }

    pub fn scroll_top(&mut self, id: Id) {
        if let Some(s) = self.scrolls.get_mut(&id) {
            s.off = 0.;
        }
    }

    pub fn scroll_offset(&self, id: Id) -> f32 {
        self.scrolls.get(&id).map_or(0., |s| s.off)
    }

    pub fn set_scroll(&mut self, id: Id, off: f32) {
        self.scrolls.entry(id).or_default().off = off;
    }

    /// Start a frame. Returns the navigation the screen itself must handle
    /// (back and tab switching).
    pub fn begin(&mut self, d: &Devices, dt: f32) -> Vec<Nav> {
        self.time += dt;
        self.size = d.size;
        self.ptr = d.pointer;
        self.presses = d.presses.clone();
        self.device = d.last;
        self.shift = d.shift();
        self.hand = false;
        self.activate = None;
        self.step = None;
        self.prev = std::mem::take(&mut self.nodes);
        self.top = self.prev.iter().map(|n| n.layer).max().unwrap_or(0);
        self.layer = 0;
        self.clips.clear();
        self.scroll_stack.clear();
        if !d.pointer.down && !d.pointer.released {
            self.active = None;
            self.drag = None;
        }
        if d.pointer.pressed {
            self.ring = false;
            self.by_keys = false;
        } else if !d.presses.is_empty() {
            self.by_keys = true;
        }

        // Key repeat for editing and navigation.
        self.keys_now = d
            .presses
            .iter()
            .filter_map(|p| match p {
                Press::Key(k) => Some(*k),
                _ => None,
            })
            .collect();
        if let Some(&k) = self.keys_now.last() {
            self.repeat = Some((k, 0.45));
        }
        if let Some((k, t)) = self.repeat {
            if !d.keys.contains(&k) {
                self.repeat = None;
            } else if t - dt <= 0. && matches!(k, 42 | 76 | 79..=82) {
                self.keys_now.push(k);
                self.repeat = Some((k, 0.05));
            } else {
                self.repeat = Some((k, t - dt));
            }
        }

        let mut navs = Vec::new();
        for k in self.keys_now.clone() {
            if self.edit.is_some() {
                self.edit_key(k);
            } else if let Some(n) = key_nav(k, self.shift) {
                navs.push(n);
            }
        }
        for n in d.presses.iter().filter_map(|&p| pad_nav(p)) {
            if let Some(e) = &mut self.edit {
                match n {
                    Nav::Back => self.edit = None,
                    _ if !e.pad => e.pad = true,
                    _ => navs.push(n),
                }
            } else {
                navs.push(n);
            }
        }
        let mut out = Vec::new();
        for n in navs {
            match n {
                Nav::Back if self.popup.is_some() => self.popup = None,
                Nav::Back | Nav::TabNext | Nav::TabPrev => out.push(n),
                Nav::Activate => {
                    self.ring = true;
                    self.activate = self.focus;
                }
                n => self.navigate(n),
            }
        }

        // Right stick and wheel scroll the area of the top layer under the
        // pointer, or the first one.
        let stick = d
            .pads
            .values()
            .map(|p| p.axes[AXIS_RY as usize])
            .find(|v| v.abs() > 0.3)
            .unwrap_or(0.);
        let amount = d.wheel - stick * dt * 900.;
        if amount != 0. {
            let top = self.top;
            let pos = d.pointer.pos;
            let pick = self
                .scrolls
                .iter()
                .filter(|(_, s)| s.layer == top && s.max > 0.)
                .max_by_key(|(_, s)| u8::from(s.view.contains(pos)))
                .map(|(&k, _)| k);
            if let Some(s) = pick.and_then(|k| self.scrolls.get_mut(&k)) {
                s.off = (s.off + amount).clamp(0., s.max);
            }
        }
        // Dragging a list scrolls it.
        if let Some((sid, y0, off0, moved)) = self.drag {
            let dy = d.pointer.pos.y - y0;
            if let Some(s) = self.scrolls.get_mut(&sid) {
                if moved || dy.abs() > 8. {
                    s.off = (off0 - dy).clamp(0., s.max);
                    self.drag = Some((sid, y0, off0, true));
                    self.active = None;
                }
            }
        }
        out
    }

    fn navigate(&mut self, n: Nav) {
        self.ring = true;
        let top = self.top;
        let list: Vec<Node> = self
            .prev
            .iter()
            .copied()
            .filter(|x| x.layer == top)
            .collect();
        if list.is_empty() {
            return;
        }
        let cur = list.iter().position(|x| Some(x.id) == self.focus);
        let Some(i) = cur else {
            self.focus = Some(list[0].id);
            self.reveal = self.focus;
            return;
        };
        let c = list[i];
        if c.adjust && matches!(n, Nav::Left | Nav::Right) {
            self.step = Some((c.id, if n == Nav::Left { -1 } else { 1 }));
            return;
        }
        let next = match n {
            Nav::Next => Some(list[(i + 1) % list.len()].id),
            Nav::Prev => Some(list[(i + list.len() - 1) % list.len()].id),
            _ => list
                .iter()
                .filter(|o| o.id != c.id)
                .filter_map(|o| score(c.rect, o.rect, n).map(|s| (s, o.id)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|s| s.1),
        };
        if let Some(next) = next {
            self.focus = Some(next);
            self.reveal = Some(next);
        }
    }

    fn clip(&self) -> Rect {
        self.clips
            .last()
            .copied()
            .unwrap_or(rect(0., 0., self.size.x, self.size.y))
    }

    /// Is the pointer over `r` in the current layer?
    pub fn over(&self, r: Rect) -> bool {
        self.ptr.inside && self.layer >= self.top && r.intersect(self.clip()).contains(self.ptr.pos)
    }

    /// Register a focusable control.
    pub fn control(&mut self, id: Id, r: Rect, adjust: bool) -> Resp {
        let scroll = self.scroll_stack.last().map(|s| s.0);
        self.nodes.push(Node {
            id,
            rect: r,
            layer: self.layer,
            adjust,
        });
        if self.reveal == Some(id) {
            if let Some(s) = scroll.and_then(|s| self.scrolls.get_mut(&s)) {
                if r.y < s.view.y + 8. {
                    s.off -= s.view.y + 8. - r.y;
                } else if r.bottom() > s.view.bottom() - 8. {
                    s.off += (r.bottom() - s.view.bottom() + 8.).min(r.y - s.view.y - 8.);
                }
                s.off = s.off.clamp(0., s.max);
            }
            self.reveal = None;
        }
        let hover = self.over(r);
        if hover {
            self.hand = true;
            if self.ptr.pressed {
                self.active = Some(id);
                self.focus = Some(id);
            }
        }
        let active = self.active == Some(id);
        let clicked = active && self.ptr.released && hover
            || self.activate == Some(id) && self.layer >= self.top;
        if clicked {
            self.activate = None;
        }
        Resp {
            hover,
            active,
            ring: self.ring && self.focus == Some(id),
            clicked,
            step: match self.step {
                Some((s, n)) if s == id => n,
                _ => 0,
            },
        }
    }

    /// Keep the pointer on a control once pressed (sliders).
    pub fn hold_drag(&mut self, id: Id) {
        if self.active == Some(id) {
            self.drag = None;
        }
    }

    /// Start a scrolling area; content is laid out from the returned y.
    pub fn begin_scroll(&mut self, p: &mut Painter, id: Id, view: Rect) -> f32 {
        let layer = self.layer;
        let pressed = self.ptr.pressed && self.over(view);
        let s = self.scrolls.entry(id).or_default();
        s.view = view;
        s.layer = layer;
        let off = s.off.clamp(0., s.max);
        s.off = off;
        if pressed && s.max > 0. {
            self.drag = Some((id, self.ptr.pos.y, off, false));
        }
        self.scroll_stack.push((id, view.y - off));
        self.clips.push(view.intersect(self.clip()));
        p.cv.save();
        p.cv.clip_rect(view.pos(), view.size(), 0.);
        view.y - off
    }

    /// End it, with the bottom of the content.
    pub fn end_scroll(&mut self, p: &mut Painter, bottom: f32) {
        p.cv.restore();
        self.clips.pop();
        let Some((id, start)) = self.scroll_stack.pop() else {
            return;
        };
        let Some(s) = self.scrolls.get_mut(&id) else {
            return;
        };
        let h = bottom - start;
        s.max = (h - s.view.h).max(0.);
        if s.max > 0. {
            let v = s.view;
            let len = (v.h * v.h / h).max(30.);
            let y = v.y + (v.h - len) * (s.off / s.max).clamp(0., 1.);
            p.fill(
                rect(v.right() - 8., y + 2., 6., len - 4.),
                3.,
                rgba(0, 0, 0, 0.28),
            );
        }
    }

    // --- widgets ---

    pub fn ring(&self, p: &mut Painter, r: Rect, radius: f32) {
        p.border(r.inset(-5.), radius + 5., 3., RED);
    }

    fn ringed(&self, p: &mut Painter, resp: Resp, r: Rect, radius: f32) {
        if resp.ring {
            self.ring(p, r, radius);
        }
    }

    pub fn button(&mut self, p: &mut Painter, id: Id, r: Rect, label: &str, kind: Kind) -> bool {
        let resp = self.control(id, r, false);
        let (bg, fg) = match kind {
            Kind::Soft => (if resp.hover { LINE } else { SOFT }, INK),
            Kind::Red => (if resp.hover { REDD } else { RED }, WHITE),
            Kind::Disabled => (rgb(0x8b9297), WHITE),
        };
        p.fill(r, 6., bg);
        let size = if r.h >= 56. {
            20.
        } else if r.h >= 52. {
            17.
        } else {
            16.
        };
        let weight = if r.h >= 56. { 700 } else { 600 };
        p.center(style(size, weight, fg), r, label);
        self.ringed(p, resp, r, 6.);
        resp.clicked && kind != Kind::Disabled
    }

    /// The segmented control. Returns the height used and the choice.
    pub fn seg(
        &mut self,
        p: &mut Painter,
        key: &str,
        r: Rect,
        labels: &[&str],
        sel: Option<usize>,
        wrap: bool,
    ) -> (f32, Option<usize>) {
        let inner_w = r.w - 8.;
        let n = labels.len();
        let per = if wrap {
            (((inner_w + 4.) / 96.).floor() as usize).clamp(1, n.max(1))
        } else {
            n
        };
        let rows = n.div_ceil(per.max(1));
        let st = style(15., 600, MUTE);
        let cw = (inner_w - 4. * (per as f32 - 1.)) / per as f32;
        // Rows are as tall as their longest wrapped label.
        let lines: Vec<Vec<String>> = labels.iter().map(|l| p.wrap(st, cw - 4., l)).collect();
        let heights: Vec<f32> = (0..rows)
            .map(|row| {
                lines
                    .iter()
                    .skip(row * per)
                    .take(per)
                    .map(|l| (l.len() as f32 * st.height() + 4.).max(40.))
                    .fold(40., f32::max)
            })
            .collect();
        let total = heights.iter().sum::<f32>() + 4. * (rows as f32 - 1.) + 8.;
        p.fill(rect(r.x, r.y, r.w, total), 8., SOFT);
        let mut picked = None;
        let mut y = r.y + 4.;
        for (row, &h) in heights.iter().enumerate() {
            for col in 0..per {
                let i = row * per + col;
                if i >= n {
                    break;
                }
                let b = rect(r.x + 4. + col as f32 * (cw + 4.), y, cw, h);
                let resp = self.control(idx(key, i), b, false);
                let on = sel == Some(i);
                if on {
                    p.shadow(b, 5., 1., 3., 0.22);
                    p.fill(b, 5., WHITE);
                }
                let s = style(15., 600, if on { INK } else { MUTE });
                let top = b.cy() - lines[i].len() as f32 * s.height() / 2.;
                for (k, l) in lines[i].iter().enumerate() {
                    p.text(s, b.cx(), top + k as f32 * s.height(), Align::Center, l);
                }
                self.ringed(p, resp, b, 5.);
                if resp.clicked {
                    picked = Some(i);
                }
            }
            y += h + 4.;
        }
        (total, picked)
    }

    /// A labelled range input. Returns a changed value.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(
        &mut self,
        p: &mut Painter,
        id: Id,
        r: Rect,
        label: &str,
        shown: &str,
        range: (f64, f64, f64),
        value: f64,
    ) -> Option<f64> {
        let (min, max, step) = range;
        let s = style(15., 400, INK);
        let out = style(15., 600, INK).num();
        let ow = p.measure(out, shown);
        p.text(out, r.right(), r.y, Align::Right, shown);
        let lines = p.wrap(s, r.w - ow - 10., label);
        for (i, l) in lines.iter().enumerate() {
            p.text(s, r.x, r.y + i as f32 * s.height(), Align::Left, l);
        }
        let top = r.y + lines.len() as f32 * s.height();
        let track = rect(r.x, top, r.w, 28.);
        let resp = self.control(id, track, true);
        self.hold_drag(id);
        let mut new = None;
        if resp.active && (self.ptr.down || self.ptr.released) {
            let t = f64::from((self.ptr.pos.x - r.x - 8.) / (r.w - 16.)).clamp(0., 1.);
            let v = min + ((t * (max - min)) / step).round() * step;
            new = Some(v.clamp(min, max));
        }
        if resp.step != 0 {
            // Long ranges move faster than one step.
            let by = step.max((max - min) / 100.);
            let by = (by / step).round() * step;
            new = Some((value + f64::from(resp.step) * by).clamp(min, max));
        }
        // Chrome's range input with an accent color.
        let t = ((value - min) / (max - min)).clamp(0., 1.) as f32;
        let cy = track.cy();
        let x = r.x + 8. + t * (r.w - 16.);
        let bar = rect(r.x, cy - 4., r.w, 8.);
        p.fill(bar, 4., rgb(0xefefef));
        p.border(bar, 4., 1., rgb(0xb2b2b2));
        p.fill(
            rect(r.x, cy - 4., x - r.x, 8.),
            4.,
            if resp.hover { REDD } else { RED },
        );
        p.circle(x, cy, 8., if resp.hover { REDD } else { RED });
        self.ringed(p, resp, track, 4.);
        new.map(|v| (v * 1e6).round() / 1e6).filter(|v| *v != value)
    }

    /// Height of [`Gui::slider`] for one label line.
    pub const SLIDER: f32 = 22.5 + 28.;

    /// A labelled switch row. Returns true when toggled.
    pub fn check(&mut self, p: &mut Painter, id: Id, r: Rect, label: &str, on: bool) -> bool {
        let resp = self.control(id, rect(r.x, r.y, r.w, 44.), false);
        p.text(style(15., 400, INK), r.x, r.y + 10.75, Align::Left, label);
        p.fill(rect(r.x, r.y + 43., r.w, 1.), 0., LINE);
        // The knob slides in 0.12s.
        let t = self.anim(id, if on { 1. } else { 0. });
        let sw = rect(r.right() - 46., r.y + 9., 46., 26.);
        p.fill(sw, 13., if on { RED } else { FIELD });
        p.circle(sw.x + 13. + 20. * t, sw.cy(), 10., WHITE);
        self.ringed(p, resp, sw, 13.);
        resp.clicked
    }

    fn anim(&mut self, id: Id, to: f32) -> f32 {
        thread_local!(static A: std::cell::RefCell<HashMap<Id, (f32, f32)>> = Default::default());
        let now = self.time;
        A.with(|a| {
            let mut a = a.borrow_mut();
            let e = a.entry(id).or_insert((to, now));
            let step = (now - e.1).clamp(0., 0.1) / 0.12;
            e.0 += (to - e.0).clamp(-step, step);
            e.1 = now;
            e.0
        })
    }

    pub fn swatches(
        &mut self,
        p: &mut Painter,
        key: &str,
        r: Rect,
        colors: &[&str],
        sel: usize,
    ) -> (f32, Option<usize>) {
        let per = (((r.w + 8.) / 52.) as usize).max(1);
        let mut picked = None;
        for (i, c) in colors.iter().enumerate() {
            let b = rect(
                r.x + (i % per) as f32 * 52.,
                r.y + (i / per) as f32 * 52.,
                44.,
                44.,
            );
            let resp = self.control(idx(key, i), b, false);
            let on = i == sel;
            let edge = if on { 3. } else { 1. };
            p.circle(b.cx(), b.cy(), 22. + edge, if on { RED } else { FIELD });
            p.circle(b.cx(), b.cy(), 22., WHITE);
            p.circle(b.cx(), b.cy(), 19., css(c));
            self.ringed(p, resp, b, 22.);
            if resp.clicked {
                picked = Some(i);
            }
        }
        (colors.len().div_ceil(per) as f32 * 52. - 8., picked)
    }

    fn edit_key(&mut self, k: u16) {
        let Some(e) = &mut self.edit else { return };
        let code = code_name(k);
        match code.as_str() {
            "Enter" | "NumpadEnter" | "Escape" => self.edit = None,
            "Tab" => {
                self.edit = None;
                self.navigate(if self.shift { Nav::Prev } else { Nav::Next });
            }
            c => {
                if let Some(edit) = key_edit(c, self.shift) {
                    e.ed.edit(edit);
                }
            }
        }
    }

    /// A text input. Returns the text when it changes.
    pub fn text_field(
        &mut self,
        p: &mut Painter,
        id: Id,
        r: Rect,
        value: &str,
        max: usize,
        placeholder: &str,
    ) -> Option<String> {
        let resp = self.control(id, r, false);
        let editing = self.editing() == Some(id);
        if !editing && resp.clicked {
            let korean = self.korean || value.is_empty() || !value.is_ascii();
            self.edit = Some(Edited {
                id,
                ed: Editor::new(value, max, korean),
                pad: self.device == Device::Pad,
                shift: false,
            });
        } else if editing && self.ptr.pressed && !resp.hover {
            let on_keys = self.edit.as_ref().is_some_and(|e| e.pad)
                && self.ptr.pos.y > self.size.y - KEYBOARD_H;
            if !on_keys {
                self.edit = None;
            }
        }
        p.fill(r, 6., WHITE);
        p.border(r, 6., 1., FIELD);
        let s = style(16., 400, INK);
        let inner = r.pad(12., 0.);
        let top = r.cy() - s.height() / 2.;
        let mut out = None;
        p.cv.save();
        p.cv.clip_rect(
            rect(r.x + 4., r.y, r.w - 8., r.h).pos(),
            rect(0., 0., r.w - 8., r.h).size(),
            0.,
        );
        if let Some(e) = self.edit.as_ref().filter(|e| e.id == id) {
            let text = e.ed.text();
            if text != value {
                out = Some(text.clone());
            }
            self.korean = e.ed.korean;
            let (before, composing) = e.ed.caret();
            let bw = p.measure(s, before);
            let cw = composing.map_or(0., |c| p.measure(s, &c.to_string()));
            let shift = (bw + cw - (inner.w - 30.)).max(0.);
            if composing.is_some() {
                p.fill(rect(inner.x + bw - shift, r.y + r.h - 12., cw, 2.), 0., INK);
            }
            p.text(s, inner.x - shift, top, Align::Left, &text);
            if self.time.fract() < 0.55 {
                p.fill(
                    rect(inner.x + bw + cw - shift, r.cy() - 10., 1., 20.),
                    0.,
                    INK,
                );
            }
        } else if value.is_empty() {
            p.text(
                s.color(rgb(0x757b81)),
                inner.x,
                top,
                Align::Left,
                placeholder,
            );
        } else {
            p.text(s, inner.x, top, Align::Left, value);
        }
        p.cv.restore();
        if self.editing() == Some(id) {
            let badge = rect(r.right() - 34., r.cy() - 12., 28., 24.);
            p.fill(badge, 4., SOFT);
            let label = if self.korean { "한" } else { "A" };
            p.center(style(13., 700, MUTE), badge, label);
            if self.over(badge) && self.ptr.pressed {
                if let Some(e) = &mut self.edit {
                    e.ed.edit(Edit::Toggle);
                }
            }
            p.border(r.inset(-5.), 11., 3., RED);
        } else if resp.ring {
            self.ring(p, r, 6.);
        }
        out
    }

    /// A drop-down. Returns a new choice.
    pub fn select(
        &mut self,
        p: &mut Painter,
        id: Id,
        r: Rect,
        items: &[&str],
        sel: usize,
    ) -> Option<usize> {
        let resp = self.control(id, r, false);
        p.fill(r, 6., WHITE);
        p.border(r, 6., 1., if resp.hover { rgb(0x8d9399) } else { FIELD });
        let s = style(16., 400, INK);
        p.clipped(
            s,
            r.x + 12.,
            r.cy() - s.height() / 2.,
            r.w - 40.,
            items.get(sel).unwrap_or(&""),
        );
        let c = Vec2::new(r.right() - 16., r.cy());
        p.line(
            &[
                c + Vec2::new(-5., -2.5),
                c + Vec2::new(0., 2.5),
                c + Vec2::new(5., -2.5),
            ],
            1.8,
            INK,
            false,
        );
        self.ringed(p, resp, r, 6.);
        if resp.clicked && self.popup.is_none() {
            self.popup = Some(Popup::Select {
                owner: id,
                at: r,
                items: items.iter().map(|s| s.to_string()).collect(),
                sel,
            });
            self.focus = Some(idx("popup", sel));
            self.reveal = self.focus;
        }
        match self.picked {
            Some((o, i)) if o == id => {
                self.picked = None;
                Some(i).filter(|&i| i != sel)
            }
            _ => None,
        }
    }

    /// A color input. Returns a new `#rrggbb`.
    pub fn color_field(&mut self, p: &mut Painter, id: Id, r: Rect, value: &str) -> Option<String> {
        let resp = self.control(id, r, false);
        p.fill(r, 6., WHITE);
        p.border(r, 6., 1., FIELD);
        p.fill(r.inset(6.), 2., css(value));
        p.border(r.inset(6.), 2., 1., rgb(0x777777));
        self.ringed(p, resp, r, 6.);
        if resp.clicked && self.popup.is_none() {
            let c = css(value).0;
            self.popup = Some(Popup::Color {
                owner: id,
                hsv: to_hsv([c[0], c[1], c[2]]),
            });
            self.focus = Some(idx("hsv", 0));
        }
        match &self.color {
            Some((o, _)) if *o == id => self.color.take().map(|c| c.1),
            _ => None,
        }
    }

    /// Draw pop-ups and the on-screen keyboard over everything else.
    pub fn end(&mut self, p: &mut Painter) {
        self.layer = 2;
        match self.popup.take() {
            Some(Popup::Select {
                owner,
                at,
                items,
                sel,
            }) => {
                let h = (items.len() as f32 * 32. + 8.).min(self.size.y * 0.6);
                let y = if at.bottom() + h > self.size.y - 8. {
                    (at.y - h).max(8.)
                } else {
                    at.bottom()
                };
                let r = rect(at.x, y, at.w.max(160.), h);
                p.shadow(r, 6., 6., 18., 0.3);
                p.fill(r, 6., WHITE);
                p.border(r, 6., 1., FIELD);
                let top = self.begin_scroll(p, id("popup"), r.pad(0., 4.));
                let mut keep = true;
                for (i, item) in items.iter().enumerate() {
                    let row = rect(r.x + 4., top + i as f32 * 32., r.w - 8., 32.);
                    let resp = self.control(idx("popup", i), row, false);
                    let on = resp.hover || resp.ring;
                    if on {
                        p.fill(row, 4., rgb(0x1967d2));
                    } else if i == sel {
                        p.fill(row, 4., LINE);
                    }
                    let s = style(15., 400, if on { WHITE } else { INK });
                    p.text(s, row.x + 8., row.y + 4.75, Align::Left, item);
                    if resp.clicked {
                        self.picked = Some((owner, i));
                        self.focus = Some(owner);
                        keep = false;
                    }
                }
                self.end_scroll(p, top + items.len() as f32 * 32.);
                if keep && !(self.ptr.pressed && !r.contains(self.ptr.pos)) {
                    self.popup = Some(Popup::Select {
                        owner,
                        at,
                        items,
                        sel,
                    });
                }
            }
            Some(Popup::Color { owner, mut hsv }) => {
                p.fill(
                    rect(0., 0., self.size.x, self.size.y),
                    0.,
                    rgba(15, 17, 19, 0.3),
                );
                let w = (self.size.x - 32.).min(320.);
                let r = rect((self.size.x - w) / 2., (self.size.y - 420.) / 2., w, 420.);
                p.fill(r, 12., WHITE);
                let inner = r.inset(18.);
                let square = rect(inner.x, inner.y, inner.w, 150.);
                let hue = from_hsv([hsv[0], 1., 1.]);
                let across = |a, b| Paint::Linear {
                    from: square.pos(),
                    to: Vec2::new(square.right(), square.y),
                    stops: vec![(0., a), (1., b)],
                };
                p.fill(square, 0., across(WHITE, hue));
                p.fill(
                    square,
                    0.,
                    Paint::Linear {
                        from: square.pos(),
                        to: Vec2::new(square.x, square.bottom()),
                        stops: vec![(0., rgba(0, 0, 0, 0.)), (1., rgba(0, 0, 0, 1.))],
                    },
                );
                let resp = self.control(idx("hsv", 9), square, false);
                if resp.active && self.ptr.down {
                    let q = (self.ptr.pos - square.pos()) / square.size();
                    hsv[1] = q.x.clamp(0., 1.);
                    hsv[2] = 1. - q.y.clamp(0., 1.);
                }
                let mark = square.pos() + Vec2::new(hsv[1], 1. - hsv[2]) * square.size();
                p.circle(mark.x, mark.y, 7., WHITE);
                p.circle(mark.x, mark.y, 5., from_hsv(hsv));
                let mut y = square.bottom() + 12.;
                for (i, (label, max)) in [("색조", 360.), ("채도", 100.), ("명도", 100.)]
                    .into_iter()
                    .enumerate()
                {
                    let k = if i == 0 { 1. } else { 100. };
                    let v = f64::from(hsv[i] * k);
                    let row = rect(inner.x, y, inner.w, Self::SLIDER);
                    let shown = format!("{v:.0}");
                    if let Some(v) =
                        self.slider(p, idx("hsv", i), row, label, &shown, (0., max, 1.), v)
                    {
                        hsv[i] = v as f32 / k;
                    }
                    y += Self::SLIDER + 4.;
                }
                let c = from_hsv(hsv).0;
                let hex = format!(
                    "#{:02x}{:02x}{:02x}",
                    (c[0] * 255.).round() as u8,
                    (c[1] * 255.).round() as u8,
                    (c[2] * 255.).round() as u8
                );
                self.color = Some((owner, hex));
                let ok = rect(inner.x, y + 6., inner.w, 44.);
                let close = self.button(p, id("hsvok"), ok, "확인", Kind::Red);
                if close || self.ptr.pressed && !r.contains(self.ptr.pos) {
                    self.focus = Some(owner);
                } else {
                    self.popup = Some(Popup::Color { owner, hsv });
                }
            }
            None => {}
        }
        if self.edit.as_ref().is_some_and(|e| e.pad) {
            self.keyboard(p);
        }
    }

    fn keyboard(&mut self, p: &mut Painter) {
        let Some((korean, shift)) = self.edit.as_ref().map(|e| (e.ed.korean, e.shift)) else {
            return;
        };
        let w = self.size.x.min(640.);
        let area = rect(
            (self.size.x - w) / 2.,
            self.size.y - KEYBOARD_H,
            w,
            KEYBOARD_H,
        );
        p.fill(area, 12., rgb(0x171b1f));
        let rows = ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"];
        let kw = (w - 16.) / 10.;
        let mut edit = None;
        let mut done = false;
        let mut toggle_shift = false;
        for (j, row) in rows.iter().enumerate() {
            let off = (10 - row.len()) as f32 * kw / 2.;
            for (i, c) in row.chars().enumerate() {
                let r = rect(
                    area.x + 8. + off + i as f32 * kw,
                    area.y + 8. + j as f32 * 46.,
                    kw - 4.,
                    42.,
                );
                let label = match crate::hangul::jamo(c, shift) {
                    Some(j) if korean => j.to_string(),
                    _ if shift => c.to_ascii_uppercase().to_string(),
                    _ => c.to_string(),
                };
                if self.key_cap(p, idx("osk", j * 10 + i), r, &label) {
                    edit = Some(if c.is_ascii_digit() {
                        Edit::Char(c)
                    } else {
                        Edit::Letter(c.to_ascii_uppercase(), shift)
                    });
                }
            }
        }
        let labels = ["Shift", "한/영", "띄어쓰기", "지우기", "완료"];
        let widths = [0.15, 0.15, 0.36, 0.17, 0.17];
        let mut x = area.x + 8.;
        for (i, (l, f)) in labels.iter().zip(widths).enumerate() {
            let r = rect(x, area.y + 8. + 4. * 46., (w - 16.) * f - 4., 42.);
            x += (w - 16.) * f;
            if self.key_cap(p, idx("oskf", i), r, l) {
                match i {
                    0 => toggle_shift = true,
                    1 => edit = Some(Edit::Toggle),
                    2 => edit = Some(Edit::Char(' ')),
                    3 => edit = Some(Edit::Backspace),
                    _ => done = true,
                }
            }
        }
        if !self
            .focus
            .is_some_and(|f| self.nodes.iter().any(|n| n.id == f && n.layer == 2))
        {
            self.focus = Some(idx("osk", 10));
            self.ring = true;
        }
        if let Some(e) = &mut self.edit {
            if let Some(x) = edit {
                e.ed.edit(x);
                if matches!(x, Edit::Letter(..)) {
                    e.shift = false;
                }
            }
            e.shift ^= toggle_shift;
        }
        if done {
            self.focus = self.edit.take().map(|e| e.id);
        }
    }

    fn key_cap(&mut self, p: &mut Painter, id: Id, r: Rect, label: &str) -> bool {
        let resp = self.control(id, r, false);
        let on = resp.hover || resp.ring;
        p.fill(r, 6., if on { RED } else { rgb(0x333a41) });
        p.center(style(16., 600, WHITE), r, label);
        resp.clicked
    }

    /// The layer of the focused control is gone; drop stale state.
    pub fn close_layer(&mut self) {
        self.popup = None;
        self.edit = None;
        self.active = None;
    }

    pub fn ring_visible(&self) -> bool {
        self.ring
    }

    pub fn show_ring(&mut self, id: Id) {
        self.focus = Some(id);
        self.ring = self.by_keys;
    }

    pub fn presses(&self) -> &[Press] {
        &self.presses
    }

    /// Key presses of this frame including repeats.
    pub fn keys(&self) -> &[u16] {
        &self.keys_now
    }
}

const KEYBOARD_H: f32 = 8. + 5. * 46. + 4.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Soft,
    Red,
    Disabled,
}

/// Cost of moving from `a` to `b` in a direction; `None` if not that way.
pub fn score(a: Rect, b: Rect, n: Nav) -> Option<f32> {
    let gap = |a0: f32, a1: f32, b0: f32, b1: f32| (b0 - a1).max(a0 - b1).max(0.);
    let (ahead, side, off) = match n {
        Nav::Up => (
            a.cy() - b.cy(),
            gap(a.x, a.right(), b.x, b.right()),
            a.cx() - b.cx(),
        ),
        Nav::Down => (
            b.cy() - a.cy(),
            gap(a.x, a.right(), b.x, b.right()),
            a.cx() - b.cx(),
        ),
        Nav::Left => (
            a.cx() - b.cx(),
            gap(a.y, a.bottom(), b.y, b.bottom()),
            a.cy() - b.cy(),
        ),
        Nav::Right => (
            b.cx() - a.cx(),
            gap(a.y, a.bottom(), b.y, b.bottom()),
            a.cy() - b.cy(),
        ),
        _ => return None,
    };
    (ahead > 1.).then_some(ahead + side * 3. + off.abs() * 0.1)
}

fn to_hsv(c: [f32; 3]) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let d = max - c[0].min(c[1]).min(c[2]);
    let h = if d == 0. {
        0.
    } else if max == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.)
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.
    } else {
        (c[0] - c[1]) / d + 4.
    };
    [h * 60., if max == 0. { 0. } else { d / max }, max]
}

fn from_hsv([h, s, v]: [f32; 3]) -> f1_render::Color {
    let f = |n: f32| {
        let k = (n + h / 60.) % 6.;
        v - v * s * k.min(4. - k).clamp(0., 1.)
    };
    f1_render::Color([f(5.), f(3.), f(1.), 1.])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_prefers_the_nearest_in_line() {
        let a = rect(0., 0., 100., 20.);
        let below = rect(0., 30., 100., 20.);
        let aside = rect(200., 30., 100., 20.);
        assert!(score(a, below, Nav::Down) < score(a, aside, Nav::Down));
        assert_eq!(score(a, below, Nav::Up), None);
    }

    #[test]
    fn hsv_round_trip() {
        for c in [[0.8, 0.14, 0.09], [0., 0.5, 1.], [0.3, 0.3, 0.3]] {
            let back = from_hsv(to_hsv(c)).0;
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-4);
            }
        }
    }
}

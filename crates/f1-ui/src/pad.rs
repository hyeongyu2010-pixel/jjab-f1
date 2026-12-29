//! Pad mode: what stands for a key in on-screen hints, and the quick menu.
//!
//! A gamepad control is one private use character, which [`Painter`] draws as
//! an Xbox style button wherever it appears in a text.

use crate::bindings::{Act, Bindings, PadSource};
use crate::input::{self, Device, Devices};
use crate::paint::*;
use f1_render::Vec2;

const BASE: u32 = 0xe000;
const LT: u8 = 14;
const RT: u8 = 15;
const LSTICK: u8 = 16;
const RSTICK: u8 = 17;
const LAST: u8 = RSTICK;

/// Whether hints show pad buttons under this "조작 방식" setting.
pub fn style_of(mode: &str, d: &Devices) -> bool {
    match mode {
        "pad" => true,
        "key" => false,
        _ => d.last == Device::Pad,
    }
}

fn ch(n: u8) -> String {
    char::from_u32(BASE + u32::from(n))
        .map(String::from)
        .unwrap_or_default()
}

/// The button a character stands for.
pub(crate) fn code(c: char) -> Option<u8> {
    let n = (c as u32).checked_sub(BASE)?;
    u8::try_from(n).ok().filter(|&n| n <= LAST)
}

/// A button by its number.
pub fn button(n: u8) -> String {
    ch(n)
}

pub fn glyph(src: PadSource) -> String {
    match src {
        PadSource::Button(b) => ch(b),
        PadSource::Axis(4, _) => ch(LT),
        PadSource::Axis(5, _) => ch(RT),
        PadSource::Axis(a, d) => {
            let arrow = match (a % 2, d > 0) {
                (0, false) => "←",
                (0, true) => "→",
                (_, true) => "↑",
                (_, false) => "↓",
            };
            format!("{}{arrow}", ch(if a < 2 { LSTICK } else { RSTICK }))
        }
    }
}

pub fn left_stick() -> String {
    ch(LSTICK)
}

pub fn right_stick() -> String {
    ch(RSTICK)
}

/// What the quick menu holds, clockwise from the top.
pub const WHEEL: [Act; 6] = [
    Act::map,
    Act::again,
    Act::tyre,
    Act::guide,
    Act::god,
    Act::hud,
];

/// What to press for `a`: a key's name, or in pad mode a button. Empty when
/// there is nothing to press.
pub fn hint(b: &Bindings, pad: bool, a: Act) -> String {
    if !pad {
        return input::key_name(b.key(a, 0));
    }
    match b.pad(a) {
        Some(s) => glyph(s),
        None if WHEEL.contains(&a) => b
            .pad(Act::wheel)
            .map_or_else(String::new, |s| format!("{} 길게", glyph(s))),
        None => String::new(),
    }
}

/// The quick menu round `at`.
pub fn draw_wheel(p: &mut Painter, at: Vec2, labels: &[&str], sel: usize, close: &str) {
    p.circle(at.x, at.y, 150., rgba(15, 17, 19, 0.78));
    for (i, label) in labels.iter().enumerate() {
        let angle = i as f32 / labels.len() as f32 * std::f32::consts::TAU;
        let c = at + Vec2::new(angle.sin(), -angle.cos()) * 100.;
        let r = rect(c.x - 58., c.y - 19., 116., 38.);
        p.fill(r, 19., if i == sel { RED } else { rgb(0x2f353b) });
        p.center(style(14., 700, WHITE), r, label);
    }
    let s = style(12., 500, rgb(0xc0c6ca));
    p.text(
        s,
        at.x,
        at.y - 18.,
        Align::Center,
        &format!("{} 고르기", right_stick()),
    );
    p.text(s, at.x, at.y + 2., Align::Center, &format!("{close} 놓기"));
}

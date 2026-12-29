//! 도색: the paint section of the car tab.

use super::*;
use crate::menu::tabs::Col;
use f1_core::paint::{hex, rgb, Paint, FINISHES, GLASS, PATTERNS};

const PRESETS: [&str; 18] = [
    "#f4f5f7", "#b9bec4", "#5b6168", "#111316", "#d8291c", "#7a0f18", "#f26a14", "#f7c600",
    "#9bd21e", "#12a150", "#0b3d2a", "#14c6c9", "#1c55d6", "#0b1f4d", "#6a2bbd", "#f0539b",
    "#c9a24a", "#e8dcc0",
];

/// What the colour controls change.
const PARTS: [&str; 5] = ["주색", "보조색", "강조색", "휠", "캘리퍼"];

/// The paint section's own state.
#[derive(Clone, Copy, Debug, Default)]
pub struct Painting {
    open: bool,
    second_player: bool,
    part: usize,
    /// Hue is lost in grey, so the sliders keep their own values: the colour
    /// they stand for and its hue, saturation and value.
    hsv: Option<([u8; 3], [f64; 3])>,
    /// The vehicle's own colours, rim and caliper, set by the game.
    factory: Paint,
}

impl Menu {
    /// Whether the menu's car stands for the second player's paint.
    pub fn painting_2p(&self) -> bool {
        self.tab == Tab::Car && self.painting.open && self.painting.second_player
    }

    /// The colours of the car on show as it comes. `caliper` is `None` for a
    /// vehicle without painted calipers.
    pub fn set_factory_paint(&mut self, factory: Paint) {
        self.painting.factory = factory;
    }

    pub(crate) fn paint_section(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
    ) {
        let was = self.painting_2p();
        let r = c.take(44.);
        c.y += 10.;
        let title = if self.painting.open {
            "도색 닫기"
        } else {
            "도색"
        };
        if g.button(p, id("paintOpen"), r, title, Kind::Soft) {
            self.painting.open = !self.painting.open;
        }
        if !ctx.settings.two.on {
            self.painting.second_player = false;
        }
        if self.painting.open {
            self.paint_controls(g, p, ctx, c);
        }
        if was != self.painting_2p() {
            ctx.actions.push(MenuAction::CarChanged);
        }
    }

    fn paint_controls(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) {
        if ctx.settings.two.on {
            let sel = usize::from(self.painting.second_player);
            if let Some(i) = c.seg(g, p, "paintWho", &["1P 차", "2P 차"], Some(sel), false) {
                self.painting.second_player = i == 1;
            }
        }
        let second = self.painting.second_player;
        let s = &*ctx.settings;
        let car = vehicle(if second { &s.two.car } else { &s.car });
        let key = car.key();
        let kept = if second { &s.two.paint } else { &s.paint };
        let stored = kept.get(key).copied();
        let factory = self.painting.factory;
        c.note(
            p,
            &format!(
                "{} 전용 도색입니다. 차마다 따로 저장돼요.",
                car_name(s, car)
            ),
        );
        let Some(change) = self.paint_editor(g, p, c, factory, stored) else {
            return;
        };
        let kept = if second {
            &mut ctx.settings.two.paint
        } else {
            &mut ctx.settings.paint
        };
        match change {
            Some(paint) => {
                kept.insert(key.into(), paint);
            }
            None => {
                kept.remove(key);
            }
        }
        ctx.dirty = true;
        // Not pushed back while a slider is dragged, so the car keeps changing.
        if self.car_soon <= 0. {
            self.car_soon = 0.1;
        }
    }

    /// The colour, finish and pattern controls. `Some(None)` asks for the
    /// factory look, `Some(Some(_))` is a new paint.
    pub(crate) fn paint_editor(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        c: &mut Col,
        factory: Paint,
        stored: Option<Paint>,
    ) -> Option<Option<Paint>> {
        let mut paint = stored.unwrap_or(Paint {
            rim: None,
            caliper: None,
            ..factory
        });
        let before = paint;

        let parts = if factory.caliper.is_some() { 5 } else { 4 };
        self.painting.part = self.painting.part.min(parts - 1);
        let part = self.painting.part;
        if let Some(i) = c.seg(g, p, "paintPart", &PARTS[..parts], Some(part), false) {
            self.painting.part = i;
        }
        let shown = match part {
            0 => paint.main,
            1 => paint.second,
            2 => paint.accent,
            3 => paint.rim.or(factory.rim).unwrap_or([0x9a, 0x9d, 0xa2]),
            _ => paint.caliper.or(factory.caliper).unwrap_or_default(),
        };
        let mut picked = None;
        let sel = PRESETS
            .iter()
            .position(|h| rgb(h) == Some(shown))
            .unwrap_or(PRESETS.len());
        let (h, swatch) = g.swatches(p, "paintSwatch", rect(c.x, c.y, c.w, 0.), &PRESETS, sel);
        c.y += h + 14.;
        if let Some(i) = swatch {
            picked = rgb(PRESETS[i]);
        }

        let mut hsv = match self.painting.hsv {
            Some((of, hsv)) if of == shown => hsv,
            _ => to_hsv(shown),
        };
        for (i, (key, label, max, step)) in [
            ("paintHue", "색상", 360., 2.),
            ("paintSat", "채도", 1., 0.02),
            ("paintVal", "밝기", 1., 0.02),
        ]
        .into_iter()
        .enumerate()
        {
            let text = if i == 0 {
                format!("{}°", hsv[0].round())
            } else {
                format!("{}%", (hsv[i] * 100.).round())
            };
            if let Some(v) = c.slider(g, p, key, label, &text, (0., max, step), hsv[i]) {
                hsv[i] = v;
                picked = Some(from_hsv(hsv));
            }
        }
        self.painting.hsv = Some((picked.unwrap_or(shown), hsv));
        if let Some(color) = picked {
            match part {
                0 => paint.main = color,
                1 => paint.second = color,
                2 => paint.accent = color,
                3 => paint.rim = Some(color),
                _ => paint.caliper = Some(color),
            }
        }
        // the colour in use, with its code
        let chip = c.take(24.);
        c.y += 8.;
        let code = hex(picked.unwrap_or(shown));
        p.fill(rect(chip.x, chip.y, 48., 24.), 6., css(&code));
        p.border(rect(chip.x, chip.y, 48., 24.), 6., 1., LINE);
        p.text(
            style(14., 500, MUTE),
            chip.x + 58.,
            chip.y + 3.,
            Align::Left,
            &code,
        );

        for (title, key, names, value) in [
            ("마감", "paintFinish", &FINISHES[..], &mut paint.finish),
            ("무늬", "paintPattern", &PATTERNS[..], &mut paint.pattern),
            ("유리", "paintGlass", &GLASS[..], &mut paint.glass),
        ] {
            c.h2(p, 16., title);
            if let Some(i) = c.seg(g, p, key, names, Some(usize::from(*value)), true) {
                *value = i as u8;
            }
        }

        let reset = c.take(44.);
        c.y += 16.;
        let was_reset = g.button(p, id("paintReset"), reset, "기본색으로", Kind::Soft);
        if was_reset {
            self.painting.hsv = None;
            return stored.is_some().then_some(None);
        }
        (paint != before).then_some(Some(paint))
    }
}

/// Hue in degrees, saturation and value in 0..=1.
fn to_hsv(c: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = c.map(|v| f64::from(v) / 255.);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d == 0. {
        0.
    } else if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    [h * 60., if max == 0. { 0. } else { d / max }, max]
}

fn from_hsv([h, s, v]: [f64; 3]) -> [u8; 3] {
    [5., 3., 1.].map(|n: f64| {
        let k = (n + h / 60.) % 6.;
        ((v - v * s * k.min(4. - k).clamp(0., 1.)) * 255.).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_sliders() {
        for c in [[216, 41, 28], [0, 0, 0], [128, 128, 128], [28, 85, 214]] {
            assert_eq!(from_hsv(to_hsv(c)), c);
        }
    }
}

//! 도색: a player's own paint for one vehicle. Plain data, shared by the
//! settings, the LAN profile, the world's entries and the car renderer.

use serde::{Deserialize, Serialize};

pub const FINISHES: [&str; 5] = ["유광", "무광", "메탈릭", "펄", "크롬"];
/// `기본` keeps the vehicle's own design in the new colours.
pub const PATTERNS: [&str; 5] = ["기본", "없음", "레이싱 줄무늬", "투톤", "그라데이션"];
pub const GLASS: [&str; 4] = ["기본", "스모크", "블루", "골드"];

pub type Rgb = [u8; 3];

/// Colours are sRGB; `finish`, `pattern` and `glass` index the tables above.
/// `rim` and `caliper` are the vehicle's own when `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paint {
    pub main: Rgb,
    pub second: Rgb,
    pub accent: Rgb,
    pub rim: Option<Rgb>,
    pub caliper: Option<Rgb>,
    pub finish: u8,
    pub pattern: u8,
    pub glass: u8,
}

impl Paint {
    /// Gloss paint in the vehicle's own design with these `#rrggbb` colours.
    pub fn new(colors: [&str; 3]) -> Paint {
        let [main, second, accent] = colors.map(|c| rgb(c).unwrap_or_default());
        Paint {
            main,
            second,
            accent,
            ..Paint::default()
        }
    }

    /// With the indices brought into range.
    pub fn clean(mut self) -> Paint {
        let top = |v: u8, n: usize| if usize::from(v) < n { v } else { 0 };
        self.finish = top(self.finish, FINISHES.len());
        self.pattern = top(self.pattern, PATTERNS.len());
        self.glass = top(self.glass, GLASS.len());
        self
    }

    /// Main, second and accent colour as `#rrggbb`.
    pub fn colors(&self) -> [String; 3] {
        [self.main, self.second, self.accent].map(hex)
    }
}

pub fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Parses `#rrggbb`.
pub fn rgb(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6)?;
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

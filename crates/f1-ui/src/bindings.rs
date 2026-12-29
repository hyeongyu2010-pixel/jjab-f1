//! `input.js` actions, their keyboard and gamepad defaults, and rebinding.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Where an action applies; actions of different contexts may share a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Drive,
    Walk,
    Both,
    Second,
}

impl Ctx {
    pub fn overlaps(self, other: Ctx) -> bool {
        self == other || self == Ctx::Both || other == Ctx::Both
    }
}

/// A gamepad control: a button or one direction of an axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum PadSource {
    Button(u8),
    Axis(u8, i8),
}

impl From<PadSource> for String {
    fn from(s: PadSource) -> String {
        match s {
            PadSource::Button(b) => format!("b{b}"),
            PadSource::Axis(a, d) => format!("a{a}{}", if d < 0 { '-' } else { '+' }),
        }
    }
}

impl TryFrom<String> for PadSource {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let bad = || format!("bad pad control {s}");
        if let Some(b) = s.strip_prefix('b') {
            let b: u8 = b.parse().map_err(|_| bad())?;
            return if b < 14 {
                Ok(Self::Button(b))
            } else {
                Err(bad())
            };
        }
        let r = s.strip_prefix('a').ok_or_else(bad)?;
        let (n, d) = match (r.strip_suffix('+'), r.strip_suffix('-')) {
            (Some(n), _) => (n, 1),
            (_, Some(n)) => (n, -1),
            _ => return Err(bad()),
        };
        let a: u8 = n.parse().map_err(|_| bad())?;
        if a < 6 {
            Ok(Self::Axis(a, d))
        } else {
            Err(bad())
        }
    }
}

impl fmt::Display for PadSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const B: [&str; 14] = [
            "A",
            "B",
            "X",
            "Y",
            "LB",
            "RB",
            "Back",
            "Start",
            "L스틱 누름",
            "R스틱 누름",
            "십자 ↑",
            "십자 ↓",
            "십자 ←",
            "십자 →",
        ];
        match *self {
            Self::Button(b) => f.write_str(B.get(b as usize).copied().unwrap_or("?")),
            Self::Axis(4, _) => f.write_str("LT"),
            Self::Axis(5, _) => f.write_str("RT"),
            Self::Axis(a, d) => {
                let stick = if a < 2 { "L스틱" } else { "R스틱" };
                let arrow = match (a % 2, d > 0) {
                    (0, false) => "←",
                    (0, true) => "→",
                    (_, true) => "↑",
                    (_, false) => "↓",
                };
                write!(f, "{stick} {arrow}")
            }
        }
    }
}

pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    pub ctx: Ctx,
    pub keys: [&'static str; 2],
    pub pad: Option<PadSource>,
}

macro_rules! actions {
    ($($group:literal { $($id:ident $label:literal $ctx:ident [$k1:literal, $k2:literal] $pad:expr;)* })*) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Act { $($($id,)*)* }

        pub const ACTIONS: &[Action] = &[$($(Action {
            id: stringify!($id), label: $label, ctx: Ctx::$ctx, keys: [$k1, $k2], pad: $pad,
        },)*)*];

        /// Every action in table order.
        pub const ALL: &[Act] = &[$($(Act::$id,)*)*];

        /// Headings of the key dialog with their actions.
        pub const GROUPS: &[(&str, &[Act])] = &[$(($group, &[$(Act::$id,)*]),)*];
    };
}

const fn b(n: u8) -> Option<PadSource> {
    Some(PadSource::Button(n))
}
const fn ax(n: u8, d: i8) -> Option<PadSource> {
    Some(PadSource::Axis(n, d))
}

actions! {
    "운전" {
        thr "가속" Drive ["KeyW", "ArrowUp"] ax(5, 1);
        brk "브레이크·후진" Drive ["KeyS", "ArrowDown"] ax(4, 1);
        left "왼쪽 조향" Drive ["KeyA", "ArrowLeft"] ax(0, -1);
        right "오른쪽 조향" Drive ["KeyD", "ArrowRight"] ax(0, 1);
        up "기어 올림" Drive ["KeyE", "PageUp"] b(5);
        down "기어 내림" Drive ["KeyQ", "PageDown"] b(4);
        boost "전기 부스트 (F1) · 드리프트 (다른 차) · 비행 중 상승 · 견인줄 감기" Drive ["Space", "ShiftRight"] b(0);
        drift "드리프트 (누르고 있기, 모든 차) · 비행 중 하강 · 견인줄 풀기" Drive ["KeyC", ""] b(1);
        skill "스킬: 비행 (스카이볼트) · 고리 (견인차)" Drive ["KeyZ", ""] b(13);
        aero "날개 열기 (수동)" Drive ["KeyX", ""] b(2);
        skip_warmup "웜업 바퀴 건너뛰기" Drive ["KeyO", ""] b(11);
    }
    "걷기" {
        fwd "앞으로" Walk ["KeyW", "ArrowUp"] ax(1, 1);
        back "뒤로" Walk ["KeyS", "ArrowDown"] ax(1, -1);
        wl "왼쪽" Walk ["KeyA", "ArrowLeft"] ax(0, -1);
        wr "오른쪽" Walk ["KeyD", "ArrowRight"] ax(0, 1);
        run "달리기" Walk ["ShiftLeft", "ShiftRight"] b(1);
        jump "점프·담 넘기" Walk ["Space", ""] b(0);
        crouch "앉기" Walk ["KeyC", ""] b(8);
        walk "천천히 걷기" Walk ["AltLeft", ""] None;
        helmet "헬멧 쓰기·벗기" Walk ["KeyH", ""] b(11);
    }
    "공통" {
        enter "타기·내리기" Both ["KeyF", ""] b(3);
        cam "시점 바꾸기" Both ["KeyV", ""] b(6);
        guide "바닥 가이드 켜기·끄기" Both ["Digit1", ""] None;
        map "큰 지도 열기·닫기" Both ["KeyM", "KeyJ"] None;
        tyre "피트에서 바꿀 타이어 고르기" Both ["KeyY", ""] None;
        god "무적 모드 켜기·끄기" Both ["KeyI", ""] None;
        look "뒤 보기" Both ["KeyB", ""] b(9);
        reset "트랙으로 복귀" Both ["KeyR", ""] b(10);
        tow "견인차 부르기" Both ["KeyG", ""] b(12);
        repair "제자리 수리" Drive ["KeyU", ""] b(8);
        again "새 차로 다시 시작 · 도시: 구매, 도색, 차고" Both ["KeyN", ""] b(2);
        chat "입력창 열기" Both ["KeyT", "Enter"] None;
        hud "화면 정보 숨기기" Both ["F2", ""] None;
        pause "일시정지" Both ["Escape", "KeyP"] b(7);
        quit "메인으로 나가기 (두 번 누르기)" Both ["Backspace", ""] None;
        wheel "빠른 메뉴 (게임패드: 누르고 있기)" Both ["", ""] b(6);
    }
    "2인 플레이 2P 운전" {
        thr2 "가속" Second ["ArrowUp", ""] ax(5, 1);
        brk2 "브레이크·후진" Second ["ArrowDown", ""] ax(4, 1);
        left2 "왼쪽 조향" Second ["ArrowLeft", ""] ax(0, -1);
        right2 "오른쪽 조향" Second ["ArrowRight", ""] ax(0, 1);
        boost2 "전기 부스트 (F1) · 드리프트 (다른 차)" Second ["ShiftRight", "Numpad0"] b(0);
        drift2 "드리프트 (누르고 있기, 모든 차)" Second ["Quote", "Numpad6"] b(1);
        skill2 "스킬: 비행 (스카이볼트) · 고리 (견인차)" Second ["Semicolon", "Numpad7"] b(13);
        cam2 "시점 바꾸기" Second ["Period", "Numpad1"] b(6);
        look2 "뒤 보기" Second ["Slash", "Numpad2"] b(9);
        reset2 "트랙으로 복귀" Second ["Comma", "Numpad3"] b(10);
        tow2 "견인차 부르기" Second ["KeyL", "Numpad4"] b(12);
        tyre2 "피트에서 바꿀 타이어 고르기" Second ["KeyK", "Numpad5"] None;
        repair2 "제자리 수리" Second ["BracketRight", "Numpad8"] b(8);
    }
}

impl Act {
    pub fn def(self) -> &'static Action {
        &ACTIONS[self as usize]
    }

    /// The second player's counterpart.
    pub fn second(self) -> Option<Act> {
        let id = format!("{}2", self.def().id);
        ALL.iter().copied().find(|a| a.def().id == id)
    }

    pub fn is_second(self) -> bool {
        self.def().ctx == Ctx::Second
    }
}

/// Two keyboard slots and one pad control per action.
#[derive(Clone, Debug, PartialEq)]
pub struct Bindings {
    pub keys: Vec<[String; 2]>,
    pub pad: Vec<Option<PadSource>>,
}

impl Default for Bindings {
    fn default() -> Self {
        Self {
            keys: ACTIONS.iter().map(|a| a.keys.map(String::from)).collect(),
            pad: ACTIONS.iter().map(|a| a.pad).collect(),
        }
    }
}

impl Bindings {
    /// The pad's buttons as they were at first; keys stay.
    pub fn reset_pad(&mut self) {
        self.pad = Self::default().pad;
    }
}

/// The saved form: only what differs from the defaults.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub keys: BTreeMap<String, [String; 2]>,
    pub pad: BTreeMap<String, Option<PadSource>>,
}

impl Bindings {
    pub fn load(saved: &Saved) -> Self {
        let mut b = Self::default();
        for (i, a) in ACTIONS.iter().enumerate() {
            if let Some(k) = saved.keys.get(a.id) {
                b.keys[i] = k.clone();
            }
            if let Some(p) = saved.pad.get(a.id) {
                b.pad[i] = *p;
            }
        }
        // these defaults came later: a key the player already uses stays theirs
        for a in [Act::map, Act::guide] {
            if saved.keys.contains_key(a.def().id) {
                continue;
            }
            for slot in 0..2 {
                let code = b.key(a, slot).to_string();
                if b.key_conflict(a, &code).is_some() {
                    b.keys[a as usize][slot].clear();
                }
            }
            let keys = &mut b.keys[a as usize];
            if keys[0].is_empty() {
                keys.swap(0, 1);
            }
        }
        b
    }

    pub fn save(&self) -> Saved {
        let d = Self::default();
        let mut s = Saved::default();
        for (i, a) in ACTIONS.iter().enumerate() {
            if self.keys[i] != d.keys[i] {
                s.keys.insert(a.id.into(), self.keys[i].clone());
            }
            if self.pad[i] != d.pad[i] {
                s.pad.insert(a.id.into(), self.pad[i]);
            }
        }
        s
    }

    pub fn key(&self, a: Act, slot: usize) -> &str {
        &self.keys[a as usize][slot]
    }

    pub fn pad(&self, a: Act) -> Option<PadSource> {
        self.pad[a as usize]
    }

    /// Another action of an overlapping context that uses this key.
    pub fn key_conflict(&self, a: Act, code: &str) -> Option<Act> {
        if code.is_empty() {
            return None;
        }
        ALL.iter().copied().find(|&o| {
            o != a
                && o.def().ctx.overlaps(a.def().ctx)
                && self.keys[o as usize].iter().any(|k| k == code)
        })
    }

    /// As for keys, except that the second player has a pad of their own, so
    /// only their own actions can clash.
    pub fn pad_conflict(&self, a: Act, src: PadSource) -> Option<Act> {
        ALL.iter().copied().find(|&o| {
            o != a
                && o.is_second() == a.is_second()
                && o.def().ctx.overlaps(a.def().ctx)
                && self.pad(o) == Some(src)
                && !shares(a, o)
        })
    }

    /// Does `code` belong to the second player?
    pub fn second_key(&self, code: &str) -> bool {
        ALL.iter()
            .any(|&a| a.is_second() && self.keys[a as usize].iter().any(|k| k == code))
    }
}

/// Pairs one button serves well: tap and hold, or a wing and a key that only
/// does something when the car is broken or in the city.
fn shares(a: Act, b: Act) -> bool {
    [
        (Act::cam, Act::wheel),
        (Act::cam2, Act::wheel),
        (Act::aero, Act::again),
    ]
    .iter()
    .any(|&(x, y)| (a, b) == (x, y) || (a, b) == (y, x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_original() {
        let b = Bindings::default();
        assert_eq!(b.key(Act::thr, 0), "KeyW");
        assert_eq!(b.key(Act::boost2, 1), "Numpad0");
        assert_eq!(b.pad(Act::up), Some(PadSource::Button(5)));
        assert_eq!(Act::thr.second(), Some(Act::thr2));
        for (i, a) in ALL.iter().enumerate() {
            assert_eq!(*a as usize, i);
            if let Some(p) = b.pad(*a) {
                assert_eq!(b.pad_conflict(*a, p), None, "{:?}", a);
            }
        }
    }

    #[test]
    fn conflicts_respect_contexts() {
        let b = Bindings::default();
        // Walking and driving share W without a warning.
        assert_eq!(b.key_conflict(Act::thr, "KeyW"), None);
        assert_eq!(b.key_conflict(Act::thr, "KeyF"), Some(Act::enter));
        assert_eq!(b.key_conflict(Act::enter, "KeyW"), Some(Act::thr));
        assert_eq!(
            b.pad_conflict(Act::aero, PadSource::Button(7)),
            Some(Act::pause)
        );
        assert_eq!(b.pad_conflict(Act::thr2, PadSource::Button(7)), None);
    }

    #[test]
    fn saved_form_round_trips() {
        let mut b = Bindings::default();
        b.keys[Act::thr as usize] = ["KeyI".into(), String::new()];
        b.pad[Act::brk as usize] = None;
        b.pad[Act::map as usize] = Some(PadSource::Axis(3, -1));
        let s = b.save();
        assert_eq!(s.keys.len() + s.pad.len(), 3);
        let json = serde_json::to_string(&s).expect("json");
        let back: Saved = serde_json::from_str(&json).expect("parse");
        assert_eq!(Bindings::load(&back), b);
        assert!(PadSource::try_from("a9+".to_string()).is_err());
    }

    #[test]
    fn the_map_key_yields_to_a_chosen_one() {
        let mut s = Saved::default();
        s.keys.insert("tow".into(), ["KeyM".into(), String::new()]);
        let b = Bindings::load(&s);
        assert_eq!(b.key(Act::tow, 0), "KeyM");
        assert_eq!(b.key(Act::map, 0), "KeyJ");
        assert_eq!(Bindings::load(&Saved::default()).key(Act::map, 0), "KeyM");
    }
}

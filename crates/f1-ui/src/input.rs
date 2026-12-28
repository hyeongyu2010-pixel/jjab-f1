//! Raw device state built from the engine's physical and UI input.
use engine::actions::{Control, PhysicalInput};
use engine::host::{PointerPhase, UiInput};
use f1_render::Vec2;
use std::collections::{BTreeMap, BTreeSet};

pub const PAD_A: u8 = 0;
pub const PAD_B: u8 = 1;
pub const PAD_X: u8 = 2;
pub const PAD_Y: u8 = 3;
pub const PAD_LB: u8 = 4;
pub const PAD_RB: u8 = 5;
pub const PAD_BACK: u8 = 6;
pub const PAD_START: u8 = 7;
pub const PAD_LS: u8 = 8;
pub const PAD_RS: u8 = 9;
pub const PAD_UP: u8 = 10;
pub const PAD_DOWN: u8 = 11;
pub const PAD_LEFT: u8 = 12;
pub const PAD_RIGHT: u8 = 13;
pub const AXIS_LX: u8 = 0;
pub const AXIS_LY: u8 = 1;
pub const AXIS_RX: u8 = 2;
pub const AXIS_RY: u8 = 3;
pub const AXIS_LT: u8 = 4;
pub const AXIS_RT: u8 = 5;

/// USB HID usage IDs to the `KeyboardEvent.code` names the settings store.
const KEYS: &[(u16, &str)] = &[
    (40, "Enter"),
    (41, "Escape"),
    (42, "Backspace"),
    (43, "Tab"),
    (44, "Space"),
    (45, "Minus"),
    (46, "Equal"),
    (47, "BracketLeft"),
    (48, "BracketRight"),
    (49, "Backslash"),
    (51, "Semicolon"),
    (52, "Quote"),
    (53, "Backquote"),
    (54, "Comma"),
    (55, "Period"),
    (56, "Slash"),
    (57, "CapsLock"),
    (58, "F1"),
    (59, "F2"),
    (60, "F3"),
    (61, "F4"),
    (62, "F5"),
    (63, "F6"),
    (64, "F7"),
    (65, "F8"),
    (66, "F9"),
    (67, "F10"),
    (68, "F11"),
    (69, "F12"),
    (73, "Insert"),
    (74, "Home"),
    (75, "PageUp"),
    (76, "Delete"),
    (77, "End"),
    (78, "PageDown"),
    (79, "ArrowRight"),
    (80, "ArrowLeft"),
    (81, "ArrowDown"),
    (82, "ArrowUp"),
    (83, "NumLock"),
    (84, "NumpadDivide"),
    (85, "NumpadMultiply"),
    (86, "NumpadSubtract"),
    (87, "NumpadAdd"),
    (88, "NumpadEnter"),
    (89, "Numpad1"),
    (90, "Numpad2"),
    (91, "Numpad3"),
    (92, "Numpad4"),
    (93, "Numpad5"),
    (94, "Numpad6"),
    (95, "Numpad7"),
    (96, "Numpad8"),
    (97, "Numpad9"),
    (98, "Numpad0"),
    (99, "NumpadDecimal"),
    (144, "Lang1"),
    (145, "Lang2"),
    (224, "ControlLeft"),
    (225, "ShiftLeft"),
    (226, "AltLeft"),
    (227, "MetaLeft"),
    (228, "ControlRight"),
    (229, "ShiftRight"),
    (230, "AltRight"),
    (231, "MetaRight"),
];

pub fn code_name(hid: u16) -> String {
    match hid {
        4..=29 => format!("Key{}", (b'A' + (hid - 4) as u8) as char),
        30..=39 => format!("Digit{}", (hid - 29) % 10),
        _ => KEYS
            .iter()
            .find(|k| k.0 == hid)
            .map_or_else(String::new, |k| k.1.into()),
    }
}

pub fn hid(code: &str) -> Option<u16> {
    (4..=231).find(|&h| !code.is_empty() && code_name(h) == code)
}

/// `keyName`: the label shown for a code.
pub fn key_name(code: &str) -> String {
    let n = match code {
        "" => "없음",
        "Space" => "스페이스",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ShiftLeft" => "왼쪽 Shift",
        "ShiftRight" => "오른쪽 Shift",
        "ControlLeft" => "왼쪽 Ctrl",
        "ControlRight" => "오른쪽 Ctrl",
        "AltLeft" => "왼쪽 Alt",
        "AltRight" => "오른쪽 Alt",
        "Escape" => "Esc",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Semicolon" => ";",
        "Quote" => "'",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Minus" => "-",
        "Equal" => "=",
        "Backquote" => "`",
        "Backslash" => "\\",
        "CapsLock" => "Caps Lock",
        c => {
            if let Some(r) = c.strip_prefix("Numpad") {
                return format!("숫자패드 {r}");
            }
            return c
                .strip_prefix("Key")
                .or_else(|| c.strip_prefix("Digit"))
                .unwrap_or(c)
                .into();
        }
    };
    n.into()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pad {
    pub buttons: u16,
    pub axes: [f32; 6],
}

impl Pad {
    pub fn button(&self, b: u8) -> bool {
        self.buttons & (1 << b) != 0
    }
}

/// What happened since the last frame, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Key(u16),
    /// Device and button.
    Pad(u32, u8),
    /// A stick or trigger pushed past half: device, axis, sign.
    Axis(u32, u8, i8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Device {
    #[default]
    Keyboard,
    Mouse,
    Pad,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    /// CSS pixels.
    pub pos: Vec2,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub moved: bool,
    pub inside: bool,
}

#[derive(Default)]
pub struct Devices {
    pub keys: BTreeSet<u16>,
    /// Connected gamepads by engine device id.
    pub pads: BTreeMap<u32, Pad>,
    pub presses: Vec<Press>,
    pub pointer: Pointer,
    /// Scroll in CSS pixels, for hosts that have a wheel.
    pub wheel: f32,
    /// Relative motion of a locked pointer this frame.
    pub look: Vec2,
    pub last: Device,
    /// The pad last used.
    pub last_pad: u32,
    /// CSS size of the window.
    pub size: Vec2,
}

impl Devices {
    pub fn physical(&mut self, input: PhysicalInput) {
        match input {
            PhysicalInput::Value {
                device,
                control,
                value,
            } => self.value(device.0, control, value),
            PhysicalInput::Connected(d) => {
                self.pads.entry(d.0).or_default();
            }
            PhysicalInput::Disconnected(d) => {
                self.pads.remove(&d.0);
            }
            PhysicalInput::Reset => {
                self.keys.clear();
                for p in self.pads.values_mut() {
                    *p = Pad::default();
                }
                self.pointer.down = false;
            }
        }
    }

    fn value(&mut self, device: u32, control: Control, value: i16) {
        match control {
            Control::Keyboard(k) => {
                if value == 0 {
                    self.keys.remove(&k);
                } else if self.keys.insert(k) {
                    self.presses.push(Press::Key(k));
                    self.last = Device::Keyboard;
                }
            }
            Control::GamepadButton(b) if b < 16 => {
                let p = self.pads.entry(device).or_default();
                let was = p.button(b);
                if value == 0 {
                    p.buttons &= !(1 << b);
                } else {
                    p.buttons |= 1 << b;
                    if !was {
                        self.presses.push(Press::Pad(device, b));
                        self.used(device);
                    }
                }
            }
            Control::GamepadAxis(a) if a < 6 => {
                let v = f32::from(value) / f32::from(i16::MAX);
                let p = self.pads.entry(device).or_default();
                let old = p.axes[a as usize];
                p.axes[a as usize] = v;
                for sign in [-1i8, 1] {
                    let s = f32::from(sign);
                    if v * s > 0.55 && old * s <= 0.55 {
                        self.presses.push(Press::Axis(device, a, sign));
                        self.used(device);
                    }
                }
            }
            _ => {}
        }
    }

    fn used(&mut self, device: u32) {
        self.last = Device::Pad;
        self.last_pad = device;
    }

    /// Pointer and resize events. `physical_size` of `Resize` is in engine UI
    /// units, which the caller passes to [`Devices::resize`] instead.
    pub fn ui(&mut self, event: UiInput) {
        // Navigate and Activate duplicate the physical keys and buttons.
        if let UiInput::Look { x, y } = event {
            self.look += Vec2::new(f32::from(x), f32::from(y));
        }
        if let UiInput::Wheel { y, .. } = event {
            self.wheel += f32::from(y);
        }
        if let UiInput::Pointer { phase, x, y, .. } = event {
            let pos = Vec2::new(f32::from(x), f32::from(y)) / 65535. * self.size;
            match phase {
                PointerPhase::Move => self.move_to(pos),
                PointerPhase::Down => {
                    self.move_to(pos);
                    self.pointer.down = true;
                    self.pointer.pressed = true;
                    self.last = Device::Mouse;
                }
                PointerPhase::Up => {
                    self.move_to(pos);
                    self.pointer.down = false;
                    self.pointer.released = true;
                }
                PointerPhase::Cancel => {
                    self.pointer.down = false;
                    self.pointer.inside = false;
                }
            }
        }
    }

    fn move_to(&mut self, pos: Vec2) {
        if pos.distance(self.pointer.pos) > 0.5 {
            self.pointer.moved = true;
            self.last = Device::Mouse;
        }
        self.pointer.pos = pos;
        self.pointer.inside = true;
    }

    pub fn resize(&mut self, css: Vec2) {
        self.size = css;
    }

    pub fn key(&self, code: &str) -> bool {
        hid(code).is_some_and(|h| self.keys.contains(&h))
    }

    pub fn shift(&self) -> bool {
        self.keys.contains(&225) || self.keys.contains(&229)
    }

    /// The device of the `n`th connected pad.
    pub fn pad_at(&self, n: usize) -> Option<u32> {
        self.pads.keys().nth(n).copied()
    }

    /// Forget edges; call after the frame has been processed.
    pub fn end_frame(&mut self) {
        self.presses.clear();
        self.pointer.pressed = false;
        self.pointer.released = false;
        self.pointer.moved = false;
        self.wheel = 0.;
        self.look = Vec2::ZERO;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for c in ["KeyW", "Digit0", "Digit1", "Space", "ShiftRight", "Numpad0"] {
            assert_eq!(code_name(hid(c).expect(c)), c);
        }
        assert_eq!(hid("KeyW"), Some(26));
        assert_eq!(hid(""), None);
        assert_eq!(key_name("Numpad7"), "숫자패드 7");
        assert_eq!(key_name("KeyM"), "M");
    }
}

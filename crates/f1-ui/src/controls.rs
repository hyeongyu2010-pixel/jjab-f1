//! `main.js` `play`/`play2`: devices to driving, walking and commands.
use crate::bindings::{Act, Bindings, PadSource};
use crate::input::{Devices, Pad, Press, AXIS_LT, AXIS_RT, AXIS_RX, AXIS_RY};
use crate::settings::{self, Settings};
use f1_core::world::{DriveInput, PlayerMode};

/// The device a player's pad setting selects.
pub fn player_pad(d: &Devices, s: &Settings, player: usize) -> Option<u32> {
    if s.input_mode == "key" {
        return None;
    }
    match s.pad.player[player] {
        -2 => None,
        -1 => {
            // Automatic: the pads the other player did not take, in order.
            let other = s.pad.player[1 - player];
            let mut free = d.pads.keys().copied().filter(|&k| k as i32 != other);
            let skip = usize::from(player == 1 && other == -1);
            free.nth(skip)
        }
        id => d.pads.contains_key(&(id as u32)).then_some(id as u32),
    }
}

/// Dead zone removed and the rest rescaled (`axis()`).
pub fn deadzone(v: f64, dz: f64) -> f64 {
    if v.abs() < dz {
        0.
    } else {
        (v - v.signum() * dz) / (1. - dz)
    }
}

/// A trigger's travel mapped to 0..1.
pub fn trigger(v: f64, low: f64, high: f64) -> f64 {
    ((v - low) / (high - low).max(1e-3)).clamp(0., 1.)
}

/// The steering response of a stick value after the dead zone.
pub fn curve(v: f64, p: &settings::Pad) -> f64 {
    let out = v.signum() * v.abs().powf(p.curve) * p.sens;
    let out = out.clamp(-1., 1.);
    if p.invert_steer {
        -out
    } else {
        out
    }
}

/// The analogue value 0..=1 of one pad control.
pub fn source_value(pad: &Pad, s: PadSource, p: &settings::Pad) -> f64 {
    match s {
        PadSource::Button(b) => f64::from(u8::from(pad.button(b))),
        PadSource::Axis(mut a, dir) => {
            if p.swap_triggers && (a == AXIS_LT || a == AXIS_RT) {
                a = AXIS_LT + AXIS_RT - a;
            }
            let v = f64::from(pad.axes[a as usize]) * f64::from(dir);
            if a >= AXIS_LT {
                trigger(v, p.trigger_low, p.trigger_high)
            } else {
                deadzone(v, p.deadzone).max(0.)
            }
        }
    }
}

struct Player<'a> {
    d: &'a Devices,
    b: &'a Bindings,
    s: &'a Settings,
    pad: Option<u32>,
    two: bool,
}

impl Player<'_> {
    /// `Input.mine`: in split screen 1P does not use keys given to 2P.
    fn mine(&self, a: Act, code: &str) -> bool {
        if self.two {
            a.is_second() || !self.b.second_key(code)
        } else {
            !a.is_second()
        }
    }

    fn key(&self, a: Act) -> bool {
        (0..2).any(|i| {
            let k = self.b.key(a, i);
            !k.is_empty() && self.mine(a, k) && self.d.key(k)
        })
    }

    fn pad(&self, a: Act) -> f64 {
        match (self.pad.and_then(|i| self.d.pads.get(&i)), self.b.pad(a)) {
            (Some(pad), Some(src)) => source_value(pad, src, &self.s.pad),
            _ => 0.,
        }
    }

    fn value(&self, a: Act) -> f64 {
        if self.key(a) {
            1.
        } else {
            self.pad(a)
        }
    }

    fn held(&self, a: Act) -> bool {
        self.value(a) > 0.5
    }

    fn took(&self, a: Act) -> bool {
        self.d.presses.iter().any(|p| match *p {
            Press::Key(k) => {
                let c = crate::input::code_name(k);
                (0..2).any(|i| self.b.key(a, i) == c) && self.mine(a, &c)
            }
            Press::Pad(dev, n) => {
                let source = Some(PadSource::Button(n));
                // the camera on the quick menu's button waits for its release
                let held = matches!(a, Act::cam | Act::cam2) && self.b.pad(Act::wheel) == source;
                Some(dev) == self.pad && self.b.pad(a) == source && !held
            }
            Press::Axis(dev, n, s) => {
                Some(dev) == self.pad && self.b.pad(a) == Some(PadSource::Axis(n, s))
            }
        })
    }
}

/// What the world needs to know to read the controls.
#[derive(Clone, Copy, Debug)]
pub struct DriveCtx {
    pub mode: PlayerMode,
    pub f1: bool,
    /// Split screen is on.
    pub two: bool,
    /// Camera yaw, for walking relative to the view.
    pub orbit_yaw: f64,
    /// Mouse steering position, -1..1 (see [`mouse_position`]).
    pub mouse: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub input: DriveInput,
    /// Actions pressed this frame, by their first player name.
    pub pressed: Vec<Act>,
    /// Held: look behind.
    pub look_back: bool,
    /// Right stick camera, -1..1 per second scale (yaw, pitch).
    pub look: [f64; 2],
}

/// Actions that are reported as presses.
const EDGES: &[Act] = &[
    Act::pause,
    Act::chat,
    Act::hud,
    Act::quit,
    Act::guide,
    Act::map,
    Act::god,
    Act::tyre,
    Act::tow,
    Act::repair,
    Act::again,
    Act::enter,
    Act::cam,
    Act::skill,
    Act::up,
    Act::down,
    Act::reset,
    Act::jump,
    Act::helmet,
];

/// `mouseSteer()`: the pointer's offset to the wheel angle.
pub fn mouse_steer(position: f64) -> f64 {
    let x = position.clamp(-1., 1.);
    let a = (x.abs() - 0.025).max(0.) / 0.975;
    x.signum() * a.powf(1.45)
}

/// Pointer position to -1..1 over the player's half of the window.
pub fn mouse_position(x: f64, width: f64, msens: f64) -> f64 {
    ((x - width / 2.) / (width * 0.36 / msens)).clamp(-1., 1.)
}

/// Read one player's controls. `n` is 0 for 1P and 1 for 2P.
pub fn read(d: &Devices, b: &Bindings, s: &Settings, n: usize, c: DriveCtx) -> Frame {
    let p = Player {
        d,
        b,
        s,
        pad: player_pad(d, s, n),
        two: c.two,
    };
    let act = |a: Act| if n == 1 { a.second() } else { Some(a) };
    let value = |a: Act| act(a).map_or(0., |a| p.value(a));
    let key = |a: Act| act(a).is_some_and(|a| p.key(a));
    let held = |a: Act| value(a) > 0.5;
    let mut f = Frame {
        pressed: EDGES
            .iter()
            .copied()
            .filter(|&e| act(e).is_some_and(|a| p.took(a)))
            .collect(),
        look_back: act(Act::look).is_some_and(|a| p.held(a)),
        ..Default::default()
    };
    if let Some(pad) = p.pad.and_then(|i| d.pads.get(&i)) {
        let axis = |a: u8| deadzone(f64::from(pad.axes[a as usize]), s.pad.deadzone);
        let sign = |inv: bool| if inv { -1. } else { 1. };
        // Engine sticks are positive up; the original's are positive down.
        f.look = [
            axis(AXIS_RX) * sign(s.pad.invert_look_x),
            -axis(AXIS_RY) * sign(s.pad.invert_look_y),
        ];
    }
    let i = &mut f.input;
    i.sens = s.sens;
    if c.mode == PlayerMode::Drive || n == 1 {
        let keys = f64::from(u8::from(key(Act::right))) - f64::from(u8::from(key(Act::left)));
        let pad = |a: Act| act(a).map_or(0., |a| p.pad(a));
        let stick = pad(Act::right) - pad(Act::left);
        let mouse = if n == 0 && s.steer == "mouse" {
            mouse_steer(c.mouse)
        } else {
            0.
        };
        let use_mouse = n == 0 && s.steer == "mouse";
        i.analog = (stick != 0. || use_mouse) && keys == 0.;
        i.steer = if keys != 0. {
            keys
        } else if stick != 0. {
            curve(stick, &s.pad)
        } else {
            mouse
        };
        i.thr = value(Act::thr);
        i.brk = value(Act::brk);
        i.boost = held(Act::boost);
        i.drift = held(Act::drift) || !c.f1 && i.boost;
        i.up = i.boost;
        i.dn = held(Act::drift);
        // `aero` has no 2P binding.
        i.aero = if n == 0 && held(Act::aero) { 1 } else { -1 };
    } else {
        let x = value(Act::wr) - value(Act::wl);
        let z = value(Act::back) - value(Act::fwd);
        let (sin, cos) = c.orbit_yaw.sin_cos();
        i.x = x * cos + z * sin;
        i.z = -x * sin + z * cos;
        i.run = held(Act::run);
        i.walk = held(Act::walk);
        i.crouch = held(Act::crouch);
        i.hold = held(Act::enter);
        i.jump = f.pressed.contains(&Act::jump);
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::actions::{Control, DeviceId, PhysicalInput, FULL_SCALE};

    fn send(d: &mut Devices, device: u32, control: Control, value: i16) {
        d.physical(PhysicalInput::Value {
            device: DeviceId(device),
            control,
            value,
        });
    }

    const CTX: DriveCtx = DriveCtx {
        mode: PlayerMode::Drive,
        f1: true,
        two: false,
        orbit_yaw: 0.,
        mouse: 0.,
    };

    #[test]
    fn keyboard_and_pad_drive() {
        let (mut d, b, s) = (Devices::default(), Bindings::default(), Settings::default());
        send(&mut d, 0, Control::Keyboard(26), FULL_SCALE);
        send(&mut d, 0, Control::Keyboard(4), FULL_SCALE);
        let f = read(&d, &b, &s, 0, CTX);
        assert_eq!(
            (f.input.thr, f.input.steer, f.input.analog),
            (1., -1., false)
        );
        let mut d = Devices::default();
        d.physical(PhysicalInput::Connected(DeviceId(2)));
        send(&mut d, 2, Control::GamepadAxis(0), FULL_SCALE / 2);
        send(&mut d, 2, Control::GamepadAxis(AXIS_LT), FULL_SCALE);
        send(&mut d, 2, Control::GamepadButton(5), FULL_SCALE);
        let f = read(&d, &b, &s, 0, CTX);
        let want = ((0.5 - 0.1) / 0.9f64).powf(1.4);
        assert!((f.input.steer - want).abs() < 1e-3, "{}", f.input.steer);
        assert!(f.input.analog);
        assert_eq!(f.input.brk, 1.);
        assert!(f.pressed.contains(&Act::up));
    }

    #[test]
    fn split_screen_keys_and_pads() {
        let (mut d, b, mut s) = (Devices::default(), Bindings::default(), Settings::default());
        send(&mut d, 0, Control::Keyboard(82), FULL_SCALE);
        let two = DriveCtx { two: true, ..CTX };
        assert_eq!(read(&d, &b, &s, 0, two).input.thr, 0.);
        assert_eq!(read(&d, &b, &s, 1, two).input.thr, 1.);
        assert_eq!(read(&d, &b, &s, 0, CTX).input.thr, 1.);
        for id in [2, 3] {
            d.physical(PhysicalInput::Connected(DeviceId(id)));
        }
        assert_eq!(player_pad(&d, &s, 0), Some(2));
        assert_eq!(player_pad(&d, &s, 1), Some(3));
        s.pad.player = [3, -1];
        assert_eq!(player_pad(&d, &s, 1), Some(2));
        d.physical(PhysicalInput::Disconnected(DeviceId(3)));
        assert_eq!(player_pad(&d, &s, 0), None);
    }

    #[test]
    fn response_maths() {
        assert_eq!(deadzone(0.05, 0.1), 0.);
        assert!((deadzone(1., 0.1) - 1.).abs() < 1e-12);
        assert_eq!(trigger(0.2, 0.2, 0.8), 0.);
        assert_eq!(trigger(0.9, 0.2, 0.8), 1.);
        assert_eq!(mouse_steer(0.02), 0.);
        assert_eq!(mouse_steer(1.), 1.);
        assert_eq!(mouse_position(640., 1280., 1.), 0.);
    }
}

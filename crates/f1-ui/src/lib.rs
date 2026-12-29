//! Menus, HUD and input of the game, drawn on `f1-render`'s 2D canvas.
//!
//! The game feeds [`Ui::devices`] with the engine's physical and UI input,
//! calls [`Ui::frame`] once per frame and acts on the [`Output`].
pub mod bindings;
pub mod controls;
pub mod font;
pub mod gui;
pub mod hangul;
pub mod hud;
pub mod input;
pub mod lan;
pub mod menu;
pub mod pad;
pub mod paint;
pub mod records;
pub mod settings;

use bindings::{Act, Bindings};
use controls::{DriveCtx, Frame};
use f1_core::track::Track;
use f1_core::track_data::RawTrack;
use f1_core::vehicles::VehicleId;
use f1_core::world::{Event, GameMode, PlayerMode, World};
use f1_render::{Canvas2d, Vec2};
use gui::{Gui, Nav};
use hangul::{key_edit, Edit, Editor};
use hud::{BigMap, Hud, HudClick, HudState, MapShape, NameTag, View};
use input::{Devices, Press};
use lan::{LanBackend, NoLan};
use menu::{Menu, MenuAction, MenuCtx, Results, TrackInfo};
use paint::*;
use settings::Settings;

/// What is on screen behind the UI.
pub enum Screen<'a> {
    /// The main menu; `track` is the built circuit of the settings, if ready.
    Menu { track: Option<&'a Track> },
    Loading {
        text: &'a str,
        progress: f32,
        /// A small box over the menu instead of the whole screen.
        lite: bool,
    },
    Race {
        world: &'a World,
        /// Names over other cars, projected by the game (LAN).
        names: &'a [NameTag],
        /// Chat lines `(name, text, mine)` (LAN).
        feed: &'a [(String, String, bool)],
        /// Camera yaw of each player, for walking.
        yaw: [f64; 2],
    },
}

#[derive(Default)]
pub struct FrameInfo<'a> {
    pub dt: f32,
    /// Graphics card, size and frame rate, for the graphics dialog.
    pub gpu_info: &'a str,
    pub fps: f32,
    /// The window in pixels and the graphics device's largest texture side.
    pub screen: [u32; 2],
    pub max_texture: u32,
}

/// A request to the game during a race.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// An action of a player was pressed: `tyre`, `tow`, `again`, `enter`,
    /// `cam`, `skill`, `up`, `down`, `reset`, `guide`, `god`, `jump`,
    /// `helmet`.
    Press(usize, Act),
    /// Autopilot level, 0 is off (`World::fsd_cmd`).
    Fsd(usize),
    /// A point picked on the big map (`World::fsd_go`).
    FsdGo(f64, f64),
    /// Turn the car into the cheat car (`World::cheat`).
    Cheat,
    /// Call `World::skip_warmup`.
    SkipWarmup,
}

#[derive(Default)]
pub struct Output {
    pub actions: Vec<MenuAction>,
    pub commands: Vec<Command>,
    /// Driving input of the two players.
    pub controls: [Frame; 2],
    /// Save the settings.
    pub settings_changed: bool,
    /// The pointer is over something clickable.
    pub hand: bool,
}

struct Chat {
    editor: Editor,
}

/// A player's quick menu button.
#[derive(Clone, Copy, Debug, Default)]
struct Wheel {
    /// Seconds the button has been down.
    held: f32,
    open: bool,
    sel: usize,
    /// Closed with B: nothing happens at the release.
    off: bool,
}

pub struct Ui {
    pub settings: Settings,
    pub bindings: Bindings,
    pub devices: Devices,
    pub menu: Menu,
    pub gui: Gui,
    pub tracks: Vec<TrackInfo>,
    /// The local leaderboard. The game loads and saves it.
    pub records: records::Records,
    pub lan: Box<dyn LanBackend>,
    /// Set once the weather system exists; shows its selector.
    pub weather_ready: bool,
    /// The weather in force, a key of [`settings::WEATHER`] (never "random"),
    /// for the HUD tag on off-road maps.
    pub weather_now: Option<&'static str>,
    pub huds: Vec<Hud>,
    pub bigmap: BigMap,
    wheel: [Wheel; 2],
    /// The stick steering after its speed dependent smoothing.
    stick: [f64; 2],
    fonts: font::Fonts,
    map: Option<(String, MapShape)>,
    hud_hidden: bool,
    quit_t: f32,
    chat: Option<Chat>,
    /// Recent keys in menus: was it D, and when.
    typed: Vec<(bool, f32)>,
    time: f32,
    dirty: bool,
}

/// `fsdText`: the autopilot level a chat line asks for. `None` if the line is
/// not a command; `auto` accepts only a complete digit form.
pub fn fsd_level(text: &str, auto: bool) -> Option<usize> {
    let t: String = text.to_lowercase().split_whitespace().collect();
    let rest = ["fsd", "ㄹㄴㅇ", "에프에스디", "자율주행"]
        .iter()
        .find_map(|p| t.strip_prefix(p))?;
    if auto && !matches!(rest, "0" | "1" | "2" | "3" | "4" | "5") {
        return None;
    }
    match rest {
        "" => Some(1),
        "끄기" | "off" => Some(0),
        d if d.chars().all(|c| c.is_ascii_digit()) => d.parse().ok(),
        _ => None,
    }
}

/// `maybeCheat`: the chat spellings of the cheat.
pub fn is_cheat(text: &str) -> bool {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    s.ends_with("ㅇㅇㅇㅇ") || s == "응응" || s.eq_ignore_ascii_case("dddd")
}

impl Ui {
    /// Registers the fonts in `canvas`; use the same canvas for every frame.
    pub fn new(
        canvas: &mut Canvas2d,
        settings: Settings,
        tracks: &[RawTrack],
    ) -> Result<Ui, String> {
        Ok(Ui {
            bindings: Bindings::load(&settings.keys),
            settings,
            devices: Devices::default(),
            menu: Menu::default(),
            gui: Gui::default(),
            tracks: TrackInfo::all(tracks),
            records: records::Records::new(tracks, None),
            lan: Box::new(NoLan::default()),
            weather_ready: false,
            weather_now: None,
            huds: Vec::new(),
            bigmap: BigMap::default(),
            wheel: Default::default(),
            stick: [0.; 2],
            fonts: font::Fonts::load(canvas)?,
            map: None,
            hud_hidden: false,
            quit_t: 0.,
            chat: None,
            typed: Vec::new(),
            time: 0.,
            dirty: false,
        })
    }

    /// The name shown for a car, with the player's renames.
    pub fn car_name(&self, v: VehicleId) -> String {
        menu::car_name(&self.settings, v)
    }

    /// Call when a race has been built.
    pub fn begin_race(&mut self, world: &World) {
        self.huds = world.players.iter().map(|_| Hud::default()).collect();
        self.menu.close_all();
        self.gui.reset_focus();
        self.bigmap.on = false;
        self.chat = None;
        self.hud_hidden = false;
        self.quit_t = 0.;
        let pad = self.pad_style();
        let key = pad::hint(&self.bindings, pad, Act::enter);
        let with = if pad { "눌러" } else { "키로" };
        if let Some(h) = self.huds.first_mut() {
            h.hints.pad = pad;
            if world.options.cheat {
                h.message("사기차 등장", 3.);
            }
            if world.options.mode == GameMode::Free {
                h.message(&format!("{key} {with} 차에 타세요"), 4.);
            }
        }
    }

    /// Hints are to show pad buttons.
    pub fn pad_style(&self) -> bool {
        pad::style_of(&self.settings.input_mode, &self.devices)
    }

    /// Call when the race has been left.
    pub fn end_race(&mut self) {
        self.huds.clear();
        self.menu.close_all();
        self.gui.reset_focus();
        self.bigmap.on = false;
        self.chat = None;
    }

    /// Turn the world's events into messages, lights and records.
    pub fn world_events(&mut self, world: &World, events: &[Event]) {
        let out = Hud::events(
            &mut self.huds,
            world,
            events,
            &mut self.settings,
            &mut self.records,
            &self.bindings,
        );
        self.dirty |= out.dirty;
    }

    /// Stop the game: the pause dialog (also when the window loses focus).
    pub fn pause(&mut self, online: bool, host: bool) {
        if !self.menu.dialog_open() {
            self.bigmap.on = false;
            self.chat = None;
            self.gui.reset_focus();
            self.menu.open_pause(online, host);
        }
    }

    /// The world must not advance.
    pub fn paused(&self) -> bool {
        self.menu.dialog_open()
    }

    /// The big map, the chat line or a dialog is over the race.
    pub fn overlay_open(&self) -> bool {
        self.bigmap.on || self.chat.is_some() || self.menu.dialog_open()
    }

    /// Four D keys within 2.6 s in a menu.
    fn cheat_keys(&mut self) -> bool {
        for p in &self.devices.presses {
            if let Press::Key(k) = *p {
                self.typed.push((input::code_name(k) == "KeyD", self.time));
            }
        }
        let n = self.typed.len();
        self.typed.drain(..n.saturating_sub(4));
        let hit = self.typed.len() == 4
            && self.typed.iter().all(|t| t.0)
            && self.typed[3].1 - self.typed[0].1 < 2.6;
        if hit {
            self.typed.clear();
        }
        hit
    }

    /// Keys typed into the race's chat box.
    fn chat_keys(&mut self, world: &World, out: &mut Output) {
        let keys: Vec<String> = self
            .devices
            .presses
            .iter()
            .filter_map(|p| match p {
                Press::Key(k) => Some(input::code_name(*k)),
                _ => None,
            })
            .collect();
        let shift = self.devices.shift();
        for code in keys {
            let Some(chat) = &mut self.chat else { return };
            let online = world.net.is_some();
            match code.as_str() {
                "Escape" => self.chat = None,
                "Enter" | "NumpadEnter" => {
                    let text = chat.editor.text();
                    self.chat = None;
                    if let Some(level) = fsd_level(&text, false) {
                        self.autopilot(level, out);
                    } else if online {
                        if !text.trim().is_empty() {
                            self.lan.say(&text);
                        }
                    } else if is_cheat(&text) {
                        self.cheat(out);
                    } else if !text.trim().is_empty() {
                        self.message("알 수 없는 입력이에요", 1.6);
                    }
                }
                c => {
                    let Some(e) = key_edit(c, shift) else {
                        continue;
                    };
                    chat.editor.edit(e);
                    if matches!(e, Edit::Backspace) || online {
                        continue;
                    }
                    let text = chat.editor.text();
                    if is_cheat(&text) {
                        self.chat = None;
                        self.cheat(out);
                    } else if let Some(level) = fsd_level(&text, true) {
                        self.chat = None;
                        self.autopilot(level, out);
                    }
                }
            }
        }
    }

    fn autopilot(&mut self, level: usize, out: &mut Output) {
        if level > 5 {
            self.message("자율주행 단계는 1(빠름)부터 5(느림)까지예요", 2.4);
        } else {
            out.commands.push(Command::Fsd(level));
        }
    }

    fn cheat(&mut self, out: &mut Output) {
        out.commands.push(Command::Cheat);
        self.message("사기차 등장\n6,800마력, 무적, 무한 배터리", 3.2);
    }

    fn message(&mut self, text: &str, seconds: f32) {
        if let Some(h) = self.huds.first_mut() {
            h.message(text, seconds);
        }
    }

    /// Read the controls and the race's own keys.
    fn race_input(&mut self, world: &World, yaw: [f64; 2], dt: f32, out: &mut Output) {
        let two = world.players.len() > 1;
        let size = self.devices.size;
        for (n, p) in world.players.iter().enumerate().take(2) {
            let width = if two && self.settings.two.split == "lr" {
                size.x / 2.
            } else {
                size.x
            };
            let mouse = if self.devices.pointer.inside {
                controls::mouse_position(
                    f64::from(self.devices.pointer.pos.x),
                    f64::from(width),
                    self.settings.msens,
                )
            } else {
                0.
            };
            let ctx = DriveCtx {
                mode: p.mode,
                f1: p
                    .car
                    .and_then(|id| world.car(id))
                    .is_some_and(|c| c.kind == VehicleId::F1),
                two,
                orbit_yaw: yaw[n],
                mouse,
            };
            out.controls[n] = controls::read(&self.devices, &self.bindings, &self.settings, n, ctx);
        }
        let mut chosen = Vec::new();
        let players = world.players.len();
        for (n, f) in out.controls.iter_mut().enumerate().take(players) {
            chosen.extend(self.quick_menu(n, dt, f).map(|a| (n, a)));
            self.smooth_stick(world, n, dt, &mut f.input);
        }
        self.map_pad(dt, &mut out.controls);
        let mut pressed: Vec<(usize, Act)> = out
            .controls
            .iter()
            .enumerate()
            .flat_map(|(n, f)| f.pressed.iter().map(move |&a| (n, a)))
            .collect();
        pressed.append(&mut chosen);
        let online = world.net.is_some();
        for (n, a) in pressed {
            match a {
                Act::pause => {
                    let host = self.lan.lobby().is_some_and(|l| l.am_host);
                    self.pause(online, host);
                    return;
                }
                Act::chat => {
                    self.chat = Some(Chat {
                        editor: Editor::new("", 60, online),
                    });
                    return;
                }
                Act::hud => self.hud_hidden = !self.hud_hidden,
                Act::map => self.bigmap.toggle(),
                Act::quit => {
                    if self.quit_t > 0. {
                        self.quit_t = 0.;
                        out.actions.push(MenuAction::Quit);
                        return;
                    }
                    self.quit_t = 2.5;
                    let pad = self.pad_style();
                    let key = pad::hint(&self.bindings, pad, Act::quit);
                    let key = if pad { key } else { format!("{key} 키를") };
                    let to = if online {
                        "대기실로"
                    } else {
                        "메인으로"
                    };
                    self.message(&format!("{key} 한 번 더 누르면 {to} 나갑니다"), 2.5);
                }
                Act::guide => {
                    let on = !self.settings.assist.line;
                    self.settings.assist.line = on;
                    self.dirty = true;
                    self.message(
                        if on {
                            "바닥 가이드 켜짐"
                        } else {
                            "바닥 가이드 꺼짐"
                        },
                        2.4,
                    );
                    out.commands.push(Command::Press(n, a));
                }
                Act::god if !online => {
                    let on = !self.settings.god;
                    self.settings.god = on;
                    self.dirty = true;
                    self.message(
                        if on {
                            "무적 모드 켜짐"
                        } else {
                            "무적 모드 꺼짐"
                        },
                        2.4,
                    );
                    out.commands.push(Command::Press(n, a));
                }
                Act::skip_warmup => out.commands.push(Command::SkipWarmup),
                _ => out.commands.push(Command::Press(n, a)),
            }
        }
    }

    /// Tap and hold of the quick menu's button; returns the action chosen.
    fn quick_menu(&mut self, n: usize, dt: f32, f: &mut controls::Frame) -> Option<Act> {
        let device = controls::player_pad(&self.devices, &self.settings, n)?;
        let pad = *self.devices.pads.get(&device)?;
        let source = self.bindings.pad(Act::wheel)?;
        let w = &mut self.wheel[n];
        if controls::source_value(&pad, source, &self.settings.pad) <= 0.5 {
            let was = std::mem::take(w);
            w.sel = was.sel;
            let tap = !was.open && !was.off && was.held > 0.;
            return match () {
                _ if was.open => Some(pad::WHEEL[was.sel]),
                _ if tap && self.bindings.pad(Act::cam) == Some(source) => Some(Act::cam),
                _ => None,
            };
        }
        w.held += dt;
        w.open = !w.off && w.held > 0.3;
        if !w.open {
            return None;
        }
        let count = pad::WHEEL.len();
        let (x, y) = (
            pad.axes[input::AXIS_RX as usize],
            pad.axes[input::AXIS_RY as usize],
        );
        if x.hypot(y) > 0.5 {
            let turn = x.atan2(y) / std::f32::consts::TAU;
            w.sel = (turn * count as f32).round().rem_euclid(count as f32) as usize;
        }
        for p in &self.devices.presses {
            match *p {
                Press::Pad(d, input::PAD_LEFT) if d == device => {
                    w.sel = (w.sel + count - 1) % count
                }
                Press::Pad(d, input::PAD_RIGHT) if d == device => w.sel = (w.sel + 1) % count,
                Press::Pad(d, input::PAD_B) if d == device => {
                    w.off = true;
                    w.open = false;
                }
                _ => {}
            }
        }
        // while it is open these buttons belong to the menu
        f.pressed.clear();
        f.look = [0.; 2];
        f.input.drift = false;
        f.input.boost = false;
        None
    }

    /// A stick turns the wheel more gently the faster the car goes. Keys and
    /// the mouse are left as they are.
    fn smooth_stick(
        &mut self,
        world: &World,
        n: usize,
        dt: f32,
        i: &mut f1_core::world::DriveInput,
    ) {
        let mouse = n == 0 && self.settings.steer == "mouse";
        if !i.analog || mouse {
            self.stick[n] = i.steer;
            return;
        }
        let speed = world.players[n]
            .car
            .and_then(|id| world.car(id))
            .map_or(0., |c| c.speed.abs());
        let now = self.stick[n];
        let rate = if i.steer.abs() < now.abs() || i.steer * now < 0. {
            12.
        } else {
            9. - 5. * ((speed - 12.) / 60.).clamp(0., 1.)
        };
        let by = rate * f64::from(dt);
        self.stick[n] = now + (i.steer - now).clamp(-by, by);
        i.steer = self.stick[n];
    }

    /// The pad's cursor on the big map; the car is not steered meanwhile.
    fn map_pad(&mut self, dt: f32, controls: &mut [controls::Frame]) {
        self.bigmap.pad = None;
        if !self.bigmap.on || !self.pad_style() {
            return;
        }
        let device = controls::player_pad(&self.devices, &self.settings, 0);
        let Some(pad) = device.and_then(|d| self.devices.pads.get(&d)) else {
            return;
        };
        let axis = |a: u8| {
            controls::deadzone(
                f64::from(pad.axes[a as usize]),
                self.settings.pad.deadzone.max(0.15),
            ) as f32
        };
        let pressed = |b: u8| {
            self.devices
                .presses
                .iter()
                .any(|p| matches!(*p, Press::Pad(d, x) if Some(d) == device && x == b))
        };
        self.bigmap.pad = Some(hud::MapPad {
            stick: Vec2::new(axis(input::AXIS_LX), -axis(input::AXIS_LY)),
            pick: pressed(input::PAD_A),
            close: pressed(input::PAD_B),
            town: match () {
                _ if pressed(input::PAD_LB) => Some(false),
                _ if pressed(input::PAD_RB) => Some(true),
                _ => None,
            },
            dt,
        });
        for f in controls {
            f.pressed
                .retain(|a| matches!(a, Act::pause | Act::map | Act::quit));
            f.look = [0.; 2];
            let i = &mut f.input;
            if i.analog {
                i.steer = 0.;
            }
            (i.x, i.z, i.jump, i.boost, i.drift, i.up, i.dn) =
                (0., 0., false, false, false, false, false);
        }
    }

    /// The message after the game cycled the pit tyre choice.
    pub fn tyre_message(&mut self, player: usize, choice: f1_core::world::PitChoice) {
        if let Some(h) = self.huds.get_mut(player) {
            h.message(&format!("피트에서 {}", hud::pit_text(choice)), 1.8);
        }
    }

    /// Process input and draw one frame. `canvas` has its scale set so that
    /// one unit is a CSS pixel of [`Devices::size`].
    pub fn frame(
        &mut self,
        canvas: &mut Canvas2d,
        screen: Screen<'_>,
        info: FrameInfo<'_>,
    ) -> Output {
        let dt = info.dt;
        self.time += dt;
        self.quit_t = (self.quit_t - dt).max(0.);
        let mut out = Output::default();
        let pads: Vec<u32> = self.devices.pads.keys().copied().collect();
        let live: Vec<input::Pad> = self.devices.pads.values().copied().collect();
        let pad_style = self.pad_style();
        let racing = matches!(screen, Screen::Race { .. });
        let dialog = self.menu.dialog_open();
        macro_rules! ctx {
            ($track:expr) => {
                MenuCtx {
                    settings: &mut self.settings,
                    bindings: &mut self.bindings,
                    records: &mut self.records,
                    tracks: &self.tracks,
                    track: $track,
                    lan: self.lan.as_mut(),
                    gpu_info: info.gpu_info,
                    screen: info.screen,
                    max_texture: info.max_texture,
                    pads: &pads,
                    live: &live,
                    pad: pad_style,
                    weather_ready: self.weather_ready,
                    actions: Vec::new(),
                    dirty: false,
                }
            };
        }
        let track = match &screen {
            Screen::Menu { track } => *track,
            _ => None,
        };
        let mut ctx = ctx!(track);
        if self.menu.rebinding() {
            self.menu.capture(&mut self.devices, &mut ctx, dt);
        }
        let (mut actions, mut dirty) = (ctx.actions, ctx.dirty);
        self.menu.car_soon = self.menu.car_soon.max(0.);

        let typing = self.gui.editing().is_some();
        if !typing && (matches!(screen, Screen::Menu { .. }) || dialog) && self.cheat_keys() {
            self.menu.open_cheat();
        }
        // Start on a pad drives off, or resumes.
        let start = self
            .devices
            .presses
            .iter()
            .any(|p| matches!(p, Press::Pad(_, input::PAD_START)));

        if let Screen::Race { world, yaw, .. } = &screen {
            if self.chat.is_some() {
                self.chat_keys(world, &mut out);
                self.devices.presses.clear();
            } else if !dialog {
                self.race_input(world, *yaw, dt, &mut out);
                // The focus must not move while driving.
                self.devices.presses.clear();
            }
        }
        let navs = self.gui.begin(&self.devices, dt);
        let mut p = Painter {
            cv: canvas,
            fonts: self.fonts,
        };
        let mut ctx = ctx!(track);
        let paged = !racing;
        self.menu.nav(&mut self.gui, &mut ctx, &navs, paged);
        if start {
            if dialog && racing {
                if navs.iter().all(|n| *n != Nav::Back) {
                    self.menu.close(&mut self.gui, &mut ctx);
                }
            } else if !racing && !dialog && matches!(screen, Screen::Menu { .. }) {
                self.menu.go(&mut ctx);
            }
        }
        self.menu.tick(&mut ctx, dt);

        match &screen {
            Screen::Menu { .. } => {
                self.menu.draw(&mut self.gui, &mut p, &mut ctx);
                self.menu.overlay(&mut self.gui, &mut p, &mut ctx);
            }
            Screen::Loading {
                text,
                progress,
                lite,
            } => loading(&mut p, self.gui.size, text, *progress, *lite),
            Screen::Race {
                world, names, feed, ..
            } => {
                let size = self.gui.size;
                let two = world.players.len() > 1;
                if self.huds.len() != world.players.len() {
                    self.huds = world.players.iter().map(|_| Hud::default()).collect();
                }
                let lr = ctx.settings.two.split == "lr";
                let views = if two {
                    View::split(size, lr).to_vec()
                } else {
                    vec![View::full(size)]
                };
                if self.map.as_ref().is_none_or(|m| m.0 != world.track.id) {
                    self.map = Some((world.track.id.clone(), MapShape::mini(&world.track)));
                }
                let map = self.map.as_ref().map(|m| &m.1);
                let click = (self.gui.ptr.pressed && !dialog && !self.bigmap.on)
                    .then_some(self.gui.ptr.pos);
                let mut finished = false;
                for (n, (hud, view)) in self.huds.iter_mut().zip(&views).enumerate() {
                    let step = if dialog { 0. } else { dt };
                    hud.hints.pad = pad_style;
                    finished |= hud.tick(step);
                    let mut state = HudState::from_world(
                        world,
                        n,
                        ctx.settings,
                        ctx.bindings,
                        view.area.h,
                        &mut hud.hints,
                        step,
                    );
                    if let Some(lap) = &mut state.lap {
                        let first = ctx.records.list(&world.track.id, None);
                        lap.leader = first.first().map(|e| {
                            let time = menu::fmt(Some(e.record.ms / 1000.));
                            (format!("리더보드 1위 {time}"), e.record.name.clone())
                        });
                    }
                    let now = self.weather_now.filter(|_| world.track.meta.off_road);
                    if let Some(w) = settings::WEATHER.iter().find(|w| Some(w.0) == now) {
                        state.tags.push((w.1.into(), hud::Tag::Plain));
                    }
                    if ctx.settings.steer == "mouse" && !two && state.dash.is_some() {
                        state.steer = Some(controls::mouse_steer(controls::mouse_position(
                            f64::from(self.devices.pointer.pos.x),
                            f64::from(size.x),
                            ctx.settings.msens,
                        )) as f32);
                    }
                    if !self.hud_hidden {
                        match hud.draw(&mut p, &state, map, *view, click) {
                            Some(HudClick::Tow) => out.commands.push(Command::Press(n, Act::tow)),
                            Some(HudClick::Again) => {
                                out.commands.push(Command::Press(n, Act::again));
                            }
                            None => {}
                        }
                    }
                }
                if two {
                    View::divider(&mut p, size, lr);
                }
                for (w, view) in self.wheel.iter().zip(&views) {
                    if !w.open || dialog {
                        continue;
                    }
                    let again = if world.track.roam {
                        "구매·도색·차고"
                    } else {
                        "새 차"
                    };
                    let labels = ["지도", again, "타이어", "바닥 가이드", "무적", "화면 정보"];
                    let close = ctx
                        .bindings
                        .pad(Act::wheel)
                        .map_or_else(String::new, pad::glyph);
                    let a = view.area;
                    let at = Vec2::new(a.x + a.w / 2., a.y + a.h / 2.);
                    pad::draw_wheel(&mut p, at, &labels, w.sel, &close);
                }
                Hud::names(&mut p, names);
                Hud::feed(&mut p, View::full(size), feed);
                if ctx.settings.fps {
                    let x = if two {
                        192.
                    } else if size.x <= 820. {
                        184.
                    } else {
                        244.
                    };
                    let s = style(14., 600, WHITE).shadowed();
                    p.text(s, x, 16., Align::Left, &format!("{:.0} FPS", info.fps));
                }
                if let Some((x, z)) = self.bigmap.draw(&mut self.gui, &mut p, world) {
                    out.commands.push(Command::FsdGo(x, z));
                }
                if finished {
                    let settings = &*ctx.settings;
                    let names = |v| menu::car_name(settings, v);
                    self.menu.open_results(Results::from_world(world, &names));
                }
                self.menu.overlay(&mut self.gui, &mut p, &mut ctx);
                if let Some(c) = &self.chat {
                    chat_box(&mut p, size, c, self.time, world.net.is_some());
                }
            }
        }
        self.gui.end(&mut p);

        actions.append(&mut ctx.actions);
        dirty |= ctx.dirty;
        out.actions.append(&mut actions);
        if dirty {
            self.settings.keys = self.bindings.save();
        }
        out.settings_changed = dirty | std::mem::take(&mut self.dirty);
        out.hand = self.gui.hand;
        self.devices.end_frame();
        out
    }
}

fn chat_box(p: &mut Painter, size: Vec2, c: &Chat, time: f32, online: bool) {
    let w = (size.x * 0.86).min(380.);
    let r = rect((size.x - w) / 2., size.y * 0.66 - 50., w, 50.);
    p.fill(r, 6., WHITE);
    p.border(r, 6., 1., FIELD);
    let s = style(18., 400, INK);
    let top = r.cy() - s.height() / 2.;
    let text = c.editor.text();
    if text.is_empty() {
        let hint = if online {
            "채팅 입력 후 Enter"
        } else {
            "입력 후 Enter"
        };
        p.text(s.color(rgb(0x757b81)), r.x + 12., top, Align::Left, hint);
    } else {
        p.clipped(s, r.x + 12., top, r.w - 56., &text);
    }
    if time.fract() < 0.55 {
        let (before, composing) = c.editor.caret();
        let cw = composing.map_or(0., |c| p.measure(s, &c.to_string()));
        let x = r.x + 12. + (p.measure(s, before) + cw).min(r.w - 56.);
        p.fill(rect(x, r.cy() - 11., 1., 22.), 0., INK);
    }
    let badge = rect(r.right() - 36., r.cy() - 12., 28., 24.);
    p.fill(badge, 4., SOFT);
    let label = if c.editor.korean { "한" } else { "A" };
    p.center(style(13., 700, MUTE), badge, label);
}

/// `#load`: the striped progress bar.
fn loading(p: &mut Painter, size: Vec2, text: &str, progress: f32, lite: bool) {
    let (bar, label) = if lite {
        let w = (size.x * 0.6).min(320.);
        let r = rect(size.x - 20. - w, 86., w, 76.);
        p.fill(r, 10., ASPH);
        p.text(
            style(16., 700, WHITE),
            r.x + 18.,
            r.y + 14.,
            Align::Left,
            text,
        );
        (rect(r.x + 18., r.y + 46., w - 36., 16.), None)
    } else {
        p.fill(rect(0., 0., size.x, size.y), 0., rgb(0x24272a));
        let w = (size.x * 0.84).min(420.);
        let x = (size.x - w) / 2.;
        let y = size.y / 2. - 29.;
        (rect(x, y + 42., w, 16.), Some((x, y)))
    };
    if let Some((x, y)) = label {
        p.text(style(20., 700, WHITE), x, y, Align::Left, text);
    }
    p.fill(bar, 3., rgb(0x3a3f43));
    let filled = bar.w * progress.clamp(0.04, 1.);
    let mut x = 0.;
    while x < filled {
        let c = if ((x / 24.) as u32) % 2 == 0 {
            RED
        } else {
            WHITE
        };
        p.fill(rect(bar.x + x, bar.y, (filled - x).min(24.), 16.), 0., c);
        x += 24.;
    }
}

/// A race is on and the player is in a car.
pub fn driving(world: &World) -> bool {
    world.player().mode == PlayerMode::Drive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_commands() {
        assert_eq!(fsd_level("fsd", false), Some(1));
        assert_eq!(fsd_level(" FSD 3", true), Some(3));
        assert_eq!(fsd_level("ㄹㄴㅇ0", false), Some(0));
        assert_eq!(fsd_level("자율주행끄기", false), Some(0));
        assert_eq!(fsd_level("fsd", true), None);
        assert_eq!(fsd_level("hello", false), None);
        assert!(is_cheat("ㅇㅇㅇㅇ") && is_cheat("dddd") && !is_cheat("ㅇㅇ"));
    }

    #[test]
    fn times_format_as_the_original() {
        assert_eq!(menu::fmt(None), "-");
        assert_eq!(menu::fmt(Some(59.5)), "59.500");
        assert_eq!(menu::fmt(Some(65.4321)), "1:05.432");
        assert_eq!(menu::thousands(1234567.), "1,234,567");
    }
}

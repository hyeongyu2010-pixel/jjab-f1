//! `ui.js` `UI`: the main menu, its tabs and dialogs.
mod dialogs;
mod livery;
mod online;
mod tabs;
mod update;

use crate::bindings::Bindings;
use crate::gui::{id, idx, Gui, Id, Kind, Nav};
use crate::lan::LanBackend;
use crate::paint::*;
use crate::records::{grip_note, Records};
use crate::settings::Settings;
use f1_core::ai::{self, SpecSheet};
use f1_core::circuits::circuit;
use f1_core::city::street::ROAM;
use f1_core::paint::Paint;
use f1_core::track::Track;
use f1_core::track_data::{undelta, RawTrack};
use f1_core::vehicles::{self, Grip, Spec, TyreId, VehicleDef, VehicleId};
use f1_render::Vec2;
use std::collections::HashMap;

pub use dialogs::{ResultRow, Results};
pub(crate) use tabs::design_col;
pub use update::{UpdateAction, UpdateState, UpdateView};

/// What the menu needs to know about a circuit.
#[derive(Clone, Debug)]
pub struct TrackInfo {
    pub id: String,
    pub name: &'static str,
    pub en: &'static str,
    pub place: &'static str,
    pub turns: u32,
    pub dirt: f64,
    pub off_road: bool,
    pub length: f64,
    /// Outline in the icon's 110x82 box.
    pub icon: Vec<Vec2>,
    pub climb_m: f64,
    pub pole: f64,
    pub pole_practice: bool,
}

/// Headings of the track list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackGroup {
    Real,
    City,
    OffRoad,
}

impl TrackInfo {
    pub fn group(&self) -> TrackGroup {
        if self.off_road {
            TrackGroup::OffRoad
        } else if self.id.starts_with("haeon") {
            TrackGroup::City
        } else {
            TrackGroup::Real
        }
    }

    /// The open city has streets instead of a lap.
    pub fn roam(&self) -> bool {
        self.id == ROAM
    }

    pub fn all(raw: &[RawTrack]) -> Vec<TrackInfo> {
        raw.iter().filter_map(TrackInfo::new).collect()
    }

    pub fn new(r: &RawTrack) -> Option<TrackInfo> {
        let c = circuit(&r.id)?;
        let (x, y) = (undelta(&r.x, 1.), undelta(&r.y, 1.));
        let span = |a: &[f64]| {
            a.iter()
                .fold((f64::MAX, f64::MIN), |s, &v| (s.0.min(v), s.1.max(v)))
        };
        let (x0, x1) = span(&x);
        let (y0, y1) = span(&y);
        let k = (100. / (x1 - x0)).min(72. / (y1 - y0));
        let icon = x
            .iter()
            .zip(&y)
            .step_by(6)
            .map(|(&px, &py)| {
                Vec2::new(
                    ((px - x0) * k + 5. + (100. - (x1 - x0) * k) / 2.) as f32,
                    ((y1 - py) * k + 5. + (72. - (y1 - y0) * k) / 2.) as f32,
                )
            })
            .collect();
        let (z0, z1) = span(&undelta(&r.z, 1.));
        Some(TrackInfo {
            id: r.id.clone(),
            name: c.name,
            en: c.en,
            place: c.where_,
            turns: c.turns,
            dirt: c.dirt,
            off_road: c.off_road,
            length: r.length,
            icon,
            climb_m: ((z1 - z0) / 50.).round(),
            pole: r.pole,
            pole_practice: r.pole_note.is_some(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Car,
    Track,
    Driver,
    Race,
    Online,
}

pub const TABS: [(Tab, &str); 5] = [
    (Tab::Car, "차량"),
    (Tab::Track, "서킷"),
    (Tab::Driver, "선수"),
    (Tab::Race, "레이스"),
    (Tab::Online, "온라인"),
];

/// What the game must do after a frame. Settings are saved by the UI itself.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    /// The start button, or "drive again" on the results.
    Start,
    /// Start with the cheat car.
    StartCheat,
    Resume,
    /// Pause menu "new car".
    Restart,
    Quit,
    /// Rebuild the menu's circuit.
    TrackChanged,
    /// Rebuild the preview car.
    CarChanged,
    /// Rebuild the preview driver.
    DriverChanged,
    /// The camera of the menu background follows the tab.
    TabChanged(Tab),
    GraphicsChanged,
    SoundChanged,
    ToggleGod,
    ToggleGuide,
    /// Shake the pads for a moment, to feel the vibration strength.
    RumbleTest,
    /// Show this paint on the car in the paint shop.
    PaintTry(Option<Paint>),
    /// Pay for the second paint; the first one stays if that fails.
    PaintBuy(Option<Paint>, Option<Paint>),
    /// Have this car of one's own brought to the player in the city.
    CallCar(VehicleId),
    /// Something asked of the updater.
    Update(UpdateAction),
}

pub struct MenuCtx<'a> {
    pub settings: &'a mut Settings,
    pub bindings: &'a mut Bindings,
    pub records: &'a mut Records,
    pub tracks: &'a [TrackInfo],
    /// The built circuit, for the predicted lap.
    pub track: Option<&'a Track>,
    pub lan: &'a mut dyn LanBackend,
    /// The state of each connected pad, in the order of `pads`.
    pub live: &'a [crate::input::Pad],
    /// Hints show pad buttons.
    pub pad: bool,
    /// Graphics card, size and frame rate for the graphics dialog.
    pub gpu_info: &'a str,
    /// The window in pixels and the graphics device's largest texture side.
    pub screen: [u32; 2],
    pub max_texture: u32,
    /// The weather system exists, so its selector is shown.
    pub weather_ready: bool,
    /// Connected pads: engine device id.
    pub pads: &'a [u32],
    pub actions: Vec<MenuAction>,
    /// Settings were changed.
    pub dirty: bool,
}

#[derive(Default)]
pub struct Menu {
    pub tab: Tab,
    pub(crate) dialogs: Vec<dialogs::Dialog>,
    pub(crate) card_h: f32,
    toast: Option<(String, f32)>,
    sheets: HashMap<String, SpecSheet>,
    lap: Option<(String, f64)>,
    pub(crate) rebind: Option<dialogs::Rebind>,
    /// Colour and name changes wait before the 3D preview is rebuilt.
    pub(crate) car_soon: f32,
    painting: livery::Painting,
    pub(crate) driver_soon: f32,
    pub(crate) chat_draft: String,
    /// What the game's updater has to say.
    pub update: UpdateView,
    /// The version already offered once.
    offered: String,
}

pub(crate) fn thousands(v: f64) -> String {
    let s = (v.round() as i64).to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 && c.is_ascii_digit() {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(crate) fn horsepower(kw: f64) -> f64 {
    (kw * 1.35962).round()
}

/// `nt`: seconds for 0-100.
pub(crate) fn nt(v: f64) -> String {
    if v < 0.5 {
        format!("{v:.2}")
    } else {
        format!("{v:.1}")
    }
}

pub(crate) fn vehicle(key: &str) -> VehicleId {
    VehicleId::from_key(key).unwrap_or(VehicleId::F1)
}

pub(crate) fn car_name(s: &Settings, v: VehicleId) -> String {
    s.names
        .get(v.key())
        .cloned()
        .unwrap_or_else(|| v.def().name.into())
}

pub(crate) fn description(v: VehicleId) -> &'static str {
    v.def().desc.unwrap_or(match v {
        VehicleId::F1 => "2026 규정 하이브리드 포뮬러",
        VehicleId::Gt => "V8 스포츠 세단형 안전차",
        _ => "트랙 구조용 사륜구동",
    })
}

pub(crate) fn mods(s: &Settings, car: VehicleId) -> impl Iterator<Item = (&str, f64)> {
    s.mods
        .get(car.key())
        .into_iter()
        .flat_map(|m| m.iter().map(|(k, v)| (k.as_str(), *v)))
}

pub(crate) fn tuned_spec(s: &Settings, car: VehicleId) -> Spec {
    let mut sp = vehicles::base_spec(car);
    sp.apply(&vehicles::build_spec(car, mods(s, car)));
    sp
}

pub(crate) struct Figures {
    pub hp: f64,
    pub kg: f64,
    pub t100: f64,
    pub t200: f64,
    pub top: f64,
    pub drive: &'static str,
}

impl Menu {
    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), 3.2));
    }

    pub(crate) fn sheet(&mut self, s: &Settings, car: VehicleId, tuned: bool) -> SpecSheet {
        let patch = if tuned {
            vehicles::build_spec(car, mods(s, car))
        } else {
            vehicles::build_spec(car, [])
        };
        let key = format!("{}{}{:?}", car.key(), s.grip, patch);
        if self.sheets.len() > 200 {
            self.sheets.clear();
        }
        *self
            .sheets
            .entry(key)
            .or_insert_with(|| ai::spec_sheet(&patch, Some(car.def()), &Grip::from_key(&s.grip)))
    }

    /// `num`: official figures where there are any.
    pub(crate) fn figures(&mut self, s: &Settings, car: VehicleId) -> Figures {
        let b = vehicles::base_spec(car);
        let sheet = self.sheet(s, car, false);
        let d: &VehicleDef = car.def();
        let (a, c, top) = match d.real {
            Some(r) => (
                if r[0] != 0. { r[0] } else { sheet.t100 },
                if r[1] != 0. { r[1] } else { sheet.t200 },
                r[2],
            ),
            None => (sheet.t100, sheet.t200, sheet.top),
        };
        Figures {
            hp: d.ps.unwrap_or_else(|| horsepower(b.ice + b.mgu)),
            kg: b.mass.round(),
            t100: a,
            t200: c,
            top,
            drive: d.drv.unwrap_or(if d.awd { "사륜" } else { "후륜" }),
        }
    }

    pub(crate) fn predicted_lap(&mut self, ctx: &MenuCtx) -> Option<f64> {
        let s = &*ctx.settings;
        let t = ctx.track.filter(|t| t.id == s.track)?;
        let car = vehicle(&s.car);
        let spec = tuned_spec(s, car);
        let key = format!("{}{}{}{:?}", t.id, s.tyre, s.grip, spec);
        if self.lap.as_ref().is_none_or(|l| l.0 != key) {
            let tyre = TyreId::from_key(&s.tyre).unwrap_or(TyreId::Soft);
            let time = ai::lap_sim(t, &spec, tyre, 1., &Grip::from_key(&s.grip)).time;
            self.lap = Some((key, time));
        }
        self.lap.as_ref().map(|l| l.1)
    }

    pub fn dialog_open(&self) -> bool {
        !self.dialogs.is_empty()
    }

    fn set_tab(&mut self, g: &mut Gui, ctx: &mut MenuCtx, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            g.scroll_top(id("body"));
            ctx.actions.push(MenuAction::TabChanged(tab));
        }
    }

    /// Back and tab switching, from keys and pad.
    pub fn nav(&mut self, g: &mut Gui, ctx: &mut MenuCtx, navs: &[Nav], paged: bool) {
        for &n in navs {
            match n {
                Nav::Back if self.dialog_open() => self.close(g, ctx),
                Nav::TabNext | Nav::TabPrev if paged && !self.dialog_open() => {
                    let i = TABS.iter().position(|t| t.0 == self.tab).unwrap_or(0);
                    let i = (i + if n == Nav::TabNext { 1 } else { 4 }) % 5;
                    self.set_tab(g, ctx, TABS[i].0);
                    g.show_ring(idx("tabs", i));
                }
                _ => {}
            }
        }
    }

    pub fn tick(&mut self, ctx: &mut MenuCtx, dt: f32) {
        if let Some(t) = &mut self.toast {
            t.1 -= dt;
            if t.1 <= 0. {
                self.toast = None;
            }
        }
        for (t, a) in [
            (&mut self.car_soon, MenuAction::CarChanged),
            (&mut self.driver_soon, MenuAction::DriverChanged),
        ] {
            if *t > 0. {
                *t -= dt;
                if *t <= 0. {
                    ctx.actions.push(a);
                }
            }
        }
        if let Some(n) = ctx.lan.notice() {
            self.toast(n);
        }
    }

    /// The whole main menu page.
    pub fn draw(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx) {
        let size = g.size;
        let narrow = size.x <= 820.;
        self.offer_update(ctx);
        let head = self.header(g, p, ctx, narrow);
        let panel = if narrow {
            let h = (size.y * 0.58).min(size.y - head);
            rect(0., size.y - h, size.x, h)
        } else {
            rect(0., head, size.x.min(400.), size.y - head)
        };
        if self.tab != Tab::Driver {
            self.stage(g, p, ctx, narrow, head, panel);
        }
        p.shadow(panel, 0., 10., 40., 0.35);
        p.fill(panel, 0., WHITE);
        // Tabs.
        let mut picked = None;
        for (i, (cell, (tab, label))) in rect(panel.x, panel.y, panel.w, 50.)
            .columns(5, 0.)
            .zip(TABS)
            .enumerate()
        {
            let r = g.control(idx("tabs", i), cell, false);
            let on = self.tab == tab;
            p.center(style(16., 600, if on { INK } else { MUTE }), cell, label);
            if on {
                p.fill(rect(cell.x, cell.bottom() - 3., cell.w, 3.), 0., RED);
            }
            if tab == Tab::Online && ctx.lan.lobby().is_some() {
                p.circle(cell.right() - 12., cell.cy() - 6., 4., rgb(0x2fa35a));
            }
            if r.ring {
                g.ring(p, cell.inset(5.), 4.);
            }
            if r.clicked {
                picked = Some(tab);
            }
        }
        if let Some(t) = picked {
            self.set_tab(g, ctx, t);
        }
        p.fill(rect(panel.x, panel.y + 50., panel.w, 1.), 0., LINE);
        let go = rect(panel.x, panel.bottom() - 81., panel.w, 81.);
        let body = rect(panel.x, panel.y + 51., panel.w, go.y - panel.y - 51.);
        let top = g.begin_scroll(p, id("body"), body);
        let mut col = tabs::Col::new(body.x + 18., top + 16., body.w - 36.);
        match self.tab {
            Tab::Car => self.car_tab(g, p, ctx, &mut col),
            Tab::Track => self.track_tab(g, p, ctx, &mut col),
            Tab::Driver => self.driver_tab(g, p, ctx, &mut col),
            Tab::Race => self.race_tab(g, p, ctx, &mut col),
            Tab::Online => self.online_tab(g, p, ctx, &mut col),
        }
        g.end_scroll(p, col.y + 24.);
        p.fill(rect(go.x, go.y, go.w, 1.), 0., LINE);
        let (label, kind) = self.start_label(ctx);
        let b = rect(go.x + 18., go.y + 13., go.w - 36., 56.);
        if g.button(p, id("start"), b, &label, kind) {
            self.go(ctx);
        }
    }

    fn header(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, narrow: bool) -> f32 {
        let w = g.size.x;
        let (px, py) = if narrow { (12., 8.) } else { (20., 12.) };
        let title = style(if narrow { 19. } else { 26. }, 800, INK)
            .lh(1.1)
            .tight();
        let sound = if ctx.settings.snd {
            "소리 켜짐"
        } else {
            "소리 꺼짐"
        };
        let mode = format!("조작: {}", dialogs::mode_name(&ctx.settings.input_mode));
        let mut labels = vec![mode.as_str(), "그래픽", "키 설정", sound];
        // No updating while in a LAN room.
        if let Some(l) = self.update.button() {
            if ctx.lan.lobby().is_none() {
                labels.push(l);
            }
        }
        let font = style(if narrow { 14. } else { 16. }, 600, INK);
        let pad = if narrow { 9. } else { 14. };
        let widths: Vec<f32> = labels
            .iter()
            .map(|l| p.measure(font, l) + 2. * pad)
            .collect();
        let tools: f32 = widths.iter().sum::<f32>() + 12.;
        let title_w = p.measure(title, "F1 서킷 레이서");
        // Below 600 px the tools wrap under the title.
        let wrapped = w <= 600. && title_w + tools + 2. * px + 8. > w;
        let inner = if wrapped {
            44. + 8. + title.height()
        } else {
            44.
        };
        let h = py * 2. + inner;
        p.fill(rect(0., 0., w, h + 8.), 0., WHITE);
        let mut x = 0.;
        while x < w {
            p.fill(rect(x, h, 44.0f32.min(w - x), 8.), 0., RED);
            x += 88.;
        }
        let title_top = if wrapped {
            py
        } else {
            py + 22. - title.height() / 2.
        };
        p.text(title, px, title_top, Align::Left, "F1 서킷 레이서");
        let mut x = if wrapped { px } else { w - px - tools };
        let y = if wrapped {
            py + title.height() + 8.
        } else {
            py
        };
        for (i, (l, bw)) in labels.iter().zip(widths).enumerate() {
            let b = rect(x, y, bw, 44.);
            x += bw + 6.;
            let r = g.control(idx("tools", i), b, false);
            p.fill(b, 6., if r.hover { LINE } else { SOFT });
            p.center(font, b, l);
            if r.ring {
                g.ring(p, b, 6.);
            }
            if r.clicked {
                match i {
                    0 => {
                        let next = match ctx.settings.input_mode.as_str() {
                            "auto" => "pad",
                            "pad" => "key",
                            _ => "auto",
                        };
                        ctx.settings.input_mode = next.into();
                        ctx.dirty = true;
                    }
                    1 => self.open_graphics(),
                    2 => self.open_keys(),
                    4 => self.open_update(),
                    _ => {
                        ctx.settings.snd = !ctx.settings.snd;
                        ctx.dirty = true;
                        ctx.actions.push(MenuAction::SoundChanged);
                    }
                }
            }
        }
        h + 8.
    }

    /// The panel of track or car figures.
    fn stage(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        narrow: bool,
        head: f32,
        panel: Rect,
    ) {
        let size = g.size;
        let (w, margin) = if narrow {
            (size.x - 24., 12.)
        } else {
            (560f32.min(size.x - 400. - 48.), 24.)
        };
        if w < 200. {
            return;
        }
        let (px, py) = if narrow { (14., 10.) } else { (20., 16.) };
        let s = &*ctx.settings;
        let Some(info) = ctx.tracks.iter().find(|t| t.id == s.track) else {
            return;
        };
        let car = vehicle(&s.car);
        let grey = rgb(0xc0c6ca);
        // (label, value, unit)
        let mut cells: Vec<(String, String, &str)> = Vec::new();
        let (title, sub, bold);
        let mut extra: Vec<String> = Vec::new();
        let track_tab = self.tab == Tab::Track;
        if track_tab {
            title = info.name.to_string();
            sub = format!("{}, {}", info.en, info.place);
            bold = String::new();
            if !info.roam() {
                cells.push(("길이".into(), format!("{:.3}", info.length / 1000.), "km"));
                cells.push(("코너".into(), info.turns.to_string(), "개"));
                cells.push(("고저차".into(), format!("{}", info.climb_m), "m"));
            }
            if info.group() == TrackGroup::City {
                cells.push(("노면".into(), "시내 도로".into(), ""));
            } else if info.pole > 0. {
                let label = if info.pole_practice {
                    "2026 연습 최고"
                } else {
                    "2026 폴"
                };
                cells.push((label.into(), fmt(Some(info.pole)), ""));
            } else {
                let v = if info.dirt > 1. {
                    "젖은 숲길"
                } else {
                    "마른 흙길"
                };
                cells.push(("노면".into(), v.into(), ""));
            }
            if let Some(t) = s.best.get(&format!("{}_{}", s.track, s.car)) {
                extra.push(format!(
                    "{} 내 최고 기록 {}",
                    car_name(s, car),
                    fmt(Some(*t))
                ));
            }
        } else {
            let tuned = mods(s, car).next().is_some();
            title = car_name(s, car);
            bold = car.def().tag.to_string();
            sub = format!(
                "{}{}",
                description(car),
                if tuned { " · 성능 조절됨" } else { "" }
            );
            let n = self.figures(s, car);
            let sheet = self.sheet(s, car, true);
            let sp = tuned_spec(s, car);
            let pick = |a: f64, b: f64| if tuned { a } else { b };
            let hp = if tuned {
                horsepower(sp.ice + sp.mgu)
            } else {
                n.hp
            };
            cells.push(("최고 출력".into(), thousands(hp), "마력"));
            cells.push(("무게".into(), thousands(sp.mass), "kg"));
            cells.push(("0-100".into(), nt(pick(sheet.t100, n.t100)), "초"));
            let t200 = pick(sheet.t200, n.t200);
            let t200 = if t200 > 0. { nt(t200) } else { "-".into() };
            cells.push(("0-200".into(), t200, "초"));
            cells.push((
                "최고 속도".into(),
                format!("{:.0}", pick(sheet.top, n.top)),
                "km/h",
            ));
            cells.push(("250km/h 코너".into(), format!("{:.1}", sheet.g250), "G"));
            cells.push(("300km/h 제동".into(), format!("{:.1}", sheet.b300), "G"));
            let short = info.name.split('-').next().unwrap_or("");
            let short = short.split(' ').next().unwrap_or("");
            let lap: String = fmt(self.predicted_lap(ctx)).chars().take(6).collect();
            cells.push((format!("{short} 예상"), lap, ""));
        }
        let s = &*ctx.settings;
        let h3 = style(if narrow { 22. } else { 30. }, 800, WHITE)
            .lh(1.1)
            .tight();
        let psty = style(if narrow { 14. } else { 15. }, 400, rgb(0xd5d9dc));
        let dt = style(13., 400, grey);
        let dd = style(if narrow { 17. } else { 22. }, 700, WHITE)
            .lh(1.15)
            .num();
        let inner = w - 2. * px;
        let sub_lines = p.wrap(psty, inner, &sub).len() + usize::from(!bold.is_empty());
        let (pt, pb) = if narrow { (2., 6.) } else { (4., 12.) };
        let row_h = dt.height() + dd.height();
        let rows = cells.len().div_ceil(4) as f32;
        let off_button = track_tab && info.dirt > 1.0_f64.min(0.) && car.def().spec.off.is_none();
        let records = (track_tab && !info.roam()).then(|| {
            let mut top = ctx.records.top(&s.track);
            top.truncate(if narrow { 3 } else { 5 });
            top
        });
        let rec_h = records.as_ref().map_or(0., |r| {
            14. + 30.
                + 4.
                + if r.is_empty() {
                    44.
                } else {
                    r.len() as f32 * 29.
                }
        });
        let mut h = 2. * py
            + h3.height()
            + pt
            + sub_lines as f32 * psty.height()
            + pb
            + rows * row_h
            + (rows - 1.) * 12.;
        h += extra.len() as f32 * (12. + 22.5) + rec_h;
        if off_button {
            h += 50.;
        }
        let bottom = if narrow {
            panel.y - margin
        } else {
            size.y - margin
        };
        let x = size.x - margin - w;
        let y = (bottom - h).max(head);
        let r = rect(x, y, w, (bottom - y).min(h));
        p.fill(r, 10., ASPH);
        p.cv.save();
        p.cv.clip_rect(r.pos(), r.size(), 10.);
        let (x, mut y) = (r.x + px, r.y + py);
        p.text(h3, x, y, Align::Left, &title);
        y += h3.height() + pt;
        if !bold.is_empty() {
            p.text(psty_bold(psty), x, y, Align::Left, &bold);
            y += psty.height();
        }
        y += p.paragraph(psty, x, y, inner, Align::Left, &sub) + pb;
        let cw = (inner - 48.) / 4.;
        for (i, (label, value, unit)) in cells.iter().enumerate() {
            let cx = x + (i % 4) as f32 * (cw + 16.);
            let cy = y + (i / 4) as f32 * (row_h + 12.);
            p.clipped(dt, cx, cy, cw, label);
            let vw = p.text(dd, cx, cy + dt.height(), Align::Left, value);
            p.text(
                dt,
                cx + vw + 3.,
                cy + dt.height() + dd.height() - 19.5,
                Align::Left,
                unit,
            );
        }
        y += rows * row_h + (rows - 1.) * 12.;
        if off_button {
            let label = "오프로드 차로 바꾸기";
            let bw = p.measure(style(15., 700, WHITE), label) + 28.;
            let b = rect(x, y + 12., bw, 38.);
            if g.button(p, id("offGo"), b, label, Kind::Red) {
                ctx.settings.car = "rally".into();
                ctx.settings.klass = "off".into();
                ctx.dirty = true;
                ctx.actions.push(MenuAction::CarChanged);
                self.toast("랠리 420으로 바꾸고 상대도 오프로드 차로 맞췄어요");
            }
            y += 50.;
        }
        for line in &extra {
            y += 12.;
            p.text(style(15., 700, WHITE), x, y, Align::Left, line);
            y += 22.5;
        }
        if let Some(records) = records {
            y += 14.;
            p.text(style(16., 700, WHITE), x, y + 3., Align::Left, "리더보드");
            let b = rect(r.right() - px - 80., y, 80., 30.);
            let c = g.control(id("records"), b, false);
            p.fill(
                b,
                6.,
                rgba(255, 255, 255, if c.hover { 0.24 } else { 0.14 }),
            );
            p.center(style(13., 600, WHITE), b, "전체 보기");
            if c.ring {
                g.ring(p, b, 6.);
            }
            if c.clicked {
                self.open_records();
            }
            y += 34.;
            if records.is_empty() {
                p.paragraph(
                    style(14., 400, rgba(255, 255, 255, 0.85)),
                    x,
                    y,
                    inner,
                    Align::Left,
                    "아직 기록이 없습니다. 한 바퀴를 끝까지 달리면 여기에 올라갑니다.",
                );
            }
            let first = records.first().map_or(0., |(_, e)| e.record.ms);
            let column = (inner - 170.).max(0.) * 0.46;
            for (i, (place, e)) in records.iter().enumerate() {
                let cy = y + i as f32 * 29.;
                if e.me {
                    let row = rect(x - 6., cy, inner + 12., 27.);
                    p.fill(row, 5., rgba(255, 210, 60, 0.2));
                }
                p.text(
                    style(14., 700, grey),
                    x + 12.,
                    cy + 4.,
                    Align::Center,
                    &(place + 1).to_string(),
                );
                p.clipped(
                    style(14., 700, WHITE),
                    x + 32.,
                    cy + 4.,
                    column - 8.,
                    &e.record.name,
                );
                let car = car_name(ctx.settings, vehicle(&e.record.car));
                p.clipped(
                    style(13., 400, grey),
                    x + 32. + column,
                    cy + 5.,
                    column - 8.,
                    &format!("{car}{}", grip_note(e.record.grip)),
                );
                p.text(
                    style(16., 700, WHITE),
                    x + inner - 70.,
                    cy + 2.5,
                    Align::Right,
                    &fmt(Some(e.record.ms / 1000.)),
                );
                if i > 0 {
                    let gap = format!("+{:.3}", (e.record.ms - first) / 1000.);
                    p.text(
                        style(13., 500, grey),
                        x + inner,
                        cy + 4.,
                        Align::Right,
                        &gap,
                    );
                }
            }
        }
        p.cv.restore();
    }

    /// The toast and the dialogs, over the page or the race.
    pub fn overlay(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx) {
        self.draw_dialog(g, p, ctx);
        if let Some((text, _)) = &self.toast {
            let s = style(16., 600, WHITE);
            let max = g.size.x * 0.88;
            let w = (p.measure(s, text) + 40.).min(max);
            let lines = p.wrap(s, w - 40., text).len() as f32;
            let h = lines * s.height() + 24.;
            let r = rect((g.size.x - w) / 2., g.size.y - 96. - h, w, h);
            p.fill(r, 8., ASPH);
            p.paragraph(s, r.x + 20., r.y + 12., w - 40., Align::Center, text);
        }
    }

    pub(crate) fn key_id(n: usize) -> Id {
        idx("keys", n)
    }
}

fn psty_bold(mut s: Style) -> Style {
    s.weight = 700;
    s
}

pub(crate) fn fmt(t: Option<f64>) -> String {
    f1_core::board::fmt(t)
}

//! The car, circuit, driver and race tabs.
use super::*;
use crate::settings::{ASSISTS, DENSITY, HOURS, WEATHER};
use f1_core::city::street::ROAM;
use f1_core::people::TEAMS;
use f1_core::vehicles::{SliderUnit, CARS, PRESET_NAMES, SLIDERS, TYRES};
use f1_render::Color;
use std::collections::BTreeMap;

/// `human.js` colours.
pub const SKINS: [&str; 6] = [
    "#f3cdb4", "#e6b38f", "#dfae88", "#b67b52", "#8a5636", "#5b3622",
];
const HAIRC: [&str; 7] = [
    "#0d0b0b", "#3a2214", "#6b4a2a", "#a5794a", "#d9bb84", "#93391a", "#7d8085",
];
const EYEC: [&str; 5] = ["#2b1a10", "#5a3a1c", "#4d6b45", "#4b7396", "#6d7478"];
const HAIRS: [&str; 5] = ["짧은", "단정한", "넘긴", "곱슬", "삭발"];
const PRE_GRIPS: [(&str, &str); 3] = [("real", "사실적"), ("high", "높음"), ("max", "최고")];
pub(crate) const GRIP_CHOICES: [(&str, &str); 3] = PRE_GRIPS;
pub(crate) const SKILLS: [(f64, &str); 5] = [
    (0.9, "입문"),
    (0.94, "보통"),
    (0.97, "어려움"),
    (1., "전문가"),
    (1.03, "극한"),
];

/// A column of blocks laid out from the top.
pub(crate) struct Col {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    top: f32,
}

impl Col {
    pub fn new(x: f32, y: f32, w: f32) -> Col {
        Col { x, y, w, top: y }
    }

    pub fn take(&mut self, h: f32) -> Rect {
        let r = rect(self.x, self.y, self.w, h);
        self.y += h;
        r
    }

    /// Margins 20 and 10; the first heading has no top margin.
    pub fn h2(&mut self, p: &mut Painter, size: f32, text: &str) {
        if self.y > self.top {
            self.y += 20.;
        }
        let s = style(size, 700, INK).lh(1.3);
        self.y += p.paragraph(s, self.x, self.y, self.w, Align::Left, text) + 10.;
    }

    pub fn note(&mut self, p: &mut Painter, text: &str) {
        self.y += 6.;
        let s = style(14., 400, MUTE);
        self.y += p.paragraph(s, self.x, self.y, self.w, Align::Left, text) + 12.;
    }

    /// A segmented control with its bottom margin.
    pub fn seg(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        key: &str,
        labels: &[&str],
        sel: Option<usize>,
        wrap: bool,
    ) -> Option<usize> {
        let (h, picked) = g.seg(p, key, rect(self.x, self.y, self.w, 0.), labels, sel, wrap);
        self.y += h + 12.;
        picked
    }

    #[allow(clippy::too_many_arguments)]
    pub fn slider(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        key: &str,
        label: &str,
        shown: &str,
        range: (f64, f64, f64),
        value: f64,
    ) -> Option<f64> {
        let lines = p.wrap(style(15., 400, INK), self.w - 70., label).len();
        let h = Gui::SLIDER + (lines as f32 - 1.) * 22.5;
        let r = self.take(h);
        self.y += 10.;
        g.slider(p, id(key), r, label, shown, range, value)
    }

    /// A switch row; flips `value` and returns true when used.
    pub fn check(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        key: &str,
        label: &str,
        value: &mut bool,
    ) -> bool {
        let r = self.take(44.);
        let hit = g.check(p, id(key), r, label, *value);
        *value ^= hit;
        hit
    }

    /// `label.f` around a field; returns the field's box.
    pub fn label(&mut self, p: &mut Painter, text: &str) -> Rect {
        let s = style(14., 500, MUTE);
        p.text(s, self.x, self.y, Align::Left, text);
        self.y += s.height() + 4.;
        self.take(44.)
    }
}

/// Label above a field in one cell of a grid.
pub(crate) fn cell_label(p: &mut Painter, cell: Rect, text: &str) -> Rect {
    let s = style(14., 500, MUTE);
    p.text(s, cell.x, cell.y, Align::Left, text);
    rect(cell.x, cell.y + s.height() + 4., cell.w, 44.)
}

pub(crate) const CELL: f32 = 21. + 4. + 44.;

fn position<T: PartialEq>(list: &[T], v: &T) -> Option<usize> {
    list.iter().position(|x| x == v)
}

/// A card of a `.pick` list.
pub(crate) fn pick_card(g: &mut Gui, p: &mut Painter, key: Id, r: Rect, on: bool) -> bool {
    let c = g.control(key, r, false);
    p.fill(r, 8., if on { PICK } else { WHITE });
    let edge = if on {
        RED
    } else if c.hover {
        rgb(0xa9afb5)
    } else {
        LINE
    };
    p.border(r, 8., 2., edge);
    if c.ring {
        g.ring(p, r, 8.);
    }
    c.clicked
}

fn slider_text(u: SliderUnit, v: f64, m: f64) -> String {
    match u {
        SliderUnit::Horsepower => format!("{}마력", horsepower(v)),
        SliderUnit::Megajoule => format!("{v:.1} MJ"),
        SliderUnit::Kilogram => format!("{:.0} kg", v.round()),
        SliderUnit::PercentOfBase => format!("{:.0}%", (m * 100.).round()),
        SliderUnit::Share => format!("{:.1}%", v * 100.),
        SliderUnit::DiffLock => format!("{:.0}%", (v.min(0.95) * 100.).round()),
        SliderUnit::Ratio => format!("{m:.2}"),
        SliderUnit::Degree => format!("{:.0}°", v.round()),
    }
}

pub(crate) fn percent(v: f64) -> String {
    format!("{}%", (v * 100.).round())
}

/// The city's time of day.
pub(super) fn hours(g: &mut Gui, p: &mut Painter, c: &mut Col, s: &mut Settings, dirty: &mut bool) {
    c.h2(p, 18., "시간대");
    let sel = HOURS.iter().position(|h| h.0 == s.hour);
    if let Some(i) = c.seg(g, p, "hour", &HOURS.map(|h| h.1), sel, false) {
        s.hour = HOURS[i].0.into();
        *dirty = true;
    }
}

impl Menu {
    pub(crate) fn car_tab(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) {
        c.h2(p, 18., "차량");
        self.paint_section(g, p, ctx, c);
        for (i, &car) in CARS.iter().enumerate() {
            let s = &*ctx.settings;
            let on = s.car == car.key();
            let n = self.figures(s, car);
            let g150 = self.sheet(s, car, false).g150;
            let name = car_name(s, car);
            let inner = c.w - 30.;
            let desc = style(14., 400, MUTE);
            let lines = p.wrap(desc, inner, description(car));
            let h = 4.
                + 22.
                + 25.
                + 2.
                + 21.75
                + 2.
                + lines.len() as f32 * 21.
                + 2.
                + 6.
                + 1.
                + 7.
                + 37.7;
            let r = c.take(h);
            c.y += 8.;
            if pick_card(g, p, idx("cars", i), r, on) {
                ctx.settings.car = car.key().into();
                ctx.dirty = true;
                ctx.actions.push(MenuAction::CarChanged);
            }
            let (x, right, mut y) = (r.x + 15., r.right() - 15., r.y + 13.);
            p.text(style(20., 700, INK).lh(1.25), x, y, Align::Left, &name);
            let unit = style(13., 500, MUTE).lh(1.1);
            let uw = p.text(unit, right, y + 6., Align::Right, " 마력");
            let hp = style(20., 700, INK).lh(1.1).num();
            p.text(hp, right - uw, y + 1.5, Align::Right, &thousands(n.hp));
            y += 27.;
            p.text(style(14.5, 700, RED), x, y, Align::Left, car.def().tag);
            let weight = format!("{} kg · {}", thousands(n.kg), n.drive);
            p.text(desc, right, y + 0.5, Align::Right, &weight);
            y += 23.75;
            for l in &lines {
                p.text(desc, x, y, Align::Left, l);
                y += 21.;
            }
            y += 8.;
            p.fill(rect(x, y, inner, 1.), 0., LINE);
            y += 8.;
            let cells = [
                ("0-100", format!("{}초", nt(n.t100))),
                (
                    "0-200",
                    if n.t200 > 0. {
                        format!("{}초", nt(n.t200))
                    } else {
                        "-".into()
                    },
                ),
                ("최고속", format!("{}", n.top.round())),
                ("코너", format!("{g150:.1}G")),
            ];
            for (cell, (l, v)) in rect(x, y, inner, 37.7).columns(4, 8.).zip(cells) {
                p.text(
                    style(13., 400, MUTE).lh(1.3),
                    cell.x,
                    cell.y,
                    Align::Left,
                    l,
                );
                p.text(
                    style(16., 700, INK).lh(1.3),
                    cell.x,
                    cell.y + 17.,
                    Align::Left,
                    &v,
                );
            }
        }
        c.y -= 8.;

        let car = vehicle(&ctx.settings.car);
        let field = c.label(p, "고른 차 이름 바꾸기");
        let value = ctx
            .settings
            .names
            .get(car.key())
            .cloned()
            .unwrap_or_default();
        if let Some(v) = g.text_field(p, id("cName"), field, &value, 24, car.def().name) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                ctx.settings.names.remove(car.key());
            } else {
                // Spaces at the end are kept while typing.
                ctx.settings.names.insert(car.key().into(), v);
            }
            ctx.dirty = true;
            self.car_soon = 0.2;
        }

        c.h2(p, 18., "성능 조절");
        if let Some(i) = c.seg(g, p, "pre", &PRESET_NAMES, None, true) {
            if let Some(list) = vehicles::preset(PRESET_NAMES[i], car) {
                let m: BTreeMap<String, f64> =
                    list.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
                ctx.settings.mods.insert(car.key().into(), m);
                ctx.dirty = true;
            }
        }
        let base = vehicles::base_spec(car);
        let mut group = "";
        for sl in SLIDERS.iter().filter(|s| s.only.is_none_or(|o| o == car)) {
            if sl.group != group {
                group = sl.group;
                c.h2(p, 18., group);
            }
            let m = ctx
                .settings
                .mods
                .get(car.key())
                .and_then(|m| m.get(sl.key))
                .copied()
                .unwrap_or(1.);
            let b = base.get(sl.key).unwrap_or(0.);
            let shown = slider_text(sl.unit, b * m, m);
            let range = (sl.min, sl.max, 0.01);
            if let Some(v) = c.slider(g, p, &format!("s_{}", sl.key), sl.label, &shown, range, m) {
                let mods = ctx.settings.mods.entry(car.key().into()).or_default();
                if (v - 1.).abs() < 1e-9 {
                    mods.remove(sl.key);
                } else {
                    mods.insert(sl.key.into(), v);
                }
                ctx.dirty = true;
            }
        }
        c.h2(p, 18., "타이어");
        let keys: Vec<&str> = TYRES.iter().map(|t| t.id).collect();
        let names: Vec<&str> = TYRES.iter().map(|t| t.name).collect();
        let sel = position(&keys, &ctx.settings.tyre.as_str());
        if let Some(i) = c.seg(g, p, "tyre", &names, sel, false) {
            ctx.settings.tyre = keys[i].into();
            ctx.dirty = true;
            ctx.actions.push(MenuAction::CarChanged);
        }
        c.note(
            p,
            "소프트는 접지력이 가장 높고 빨리 닳습니다. 하드는 반대입니다.",
        );
    }

    pub(crate) fn track_tab(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
    ) {
        let tracks = ctx.tracks;
        let mut n = 0;
        for (title, group) in [
            ("실제 서킷", TrackGroup::Real),
            ("도시", TrackGroup::City),
            ("오프로드", TrackGroup::OffRoad),
        ] {
            let list: Vec<&TrackInfo> = tracks.iter().filter(|t| t.group() == group).collect();
            if list.is_empty() {
                continue;
            }
            c.h2(p, 18., &format!("{title} {}곳", list.len()));
            for t in list {
                let name = style(17., 700, INK).lh(1.25);
                let small = style(14., 400, MUTE);
                let tw = c.w - 30. - 78. - 12.;
                let names = p.wrap(name, tw, t.name);
                let detail = if t.roam() {
                    "신호등과 시내 차량".to_string()
                } else {
                    format!("{:.3} km · 코너 {}개", t.length / 1000., t.turns)
                };
                let mut sub = p.wrap(small, tw, t.place);
                sub.push(detail);
                let text_h = names.len() as f32 * name.height() + 2. + sub.len() as f32 * 21.;
                let r = c.take(text_h.max(58.) + 26.);
                c.y += 8.;
                let on = ctx.settings.track == t.id;
                if pick_card(g, p, idx("trks", n), r, on) && !on {
                    ctx.settings.track = t.id.clone();
                    ctx.dirty = true;
                    ctx.actions.push(MenuAction::TrackChanged);
                }
                n += 1;
                let k = 78. / 110.;
                let o = Vec2::new(r.x + 15., r.cy() - 82. * k / 2.);
                let pts: Vec<Vec2> = t.icon.iter().map(|&q| o + q * k).collect();
                if t.roam() {
                    street_icon(p, o, k);
                } else {
                    p.line(&pts, 3. * k, INK, true);
                }
                let x = r.x + 15. + 90.;
                let mut y = r.cy() - text_h / 2.;
                for l in &names {
                    p.text(name, x, y, Align::Left, l);
                    y += name.height();
                }
                y += 2.;
                for l in &sub {
                    p.text(small, x, y, Align::Left, l);
                    y += 21.;
                }
            }
            c.y -= 8.;
        }
        let off = tracks
            .iter()
            .any(|t| t.id == ctx.settings.track && t.off_road);
        if ctx.weather_ready && off {
            c.h2(p, 18., "날씨");
            let sel = WEATHER.iter().position(|w| w.0 == ctx.settings.weather);
            if let Some(i) = c.seg(g, p, "weather", &WEATHER.map(|w| w.1), sel, true) {
                ctx.settings.weather = WEATHER[i].0.into();
                ctx.dirty = true;
            }
        }
        c.note(
            p,
            "실제 서킷의 노면 형상은 TUMFTM racetrack-database(LGPL-3.0), 고저차와 폴 기록은 TracingInsights 2026 시즌 주행 데이터(Apache-2.0)를 썼습니다.",
        );
    }

    pub(crate) fn driver_tab(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
    ) {
        let mut changed = None;
        let row = c.take(CELL);
        c.y += 12.;
        let mut cells = row.columns(2, 10.);
        if let Some(cell) = cells.next() {
            let f = cell_label(p, cell, "이름");
            let shown = if ctx.settings.me.name == "나" && g.editing() == Some(id("pName")) {
                ""
            } else {
                &ctx.settings.me.name
            };
            let shown = shown.to_string();
            if let Some(v) = g.text_field(p, id("pName"), f, &shown, 10, "나") {
                // the cheat code typed as a name (`maybeCheat`)
                if crate::is_cheat(&v) {
                    self.open_cheat();
                }
                ctx.settings.me.name = if v.is_empty() { "나".into() } else { v };
                changed = Some(0.5);
            }
        }
        if let Some(cell) = cells.next() {
            let f = cell_label(p, cell, "등번호");
            let no = ctx.settings.me.no.to_string();
            if let Some(v) = g.text_field(p, id("pNo"), f, &no, 2, "1") {
                let digits: String = v.chars().filter(char::is_ascii_digit).collect();
                ctx.settings.me.no = digits.parse().unwrap_or(1).clamp(1, 99);
                changed = Some(0.5);
            }
        }
        let f = c.label(p, "팀 이름");
        let team = ctx.settings.me.team_name.clone();
        if let Some(v) = g.text_field(p, id("pTeam"), f, &team, 12, "") {
            ctx.settings.me.team_name = v;
            changed = Some(0.5);
        }
        c.y += 14.;

        let swatch =
            |g: &mut Gui, p: &mut Painter, c: &mut Col, key, colors: &[&str], v: &mut u8| {
                let r = rect(c.x, c.y, c.w, 0.);
                let (h, picked) = g.swatches(p, key, r, colors, *v as usize);
                c.y += h + 14.;
                picked.map(|i| *v = i as u8).is_some()
            };
        let face = &mut ctx.settings.me.face;
        c.h2(p, 18., "얼굴");
        if swatch(g, p, c, "fSkin", &SKINS, &mut face.skin) {
            changed = Some(0.02);
        }
        c.h2(p, 18., "머리");
        if let Some(i) = c.seg(g, p, "fHair", &HAIRS, Some(face.hair as usize), true) {
            face.hair = i as u8;
            changed = Some(0.02);
        }
        if swatch(g, p, c, "fHc", &HAIRC, &mut face.hc) {
            changed = Some(0.02);
        }
        c.h2(p, 18., "눈동자");
        if swatch(g, p, c, "fEye", &EYEC, &mut face.eye) {
            changed = Some(0.02);
        }
        for (key, label, v) in [
            ("f_jaw", "턱 너비", &mut face.jaw),
            ("f_nose", "코 크기", &mut face.nose),
            ("f_cheek", "광대", &mut face.cheek),
            ("f_brow", "눈썹 굵기", &mut face.brow),
            ("f_beard", "수염", &mut face.beard),
        ] {
            let shown = percent(*v);
            if let Some(n) = c.slider(g, p, key, label, &shown, (0., 1., 0.05), *v) {
                *v = n;
                changed = Some(0.26);
            }
        }
        let w = p.measure(style(16., 600, INK), "무작위 얼굴") + 32.;
        let r = c.take(44.);
        if g.button(
            p,
            id("fRand"),
            rect(r.x, r.y, w, 44.),
            "무작위 얼굴",
            Kind::Soft,
        ) {
            let mut seed = u64::from(g.time.to_bits()) | 1;
            let mut random = move || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed % 1_000_000) as f64 / 1_000_000.
            };
            face.skin = (random() * 6.) as u8;
            face.hair = (random() * 5.) as u8;
            face.hc = (random() * 7.) as u8;
            face.eye = (random() * 5.) as u8;
            face.jaw = random();
            face.nose = random();
            face.cheek = random();
            face.brow = random();
            face.beard = if random() < 0.5 { 0. } else { random() };
            changed = Some(0.01);
        }

        c.h2(p, 18., "유니폼과 차량 색");
        let row = c.take(CELL);
        c.y += 12.;
        let s = &mut *ctx.settings;
        let colors = s.col.iter_mut().chain(std::iter::once(&mut s.helmet));
        for (i, (cell, value)) in row.columns(4, 10.).zip(colors).enumerate() {
            let f = cell_label(p, cell, ["주색", "보조색", "강조색", "헬멧"][i]);
            if let Some(v) = g.color_field(p, idx("color", i), f, value) {
                if *value != v {
                    *value = v;
                    changed = Some(0.26);
                    self.car_soon = 0.2;
                }
            }
        }
        let names: Vec<&str> = TEAMS.iter().map(|t| t.name).collect();
        if let Some(i) = c.seg(g, p, "teamPre", &names, None, true) {
            s.col = TEAMS[i].c.map(String::from);
            s.helmet = TEAMS[i].c[2].into();
            s.me.team_name = TEAMS[i].name.into();
            changed = Some(0.01);
            self.car_soon = 0.01;
        }
        if let Some(delay) = changed {
            ctx.dirty = true;
            self.driver_soon = delay;
        }
    }

    pub(crate) fn race_tab(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
    ) {
        let modes = ["race", "time", "free"];
        let guide_key = key_with(ctx, crate::bindings::Act::guide);
        let tyre_key = key_with(ctx, crate::bindings::Act::tyre);
        let god_key = key_with(ctx, crate::bindings::Act::god);
        let s = &mut *ctx.settings;
        let mut dirty = false;
        c.h2(p, 18., "모드");
        let roam = s.track == ROAM;
        let sel = position(&modes, &s.mode.as_str());
        if roam {
            c.note(
                p,
                "해온시를 마음대로 달립니다. 지나가는 차도 멈춰 세우고 탈 수 있고, 지도에서 목적지를 누르면 길을 알려 줍니다.",
            );
        } else if let Some(i) = c.seg(
            g,
            p,
            "mode",
            &["그랑프리", "타임어택", "자유 모드"],
            sel,
            false,
        ) {
            s.mode = modes[i].into();
            dirty = true;
        }
        if roam {
            hours(g, p, c, s, &mut dirty);
            c.h2(p, 18., "교통량");
            let sel = DENSITY.iter().position(|d| d.0 == s.traffic);
            if let Some(i) = c.seg(g, p, "traffic", &DENSITY.map(|d| d.1), sel, false) {
                s.traffic = DENSITY[i].0.into();
                dirty = true;
            }
            c.h2(p, 18., "보행자");
            let sel = DENSITY.iter().position(|d| d.0 == s.crowd);
            if let Some(i) = c.seg(g, p, "crowd", &DENSITY.map(|d| d.1), sel, false) {
                s.crowd = DENSITY[i].0.into();
                dirty = true;
            }
            c.h2(p, 18., "경찰");
            let sel = Some(usize::from(!s.police));
            if let Some(i) = c.seg(g, p, "police", &["켜기", "끄기"], sel, false) {
                s.police = i == 0;
                dirty = true;
            }
        } else {
            c.note(
                p,
                match s.mode.as_str() {
                    "race" => "신호등 출발부터 결승까지 AI와 순위를 겨룹니다.",
                    "time" => "혼자 달리며 최고 기록에 도전합니다.",
                    _ => "피트에서 걸어서 시작합니다. 세워둔 모든 차와 달리는 차에 탈 수 있습니다.",
                },
            );
        }
        c.h2(p, 18., "플레이어");
        if let Some(i) = c.seg(
            g,
            p,
            "two",
            &["1인", "2인"],
            Some(usize::from(s.two.on)),
            false,
        ) {
            s.two.on = i == 1;
            if s.two.on && s.two.car == "f1" && s.car != "f1" && !s.two.set {
                s.two.car = s.car.clone();
            }
            dirty = true;
        }
        if s.two.on {
            c.note(
                p,
                "한 키보드로 화면을 나눠 달립니다. 1P는 W A S D, 2P는 방향키입니다.",
            );
            let row = c.take(CELL);
            c.y += 12.;
            let mut cells = row.columns(2, 10.);
            if let Some(cell) = cells.next() {
                let f = cell_label(p, cell, "2P 이름");
                let name = s.two.name.clone();
                if let Some(v) = g.text_field(p, id("n2"), f, &name, 10, "2P") {
                    s.two.name = if v.is_empty() { "2P".into() } else { v };
                    dirty = true;
                }
            }
            if let Some(cell) = cells.next() {
                let f = cell_label(p, cell, "2P 차량");
                let names: Vec<String> = CARS.iter().map(|&v| car_name(s, v)).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let sel = CARS.iter().position(|v| v.key() == s.two.car).unwrap_or(0);
                if let Some(i) = g.select(p, id("c2"), f, &names, sel) {
                    s.two.car = CARS[i].key().into();
                    s.two.set = true;
                    dirty = true;
                }
            }
            let sel = position(&["lr", "tb"], &s.two.split.as_str());
            if let Some(i) = c.seg(g, p, "spl", &["좌우 분할", "위아래 분할"], sel, false)
            {
                s.two.split = ["lr", "tb"][i].into();
                dirty = true;
            }
        }
        let time = s.mode == "time" || roam;
        let race = s.mode == "race" && !roam;
        if !time {
            let min = if s.mode == "free" { 0. } else { 1. };
            let shown = format!("{}대", s.n_ai);
            let range = (min, 21., 1.);
            if let Some(v) = c.slider(g, p, "nAI", "AI 상대 수", &shown, range, f64::from(s.n_ai))
            {
                s.n_ai = v as u32;
                dirty = true;
            }
            c.h2(p, 18., "상대 차종");
            let klass = ["same", "f1", "hk", "super", "off", "all"];
            let labels = [
                "나와 같은 차",
                "F1만",
                "현규현규 731만",
                "스포츠카 섞기",
                "오프로드 차 섞기",
                "전부 섞기",
            ];
            let sel = position(&klass, &s.klass.as_str());
            if let Some(i) = c.seg(g, p, "klass", &labels, sel, true) {
                s.klass = klass[i].into();
                dirty = true;
            }
            c.h2(p, 18., "AI 실력");
            let sel = SKILLS.iter().position(|k| k.0 == s.skill);
            if let Some(i) = c.seg(g, p, "skill", &SKILLS.map(|k| k.1), sel, true) {
                s.skill = SKILLS[i].0;
                dirty = true;
            }
        }
        if race {
            let shown = format!("{}바퀴", s.laps);
            if let Some(v) = c.slider(
                g,
                p,
                "laps",
                "바퀴 수",
                &shown,
                (1., 30., 1.),
                f64::from(s.laps),
            ) {
                s.laps = v as u32;
                dirty = true;
            }
            let shown = format!("{}번째", s.grid);
            if let Some(v) = c.slider(
                g,
                p,
                "grid",
                "출발 순서",
                &shown,
                (1., 22., 1.),
                f64::from(s.grid),
            ) {
                s.grid = v as u32;
                dirty = true;
            }
            dirty |= c.check(g, p, "warmup", "웜업 바퀴", &mut s.warmup_lap);
        }
        if !time {
            dirty |= c.check(
                g,
                p,
                "same",
                "같은 차종 AI에 내 성능 설정 적용",
                &mut s.same,
            );
        }
        c.h2(p, 18., "접지력");
        let sel = GRIP_CHOICES.iter().position(|k| k.0 == s.grip);
        if let Some(i) = c.seg(g, p, "grp", &GRIP_CHOICES.map(|k| k.1), sel, false) {
            s.grip = GRIP_CHOICES[i].0.into();
            dirty = true;
        }
        c.note(
            p,
            "높을수록 코너를 빨리 돌고 덜 미끄러집니다. 모든 차와 AI에 똑같이 적용되며, 사실적은 실제 랩 타임에 맞춘 값입니다.",
        );
        dirty |= c.check(
            g,
            p,
            "tyreSim",
            "타이어 온도·마모에 따른 접지력 변화",
            &mut s.tyre_sim,
        );
        c.h2(p, 18., "드리프트 각도");
        let angles = [26u32, 38, 50];
        let sel = position(&angles, &s.drift_a);
        if let Some(i) = c.seg(g, p, "dra", &["작게", "보통", "크게"], sel, false) {
            s.drift_a = angles[i];
            dirty = true;
        }
        let best = if s.drift_best > 0 {
            format!(" 내 최고 점수 {}점.", thousands(s.drift_best as f64))
        } else {
            String::new()
        };
        let (press, release) = if ctx.pad {
            let hint = |a| crate::pad::hint(ctx.bindings, true, a);
            (
                format!(
                    "{}(F1은 {})",
                    hint(crate::bindings::Act::boost),
                    hint(crate::bindings::Act::drift)
                ),
                "버튼을",
            )
        } else {
            ("스페이스(F1은 C)".to_string(), "키를")
        };
        c.note(p, &format!("달리면서 {press}를 누른 채 꺾으면 뒤가 미끄러집니다. 꺾은 만큼 각도가 커지고, {release} 놓으면 다시 잡힙니다. 오래 미끄러질수록 부스터가 3단계까지 모이고, {release} 놓는 순간 튀어 나갑니다.{best}"));
        dirty |= c.check(g, p, "dbo", "드리프트 부스터", &mut s.dboost);
        c.h2(p, 18., "조향 방식");
        let sel = position(&["key", "mouse"], &s.steer.as_str());
        if let Some(i) = c.seg(g, p, "stm", &["키보드", "마우스·트랙패드"], sel, false) {
            s.steer = ["key", "mouse"][i].into();
            dirty = true;
        }
        if s.steer == "mouse" {
            c.note(p, "커서를 화면 가운데에서 옆으로 옮긴 만큼 핸들이 꺾입니다. 가속과 브레이크는 키보드를 그대로 씁니다.");
            let shown = percent(s.msens);
            let range = (0.5, 2., 0.05);
            if let Some(v) = c.slider(g, p, "msens", "마우스 조향 감도", &shown, range, s.msens)
            {
                s.msens = v;
                dirty = true;
            }
        }
        c.h2(p, 18., "바닥 가이드");
        let sel = Some(usize::from(!s.assist.line));
        if let Some(i) = c.seg(g, p, "gd", &["켜기", "끄기"], sel, false) {
            s.assist.line = i == 0;
            dirty = true;
        }
        c.note(p, &format!("추천 주행 라인을 바닥에 초록(가속)·노랑·빨강(감속)으로 표시합니다. 달리는 중에는 {guide_key} 켜고 끕니다."));
        c.h2(p, 18., "피트 타이어 교체");
        let pit = ["same", "soft", "medium", "hard", "keep"];
        let labels = ["같은 타이어", "소프트", "미디엄", "하드", "교체 안 함"];
        let sel = position(&pit, &s.pit_t.as_str());
        if let Some(i) = c.seg(g, p, "ptt", &labels, sel, true) {
            s.pit_t = pit[i].into();
            dirty = true;
        }
        c.note(p, &format!("피트에 멈추면 고른 타이어로 바꿉니다. 달리는 중에는 {tyre_key} 다음에 끼울 타이어를 고릅니다."));
        dirty |= c.check(g, p, "pitMsg", "피트 안내 메시지", &mut s.pit_message);
        c.h2(p, 18., "차 내구성");
        if let Some(i) = c.seg(
            g,
            p,
            "gdm",
            &["기본", "무적"],
            Some(usize::from(s.god)),
            false,
        ) {
            s.god = i == 1;
            dirty = true;
        }
        c.note(p, &format!("무적이면 내 차가 부서지거나 느려지지 않습니다. 달리는 중에는 {god_key} 켜고 끕니다."));
        c.h2(p, 18., "고장 났을 때");
        let sel = Some(usize::from(s.auto_tow));
        if let Some(i) = c.seg(
            g,
            p,
            "atow",
            &["견인차 직접 부르기", "견인차 자동 호출"],
            sel,
            false,
        ) {
            s.auto_tow = i == 1;
            dirty = true;
        }
        c.note(p, "차가 부서져 멈추면 견인차가 피트까지 옮겨 수리합니다. 새 차로 다시 시작할 수도 있습니다.");
        c.h2(p, 18., "주행 보조");
        let same = |a: &crate::settings::Assist| {
            let mut a = *a;
            a.line = s.assist.line;
            a == s.assist
        };
        let sel = ASSISTS.iter().position(|a| same(&a.1));
        if let Some(i) = c.seg(g, p, "ass", &ASSISTS.map(|a| a.0), sel, false) {
            let line = s.assist.line;
            s.assist = ASSISTS[i].1;
            s.assist.line = line;
            dirty = true;
        }
        let a = &mut s.assist;
        dirty |= c.check(g, p, "a_tc", "트랙션 컨트롤", &mut a.tc);
        dirty |= c.check(g, p, "a_abs", "ABS", &mut a.abs);
        dirty |= c.check(g, p, "a_steer", "조향·미끄럼 보조", &mut a.steer);
        dirty |= c.check(g, p, "a_brake", "자동 감속", &mut a.brake);
        dirty |= c.check(g, p, "a_gear", "자동 변속", &mut a.gear);
        c.y += 12.;
        let shown = format!("{}%", (100. + s.sens * 34.).round());
        if let Some(v) = c.slider(
            g,
            p,
            "sens",
            "키보드 조향 속도",
            &shown,
            (-1., 3., 0.1),
            s.sens,
        ) {
            s.sens = v;
            dirty = true;
        }
        ctx.dirty |= dirty;
    }

    /// Colour of a car's entry in the standings (`DESIGN[type].col`).
    pub fn design_color(v: VehicleId) -> Color {
        css(design_col(v))
    }
}

pub(crate) fn design_col(v: VehicleId) -> &'static str {
    match v {
        VehicleId::Silver => "#aeb4b8",
        VehicleId::Alpen => "#1e5f8f",
        VehicleId::Verm => "#b0121c",
        VehicleId::Nero => "#c98a12",
        VehicleId::Stella => "#e9ebe8",
        VehicleId::Hyper => "#1b1d20",
        VehicleId::Hk731 => "#e8e4da",
        VehicleId::Sedan => "#5d7568",
        VehicleId::Sky => "#0c9a8b",
        VehicleId::Rally => "#1565c9",
        VehicleId::Volt => "#d1521c",
        _ => "#cccccc",
    }
}

/// A few blocks and the elevated road, in the icon's 110x82 box.
fn street_icon(p: &mut Painter, o: Vec2, k: f32) {
    let mut line = |w: f32, c, q: &[[f32; 2]]| {
        let q: Vec<Vec2> = q.iter().map(|&v| o + Vec2::from(v) * k).collect();
        p.line(&q, w * k, c, false);
    };
    for x in [12., 34., 56., 98.] {
        line(3., INK, &[[x, 8.], [x, 74.]]);
    }
    for y in [8., 30., 52., 74.] {
        line(3., INK, &[[12., y], [98., y]]);
    }
    line(6., RED, &[[34., 30.], [68., 30.], [77., 39.], [77., 74.]]);
}

/// The key or pad button of an action, with the words that lead on to a verb.
fn key_with(ctx: &MenuCtx, a: crate::bindings::Act) -> String {
    let hint = crate::pad::hint(ctx.bindings, ctx.pad, a);
    if ctx.pad {
        format!("{hint} 눌러")
    } else {
        format!("{hint} 키로")
    }
}

//! `#modal`: graphics, key settings, pause, results, cheat and records.
use super::tabs::{cell_label, percent, Col};
use super::*;
use crate::bindings::{Act, PadSource, GROUPS};
use crate::input::{code_name, Devices, Press, PAD_B};
use crate::settings::{Gfx, Pad, PRESETS, RESOLUTIONS};
use f1_core::vehicles::CARS;
use f1_core::world::World;

#[derive(Clone, Debug, PartialEq)]
pub struct ResultRow {
    pub place: String,
    pub name: String,
    pub car: String,
    pub gap: String,
    pub best: String,
    pub me: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub title: String,
    pub rows: Vec<ResultRow>,
    /// A LAN race, and whether this player hosts it.
    pub online: bool,
    pub host: bool,
}

impl Results {
    /// `ui.js` `results`/`resHtml`.
    pub fn from_world(w: &World, names: &dyn Fn(VehicleId) -> String) -> Results {
        let me = w.player().me;
        let pos = |id| w.entry(id).map_or(0, |e| e.pos);
        let title = if let Some(p2) = w.players.get(1) {
            format!("1P {}위, 2P {}위", pos(w.players[0].me), pos(p2.me))
        } else {
            match w.entry(me).map(|e| e.finished) {
                Some(f) if f > 0 => format!("{f}위로 완주"),
                _ => "레이스 결과".into(),
            }
        };
        let first = w
            .order
            .first()
            .and_then(|&i| w.entry(i))
            .and_then(|e| e.fin_t);
        let rows = w
            .order
            .iter()
            .enumerate()
            .filter_map(|(i, &cid)| {
                let (car, e) = (w.car(cid)?, w.entry(cid)?);
                let gap = if e.out {
                    String::new()
                } else if e.finished > 0 {
                    match (i, e.fin_t, first) {
                        (0, t, _) => fmt(t),
                        (_, Some(t), Some(f)) => format!("+{:.2}", t - f),
                        _ => String::new(),
                    }
                } else {
                    "주행 중".into()
                };
                Some(ResultRow {
                    place: if e.out {
                        "중단".into()
                    } else {
                        (i + 1).to_string()
                    },
                    name: w.label(cid),
                    car: names(car.kind),
                    gap,
                    best: fmt(e.best_lap),
                    me: w.own(cid) || cid == me,
                })
            })
            .collect();
        Results {
            title,
            rows,
            online: false,
            host: false,
        }
    }
}

/// "조작 방식" in the order shown.
const MODES: [&str; 3] = ["auto", "key", "pad"];
const MODE_NAMES: [&str; 3] = ["자동", "키보드", "패드"];

pub(crate) fn mode_name(mode: &str) -> &'static str {
    MODE_NAMES[MODES.iter().position(|&m| m == mode).unwrap_or(0)]
}

#[derive(Clone, Debug)]
pub(crate) enum Dialog {
    Graphics,
    Keys,
    PadTest,
    Pause {
        online: bool,
        host: bool,
    },
    Results(Results),
    Cheat,
    Records {
        track: Option<String>,
        car: usize,
    },
    /// The city's paint shop: the car's paint as it came in and now.
    Spray(Spray),
    /// The cars bought in the city, to call one of them.
    Garage(Vec<VehicleId>),
    Update,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Spray {
    car: VehicleId,
    factory: Paint,
    before: Option<Paint>,
    paint: Option<Paint>,
    /// Not on the car yet.
    fresh: bool,
}

/// Waiting for a key or pad control to bind.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rebind {
    pub act: Act,
    /// 0 and 1 are the keyboard slots, 2 the pad.
    pub slot: usize,
    pub left: f32,
}

const PAD_WAIT: f32 = 6.;

impl Menu {
    pub(super) fn open(&mut self, d: Dialog) {
        self.rebind = None;
        self.card_h = 0.;
        self.dialogs.push(d);
    }

    pub fn open_graphics(&mut self) {
        self.open(Dialog::Graphics);
    }

    pub fn open_keys(&mut self) {
        self.open(Dialog::Keys);
    }

    pub fn open_records(&mut self) {
        self.open(Dialog::Records {
            track: None,
            car: 0,
        });
    }

    pub fn open_pause(&mut self, online: bool, host: bool) {
        self.dialogs.clear();
        self.open(Dialog::Pause { online, host });
    }

    pub fn open_results(&mut self, r: Results) {
        self.dialogs.clear();
        self.open(Dialog::Results(r));
    }

    /// The paint shop for the car the player sits in.
    pub fn open_spray(&mut self, car: VehicleId, factory: Paint, paint: Option<Paint>) {
        self.dialogs.clear();
        self.open(Dialog::Spray(Spray {
            car,
            factory,
            before: paint,
            paint,
            fresh: false,
        }));
    }

    pub fn open_garage(&mut self, cars: Vec<VehicleId>) {
        self.dialogs.clear();
        self.open(Dialog::Garage(cars));
    }

    fn garage(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
        cars: &[VehicleId],
    ) -> Id {
        self.heading(g, p, ctx, c, "내 차고", true);
        if self.dialogs.is_empty() {
            return id("dlgClose");
        }
        c.note(p, "고른 차를 가까운 길가로 부릅니다.");
        for (i, &car) in cars.iter().enumerate() {
            let name = car_name(ctx.settings, car);
            if Self::menu_button(g, p, c, &format!("garage{i}"), &name, Kind::Soft) {
                self.close_all();
                ctx.actions.push(MenuAction::CallCar(car));
            }
        }
        id("garage0")
    }

    fn spray(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
        mut q: Spray,
    ) -> Id {
        self.heading(g, p, ctx, c, "도색 가게", true);
        if self.dialogs.is_empty() {
            return id("dlgClose");
        }
        let cost = crate::hud::won(f1_core::world::SPRAY);
        c.note(
            p,
            &format!(
                "{} 도색. 한 번에 {cost}입니다.",
                car_name(ctx.settings, q.car)
            ),
        );
        if let Some(change) = self.paint_editor(g, p, c, q.factory, q.paint) {
            q.paint = change;
            q.fresh = true;
        }
        // The car is redrawn once the slider is let go.
        if q.fresh && !g.ptr.down {
            q.fresh = false;
            ctx.actions.push(MenuAction::PaintTry(q.paint));
        }
        if let Some(Dialog::Spray(kept)) = self.dialogs.last_mut() {
            *kept = q;
        }
        if Self::menu_button(g, p, c, "sprayGo", &format!("{cost}에 칠하기"), Kind::Red) {
            self.close_all();
            ctx.actions.push(MenuAction::PaintBuy(q.before, q.paint));
        }
        if Self::menu_button(g, p, c, "sprayNo", "그만두기", Kind::Soft) {
            self.close(g, ctx);
        }
        id("sprayGo")
    }

    pub fn open_cheat(&mut self) {
        self.open(Dialog::Cheat);
    }

    pub fn close_all(&mut self) {
        self.dialogs.clear();
        self.rebind = None;
    }

    /// The close button, Esc or pad B.
    pub(crate) fn close(&mut self, g: &mut Gui, ctx: &mut MenuCtx) {
        // The results stay until a button is chosen.
        if matches!(self.dialogs.last(), Some(Dialog::Results(_))) {
            return;
        }
        let d = self.dialogs.pop();
        self.rebind = None;
        self.card_h = 0.;
        g.close_layer();
        if let Some(Dialog::Spray(q)) = &d {
            ctx.actions.push(MenuAction::PaintTry(q.before));
        }
        if matches!(d, Some(Dialog::Pause { .. })) && self.dialogs.is_empty() {
            ctx.actions.push(MenuAction::Resume);
        }
    }

    pub fn rebinding(&self) -> bool {
        self.rebind.is_some()
    }

    /// While waiting for a control, take this frame's presses from the UI.
    pub fn capture(&mut self, devices: &mut Devices, ctx: &mut MenuCtx, dt: f32) {
        let Some(mut r) = self.rebind else { return };
        r.left -= dt;
        let presses = std::mem::take(&mut devices.presses);
        let mut done = r.left <= 0. || devices.pointer.pressed;
        for press in presses {
            if done {
                break;
            }
            let a = r.act as usize;
            if r.slot < 2 {
                match press {
                    Press::Key(k) => {
                        let mut code = code_name(k);
                        if code == "Delete" {
                            code.clear();
                        } else if code.is_empty() {
                            continue;
                        }
                        if let Some(o) = ctx.bindings.key_conflict(r.act, &code) {
                            self.toast(format!("'{}'와(과) 같은 키예요", o.def().label));
                        }
                        ctx.bindings.keys[a][r.slot] = code;
                        done = true;
                        ctx.dirty = true;
                    }
                    Press::Pad(_, PAD_B) => done = true,
                    _ => {}
                }
            } else {
                let src = match press {
                    Press::Pad(_, b) => Some(PadSource::Button(b)),
                    Press::Axis(_, axis, dir) => Some(PadSource::Axis(axis, dir)),
                    Press::Key(k) => {
                        match code_name(k).as_str() {
                            "Delete" => {
                                ctx.bindings.pad[a] = None;
                                ctx.dirty = true;
                                done = true;
                            }
                            "Escape" => done = true,
                            _ => {}
                        }
                        None
                    }
                };
                if let Some(src) = src {
                    // Pressing the control it already has clears it.
                    let next = (ctx.bindings.pad(r.act) != Some(src)).then_some(src);
                    if let Some(o) = next.and_then(|s| ctx.bindings.pad_conflict(r.act, s)) {
                        self.toast(format!("'{}'와(과) 같은 버튼이에요", o.def().label));
                    }
                    ctx.bindings.pad[a] = next;
                    ctx.dirty = true;
                    done = true;
                }
            }
        }
        self.rebind = (!done).then_some(r);
    }

    pub(crate) fn draw_dialog(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx) {
        let Some(d) = self.dialogs.last().cloned() else {
            return;
        };
        let size = g.size;
        g.layer = 1;
        let shade = if matches!(d, Dialog::Spray(_)) {
            0.
        } else {
            0.6
        };
        p.fill(rect(0., 0., size.x, size.y), 0., rgba(15, 17, 19, shade));
        let wide = matches!(d, Dialog::Graphics | Dialog::Records { .. });
        let w = (size.x - 32.).min(if wide { 860. } else { 680. });
        let max = size.y - 32.;
        let fresh = self.card_h == 0.;
        let h = if fresh { max } else { self.card_h.min(max) };
        // The paint shop leaves the car in sight.
        let aside = matches!(d, Dialog::Spray(_));
        let (w, x) = if aside {
            let w = w.min(size.x * 0.4).max(360.).min(size.x - 32.);
            (w, size.x - w - 16.)
        } else {
            (w, (size.x - w) / 2.)
        };
        let card = rect(x, (size.y - h) / 2., w, h);
        p.fill(card, 12., WHITE);
        let scroll = id("card");
        if fresh {
            g.scroll_top(scroll);
        }
        let top = g.begin_scroll(p, scroll, card);
        let mut c = Col::new(card.x + 24., top + 22., w - 48.);
        let primary = match d {
            Dialog::Graphics => self.graphics(g, p, ctx, &mut c),
            Dialog::Keys => self.keys(g, p, ctx, &mut c),
            Dialog::PadTest => self.pad_test(g, p, ctx, &mut c),
            Dialog::Pause { online, host } => self.pause(g, p, ctx, &mut c, online, host),
            Dialog::Results(r) => self.results(g, p, ctx, &mut c, &r),
            Dialog::Cheat => self.cheat(g, p, ctx, &mut c),
            Dialog::Spray(q) => self.spray(g, p, ctx, &mut c, q),
            Dialog::Garage(cars) => self.garage(g, p, ctx, &mut c, &cars),
            Dialog::Records { track, car } => self.records(g, p, ctx, &mut c, track, car),
            Dialog::Update => self.update_dialog(g, p, ctx, &mut c),
        };
        let bottom = c.y + 22.;
        g.end_scroll(p, bottom);
        if fresh {
            g.show_ring(primary);
        }
        // The dialog may have closed or changed while it was drawn.
        if self.card_h == 0. && !fresh {
            return;
        }
        self.card_h = bottom - top;
    }

    /// Title row with a close button; returns the button.
    pub(super) fn heading(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
        title: &str,
        closable: bool,
    ) -> Id {
        let h = if closable { 44. } else { 31.2 };
        let r = c.take(h);
        p.text(
            style(24., 700, INK).lh(1.3),
            r.x,
            r.cy() - 15.6,
            Align::Left,
            title,
        );
        c.y += 12.;
        let close = id("dlgClose");
        if closable {
            let w = p.measure(style(16., 600, INK), "닫기") + 32.;
            if g.button(
                p,
                close,
                rect(r.right() - w, r.y, w, 44.),
                "닫기",
                Kind::Soft,
            ) {
                self.close(g, ctx);
            }
        }
        close
    }

    #[allow(unused_assignments)] // the grid macros count one past the last cell
    fn graphics(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) -> Id {
        let first = self.heading(g, p, ctx, c, "그래픽", true);
        let preset = ctx.settings.preset.clone().unwrap_or_else(|| "mid".into());
        let names: Vec<&str> = PRESETS
            .iter()
            .map(|k| f1_render::Quality::by_key(k).map_or("", |q| q.name))
            .collect();
        let sel = if ctx.settings.gfx.is_some() {
            None
        } else {
            PRESETS.iter().position(|k| *k == preset)
        };
        if let Some(i) = c.seg(g, p, "gp", &names, sel, true) {
            let fps = ctx.settings.fps;
            ctx.settings.preset = Some(PRESETS[i].into());
            ctx.settings.gfx = None;
            ctx.settings.fps = fps;
            ctx.dirty = true;
            ctx.actions.push(MenuAction::GraphicsChanged);
        }
        c.note(p, ctx.gpu_info);
        self.resolution(g, p, ctx, c);
        let mut q = ctx
            .settings
            .gfx
            .clone()
            .unwrap_or_else(|| Gfx::preset(&preset));
        let before = q.clone();

        let n = (((c.w + 28.) / 288.).floor() as usize).max(1);
        let cw = (c.w - 28. * (n as f32 - 1.)) / n as f32;
        let (x, y) = (c.x, c.y);
        // A row with a drop-down is taller than one with sliders only.
        const DROP: [bool; 15] = [
            true, true, true, false, true, true, false, false, false, false, false, false, false,
            false, false,
        ];
        let row_h: Vec<f32> = DROP
            .chunks(n)
            .map(|r| if r.contains(&true) { 81. } else { 64. })
            .collect();
        let cell = |i: usize| {
            let top: f32 = row_h.iter().take(i / n).sum();
            rect(x + (i % n) as f32 * (cw + 28.), y + top, cw, 70.)
        };
        let mut i = 0;
        let pc = |v: f64| percent(v);
        let off = |v: f64| if v > 0. { percent(v) } else { "끔".into() };
        let meters = |v: f64| format!("{v} m");
        macro_rules! range {
            ($key:literal, $label:literal, $min:expr, $max:expr, $step:expr, $v:expr, $f:expr) => {{
                let shown = $f($v);
                if let Some(v) = g.slider(
                    p,
                    id($key),
                    cell(i),
                    $label,
                    &shown,
                    ($min, $max, $step),
                    $v,
                ) {
                    $v = v;
                }
                i += 1;
            }};
        }
        macro_rules! choose {
            ($key:literal, $label:literal, $v:expr, $list:expr) => {{
                let r = cell(i);
                p.text(style(15., 400, INK), r.x, r.y, Align::Left, $label);
                let list: &[(u32, &str)] = &$list;
                let names: Vec<&str> = list.iter().map(|x| x.1).collect();
                let sel = list.iter().position(|x| x.0 == $v).unwrap_or(0);
                if let Some(k) = g.select(p, id($key), rect(r.x, r.y + 24., r.w, 44.), &names, sel)
                {
                    $v = list[k].0;
                }
                i += 1;
            }};
        }
        choose!(
            "g_msaa",
            "계단 현상 제거",
            q.msaa,
            [
                (0, "빠른 방식"),
                (2, "MSAA 2배"),
                (4, "MSAA 4배"),
                (8, "MSAA 8배")
            ]
        );
        choose!(
            "g_shadow",
            "그림자 해상도",
            q.shadow,
            [
                (1024, "1024"),
                (2048, "2048"),
                (4096, "4096"),
                (8192, "8192")
            ]
        );
        choose!(
            "g_casc",
            "그림자 단계",
            q.casc,
            [(1, "1단계"), (2, "2단계"), (3, "3단계"), (4, "4단계")]
        );
        range!("g_shFar", "그림자 거리", 60., 900., 20., q.sh_far, meters);
        choose!(
            "g_ao",
            "틈새 음영",
            q.ao,
            [(0, "끄기"), (1, "보통"), (2, "높음"), (3, "최고")]
        );
        choose!(
            "g_refl",
            "차체 실시간 반사",
            q.refl,
            [(0, "하늘만"), (1, "보통"), (2, "높음"), (3, "최고")]
        );
        range!("g_car", "차량 정밀도", 0.5, 2., 0.1, q.car, pc);
        range!(
            "g_carLod",
            "정밀 차량 표시 거리",
            10.,
            200.,
            5.,
            q.car_lod,
            meters
        );
        range!("g_grass", "잔디", 0., 2., 0.05, q.grass, off);
        range!("g_trees", "나무 밀도", 0.2, 1., 0.05, q.trees, pc);
        range!(
            "g_treeNear",
            "정밀 나무 거리",
            20.,
            600.,
            10.,
            q.tree_near,
            meters
        );
        range!("g_crowd", "관중 수", 0., 1.4, 0.05, q.crowd, pc);
        range!("g_far", "시야 거리", 0.4, 1.5, 0.1, q.far, pc);
        range!("g_blur", "움직임 흐림", 0., 1.5, 0.1, q.blur, off);
        range!("g_parts", "연기와 파편", 0.2, 2., 0.1, q.parts, pc);
        c.y += row_h.iter().sum::<f32>();
        c.check(g, p, "g_bloom", "빛 번짐", &mut q.bloom);
        c.check(g, p, "g_rays", "태양 빛줄기", &mut q.rays);
        let mut fps = ctx.settings.fps;
        if c.check(g, p, "g_fps", "초당 프레임 표시", &mut fps) {
            ctx.settings.fps = fps;
            ctx.dirty = true;
            ctx.actions.push(MenuAction::GraphicsChanged);
        }
        if q != before {
            ctx.settings.gfx = Some(q);
            ctx.settings.preset = Some(preset);
            ctx.dirty = true;
            ctx.actions.push(MenuAction::GraphicsChanged);
        }
        first
    }

    /// The render resolution, apart from the presets, and what it comes to in
    /// this window.
    fn resolution(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) {
        let limit = match ctx.max_texture {
            0 => 8192,
            n => n,
        };
        let size = |lines| f1_render::internal_size(ctx.screen, lines, limit);
        // Only what the graphics device can make at this window's shape.
        let fits: Vec<(u32, &str)> = RESOLUTIONS
            .into_iter()
            .filter(|&(lines, _)| lines == 0 || size(lines)[1] == lines)
            .collect();
        let names: Vec<&str> = fits.iter().map(|r| r.1).collect();
        let sel = fits.iter().position(|r| r.0 == ctx.settings.resolution);
        let head = style(15., 400, INK);
        p.text(head, c.x, c.y, Align::Left, "해상도");
        c.y += head.height() + 6.;
        if let Some(i) = c.seg(g, p, "gres", &names, sel, true) {
            ctx.settings.resolution = fits[i].0;
            ctx.dirty = true;
            ctx.actions.push(MenuAction::GraphicsChanged);
        }
        let [w, h] = size(ctx.settings.resolution);
        c.note(p, &format!("현재 {w}×{h}"));
    }

    fn keys(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) -> Id {
        let first = self.heading(g, p, ctx, c, "키 설정", true);
        Self::mode_seg(g, p, ctx, c, "km");
        let r = c.take(52.);
        if g.button(p, id("kTest"), r, "게임패드 테스트", Kind::Soft) {
            self.open(Dialog::PadTest);
        }
        c.y += 8.;
        c.note(p, "바꿀 칸을 누른 뒤 원하는 키나 게임패드 버튼을 누르세요. Delete는 비우기이고, 게임패드 칸은 같은 버튼을 다시 눌러도 비워집니다. 빨간 테두리는 겹치는 키입니다.");
        let cw = ((c.w * 0.62 - 12.) / 3.).min(126.);
        let mut n = 0;
        for (title, acts) in GROUPS {
            c.y += 16.;
            let head = style(18., 700, INK).lh(1.3);
            p.text(head, c.x, c.y, Align::Left, title);
            for (k, t) in ["키 1", "키 2", "게임패드"].iter().enumerate() {
                let x = c.x + c.w - (3 - k) as f32 * (cw + 6.) + 6. + cw / 2.;
                p.text(style(13., 500, MUTE), x, c.y + 3., Align::Center, t);
            }
            c.y += head.height() + 6.;
            for &act in *acts {
                let label = style(15., 400, INK);
                let lw = c.w - 3. * (cw + 6.) - 10.;
                let lines = p.wrap(label, lw, act.def().label);
                let h = (lines.len() as f32 * label.height()).max(44.) + 9.;
                let r = c.take(h);
                for (i, l) in lines.iter().enumerate() {
                    let y = r.cy() - lines.len() as f32 * label.height() / 2.
                        + i as f32 * label.height();
                    p.text(label, r.x, y, Align::Left, l);
                }
                p.fill(rect(r.x, r.bottom() - 1., r.w, 1.), 0., LINE);
                for slot in 0..3 {
                    let b = rect(
                        r.right() - (3 - slot) as f32 * (cw + 6.) + 6.,
                        r.cy() - 22.,
                        cw,
                        44.,
                    );
                    let waiting = self.rebind.is_some_and(|w| w.act == act && w.slot == slot);
                    let (text, dup) = if slot < 2 {
                        let code = ctx.bindings.key(act, slot);
                        (
                            crate::input::key_name(code),
                            ctx.bindings.key_conflict(act, code).is_some(),
                        )
                    } else {
                        match ctx.bindings.pad(act) {
                            Some(s) => (s.to_string(), ctx.bindings.pad_conflict(act, s).is_some()),
                            None => ("없음".into(), false),
                        }
                    };
                    let text = if !waiting {
                        text
                    } else if slot < 2 {
                        "키를 누르세요".into()
                    } else {
                        "버튼을 누르세요".into()
                    };
                    let resp = g.control(Menu::key_id(n), b, false);
                    n += 1;
                    let bg = if waiting {
                        RED
                    } else if resp.hover {
                        LINE
                    } else {
                        SOFT
                    };
                    p.fill(b, 6., bg);
                    if dup {
                        p.border(b, 6., 2., RED);
                    }
                    let size = if p.measure(style(14., 600, INK), &text) > cw - 6. {
                        11.
                    } else {
                        14.
                    };
                    p.center(
                        style(size, 600, if waiting { WHITE } else { INK }),
                        b,
                        &text,
                    );
                    if resp.ring {
                        g.ring(p, b, 6.);
                    }
                    if resp.clicked {
                        self.rebind = Some(Rebind {
                            act,
                            slot,
                            left: PAD_WAIT,
                        });
                    }
                }
            }
        }

        c.y += 16.;
        c.h2(p, 18., "마우스와 게임패드");
        c.note(p, "걷기에서는 화면을 클릭하고 마우스로 둘러봅니다. 운전 중에는 마우스를 끌어 주변을 봅니다. 게임패드는 오른쪽 스틱으로 둘러봅니다. 메뉴에서는 십자 버튼이나 왼쪽 스틱으로 고르고 A로 누르며, B는 뒤로, LB·RB는 탭 이동입니다.");
        let pad = &mut ctx.settings.pad;
        let mut dirty = false;
        let mut items: Vec<String> = vec!["자동".into(), "사용 안 함".into()];
        let mut ids: Vec<i32> = vec![-1, -2];
        for (i, &dev) in ctx.pads.iter().enumerate() {
            items.push(format!("게임패드 {}", i + 1));
            ids.push(dev as i32);
        }
        let names: Vec<&str> = items.iter().map(String::as_str).collect();
        for (i, label) in ["1P 게임패드", "2P 게임패드"].iter().enumerate() {
            let f = c.label(p, label);
            let sel = ids.iter().position(|&v| v == pad.player[i]).unwrap_or(0);
            if let Some(k) = g.select(p, idx("padSel", i), f, &names, sel) {
                pad.player[i] = ids[k];
                dirty = true;
            }
            c.y += 12.;
        }
        if ctx.pads.is_empty() {
            c.note(
                p,
                "연결된 게임패드가 없습니다. 연결하면 바로 쓸 수 있습니다.",
            );
        }
        macro_rules! range {
            ($key:literal, $label:literal, $min:expr, $max:expr, $v:expr, $f:expr) => {{
                let shown = $f($v);
                if let Some(v) = c.slider(g, p, $key, $label, &shown, ($min, $max, 0.05), $v) {
                    $v = v;
                    dirty = true;
                }
            }};
        }
        let pc = |v: f64| percent(v);
        let times = |v: f64| format!("{v:.2}");
        range!("p_dz", "스틱 데드존", 0., 0.5, pad.deadzone, pc);
        range!("p_sens", "조향 감도", 0.3, 2., pad.sens, pc);
        range!(
            "p_curve",
            "조향 곡선 (1은 직선, 클수록 가운데가 둔함)",
            0.5,
            3.,
            pad.curve,
            times
        );
        range!("p_tl", "트리거 시작 지점", 0., 0.45, pad.trigger_low, pc);
        range!("p_th", "트리거 끝 지점", 0.55, 1., pad.trigger_high, pc);
        let off = |v: f64| {
            if v <= 0. {
                "끔".to_string()
            } else {
                percent(v)
            }
        };
        range!("p_rum", "진동 세기", 0., 1., pad.rumble, off);
        dirty |= c.check(g, p, "p_is", "스틱 조향 반전", &mut pad.invert_steer);
        dirty |= c.check(g, p, "p_ix", "시점 좌우 반전", &mut pad.invert_look_x);
        dirty |= c.check(g, p, "p_iy", "시점 상하 반전", &mut pad.invert_look_y);
        dirty |= c.check(
            g,
            p,
            "p_sw",
            "왼쪽·오른쪽 트리거 바꾸기",
            &mut pad.swap_triggers,
        );
        c.y += 12.;
        let w = p.measure(style(16., 600, INK), "패드 기본값으로") + 32.;
        let r = c.take(44.);
        if g.button(
            p,
            id("kReset"),
            rect(r.x, r.y, w, 44.),
            "기본값으로",
            Kind::Soft,
        ) {
            *ctx.bindings = Bindings::default();
            let player = pad.player;
            *pad = Pad {
                player,
                ..Settings::default().pad
            };
            dirty = true;
        }
        c.y += 8.;
        let r = c.take(44.);
        let r = rect(r.x, r.y, w, 44.);
        if g.button(p, id("kPadReset"), r, "패드 기본값으로", Kind::Soft) {
            ctx.bindings.reset_pad();
            let player = pad.player;
            *pad = Pad {
                player,
                ..Settings::default().pad
            };
            dirty = true;
        }
        ctx.dirty |= dirty;
        first
    }

    fn mode_seg(g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col, key: &str) {
        c.h2(p, 18., "조작 방식");
        let sel = MODES
            .iter()
            .position(|&m| m == ctx.settings.input_mode)
            .unwrap_or(0);
        if let Some(i) = c.seg(g, p, key, &MODE_NAMES, Some(sel), false) {
            ctx.settings.input_mode = MODES[i].into();
            ctx.dirty = true;
        }
        c.note(p, "자동은 마지막에 쓴 장치를 따라 안내를 바꿉니다. 패드는 안내를 항상 게임패드 버튼으로 보여 주고, 키보드는 게임 중 게임패드를 무시합니다.");
    }

    fn pad_test(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) -> Id {
        let first = self.heading(g, p, ctx, c, "게임패드 테스트", true);
        if ctx.live.is_empty() {
            c.note(p, "게임패드를 찾지 못했어요. 패드의 전원을 켜고(Xbox 버튼), USB나 블루투스로 연결됐는지 확인하세요. 블루투스라면 설정에서 장치를 지우고 다시 페어링하면 해결될 때가 있습니다. 연결되면 여기에 바로 나타납니다.");
            return first;
        }
        let count = ctx.live.len();
        c.note(
            p,
            &format!("게임패드 {count}대가 연결돼 있습니다. 스틱과 버튼을 움직여 보세요. B는 닫기입니다."),
        );
        for (n, pad) in ctx.live.iter().enumerate() {
            c.h2(p, 16., &format!("게임패드 {}", n + 1));
            let r = c.take(118.);
            let axis = |a: usize| pad.axes[a].clamp(-1., 1.);
            for (k, (x, y)) in [(axis(0), axis(1)), (axis(2), axis(3))]
                .into_iter()
                .enumerate()
            {
                let at = Vec2::new(r.x + 60. + k as f32 * 130., r.y + 52.);
                p.circle(at.x, at.y, 48., LINE);
                p.circle(at.x, at.y, 46., SOFT);
                p.circle(at.x + x * 40., at.y - y * 40., 8., RED);
                let text = format!("{x:+.2}  {y:+.2}");
                p.text(
                    style(13., 500, MUTE),
                    at.x,
                    at.y + 50.,
                    Align::Center,
                    &text,
                );
            }
            for (k, (label, a)) in [("LT", 4), ("RT", 5)].into_iter().enumerate() {
                let v = axis(a).max(0.);
                let y = r.y + 30. + k as f32 * 36.;
                let bar = rect(r.x + 290., y, (r.w - 350.).max(60.), 16.);
                p.text(style(14., 700, INK), r.x + 264., y - 1., Align::Left, label);
                p.fill(bar, 4., SOFT);
                p.fill(rect(bar.x, bar.y, bar.w * v, bar.h), 4., RED);
                let text = percent(f64::from(v));
                p.text(
                    style(13., 500, MUTE),
                    bar.right() + 8.,
                    y,
                    Align::Left,
                    &text,
                );
            }
            let r = c.take(48.);
            const SHOWN: [u8; 14] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
            let step = (r.w / SHOWN.len() as f32).min(44.);
            for (k, b) in SHOWN.into_iter().enumerate() {
                let cell = rect(r.x + k as f32 * step, r.y + 4., step - 2., 40.);
                if pad.buttons & (1 << b) != 0 {
                    p.fill(cell, 6., rgb(0xffd23c));
                }
                p.center(style(19., 700, INK), cell, &crate::pad::button(b));
            }
        }
        c.y += 12.;
        let r = c.take(44.);
        if g.button(p, id("padShake"), r, "진동 시험", Kind::Soft) {
            ctx.actions.push(MenuAction::RumbleTest);
        }
        first
    }

    pub(super) fn menu_button(
        g: &mut Gui,
        p: &mut Painter,
        c: &mut Col,
        key: &str,
        label: &str,
        kind: Kind,
    ) -> bool {
        let r = c.take(52.);
        c.y += 8.;
        g.button(p, id(key), r, label, kind)
    }

    fn pause(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
        online: bool,
        host: bool,
    ) -> Id {
        self.heading(
            g,
            p,
            ctx,
            c,
            if online { "메뉴" } else { "일시정지" },
            false,
        );
        if online {
            c.note(p, "온라인 경기는 메뉴를 열어도 계속 진행됩니다.");
        }
        let b = Self::menu_button;
        if b(g, p, c, "mGo", "계속하기", Kind::Red) {
            self.close(g, ctx);
        }
        let again = if online {
            "새 차로 바꾸기"
        } else {
            "새 차로 다시 시작"
        };
        if b(g, p, c, "mRe", again, Kind::Soft) {
            self.close_all();
            ctx.actions.push(MenuAction::Restart);
        }
        if online && host && b(g, p, c, "mN", "모두 처음부터 다시", Kind::Soft) {
            self.close_all();
            ctx.lan.start();
        }
        Self::mode_seg(g, p, ctx, c, "pm");
        let mouse = ctx.settings.steer == "mouse";
        let steer = format!(
            "조향 방식: {}",
            if mouse {
                "마우스·트랙패드"
            } else {
                "키보드"
            }
        );
        if b(g, p, c, "mS", &steer, Kind::Soft) {
            ctx.settings.steer = if mouse { "key" } else { "mouse" }.into();
            ctx.dirty = true;
        }
        if !online {
            let label = format!(
                "무적 모드 {}",
                if ctx.settings.god { "끄기" } else { "켜기" }
            );
            if b(g, p, c, "mI", &label, Kind::Soft) {
                ctx.settings.god = !ctx.settings.god;
                ctx.dirty = true;
                ctx.actions.push(MenuAction::ToggleGod);
            }
        }
        let line = ctx.settings.assist.line;
        let label = format!("바닥 가이드 {}", if line { "끄기" } else { "켜기" });
        if b(g, p, c, "mL", &label, Kind::Soft) {
            ctx.settings.assist.line = !line;
            ctx.dirty = true;
            ctx.actions.push(MenuAction::ToggleGuide);
        }
        if b(g, p, c, "mG", "그래픽", Kind::Soft) {
            self.open_graphics();
        }
        if b(g, p, c, "mK", "키 설정", Kind::Soft) {
            self.open_keys();
        }
        let quit = if online {
            "대기실로 나가기"
        } else {
            "메인으로 나가기"
        };
        if b(g, p, c, "mQ", quit, Kind::Soft) {
            self.close_all();
            ctx.actions.push(MenuAction::Quit);
        }
        c.y -= 8.;
        id("mGo")
    }

    fn results(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
        r: &Results,
    ) -> Id {
        self.heading(g, p, ctx, c, &r.title, false);
        c.y += 8.;
        // Rank, gap and best have fixed widths; name and car share the rest.
        let (rank, gap, best) = (44., 86., 82.);
        let rest = c.w - rank - gap - best;
        let xs = [c.x + 6., c.x + rank + 6., c.x + rank + rest * 0.5 + 6.];
        let right = [c.x + c.w - best - 6., c.x + c.w - 6.];
        let th = style(13., 500, MUTE);
        for (x, t) in xs.iter().zip(["순위", "선수", "차량"]) {
            p.text(th, *x, c.y + 4., Align::Left, t);
        }
        for (x, t) in right.iter().zip(["차이", "최고 랩"]) {
            p.text(th, *x, c.y + 4., Align::Right, t);
        }
        c.y += th.height() + 8.;
        for row in &r.rows {
            let line = c.take(35.5);
            if row.me {
                p.fill(line, 0., PICK);
            }
            p.fill(rect(line.x, line.y, line.w, 1.), 0., LINE);
            let s = style(15., if row.me { 700 } else { 400 }, INK);
            let y = line.y + 6.5;
            p.text(s, xs[0], y, Align::Left, &row.place);
            p.clipped(s, xs[1], y, rest * 0.5 - 8., &row.name);
            p.clipped(s, xs[2], y, rest * 0.5 - 8., &row.car);
            p.text(s.num(), right[0], y, Align::Right, &row.gap);
            p.text(s.num(), right[1], y, Align::Right, &row.best);
        }
        c.y += 16.;
        let b = Self::menu_button;
        let again = if r.online {
            "모두 다시 달리기"
        } else {
            "다시 달리기"
        };
        if !r.online || r.host {
            if b(g, p, c, "rA", again, Kind::Red) {
                self.close_all();
                if r.online {
                    ctx.lan.start();
                } else {
                    ctx.actions.push(MenuAction::Start);
                }
            }
        } else {
            c.note(p, "방장이 다시 시작하면 자동으로 다음 경기가 열립니다.");
        }
        if b(g, p, c, "rV", "계속 둘러보기", Kind::Soft) {
            self.close_all();
            ctx.actions.push(MenuAction::Resume);
        }
        if b(
            g,
            p,
            c,
            "rQ",
            if r.online {
                "대기실로"
            } else {
                "메인으로"
            },
            Kind::Soft,
        ) {
            self.close_all();
            ctx.actions.push(MenuAction::Quit);
        }
        c.y -= 8.;
        id("rA")
    }

    fn cheat(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) -> Id {
        self.heading(g, p, ctx, c, "사기차 잠금 해제", false);
        c.note(
            p,
            "이번 출발은 사기차로 달립니다. 6,800마력, 640kg이고 부서지지 않아요.",
        );
        let b = Self::menu_button;
        if b(g, p, c, "chGo", "사기차로 출발", Kind::Red) {
            self.close_all();
            ctx.actions.push(MenuAction::StartCheat);
        }
        if b(g, p, c, "chNo", "취소", Kind::Soft) {
            self.close(g, ctx);
        }
        c.y -= 8.;
        id("chGo")
    }

    fn records(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
        track: Option<String>,
        car: usize,
    ) -> Id {
        let first = self.heading(g, p, ctx, c, "리더보드", true);
        let mut track = track.unwrap_or_else(|| ctx.settings.track.clone());
        let mut car = car;
        let tracks = ctx.tracks;
        let row = c.take(65.);
        c.y += 12.;
        let mut cells = row.columns(2, 12.);
        if let Some(cell) = cells.next() {
            let cell = cell_label(p, cell, "서킷");
            let names: Vec<&str> = tracks.iter().map(|t| t.name).collect();
            let sel = tracks.iter().position(|t| t.id == track).unwrap_or(0);
            if let Some(i) = g.select(p, id("lbT"), cell, &names, sel) {
                track = tracks[i].id.clone();
            }
        }
        if let Some(cell) = cells.next() {
            let cell = cell_label(p, cell, "차");
            let mut names = vec!["모든 차".to_string()];
            names.extend(CARS.iter().map(|&v| car_name(ctx.settings, v)));
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(i) = g.select(p, id("lbC"), cell, &names, car) {
                car = i;
            }
        }
        let kind = car
            .checked_sub(1)
            .and_then(|i| CARS.get(i))
            .map(|v| v.key());
        let mut list = ctx.records.list(&track, kind);
        list.truncate(100);
        if list.is_empty() {
            c.note(p, "아직 기록이 없습니다.");
        }
        let best = list.first().map_or(0., |e| e.record.ms);
        for (i, e) in list.iter().enumerate() {
            let r = c.take(36.);
            if e.me {
                p.fill(r, 5., rgba(214, 160, 20, 0.24));
            }
            p.text(
                style(14., 700, MUTE).num(),
                r.x + 12.,
                r.y + 7.5,
                Align::Center,
                &(i + 1).to_string(),
            );
            let column = (r.w - 32. - 170.).max(0.) / 2.;
            p.clipped(
                style(15., 700, INK),
                r.x + 32.,
                r.y + 7.,
                column - 8.,
                &e.record.name,
            );
            let name = car_name(ctx.settings, vehicle(&e.record.car));
            p.clipped(
                style(13., 400, MUTE),
                r.x + 32. + column,
                r.y + 8.,
                column - 8.,
                &format!("{name}{}", grip_note(e.record.grip)),
            );
            p.text(
                style(17., 700, INK).num(),
                r.right() - 80.,
                r.y + 5.,
                Align::Right,
                &fmt(Some(e.record.ms / 1000.)),
            );
            if i > 0 {
                let gap = format!("+{:.3}", (e.record.ms - best) / 1000.);
                p.text(
                    style(13., 500, MUTE).num(),
                    r.right(),
                    r.y + 8.,
                    Align::Right,
                    &gap,
                );
            }
            p.fill(rect(r.x, r.bottom() - 1., r.w, 1.), 0., LINE);
        }
        c.y += 12.;
        let row = c.take(44.);
        let name = ctx.records.name(ctx.settings, false);
        let mut cells = row.columns(2, 12.);
        if let Some(cell) = cells.next() {
            p.text(
                style(15., 700, INK),
                cell.x,
                cell.y + 12.,
                Align::Left,
                "기록판 이름",
            );
        }
        if let Some(cell) = cells.next() {
            if let Some(v) = g.text_field(p, id("lbN"), cell, &name, 12, "") {
                ctx.records.rename(&v);
                ctx.dirty = true;
            }
        }
        c.y += 12.;
        c.note(p, "성능을 바꾼 차와 트랙을 벗어난 랩은 올라가지 않습니다.");
        if let Some(Dialog::Records { track: t, car: k }) = self.dialogs.last_mut() {
            *t = Some(track);
            *k = car;
        }
        first
    }
}

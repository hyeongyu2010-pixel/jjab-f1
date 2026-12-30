//! The LAN screens: nickname and room name, room list, host, direct IP, lobby.
use f1_core::city::street::ROAM;

use super::tabs::{hours, pick_card, Col, GRIP_CHOICES, SKILLS};
use super::*;
use crate::lan::{Lobby, MAX_PLAYERS};
use f1_core::vehicles::CARS;

pub(crate) const KLASS: [(&str, &str); 7] = [
    ("same", "방장과 같은 차"),
    ("mine", "각자 고른 차 섞기"),
    ("f1", "F1만"),
    ("hk", "현규현규 731만"),
    ("super", "스포츠카 섞기"),
    ("off", "오프로드 차 섞기"),
    ("all", "전부 섞기"),
];

fn nick(ctx: &MenuCtx) -> String {
    let n = &ctx.settings.lan.nick;
    if n.trim().is_empty() {
        ctx.settings.me.name.clone()
    } else {
        n.clone()
    }
}

impl Menu {
    pub(crate) fn start_label(&self, ctx: &MenuCtx) -> (String, Kind) {
        let Some(l) = ctx.lan.lobby() else {
            let label = if self.tab == Tab::Online {
                "혼자 출발"
            } else {
                "출발"
            };
            return (label.into(), Kind::Red);
        };
        let others = l.members.iter().filter(|m| !m.me);
        let (n, ready) = (others.clone().count(), others.filter(|m| m.ready).count());
        let label = if l.am_host && l.racing {
            "모두 새로 출발".into()
        } else if l.racing {
            return ("경기 진행 중".into(), Kind::Disabled);
        } else if l.am_host && n > 0 {
            format!("모두 출발 (준비 {ready}/{n}명)")
        } else if l.am_host {
            "혼자 출발".into()
        } else if l.am_ready {
            "준비 취소".into()
        } else {
            "준비 완료".into()
        };
        (label, Kind::Red)
    }

    /// The big button: alone it starts, in a room it starts or readies.
    pub(crate) fn go(&mut self, ctx: &mut MenuCtx) {
        match ctx.lan.lobby() {
            None => ctx.actions.push(MenuAction::Start),
            Some(l) if l.am_host => ctx.lan.start(),
            Some(l) => ctx.lan.set_ready(!l.am_ready),
        }
    }

    pub(crate) fn online_tab(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
    ) {
        if cfg!(target_family = "wasm") {
            c.note(p, "LAN 멀티플레이는 exe 버전에서만 됩니다.");
            return;
        }
        match ctx.lan.lobby() {
            None => self.rooms(g, p, ctx, c),
            Some(l) => self.lobby(g, p, ctx, c, l),
        }
    }

    fn rooms(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col) {
        c.h2(p, 18., "LAN 대전");
        c.note(p, &format!("최대 {MAX_PLAYERS}명이 같은 서킷에서 동시에 달립니다. 부딪히면 서로의 차가 실제로 밀리고 찌그러집니다."));
        let f = c.label(p, "내 이름");
        let name = ctx.settings.lan.nick.clone();
        let me = ctx.settings.me.name.clone();
        if let Some(v) = g.text_field(p, id("oName"), f, &name, 10, &me) {
            ctx.settings.lan.nick = v;
            ctx.dirty = true;
        }
        c.y += 12.;
        let f = c.label(p, "방 이름");
        let room = ctx.settings.lan.room.clone();
        let hint = format!("{} 님의 방", nick(ctx));
        if let Some(v) = g.text_field(p, id("oRoom"), f, &room, 16, &hint) {
            ctx.settings.lan.room = v;
            ctx.dirty = true;
        }
        c.y += 22.;
        let r = c.take(50.);
        if g.button(p, id("oMake"), r, "방 만들기", Kind::Red) {
            let room = ctx.settings.lan.room.trim().to_string();
            let room = if room.is_empty() { hint } else { room };
            ctx.lan.host(&nick(ctx), &room);
        }
        c.h2(p, 18., "열린 방");
        let rooms = ctx.lan.rooms();
        if rooms.is_empty() {
            c.note(
                p,
                "아직 열린 방이 없습니다. 같은 네트워크에서 친구가 방을 만들면 여기에 나타납니다.",
            );
        }
        for (i, room) in rooms.iter().enumerate() {
            let r = c.take(2. + 22. + 21.25 + 2. + 21. + 2.);
            c.y += 8.;
            if pick_card(g, p, idx("oRooms", i), r, false) {
                match room.newer {
                    None => ctx.lan.join(&nick(ctx), &room.id),
                    Some(true) => self.toast("상대의 게임이 더 새 버전이에요. 업데이트하세요"),
                    Some(false) => {
                        self.toast("상대의 게임이 예전 버전이에요. 상대가 업데이트해야 해요")
                    }
                }
            }
            let track = ctx
                .tracks
                .iter()
                .find(|t| t.id == room.track)
                .map_or("", |t| t.name);
            p.text(
                style(17., 700, INK).lh(1.25),
                r.x + 15.,
                r.y + 13.,
                Align::Left,
                &room.name,
            );
            let detail = format!(
                "{} · {track}, {}, {}명{}",
                room.host,
                if room.free {
                    "자유 모드"
                } else {
                    "그랑프리"
                },
                room.players,
                if room.racing { ", 경기 중" } else { "" }
            );
            let detail = match room.newer {
                None => detail,
                Some(true) => format!("{} · 버전이 달라요: 내 게임을 업데이트하세요", room.host),
                Some(false) => format!("{} · 버전이 달라요: 상대가 업데이트해야 해요", room.host),
            };
            p.clipped(
                style(14., 400, MUTE),
                r.x + 15.,
                r.y + 36.,
                r.w - 30.,
                &detail,
            );
        }
        c.h2(p, 18., "IP로 직접 접속");
        let r = c.take(44.);
        let ip = ctx.settings.lan.ip.clone();
        if let Some(v) = g.text_field(
            p,
            id("oIp"),
            rect(r.x, r.y, r.w - 80., 44.),
            &ip,
            45,
            "192.168.0.10",
        ) {
            ctx.settings.lan.ip = v;
            ctx.dirty = true;
        }
        let b = rect(r.right() - 72., r.y, 72., 44.);
        if g.button(p, id("oConnect"), b, "접속", Kind::Soft) {
            let ip = ctx.settings.lan.ip.trim().to_string();
            if ip.is_empty() {
                self.toast("접속할 주소를 입력하세요");
            } else {
                ctx.lan.connect(&nick(ctx), &ip);
            }
        }
    }

    fn lobby(&mut self, g: &mut Gui, p: &mut Painter, ctx: &mut MenuCtx, c: &mut Col, l: Lobby) {
        c.h2(p, 18., &format!("참가자 {}/{MAX_PLAYERS}", l.members.len()));
        if !l.address.is_empty() {
            c.note(p, &format!("{} · 주소 {}", l.name, l.address));
        }
        p.fill(rect(c.x, c.y, c.w, 1.), 0., LINE);
        c.y += 1.;
        for m in &l.members {
            let r = c.take(8. + 40.3 + 8.);
            let bar = rect(r.x, r.y + 12., 8., 32.);
            p.fill(bar, 2., css(&m.color));
            p.border(bar.inset(-1.), 3., 1., FIELD);
            let name = if m.me {
                format!("{} (나)", m.name)
            } else {
                m.name.clone()
            };
            p.clipped(
                style(16., 700, INK).lh(1.3),
                r.x + 18.,
                r.y + 8.,
                r.w - 110.,
                &name,
            );
            p.text(
                style(13.5, 400, MUTE),
                r.x + 18.,
                r.y + 28.,
                Align::Left,
                &car_name(ctx.settings, vehicle(&m.car)),
            );
            let state = if m.racing {
                "경기 중"
            } else if m.host {
                "방장"
            } else if m.ready {
                "준비 완료"
            } else {
                "대기"
            };
            let color = if state == "준비 완료" {
                rgb(0x1d7d42)
            } else {
                INK
            };
            p.text(
                style(14., 600, color),
                r.right(),
                r.y + 10.,
                Align::Right,
                state,
            );
            if let Some(ms) = m.ping_ms {
                p.text(
                    style(13.5, 400, MUTE),
                    r.right(),
                    r.y + 29.,
                    Align::Right,
                    &format!("{ms}ms"),
                );
            }
            p.fill(rect(r.x, r.bottom() - 1., r.w, 1.), 0., LINE);
        }
        c.y += 22.;
        let f = c.label(p, "내 차");
        let names: Vec<String> = CARS.iter().map(|&v| car_name(ctx.settings, v)).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let sel = CARS
            .iter()
            .position(|v| v.key() == ctx.settings.car)
            .unwrap_or(0);
        if let Some(i) = g.select(p, id("oCar"), f, &names, sel) {
            ctx.settings.car = CARS[i].key().into();
            ctx.lan.set_car(CARS[i].key());
            ctx.dirty = true;
            ctx.actions.push(MenuAction::CarChanged);
        }
        c.y += 12.;
        c.h2(p, 18., "경기 설정");
        let mut cfg = l.cfg.clone();
        let mut track = l.track.clone();
        let track_name = ctx
            .tracks
            .iter()
            .find(|t| t.id == l.track)
            .map_or("", |t| t.name);
        if l.am_host {
            let f = c.label(p, "서킷");
            let names: Vec<&str> = ctx.tracks.iter().map(|t| t.name).collect();
            let sel = ctx.tracks.iter().position(|t| t.id == l.track).unwrap_or(0);
            if let Some(i) = g.select(p, id("oT"), f, &names, sel) {
                track = ctx.tracks[i].id.clone();
            }
            c.y += 12.;
            let roam = track == ROAM;
            if roam {
                cfg.m = "free".into();
                cfg.ai = 0;
                c.note(p, "온라인에서는 시내 차량 없이 도시를 함께 달립니다.");
            }
            let sel = Some(usize::from(cfg.m == "free"));
            let labels = ["그랑프리", "자유 모드"];
            let mode = (!roam)
                .then(|| c.seg(g, p, "oM", &labels, sel, false))
                .flatten();
            if let Some(i) = mode {
                cfg.m = ["race", "free"][i].into();
            }
            if cfg.m == "race" {
                let shown = format!("{}바퀴", cfg.l);
                if let Some(v) = c.slider(
                    g,
                    p,
                    "oL",
                    "바퀴 수",
                    &shown,
                    (1., 30., 1.),
                    f64::from(cfg.l),
                ) {
                    cfg.l = v as u32;
                }
            } else {
                c.note(
                    p,
                    "피트에서 걸어서 시작합니다. 세워둔 차와 AI가 모는 차에도 탈 수 있습니다.",
                );
            }
            let shown = if cfg.ai > 0 {
                format!("{}대", cfg.ai)
            } else {
                "없음".into()
            };
            if let Some(v) = c.slider(
                g,
                p,
                "oA",
                "AI 상대 수",
                &shown,
                (0., 12., 1.),
                f64::from(cfg.ai),
            ) {
                cfg.ai = v as u32;
            }
            let f = c.label(p, "AI 차종");
            let sel = KLASS.iter().position(|k| k.0 == cfg.kl).unwrap_or(0);
            if let Some(i) = g.select(p, id("oKl"), f, &KLASS.map(|k| k.1), sel) {
                cfg.kl = KLASS[i].0.into();
            }
            c.y += 12.;
            c.note(p, "AI 실력");
            let sel = SKILLS.iter().position(|k| k.0 == cfg.sk);
            if let Some(i) = c.seg(g, p, "oSk", &SKILLS.map(|k| k.1), sel, true) {
                cfg.sk = SKILLS[i].0;
            }
            c.note(p, "접지력");
            let sel = GRIP_CHOICES.iter().position(|k| k.0 == cfg.gr);
            if let Some(i) = c.seg(g, p, "oG", &GRIP_CHOICES.map(|k| k.1), sel, false) {
                cfg.gr = GRIP_CHOICES[i].0.into();
            }
            c.check(g, p, "oc_tun", "성능 조절과 사기차 허용", &mut cfg.tun);
            c.check(g, p, "oc_god", "모두 무적", &mut cfg.god);
            c.check(g, p, "oc_tyre", "타이어 마모·온도", &mut cfg.tyre_sim);
            if cfg.m == "race" {
                c.check(g, p, "oc_warm", "웜업 바퀴", &mut cfg.warmup);
            }
            if cfg != l.cfg || track != l.track {
                ctx.lan.set_config(&track, &cfg);
                ctx.settings.net = cfg;
                ctx.dirty = true;
            }
        } else {
            let skill = SKILLS
                .iter()
                .min_by(|a, b| (a.0 - cfg.sk).abs().total_cmp(&(b.0 - cfg.sk).abs()))
                .map_or("", |k| k.1);
            let grip = GRIP_CHOICES
                .iter()
                .find(|k| k.0 == cfg.gr)
                .map_or("", |k| k.1);
            let rows = [
                ("서킷", track_name.to_string()),
                (
                    "모드",
                    if cfg.m == "race" {
                        format!("그랑프리 {}바퀴", cfg.l)
                    } else {
                        "자유 모드".into()
                    },
                ),
                (
                    "AI",
                    if cfg.ai > 0 {
                        format!("{}대, {skill}", cfg.ai)
                    } else {
                        "없음".into()
                    },
                ),
                ("접지력", grip.to_string()),
                (
                    "성능 조절·사기차",
                    if cfg.tun { "허용" } else { "금지" }.into(),
                ),
                ("무적", if cfg.god { "켜짐" } else { "꺼짐" }.into()),
                (
                    "타이어 마모·온도",
                    if cfg.tyre_sim { "켜짐" } else { "꺼짐" }.into(),
                ),
                (
                    "웜업 바퀴",
                    if cfg.warmup && cfg.m == "race" {
                        "있음"
                    } else {
                        "없음"
                    }
                    .into(),
                ),
            ];
            for (k, v) in rows {
                let r = c.take(36.5);
                p.text(style(15., 400, MUTE), r.x, r.y + 7., Align::Left, k);
                p.text(style(15., 600, INK), r.right(), r.y + 7., Align::Right, &v);
                p.fill(rect(r.x, r.bottom() - 1., r.w, 1.), 0., LINE);
            }
            c.note(p, "설정은 방장이 정합니다.");
        }
        if l.track == ROAM {
            hours(g, p, c, ctx.settings, &mut ctx.dirty);
            c.note(p, "시간대는 내 화면에만 적용됩니다.");
        }
        c.h2(p, 18., "채팅");
        let s = style(15., 400, INK);
        let mut lines: Vec<String> = Vec::new();
        for m in &l.chat {
            lines.extend(p.wrap(s, c.w - 24., &format!("{}  {}", m.name, m.text)));
        }
        let shown = lines.len().saturating_sub(6);
        let log = c.take((lines.len().min(6) as f32 * 24.5 + 16.).max(44.));
        p.fill(log, 6., SOFT);
        if lines.is_empty() {
            p.text(
                style(14., 400, MUTE),
                log.x + 12.,
                log.y + 11.5,
                Align::Left,
                "아직 메시지가 없습니다.",
            );
        }
        for (i, line) in lines[shown..].iter().enumerate() {
            p.text(
                s,
                log.x + 12.,
                log.y + 8. + i as f32 * 24.5,
                Align::Left,
                line,
            );
        }
        c.y += 8.;
        let row = c.take(44.);
        let draft = self.chat_draft.clone();
        if let Some(v) = g.text_field(
            p,
            id("oSay"),
            rect(row.x, row.y, row.w - 88., 44.),
            &draft,
            60,
            "메시지",
        ) {
            self.chat_draft = v;
        }
        let enter = g.editing() != Some(id("oSay"))
            && g.focus == Some(id("oSay"))
            && g.keys().contains(&40);
        let send = g.button(
            p,
            id("oSend"),
            rect(row.right() - 80., row.y, 80., 44.),
            "보내기",
            Kind::Soft,
        );
        if (send || enter) && !self.chat_draft.trim().is_empty() {
            ctx.lan.say(&std::mem::take(&mut self.chat_draft));
        }
        c.y += 24.;
        let r = c.take(50.);
        if g.button(p, id("oOut"), r, "방 나가기", Kind::Soft) {
            ctx.lan.leave();
        }
    }
}

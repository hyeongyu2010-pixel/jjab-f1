//! `main.js` `events()`: world events to messages, lights and records.
use super::state::won;
use super::{Hud, Sector};
use crate::bindings::{Act, Bindings};
use crate::menu::fmt;
use crate::records::{grip_key, Records};
use crate::settings::Settings;
use f1_core::world::{Event, EventKind, FlyStage, FsdNotice, Refusal, RopeNotice, World};

/// Result of a frame's events.
#[derive(Default)]
pub struct Outcome {
    /// Records or flags in the settings changed.
    pub dirty: bool,
}

fn fsd_text(n: FsdNotice, level: Option<usize>) -> (String, f32) {
    let l = level.unwrap_or(0);
    let hint = match (n, l) {
        (FsdNotice::On | FsdNotice::Slow, 1) => " (가장 빠름)",
        (FsdNotice::On | FsdNotice::Slow, 5) => " (가장 느림)",
        _ => "",
    };
    match n {
        FsdNotice::On => (
            format!("자율주행 {l}단계{hint}\n브레이크를 밟으면 꺼져요"),
            2.4,
        ),
        FsdNotice::Slow => (
            format!("자율주행 {l}단계{hint}로 바꾸는 중\n안전하게 감속합니다"),
            2.4,
        ),
        FsdNotice::End => (
            "자율주행을 끄는 중\n안전하게 감속한 뒤 넘겨드려요".into(),
            2.4,
        ),
        FsdNotice::Off => ("자율주행 꺼짐\n이제 직접 운전하세요".into(), 2.6),
        FsdNotice::Bad => ("고장으로 자율주행이 꺼졌어요".into(), 2.4),
        FsdNotice::Go => ("목적지로 갑니다".into(), 2.4),
        FsdNotice::Arrive => (
            "목적지에 도착했어요\n지도를 누르면 다시 가고, 가속하면 계속 달려요".into(),
            3.6,
        ),
    }
}

impl Hud {
    /// Which player's screen an event belongs to.
    fn screen(w: &World, e: &Event) -> usize {
        if w.players.len() < 2 {
            return 0;
        }
        let towing = matches!(
            e.kind,
            EventKind::Tow { .. } | EventKind::TowMsg(_) | EventKind::Cut
        );
        if towing {
            let p2 = w.players[1].car.and_then(|id| w.index_of(id));
            usize::from(w.tow.as_ref().map(|t| t.c) == p2)
        } else {
            usize::from(e.who.min(1))
        }
    }

    /// Show the messages of the world's events. `huds` has one per player.
    pub fn events(
        huds: &mut [Hud],
        w: &World,
        events: &[Event],
        s: &mut Settings,
        records: &mut Records,
        b: &Bindings,
    ) -> Outcome {
        let mut out = Outcome::default();
        if huds.is_empty() {
            return out;
        }
        let pad = huds[0].hints.pad;
        let key = |a: Act| crate::pad::hint(b, pad, a);
        let with = if pad { "눌러" } else { "키로" };
        for ev in events {
            let n = Self::screen(w, ev).min(huds.len() - 1);
            let mine = |a: Act| {
                let a = if n == 1 { a.second().unwrap_or(a) } else { a };
                key(a)
            };
            match &ev.kind {
                EventKind::Light { n: lit } => {
                    for h in huds.iter_mut() {
                        h.lights = Some((*lit, f32::INFINITY));
                    }
                }
                EventKind::Go => {
                    for h in huds.iter_mut() {
                        h.lights = Some((0, 0.9));
                        h.message("출발", 1.2);
                    }
                }
                EventKind::Fsd { notice, level } => {
                    let (t, d) = fsd_text(*notice, *level);
                    huds[n].message(&t, d);
                    if *notice == FsdNotice::On && !s.fsd_seen {
                        s.fsd_seen = true;
                        out.dirty = true;
                    }
                }
                EventKind::Rope { notice, car, by } => {
                    let name = car.map_or_else(String::new, |id| w.label(id));
                    let (t, d) = match notice {
                        RopeNotice::Hit => (
                            format!(
                                "{name} 고리 걸림\n{} 줄 감기, {} 줄 풀기",
                                mine(Act::boost),
                                mine(Act::drift)
                            ),
                            2.6,
                        ),
                        RopeNotice::Miss => ("고리가 빗나갔어요".into(), 1.6),
                        RopeNotice::Slip => ("줄이 다 풀려 고리가 빠졌어요".into(), 2.2),
                        RopeNotice::Off => ("고리를 풀었어요".into(), 1.3),
                        RopeNotice::Fix => (format!("{name} 견인 성공. 수리를 마쳤어요"), 3.),
                        RopeNotice::Caught => (
                            format!(
                                "{} 님의 견인줄에 걸렸어요!",
                                by.as_deref().unwrap_or("다른 선수")
                            ),
                            3.,
                        ),
                        RopeNotice::Fire => continue,
                    };
                    huds[n].message(&t, d);
                }
                EventKind::Fly { stage } => match stage {
                    FlyStage::Takeoff => huds[n].message("비행!", 1.2),
                    FlyStage::Approach => huds[n].message("트랙 위로 자동 착륙합니다", 1.8),
                    FlyStage::Touchdown => {}
                },
                EventKind::Drift { points } => {
                    let p = points.round().max(0.) as u64;
                    let best = p > s.drift_best;
                    if best {
                        s.drift_best = p;
                        out.dirty = true;
                    }
                    huds[n].drift_end(p, best);
                }
                EventKind::Msg(m) => huds[n].message(m, 2.2),
                EventKind::PitSoon { text, .. } | EventKind::PitNow { text, .. } => {
                    if s.pit_message {
                        huds[n].message(text, 4.);
                    }
                }
                EventKind::TowMsg(m) => huds[n].message(m, 2.6),
                EventKind::Pit { car, tyre, fix } => {
                    let mut t = String::from(if *fix {
                        "수리 완료"
                    } else {
                        "정비 완료"
                    });
                    if tyre.is_some() {
                        if let Some(c) = w.car(*car) {
                            t += &format!(". {} 타이어 장착", c.tyre.compound().name);
                        }
                    }
                    huds[n].message(&t, 2.4);
                }
                EventKind::Sector {
                    n: sector,
                    time,
                    best,
                } => {
                    let i = (*sector as usize).saturating_sub(1).min(2);
                    let h = &mut huds[n];
                    h.sectors[i] = if best.is_none_or(|b| *time < b) {
                        Sector::Personal
                    } else {
                        Sector::Slower
                    };
                    if *sector == 1 {
                        h.sectors[1] = Sector::None;
                        h.sectors[2] = Sector::None;
                    }
                }
                EventKind::Lap {
                    car, time, valid, ..
                } => {
                    let Some(i) = w.index_of(*car) else { continue };
                    let kind = w.cars[i].kind.key();
                    let tuned = s.mods.get(kind).is_some_and(|m| !m.is_empty());
                    let id = format!("{}_{kind}", w.track.id);
                    let record = *valid
                        && !w.entries[i].is_cheat
                        && !tuned
                        && s.best.get(&id).is_none_or(|b| time < b);
                    if record {
                        s.best.insert(id, *time);
                        out.dirty = true;
                    }
                    let head = if record {
                        "최고 기록  "
                    } else if *valid {
                        "랩 타임  "
                    } else {
                        "기록 무효  "
                    };
                    let mut text = format!("{head}{}", fmt(Some(*time)));
                    // every clean lap of a standard car goes on the board
                    if *valid && !w.entries[i].is_cheat && !tuned {
                        let grip = grip_key(w.ctx.grip.name);
                        let rank = records.add_lap(s, &w.track.id, kind, grip, *time, n == 1);
                        if let Some(rank) = rank {
                            text += &format!("\n리더보드 {rank}위");
                        }
                        out.dirty = true;
                    }
                    huds[n].message(&text, 3.2);
                }
                EventKind::Finish { pos } => {
                    huds[n].message(&format!("{pos}위 완주"), 3.5);
                    let all = w
                        .players
                        .iter()
                        .all(|p| w.entry(p.me).is_some_and(|e| e.finished > 0));
                    let wait = if w.players.len() < 2 || all { 4.2 } else { 60. };
                    huds[0].ending = Some(wait);
                }
                EventKind::Dead => {
                    let t = if w.options.auto_tow {
                        "차가 완전히 고장 났어요\n멈추면 견인차가 자동으로 옵니다".into()
                    } else {
                        format!(
                            "차가 완전히 고장 났어요\n{} {with} 견인차를 부르세요",
                            mine(Act::tow)
                        )
                    };
                    huds[n].message(&t, 5.);
                }
                EventKind::Repair { .. } => huds[n].message("수리 완료", 1.8),
                EventKind::Tow { .. } => {
                    let t = if w.options.auto_tow {
                        "견인차가 자동으로 오고 있어요"
                    } else {
                        "견인차를 불렀어요"
                    };
                    huds[n].message(t, 2.4);
                }
                EventKind::Steal { victim, .. } => {
                    let t = match victim {
                        Some(v) => format!("{v} 님의 차를 빼앗았습니다"),
                        None => "차를 빼앗았습니다".into(),
                    };
                    huds[0].message(&t, 2.);
                }
                EventKind::Theft { kind } => {
                    let t = format!(
                        "{} 훔쳤습니다\n유리를 뚫고 달아나세요",
                        with_object(&crate::menu::car_name(s, *kind))
                    );
                    huds[n].message(&t, 3.);
                }
                EventKind::Wanted { level } => {
                    let t = match level {
                        1 => "경찰이 쫓아옵니다",
                        2 => "수배 단계가 올랐습니다\n경찰을 따돌리세요",
                        _ => "수배 최고 단계\n앞길이 막힐 수 있어요",
                    };
                    huds[n].message(t, 2.6);
                }
                EventKind::Evaded => huds[n].message("경찰을 따돌렸습니다", 2.6),
                EventKind::Robbery => {
                    huds[n].message("은행을 텁니다\n오래 담을수록 돈이 늘어요", 2.6);
                }
                EventKind::Secured { sum } => {
                    let t = format!("{} 확보했습니다", with_object(&won(*sum)));
                    huds[n].message(&t, 3.);
                }
                EventKind::Bought { kind } => {
                    let t = format!(
                        "{} 샀습니다\n매장 앞 길가에 세워 두었어요",
                        with_object(&crate::menu::car_name(s, *kind))
                    );
                    huds[n].message(&t, 4.);
                }
                EventKind::Called { kind } => {
                    let t = format!(
                        "{} 가까운 길에 세워 두었어요",
                        with_object(&crate::menu::car_name(s, *kind))
                    );
                    huds[n].message(&t, 2.6);
                }
                EventKind::Refused { why } => {
                    let t = match why {
                        Refusal::Wanted => "수배 중에는 살 수 없어요".into(),
                        Refusal::Owned => "이미 가지고 있는 차예요".into(),
                        Refusal::Money(left) => format!("{} 모자라요", with_subject(&won(*left))),
                        Refusal::Seen => {
                            "경찰이 보고 있어서 받아 주지 않아요\n먼저 따돌리세요".into()
                        }
                    };
                    huds[n].message(&t, 2.8);
                }
                EventKind::Painted => huds[n].message("도색을 마쳤습니다", 2.4),
                EventKind::Wallet => {
                    if let Some(p) = &w.purse {
                        s.money = p.money;
                        s.garage = p.garage.iter().map(|g| g.0.key().into()).collect();
                        out.dirty = true;
                    }
                }
                EventKind::Busted => huds[n].message("검거되었습니다", 3.2),
                EventKind::Robbed { name } => {
                    let who = if name.is_empty() {
                        "다른 선수"
                    } else {
                        name
                    };
                    huds[0].message(
                        &format!(
                            "{who} 님이 차를 빼앗아 갔어요!\n쫓아가서 되찾거나 {} {with} 빈 차를 부르세요",
                            key(Act::again)
                        ),
                        5.,
                    );
                }
                EventKind::Trade { .. } => {
                    huds[0].message("2P 차를 빼앗았습니다", 2.);
                    if let Some(h) = huds.get_mut(1) {
                        h.message(
                            "1P가 차를 빼앗아 갔어요!\n1P가 두고 온 차로 옮겨 탑니다",
                            3.5,
                        );
                    }
                }
                _ => {}
            }
        }
        // A wheel came off.
        let p = &w.players[0];
        if let (Some(me), Some(c)) = (w.car(p.me), p.car.and_then(|id| w.car(id))) {
            if me.lost_ev > 0 && c.lost_ev > 0 && huds[0].lost_seen != (c.id, c.lost_ev) {
                huds[0].lost_seen = (c.id, c.lost_ev);
                huds[0].message("바퀴가 떨어졌어요\n피트에서 수리하세요", 3.);
            }
        }
        if s.pit_message {
            for (n, p) in w.players.iter().enumerate().take(huds.len()) {
                let Some(c) = p
                    .car
                    .and_then(|id| w.car(id))
                    .filter(|c| w.tyre_hud(c.id).is_none())
                else {
                    continue;
                };
                let wear = c.wh.iter().map(|w| w.wear).fold(0., f64::max);
                let k = if p.mode == f1_core::world::PlayerMode::Foot {
                    Act::enter
                } else {
                    Act::tyre
                };
                if let Some(t) = huds[n].pit_advice(wear, c.damage) {
                    huds[n].message(
                        &format!("{t}\n{} {with} 끼울 타이어를 고르세요", key(k)),
                        4.,
                    );
                }
            }
        }
        out
    }
}

/// `name` with the Korean object particle that fits its last letter.
fn with_subject(name: &str) -> String {
    let last = name.chars().last().map_or(0, u32::from);
    let closed = (0xac00..=0xd7a3).contains(&last) && (last - 0xac00) % 28 != 0;
    format!("{name}{}", if closed { "이" } else { "가" })
}

fn with_object(name: &str) -> String {
    let last = name.chars().last().map_or(0, u32::from);
    let closed = (0xac00..=0xd7a3).contains(&last) && (last - 0xac00) % 28 != 0;
    format!("{name}{}", if closed { "을" } else { "를" })
}

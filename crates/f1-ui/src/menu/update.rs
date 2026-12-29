//! The update dialog. The game does the work and says how far it is; the
//! dialog only asks.

use super::dialogs::Dialog;
use super::tabs::Col;
use super::*;

/// How the updater stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum UpdateState {
    /// Not looked yet, or nothing to say.
    #[default]
    Idle,
    Checking,
    /// This build has no release key.
    NotReady,
    Latest,
    /// Offline, or GitHub did not answer.
    Offline,
    Available {
        version: String,
        notes: String,
    },
    Downloading {
        version: String,
        done: u64,
        total: u64,
    },
    /// Downloaded and checked; the game restarts.
    Restarting,
    Failed(String),
    /// The game cannot replace itself where it is.
    Manual {
        version: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateView {
    /// This build's version; empty hides the updater.
    pub current: String,
    pub auto: bool,
    pub state: UpdateState,
    /// A newer version to tell the player about once, not one they skipped.
    pub offer: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    CheckNow,
    SetAuto(bool),
    Install,
    Skip,
    Cancel,
    OpenPage,
}

impl UpdateView {
    /// The header button, when there is one.
    pub(super) fn button(&self) -> Option<&'static str> {
        match self.state {
            _ if self.current.is_empty() => None,
            UpdateState::Available { .. } | UpdateState::Manual { .. } => Some("새 버전 있음"),
            _ => Some("업데이트"),
        }
    }
}

impl Menu {
    /// The update dialog is the one on screen.
    pub fn update_open(&self) -> bool {
        matches!(self.dialogs.last(), Some(Dialog::Update))
    }

    pub fn open_update(&mut self) {
        self.open(Dialog::Update);
    }

    /// Show a newer version once, on the main menu outside any LAN room.
    pub(super) fn offer_update(&mut self, ctx: &MenuCtx) {
        let Some(version) = &self.update.offer else {
            return;
        };
        if self.offered != *version && !self.dialog_open() && ctx.lan.lobby().is_none() {
            self.offered = version.clone();
            self.open_update();
        }
    }

    pub(super) fn update_dialog(
        &mut self,
        g: &mut Gui,
        p: &mut Painter,
        ctx: &mut MenuCtx,
        c: &mut Col,
    ) -> Id {
        self.heading(g, p, ctx, c, "업데이트", true);
        if self.dialogs.is_empty() {
            return id("dlgClose");
        }
        let view = self.update.clone();
        c.note(p, &format!("지금 버전 {}", view.current));
        let ask = |ctx: &mut MenuCtx, a| ctx.actions.push(MenuAction::Update(a));
        let mut first = id("upCheck");
        let mut idle = true;
        match &view.state {
            UpdateState::Idle => {}
            UpdateState::Checking => c.note(p, "새 버전을 확인하는 중..."),
            UpdateState::NotReady => c.note(p, "업데이트 준비 중"),
            UpdateState::Latest => c.note(p, "최신 버전입니다."),
            UpdateState::Offline => c.note(
                p,
                "확인하지 못했어요. 인터넷 연결을 보고 나중에 다시 해 보세요.",
            ),
            UpdateState::Available { version, notes } => {
                c.note(p, &format!("새 버전 {version}이 나왔어요."));
                if !notes.is_empty() {
                    c.note(p, notes);
                }
                first = id("upGo");
                idle = false;
                if Self::menu_button(g, p, c, "upGo", "지금 업데이트", Kind::Red) {
                    ask(ctx, UpdateAction::Install);
                }
                if Self::menu_button(g, p, c, "upLater", "나중에", Kind::Soft) {
                    self.close(g, ctx);
                }
                if Self::menu_button(g, p, c, "upSkip", "이 버전 건너뛰기", Kind::Soft) {
                    ask(ctx, UpdateAction::Skip);
                    self.close(g, ctx);
                }
            }
            UpdateState::Downloading {
                version,
                done,
                total,
            } => {
                let part = *done as f32 / (*total).max(1) as f32;
                c.note(
                    p,
                    &format!("{version} 받는 중... {:.0}%", f64::from(part) * 100.),
                );
                let bar = c.take(8.);
                p.fill(bar, 4., SOFT);
                p.fill(
                    rect(bar.x, bar.y, bar.w * part.clamp(0., 1.), bar.h),
                    4.,
                    RED,
                );
                c.y += 16.;
                first = id("upCancel");
                idle = false;
                if Self::menu_button(g, p, c, "upCancel", "취소", Kind::Soft) {
                    ask(ctx, UpdateAction::Cancel);
                }
            }
            UpdateState::Restarting => {
                c.note(p, "확인을 마쳤어요. 게임을 다시 시작합니다.");
                idle = false;
            }
            UpdateState::Failed(why) => c.note(p, why),
            UpdateState::Manual { version } => {
                c.note(
                    p,
                    &format!("이 폴더에는 게임이 파일을 바꿀 수 없어요. 새 버전 {version}을 직접 받아 주세요. (macOS는 앱을 '응용 프로그램' 폴더로 옮기면 자동으로 됩니다.)"),
                );
                first = id("upPage");
                if Self::menu_button(g, p, c, "upPage", "받는 곳 열기", Kind::Red) {
                    ask(ctx, UpdateAction::OpenPage);
                }
            }
        }
        if idle {
            if Self::menu_button(g, p, c, "upCheck", "지금 확인", Kind::Soft) {
                ask(ctx, UpdateAction::CheckNow);
            }
            let mut auto = view.auto;
            if c.check(g, p, "upAuto", "업데이트 자동 확인", &mut auto) {
                ask(ctx, UpdateAction::SetAuto(auto));
            }
        }
        first
    }
}

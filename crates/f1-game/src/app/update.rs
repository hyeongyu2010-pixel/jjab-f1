//! Drives `f1-update` from the game loop: the checks and the download run on
//! their own threads and the menu only hears how far they are.

use crate::store::Store;
use f1_ui::menu::{UpdateAction, UpdateState, UpdateView};
use f1_update::install::Program;
use f1_update::{Config, Error, Release};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Between automatic checks of a game that stays open.
const EVERY: Duration = Duration::from_secs(4 * 60 * 60);

enum Answer {
    Checked(Result<Option<Release>, Error>),
    Fetched(Result<PathBuf, Error>),
}

#[derive(Default)]
struct Fetch {
    cancel: AtomicBool,
    done: AtomicU64,
}

/// Off unless [`Updater::enable`] is called, as it is for play in a window
/// only.
#[derive(Default)]
pub struct Updater {
    program: Option<Program>,
    auto: bool,
    skipped: String,
    view: UpdateState,
    release: Option<Release>,
    /// A checked download waiting for the game to close.
    staged: Option<PathBuf>,
    answer: Option<Receiver<Answer>>,
    fetch: Arc<Fetch>,
    checked: Option<Instant>,
    enabled: bool,
    confirmed: bool,
}

impl Updater {
    pub fn enable(&mut self, store: Option<&Store>) {
        self.enabled = true;
        self.auto = true;
        if let Some((auto, skipped)) = store.map(Store::update_choice) {
            (self.auto, self.skipped) = (auto, skipped);
        }
        self.program = Program::current();
        if let Some(p) = &self.program {
            p.clean();
        }
        if !Config::release().ready() {
            self.view = UpdateState::NotReady;
        }
    }

    /// The menu is on screen: an update that just restarted the game is kept.
    pub fn menu_shown(&mut self) {
        if self.enabled && !std::mem::replace(&mut self.confirmed, true) {
            if let Some(p) = &self.program {
                p.confirm();
            }
        }
    }

    /// Once a frame. `idle` is the main menu outside any LAN room, `shown`
    /// that the update dialog is open.
    pub fn frame(&mut self, idle: bool, shown: bool, view: &mut UpdateView) {
        if !self.enabled {
            return;
        }
        match self.answer.as_ref().map(Receiver::try_recv) {
            Some(Ok(answer)) => {
                self.answer = None;
                self.hear(answer);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.answer = None;
                self.view = UpdateState::Idle;
            }
            _ => {}
        }
        let due = self.checked.is_none_or(|t| t.elapsed() >= EVERY);
        // Closing the dialog calls the update off.
        if !shown {
            if matches!(self.view, UpdateState::Downloading { .. }) {
                self.fetch.cancel.store(true, Ordering::Relaxed);
            }
            if self.staged.take().is_some() {
                self.view = self.release.as_ref().map_or(UpdateState::Idle, available);
            }
        }
        if self.auto && idle && due && self.answer.is_none() && self.staged.is_none() {
            self.check(false);
        }
        if let UpdateState::Downloading { done, .. } = &mut self.view {
            *done = self.fetch.done.load(Ordering::Relaxed);
        }
        view.current = f1_update::CURRENT.into();
        view.auto = self.auto;
        view.state.clone_from(&self.view);
        view.offer = match &self.view {
            UpdateState::Available { version, .. } if idle && *version != self.skipped => {
                Some(version.clone())
            }
            _ => None,
        };
    }

    fn check(&mut self, asked: bool) {
        let config = Config::release();
        if !config.ready() {
            self.view = UpdateState::NotReady;
            return;
        }
        self.checked = Some(Instant::now());
        if asked {
            self.view = UpdateState::Checking;
        }
        let (tx, rx) = mpsc::channel();
        self.answer = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(Answer::Checked(f1_update::check(
                &config,
                f1_update::CURRENT,
            )));
        });
    }

    fn hear(&mut self, answer: Answer) {
        self.view = match answer {
            Answer::Checked(Ok(Some(release))) => {
                let state = available(&release);
                self.release = Some(release);
                state
            }
            Answer::Checked(Ok(None)) => UpdateState::Latest,
            Answer::Checked(Err(e)) => failed(e),
            Answer::Fetched(Ok(file)) => {
                self.staged = Some(file);
                UpdateState::Restarting
            }
            Answer::Fetched(Err(Error::Cancelled)) => {
                self.release.as_ref().map_or(UpdateState::Idle, available)
            }
            Answer::Fetched(Err(e)) => failed(e),
        };
    }

    fn start(&mut self) {
        let (None, Some(release)) = (&self.answer, self.release.clone()) else {
            return;
        };
        let Some((program, dir)) = self
            .program
            .clone()
            .and_then(|p| p.prepare().ok().map(|d| (p, d)))
        else {
            self.view = UpdateState::Manual {
                version: release.version,
            };
            return;
        };
        self.view = UpdateState::Downloading {
            version: release.version.clone(),
            done: 0,
            total: release.size,
        };
        self.fetch = Arc::default();
        let fetch = self.fetch.clone();
        let (tx, rx) = mpsc::channel();
        self.answer = Some(rx);
        std::thread::spawn(move || {
            let file = dir.join(&release.name);
            let got = f1_update::download(
                &Config::release(),
                &release,
                &file,
                &fetch.cancel,
                &mut |n| fetch.done.store(n, Ordering::Relaxed),
            )
            .and_then(|()| program.unpack(&file).map_err(|_| Error::Disk));
            let _ = tx.send(Answer::Fetched(got));
        });
    }

    pub fn act(&mut self, action: UpdateAction, store: Option<&mut Store>) {
        if !self.enabled {
            return;
        }
        match action {
            UpdateAction::CheckNow if self.answer.is_none() => self.check(true),
            UpdateAction::CheckNow => {}
            UpdateAction::SetAuto(auto) => {
                self.auto = auto;
                self.save(store);
            }
            UpdateAction::Skip => {
                if let Some(r) = &self.release {
                    self.skipped.clone_from(&r.version);
                    self.save(store);
                }
            }
            UpdateAction::Install => self.start(),
            UpdateAction::Cancel => self.fetch.cancel.store(true, Ordering::Relaxed),
            UpdateAction::OpenPage => open_page(),
        }
    }

    fn save(&self, store: Option<&mut Store>) {
        if let Some(Err(e)) = store.map(|s| s.save_update_choice(self.auto, &self.skipped)) {
            eprintln!("update choice not saved: {e}");
        }
    }

    /// The download is checked and the game should close for it.
    pub fn restart_due(&self) -> bool {
        self.staged.is_some()
    }

    /// After the window has closed and everything is saved.
    pub fn install(&self) -> Result<(), String> {
        match (&self.program, &self.staged) {
            (Some(program), Some(new)) => program
                .install(new)
                .map_err(|e| format!("update not installed: {e}")),
            _ => Ok(()),
        }
    }
}

fn available(release: &Release) -> UpdateState {
    UpdateState::Available {
        version: release.version.clone(),
        notes: release.notes.clone(),
    }
}

fn failed(error: Error) -> UpdateState {
    let why = match error {
        Error::NotReady => return UpdateState::NotReady,
        Error::Unreachable => return UpdateState::Offline,
        Error::Cancelled => return UpdateState::Idle,
        Error::Refused(_) => "업데이트 파일이 올바르지 않아 설치하지 않았어요.",
        Error::Disk => "파일을 저장하지 못했어요. 남은 공간과 폴더 권한을 확인해 주세요.",
    };
    if let Error::Refused(reason) = error {
        eprintln!("update refused: {reason}");
    }
    UpdateState::Failed(why.into())
}

/// The release page in the player's browser.
fn open_page() {
    let mut command = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("open")
    };
    if let Err(e) = command.arg(f1_update::RELEASE_PAGE).spawn() {
        eprintln!("release page not opened: {e}");
    }
}

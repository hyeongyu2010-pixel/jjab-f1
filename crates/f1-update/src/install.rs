//! Putting a downloaded release in place of the running game, and taking it
//! back if it does not get as far as the menu.
//!
//! On Windows the program is the exe, whatever its name; on macOS it is the
//! `.app` bundle. A running exe cannot be overwritten but can be renamed.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long a new version has to reach its menu.
const PATIENCE: Duration = Duration::from_secs(180);

/// The running game on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// What is replaced: the exe or the bundle.
    pub root: PathBuf,
    /// The program inside it (the root itself for an exe).
    run: PathBuf,
}

impl Program {
    pub fn current() -> Option<Program> {
        let exe = std::env::current_exe().ok()?;
        if cfg!(target_os = "macos") {
            // Name.app/Contents/MacOS/program
            let root = exe.ancestors().nth(3)?;
            let bundle = root.extension().is_some_and(|e| e == "app");
            bundle.then(|| Program {
                root: root.into(),
                run: exe.clone(),
            })
        } else {
            Some(Program::file(exe))
        }
    }

    pub fn file(exe: PathBuf) -> Program {
        Program {
            root: exe.clone(),
            run: exe,
        }
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut name = OsString::from(self.root.as_os_str());
        name.push(suffix);
        name.into()
    }

    fn old(&self) -> PathBuf {
        self.sibling(".old")
    }

    /// Present from the swap until the new version shows its menu.
    fn pending(&self) -> PathBuf {
        self.sibling(".pending")
    }

    /// Where downloads wait, beside the game so that moving them is atomic.
    pub fn staging(&self) -> PathBuf {
        self.root
            .parent()
            .unwrap_or(Path::new("."))
            .join(".jjab-f1-update")
    }

    /// Make the staging folder; an error means the game cannot replace itself
    /// here.
    pub fn prepare(&self) -> io::Result<PathBuf> {
        let dir = self.staging();
        std::fs::create_dir_all(&dir)?;
        let probe = dir.join("probe");
        std::fs::write(&probe, b"")?;
        std::fs::remove_file(probe)?;
        // Renaming the game needs the right to write beside it.
        let probe = self.sibling(".probe");
        std::fs::write(&probe, b"")?;
        std::fs::remove_file(probe)?;
        Ok(dir)
    }

    /// What can take the program's place from a downloaded file: the exe
    /// itself, or the bundle unpacked from the archive.
    pub fn unpack(&self, file: &Path) -> io::Result<PathBuf> {
        if !cfg!(target_os = "macos") {
            return Ok(file.into());
        }
        let dir = self.staging().join("bundle");
        remove(&dir)?;
        std::fs::create_dir_all(&dir)?;
        let status = Command::new("/usr/bin/tar")
            .arg("-xzf")
            .arg(file)
            .arg("-C")
            .arg(&dir)
            .status()?;
        let app = std::fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "app"));
        match app {
            Some(app) if status.success() => Ok(app),
            _ => Err(io::Error::other("the archive holds no app")),
        }
    }

    /// Move `new` into the program's place, keeping the old one.
    fn swap(&self, new: &Path) -> io::Result<()> {
        #[cfg(unix)]
        if new.is_file() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755))?;
        }
        remove(&self.old())?;
        std::fs::write(self.pending(), b"")?;
        std::fs::rename(&self.root, self.old())?;
        if let Err(e) = std::fs::rename(new, &self.root) {
            std::fs::rename(self.old(), &self.root)?;
            remove(&self.pending())?;
            return Err(e);
        }
        Ok(())
    }

    fn roll_back(&self) -> io::Result<()> {
        let failed = self.sibling(".failed");
        remove(&failed)?;
        std::fs::rename(&self.root, &failed)?;
        std::fs::rename(self.old(), &self.root)?;
        remove(&self.pending())
    }

    /// The new version is up: keep it.
    pub fn confirm(&self) {
        let _ = remove(&self.pending());
    }

    /// At start: drop what an earlier update left behind, unless the last one
    /// is still unconfirmed.
    pub fn clean(&self) {
        if !self.pending().exists() {
            let _ = remove(&self.old());
            let _ = remove(&self.sibling(".failed"));
            let _ = remove(&self.staging());
        }
    }

    /// Replace the program with `new`, start it and wait until it either
    /// confirms itself or fails, in which case the old one is put back and
    /// started. Call after the game has closed and saved.
    pub fn install(&self, new: &Path) -> io::Result<()> {
        self.install_with(new, PATIENCE, |run| Command::new(run).spawn())
    }

    fn install_with(
        &self,
        new: &Path,
        patience: Duration,
        mut start: impl FnMut(&Path) -> io::Result<Child>,
    ) -> io::Result<()> {
        self.swap(new)?;
        let ran = start(&self.run).map(|mut child| {
            let (tx, rx) = mpsc::channel();
            let id = child.id();
            std::thread::spawn(move || {
                let _ = child.wait();
                let _ = tx.send(());
            });
            let until = Instant::now() + patience;
            // Leave as soon as it confirms, so that the old file is let go.
            while self.pending().exists() {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < until => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        kill(id);
                        let _ = rx.recv_timeout(Duration::from_secs(10));
                        break;
                    }
                    _ => break,
                }
            }
        });
        if ran.is_ok() && !self.pending().exists() {
            return Ok(());
        }
        self.roll_back()?;
        start(&self.run)?;
        Err(io::Error::other("the new version did not start"))
    }
}

fn kill(id: u32) {
    let mut command = if cfg!(windows) {
        let mut c = Command::new("taskkill");
        c.args(["/F", "/PID"]);
        c
    } else {
        Command::new("kill")
    };
    let _ = command.arg(id.to_string()).status();
}

fn remove(path: &Path) -> io::Result<()> {
    let result = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match result {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
impl Program {
    pub(crate) fn install_for_test(
        &self,
        new: &Path,
        start: impl FnMut(&Path) -> io::Result<Child>,
    ) -> io::Result<()> {
        self.install_with(new, Duration::from_secs(30), start)
    }
}

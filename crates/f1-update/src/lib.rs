//! The game's own updater. It reads the latest release of this repository on
//! GitHub and installs it only if its manifest is signed with the release key
//! compiled into the game.
//!
//! Nothing about the player is sent: plain HTTPS GETs with a generic
//! User-Agent.

pub mod install;
mod net;
pub mod release;

pub use net::{check, download, Config, Error, Release};

/// The running build's version. The release workflow sets `F1_VERSION`.
pub const CURRENT: &str = match option_env!("F1_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// Where a player can get the game by hand.
pub const RELEASE_PAGE: &str = "https://github.com/hyeongyu2010-pixel/jjab-f1/releases/latest";

/// The manifest's name for this build, or none where there are no releases.
pub const PLATFORM: Option<&str> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some("windows-x64")
} else if cfg!(target_os = "macos") {
    Some("macos-universal")
} else {
    None
};

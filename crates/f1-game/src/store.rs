//! Settings and records between runs, in the engine's application storage
//! (`%LOCALAPPDATA%\Relay\jjab-f1` or `~/Library/Application Support`).

use crate::setup::default_settings;
use engine::storage::Storage;
use f1_ui::settings::{Settings, SettingsStore};

const KEY: &str = "settings";
const RECORDS: &str = "board";
const LIMIT: usize = 1 << 20;

/// The storage, and whether the leaderboard was read from it.
pub struct Store(Storage, bool);

impl Store {
    pub fn open() -> Result<Self, String> {
        Storage::open("jjab-f1", LIMIT)
            .map(|s| Self(s, false))
            .map_err(|e| format!("storage: {e:?}"))
    }

    /// The saved leaderboard, on the first call only; empty if there is none.
    pub fn take_records(&mut self) -> Option<Vec<u8>> {
        if std::mem::replace(&mut self.1, true) {
            return None;
        }
        Some(self.0.get(RECORDS).unwrap_or_default().to_vec())
    }

    pub fn save_records(&mut self, data: &[u8]) -> Result<(), String> {
        self.0
            .put(RECORDS, data)
            .map_err(|e| format!("storage: {e:?}"))
    }

    /// The saved settings, or those of a new player.
    pub fn settings(&mut self) -> Settings {
        SettingsStore::load(self).map_or_else(default_settings, |d| Settings::from_slice(&d))
    }
}

impl SettingsStore for Store {
    fn load(&mut self) -> Option<Vec<u8>> {
        self.0.get(KEY).map(<[u8]>::to_vec)
    }

    fn save(&mut self, data: &[u8]) -> Result<(), String> {
        self.0.put(KEY, data).map_err(|e| format!("storage: {e:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_records_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("jjab-f1-store-{}", std::process::id()));
        let open = || Store(Storage::directory(&dir, LIMIT).expect("storage"), false);
        let mut s = open().settings();
        assert!(!s.warmup_lap && s.tyre_sim);
        s.best.insert("monza_f1".into(), 81.5);
        s.save(&mut open()).expect("save");
        let read = open().settings();
        assert_eq!(read.best.get("monza_f1"), Some(&81.5));
        assert!(!read.warmup_lap);
        std::fs::remove_dir_all(dir).expect("clean up");
    }
}

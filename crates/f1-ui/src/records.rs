//! The local leaderboard (`board.js` without its sharing): the player's number
//! and board name with the rows of [`Board`], read from and written to one
//! saved file. The file is untrusted: it is size limited, and every row passes
//! the board's own checks.

use f1_core::board::{Board, BoardConfig, Entry, GRIP_KEYS, GRIP_N};
use f1_core::track_data::RawTrack;
use f1_core::vehicles::VehicleId;
use serde_json::{json, Value};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::settings::Settings;

/// Larger saved files are ignored. 150 records per circuit stay well below.
pub const LIMIT: usize = 512 * 1024;

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

fn new_pid() -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut n = RandomState::new().build_hasher().finish();
    (0..8)
        .map(|_| {
            let c = CHARS[(n % 36) as usize];
            n /= 36;
            char::from(c)
        })
        .collect()
}

fn is_pid(p: &str) -> bool {
    p.len() == 8
        && p.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

pub struct Records {
    board: Board,
    /// The name typed into the board dialog, or empty.
    name: String,
    changed: bool,
}

impl Records {
    /// The board of `tracks`, with what `saved` holds of it.
    pub fn new(tracks: &[RawTrack], saved: Option<&[u8]>) -> Records {
        let file: Value = saved
            .filter(|d| d.len() <= LIMIT)
            .and_then(|d| serde_json::from_slice(d).ok())
            .unwrap_or_default();
        let pid = file["pid"].as_str().filter(|p| is_pid(p));
        let cfg = BoardConfig {
            pid: pid.map_or_else(new_pid, str::to_string),
            tracks: tracks
                .iter()
                .map(|t| {
                    let length = if t.length > 0.0 { t.length } else { 3000.0 };
                    (t.id.clone(), length / 420.0 * 1000.0)
                })
                .collect(),
            cars: VehicleId::ALL.iter().map(|v| v.key().to_string()).collect(),
        };
        let rows = file["r"].is_array().then(|| file["r"].to_string());
        let mut board = Board::new(cfg, rows.as_deref(), now_ms());
        board.dirty = false;
        let name = file["name"].as_str().unwrap_or_default();
        Records {
            board,
            name: f1_core::board::clean(name),
            changed: pid.is_none(),
        }
    }

    /// The file to save, if anything changed since the last call.
    pub fn take_save(&mut self) -> Option<Vec<u8>> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        self.board.dirty = true;
        let rows: Value = self
            .board
            .save()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let file = json!({ "pid": self.board.cfg.pid, "name": self.name, "r": rows });
        Some(file.to_string().into_bytes())
    }

    /// Grows when the rows change.
    pub fn version(&self) -> u64 {
        self.board.v
    }

    /// The name records are filed under (`lbName`).
    pub fn name(&self, settings: &Settings, two: bool) -> String {
        if !two && !self.name.is_empty() {
            return self.name.clone();
        }
        let n = if two {
            &settings.two.name
        } else {
            &settings.me.name
        };
        let n = if two && n.is_empty() { "2P" } else { n };
        if n.is_empty() || n == "나" {
            format!("선수 {}", self.board.cfg.pid[..4].to_uppercase())
        } else {
            n.to_string()
        }
    }

    /// Rename the player's own records. An empty name is refused.
    pub fn rename(&mut self, name: &str) {
        let name = f1_core::board::clean(name);
        if name.is_empty() {
            return;
        }
        self.board.rename(&name);
        self.name = name;
        self.changed = true;
    }

    /// File a lap; the player's place on the circuit's board if it was the
    /// best of this car and grip.
    #[allow(clippy::too_many_arguments)]
    pub fn add_lap(
        &mut self,
        settings: &Settings,
        track: &str,
        car: &str,
        grip: &str,
        seconds: f64,
        two: bool,
    ) -> Option<usize> {
        let name = self.name(settings, two);
        if !self
            .board
            .add(track, car, grip, seconds, two, &name, now_ms())
        {
            return None;
        }
        self.changed = true;
        let ms = f1_core::jsmath::round(seconds * 1000.0);
        let list = self.board.list(track, None, None);
        let at = list.iter().position(|e| e.me && e.record.ms == ms);
        at.map(|i| i + 1)
    }

    /// Each player's best on `track`, fastest first; `car` narrows it.
    pub fn list(&self, track: &str, car: Option<&str>) -> Vec<Entry> {
        self.board.list(track, car, None)
    }

    /// The first five, with the player's own in the last place if it is lower
    /// (`lbHtml`): `(place, entry)`.
    pub fn top(&self, track: &str) -> Vec<(usize, Entry)> {
        let list = self.list(track, None);
        let mine = list.iter().position(|e| e.me);
        let mut top: Vec<(usize, Entry)> = list.iter().take(5).cloned().enumerate().collect();
        if let Some(m) = mine.filter(|&m| m > 4) {
            top[4] = (m, list[m].clone());
        }
        top
    }
}

/// The grip key of a grip's display name (`real`, `high`, `max`).
pub fn grip_key(name: &str) -> &'static str {
    GRIP_N
        .iter()
        .position(|&n| n == name)
        .map_or(GRIP_KEYS[1], |i| GRIP_KEYS[i])
}

/// What a row says after the car when the grip is not the default.
pub fn grip_note(grip: f64) -> String {
    match GRIP_N.get(grip as usize) {
        Some(n) if grip as usize != 1 => format!(" · 접지력 {n}"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_survive_a_restart_and_damage() {
        let tracks = f1_core::track_data::all_raw();
        let settings = Settings::default();
        let mut records = Records::new(&tracks, None);
        let rank = records.add_lap(&settings, "monza", "f1", "high", 82.5, false);
        assert_eq!(rank, Some(1));
        let slower = records.add_lap(&settings, "monza", "f1", "high", 90.0, false);
        assert_eq!(slower, None);
        records.rename("  Kim ");
        let saved = records.take_save().expect("changed");
        assert!(records.take_save().is_none());

        let read = Records::new(&tracks, Some(&saved));
        let list = read.list("monza", None);
        assert_eq!(list.len(), 1);
        assert!(list[0].me && list[0].record.name == "Kim");
        assert_eq!(read.name(&settings, false), "Kim");

        let deep = "[".repeat(100_000);
        let huge = vec![b' '; LIMIT + 1];
        let bad: [&[u8]; 6] = [
            b"",
            b"\xff\xfe",
            deep.as_bytes(),
            &huge,
            br#"{"pid":"../..","name":5,"r":{"a":1}}"#,
            br#"{"r":[[1,2,3,4,5,6,7],["monza","f1",9,1e99,"x","",-1],null,"?",["monza","f1#",1,82000,"abcdefgh","n",30000.5]]}"#,
        ];
        for data in bad {
            let r = Records::new(&tracks, Some(data));
            assert!(r.list("monza", None).is_empty());
            assert!(r.name(&settings, false).starts_with("선수 "));
        }
    }
}

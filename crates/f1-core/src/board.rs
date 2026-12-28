//! 트랙별 최고 기록판 (`board.js`)과 시간 표기 (`ui.js`의 `fmt`).
//!
//! 원본의 기록 나누기(방 presence, 아티팩트 DB, nostr)는 옮기지 않는다. 저장은
//! 호출자가 맡고, 여기서는 원본과 같은 JSON 형식을 만들고 읽는다. 현재 시각은
//! `now_ms` (유닉스 밀리초)로 받는다.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::jsmath::{self, to_fixed};

/// 접지력 설정 키 (`GR`).
pub const GRIP_KEYS: [&str; 3] = ["real", "high", "max"];
/// 접지력 설정 표시 이름 (`GRIP_N`).
pub const GRIP_N: [&str; 3] = ["사실적", "높음", "최고"];

const DAY: f64 = 864e5;

/// 시간 표기 (`fmt`): `m:ss.sss` 또는 `s.sss`, 값이 없으면 `-`.
pub fn fmt(t: Option<f64>) -> String {
    match t {
        Some(t) if t.is_finite() => {
            if t >= 60.0 {
                format!("{}:{:0>6}", (t / 60.0).floor(), to_fixed(t % 60.0, 3))
            } else {
                to_fixed(t, 3)
            }
        }
        _ => "-".into(),
    }
}

/// 이름 정리: 제어 문자와 보이지 않는 문자를 지우고 UTF-16 12단위로 자른다.
pub fn clean(s: &str) -> String {
    let kept: String = s
        .chars()
        .filter(|&c| {
            !matches!(c,
                '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
        .collect();
    let mut units = 0;
    // 원본 `slice(0, 12)`는 서로게이트 쌍을 반으로 자를 수 있다. 여기서는 버린다.
    kept.trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 12
        })
        .collect()
}

fn valid_pid(p: &str) -> bool {
    let base = p.strip_suffix("-2").unwrap_or(p);
    base.len() == 8
        && base
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// 기록 한 줄: `[트랙, 차, 접지력, 밀리초, 선수 번호, 이름, 날짜]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub track: String,
    pub car: String,
    /// [`GRIP_KEYS`]의 인덱스.
    pub grip: f64,
    pub ms: f64,
    /// 선수 번호. 2P는 `-2`가 붙는다.
    pub pid: String,
    pub name: String,
    /// 유닉스 날짜.
    pub day: f64,
}

impl Record {
    fn to_value(&self) -> Value {
        // JSON.stringify처럼 정수는 소수점 없이 쓴다.
        json!([
            self.track,
            self.car,
            self.grip as i64,
            self.ms as i64,
            self.pid,
            self.name,
            self.day as i64
        ])
    }

    fn from_value(v: &Value) -> Option<Record> {
        let a = v.as_array().filter(|a| a.len() >= 7)?;
        let name = match &a[5] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        Some(Record {
            track: a[0].as_str()?.to_string(),
            car: a[1].as_str()?.to_string(),
            grip: a[2].as_f64()?,
            ms: a[3].as_f64()?,
            pid: a[4].as_str()?.to_string(),
            name,
            day: a[6].as_f64()?,
        })
    }

    fn key(&self) -> (String, String, i64, String) {
        (
            self.track.clone(),
            self.car.clone(),
            self.grip as i64,
            self.pid.clone(),
        )
    }
}

/// [`Board::list`]의 한 줄.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub record: Record,
    /// 내 기록.
    pub me: bool,
}

/// [`Board`] 설정.
#[derive(Debug, Clone)]
pub struct BoardConfig {
    /// 내 선수 번호.
    pub pid: String,
    /// 트랙 id와 인정하는 최소 기록 (ms). 원본: `(L || 3000) / 420 * 1000`.
    pub tracks: Vec<(String, f64)>,
    /// 차 id.
    pub cars: Vec<String>,
}

/// 기록판. 같은 (트랙, 차, 접지력, 선수)는 가장 좋은 기록 하나만 남긴다.
#[derive(Debug, Clone)]
pub struct Board {
    pub cfg: BoardConfig,
    /// 바뀔 때마다 늘어난다.
    pub v: u64,
    /// 저장하지 않은 변경이 있다.
    pub dirty: bool,
    records: Vec<Record>,
    index: HashMap<(String, String, i64, String), usize>,
}

impl Board {
    /// 저장해 둔 JSON(있으면)을 읽어 만든다.
    pub fn new(cfg: BoardConfig, saved: Option<&str>, now_ms: f64) -> Self {
        let mut board = Board {
            cfg,
            v: 0,
            dirty: false,
            records: Vec::new(),
            index: HashMap::new(),
        };
        if let Some(Value::Array(rows)) = saved.and_then(|s| serde_json::from_str(s).ok()) {
            for r in rows.iter().filter_map(Record::from_value) {
                board.put(r, now_ms);
            }
        }
        board
    }

    /// 모든 기록 (들어온 순서).
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    fn is_mine(&self, r: &Record) -> bool {
        r.pid.starts_with(&self.cfg.pid)
    }

    /// 기록을 검사해 넣는다. 받아들였으면 `true`.
    pub fn put(&mut self, r: Record, now_ms: f64) -> bool {
        let car = match r.car.len().checked_sub(2) {
            Some(cut)
                if r.car.as_bytes()[cut] == b'#'
                    && (b'1'..=b'5').contains(&r.car.as_bytes()[cut + 1]) =>
            {
                r.car[..cut].to_string()
            }
            _ => r.car.clone(),
        };
        let Some(&(_, min)) = self.cfg.tracks.iter().find(|(t, _)| *t == r.track) else {
            return false;
        };
        let name = clean(&r.name);
        let grip_ok = r.grip >= 0.0 && r.grip < 3.0 && r.grip.fract() == 0.0;
        if !self.cfg.cars.contains(&car)
            || !grip_ok
            || !r.ms.is_finite()
            || r.ms < min
            || r.ms > 36e5
            || !valid_pid(&r.pid)
            || name.is_empty()
            || r.day.fract() != 0.0
            || r.day < 20000.0
            || r.day > now_ms / DAY + 2.0
        {
            return false;
        }
        let q = Record {
            car,
            ms: jsmath::round(r.ms),
            name: name.clone(),
            ..r.clone()
        };
        let key = q.key();
        match self.index.get(&key) {
            Some(&i) => {
                let o = &self.records[i];
                if o.ms < r.ms || o.ms == r.ms && (o.day >= r.day || o.name == name) {
                    return false;
                }
                self.records[i] = q;
            }
            None => {
                self.index.insert(key, self.records.len());
                self.records.push(q);
            }
        }
        self.v += 1;
        self.dirty = true;
        true
    }

    /// 내 랩을 넣는다. `grip`은 [`GRIP_KEYS`] 중 하나 (모르면 첫 번째).
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        track: &str,
        car: &str,
        grip: &str,
        sec: f64,
        two: bool,
        name: &str,
        now_ms: f64,
    ) -> bool {
        let grip = GRIP_KEYS.iter().position(|&g| g == grip).unwrap_or(0);
        let pid = if two {
            format!("{}-2", self.cfg.pid)
        } else {
            self.cfg.pid.clone()
        };
        self.put(
            Record {
                track: track.to_string(),
                car: car.to_string(),
                grip: grip as f64,
                ms: jsmath::round(sec * 1000.0),
                pid,
                name: name.to_string(),
                day: (now_ms / DAY).floor(),
            },
            now_ms,
        )
    }

    /// 한 트랙의 순위: 선수마다 가장 빠른 기록 하나.
    pub fn list(&self, track: &str, car: Option<&str>, grip: Option<u8>) -> Vec<Entry> {
        let mut best: Vec<Entry> = Vec::new();
        let mut by_pid: HashMap<&str, usize> = HashMap::new();
        for r in &self.records {
            if r.track != track
                || car.is_some_and(|c| !c.is_empty() && r.car != c)
                || grip.is_some_and(|g| r.grip != f64::from(g))
            {
                continue;
            }
            let entry = || Entry {
                record: r.clone(),
                me: self.is_mine(r),
            };
            match by_pid.get(r.pid.as_str()) {
                Some(&i) => {
                    if r.ms < best[i].record.ms {
                        best[i] = entry();
                    }
                }
                None => {
                    by_pid.insert(&r.pid, best.len());
                    best.push(entry());
                }
            }
        }
        best.sort_by(|a, b| a.record.ms.total_cmp(&b.record.ms));
        best
    }

    /// 내 기록 (빠른 순).
    pub fn mine(&self) -> Vec<&Record> {
        let mut out: Vec<&Record> = self.records.iter().filter(|r| self.is_mine(r)).collect();
        out.sort_by(|a, b| a.ms.total_cmp(&b.ms));
        out
    }

    /// 1P 기록의 이름을 바꾼다. 저장은 [`Board::save`]로 한다.
    pub fn rename(&mut self, name: &str) {
        let name = clean(name);
        if name.is_empty() {
            return;
        }
        let pid = self.cfg.pid.clone();
        for r in &mut self.records {
            if r.pid.starts_with(&pid) && !r.pid.ends_with("-2") {
                r.name.clone_from(&name);
            }
        }
        self.v += 1;
        self.dirty = true;
    }

    /// 바뀐 것이 있으면 트랙마다 150위 밖의 남의 기록을 버리고 저장할 JSON을
    /// 돌려준다.
    pub fn save(&mut self) -> Option<String> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let mut order: Vec<usize> = (0..self.records.len()).collect();
        order.sort_by(|&a, &b| self.records[a].ms.total_cmp(&self.records[b].ms));
        let mut count: HashMap<&str, usize> = HashMap::new();
        let mut keep = vec![true; self.records.len()];
        for i in order {
            let r = &self.records[i];
            let n = count.entry(&r.track).or_default();
            if *n >= 150 && !self.is_mine(r) {
                keep[i] = false;
                continue;
            }
            *n += 1;
        }
        let mut it = keep.iter();
        self.records.retain(|_| it.next() == Some(&true));
        self.index = self
            .records
            .iter()
            .enumerate()
            .map(|(i, r)| (r.key(), i))
            .collect();
        let rows: Vec<Value> = self.records.iter().map(Record::to_value).collect();
        Some(Value::Array(rows).to_string())
    }
}

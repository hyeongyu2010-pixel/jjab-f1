//! 오프로드 트랙의 날씨와 노면 상태. 원본에 없는 선택 기능이며 `맑음`이면 아무것도
//! 만들지 않는다. 하늘은 `(씨앗, 경기 시계)`만의 함수라서 온라인에서도 따로 보낼 것이
//! 없고, 바퀴 자국은 각자 차 위치에서 만든다. 수치와 API는 `docs/WEATHER.md`.

use crate::physics::Slick;

/// 고를 수 있는 날씨. 키는 UI의 `WEATHER`와 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeatherKind {
    #[default]
    Clear,
    Cloudy,
    Rain,
    Snow,
    Blizzard,
    Fog,
    /// 씨앗으로 위의 하나를 고른다.
    Random,
}

impl WeatherKind {
    pub const ALL: [WeatherKind; 7] = [
        WeatherKind::Clear,
        WeatherKind::Cloudy,
        WeatherKind::Rain,
        WeatherKind::Snow,
        WeatherKind::Blizzard,
        WeatherKind::Fog,
        WeatherKind::Random,
    ];

    pub fn key(self) -> &'static str {
        [
            "clear", "cloudy", "rain", "snow", "blizzard", "fog", "random",
        ][self as usize]
    }

    pub fn from_key(key: &str) -> Option<WeatherKind> {
        WeatherKind::ALL.into_iter().find(|w| w.key() == key)
    }

    /// `Random`을 실제 날씨로 바꾼다.
    pub fn resolve(self, seed: u32) -> WeatherKind {
        if self == WeatherKind::Random {
            WeatherKind::ALL[(hash(seed, 7, 0) * 6.0) as usize % 6]
        } else {
            self
        }
    }

    pub fn snowy(self) -> bool {
        matches!(self, WeatherKind::Snow | WeatherKind::Blizzard)
    }
}

/// 어느 시각의 하늘. 그리기와 소리가 읽는다.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sky {
    /// 비의 세기 0..1.
    pub rain: f64,
    /// 눈의 세기 0..1.
    pub snow: f64,
    /// 안개 0..1.
    pub fog: f64,
    /// 구름 0..1.
    pub cloud: f64,
    /// 바람 (m/s), 월드의 x, z.
    pub wind: [f64; 2],
    /// 보이는 거리 (m).
    pub visibility: f64,
}

fn hash(seed: u32, a: u32, b: u32) -> f64 {
    let mut x = seed
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(a.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(b.wrapping_mul(0xC2B2_AE35));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    f64::from(x) / 4_294_967_296.0
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 부드럽게 변하는 잡음 0..1.
fn noise(seed: u32, channel: u32, x: f64) -> f64 {
    let x = x.max(0.0);
    let i = x.floor();
    let k = i as u32;
    let a = hash(seed, channel, k);
    a + (hash(seed, channel, k + 1) - a) * smooth(x - i)
}

/// 경기 시계 `t`초의 하늘. `kind`는 `Random`이 아니어야 한다.
pub fn sky(kind: WeatherKind, seed: u32, t: f64) -> Sky {
    // 천천히 변하는 값과 돌풍
    let slow = noise(seed, 1, t / 45.0);
    let gust = noise(seed, 2, t / 4.0);
    // 시간이 갈수록 거세진다
    let build = smooth(t / 240.0);
    let dir = hash(seed, 3, 0) * std::f64::consts::TAU + (noise(seed, 4, t / 30.0) - 0.5) * 0.9;
    let (rain, snow, fog, cloud, wind, visibility) = match kind {
        WeatherKind::Clear | WeatherKind::Random => (0.0, 0.0, 0.0, 0.1, 1.0 + slow, 2500.0),
        WeatherKind::Cloudy => (0.0, 0.0, 0.0, 0.7 + 0.3 * slow, 2.0 + 2.0 * slow, 2000.0),
        WeatherKind::Rain => {
            let r = 0.45 + 0.3 * build + 0.25 * slow;
            (r, 0.0, 0.0, 1.0, 3.0 + 4.0 * gust, 1100.0 - 600.0 * r)
        }
        WeatherKind::Snow => {
            let s = 0.3 + 0.4 * build + 0.3 * slow;
            (0.0, s, 0.0, 1.0, 2.0 + 4.0 * gust, 800.0 - 500.0 * s)
        }
        WeatherKind::Blizzard => {
            let s = 0.75 + 0.15 * build + 0.1 * slow;
            let sight = 220.0 - 90.0 * s - 60.0 * gust;
            (0.0, s, 0.0, 1.0, 11.0 + 12.0 * gust, sight)
        }
        WeatherKind::Fog => {
            let f = 0.75 + 0.25 * slow;
            (0.0, 0.0, f, 0.9, 0.5 + slow, 230.0 - 150.0 * f)
        }
    };
    Sky {
        rain,
        snow,
        fog,
        cloud,
        wind: [dir.cos() * wind, dir.sin() * wind],
        visibility,
    }
}

/// 노면 칸의 길이 (m, 진행 방향).
pub const ROW: f64 = 4.0;
/// 노면 칸의 폭 (m).
pub const BIN: f64 = 1.5;
/// 한 줄의 칸 수. `d`는 `-12..12` m.
pub const BINS: usize = 16;
/// 바퀴가 한 번 지나갈 때 다져지는 양.
const PER_PASS: f64 = 0.07;

/// 노면 칸 하나의 상태 (모두 0..1).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Ground {
    /// 젖은 정도. 흙에서는 진흙.
    pub wet: f64,
    /// 눈 깊이. 0.3까지는 다져진 눈, 그 위로는 푹신한 눈.
    pub snow: f64,
    /// 바퀴가 다지고 걷어 낸 정도 (바퀴 자국).
    pub pack: f64,
    /// 얼음.
    pub ice: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Mark {
    pack: f32,
    at: f32,
}

/// 한 경기의 날씨와 노면. [`crate::world::World::weather`].
#[derive(Debug, Clone)]
pub struct WeatherState {
    /// 실제 날씨 (`Random`이 아니다).
    pub kind: WeatherKind,
    pub seed: u32,
    /// 지금 하늘.
    pub sky: Sky,
    /// 경기 시계 (s).
    pub t: f64,
    forest: bool,
    ds: f64,
    marks: Vec<[Mark; BINS]>,
}

impl WeatherState {
    /// 길이 `len`, 샘플 간격 `ds`인 트랙. `forest`는 그늘이 많아 얼음이 많다.
    pub fn new(kind: WeatherKind, seed: u32, len: f64, ds: f64, forest: bool) -> WeatherState {
        let kind = kind.resolve(seed);
        let rows = ((len / ROW).ceil() as usize).max(1);
        WeatherState {
            kind,
            seed,
            sky: sky(kind, seed, 0.0),
            t: 0.0,
            forest,
            ds,
            marks: vec![[Mark::default(); BINS]; rows],
        }
    }

    pub(crate) fn advance(&mut self, t: f64) {
        self.t = t;
        self.sky = sky(self.kind, self.seed, t);
    }

    pub fn rows(&self) -> usize {
        self.marks.len()
    }

    /// 트랙 샘플 `i`가 속한 줄.
    pub fn row_of(&self, i: usize) -> usize {
        ((i as f64 * self.ds / ROW) as usize).min(self.marks.len() - 1)
    }

    /// 횡위치 `d` (+ 왼쪽)가 속한 칸.
    pub fn bin_of(d: f64) -> usize {
        (((d / BIN) + BINS as f64 / 2.0).floor().max(0.0) as usize).min(BINS - 1)
    }

    /// 눈이 새로 쌓여 자국을 메우는 빠르기 (1/s).
    fn refill(&self) -> f64 {
        match self.kind {
            WeatherKind::Snow => 1.0 / 600.0,
            WeatherKind::Blizzard => 1.0 / 250.0,
            _ => 0.0,
        }
    }

    /// 지금의 바퀴 자국.
    fn pack(&self, row: usize, bin: usize) -> f64 {
        let m = self.marks[row][bin];
        (f64::from(m.pack) - (self.t - f64::from(m.at)).max(0.0) * self.refill()).max(0.0)
    }

    /// 눈 깊이 (자국이 없는 곳).
    pub fn snow_depth(&self) -> f64 {
        match self.kind {
            WeatherKind::Snow => 0.45 + 0.35 * smooth(self.t / 300.0),
            WeatherKind::Blizzard => 0.65 + 0.35 * smooth(self.t / 200.0),
            _ => 0.0,
        }
    }

    /// 젖은 정도.
    pub fn wetness(&self) -> f64 {
        match self.kind {
            WeatherKind::Rain => 0.55 + 0.45 * smooth(self.t / 150.0),
            WeatherKind::Snow | WeatherKind::Blizzard => 1.0,
            WeatherKind::Fog => 0.2,
            _ => 0.0,
        }
    }

    /// 얼음 0 또는 1. 씨앗이 정한 같은 자리에 있다.
    pub fn ice(&self, row: usize, bin: usize) -> f64 {
        if !self.kind.snowy() {
            return 0.0;
        }
        let mut density = if self.kind == WeatherKind::Blizzard {
            0.05
        } else {
            0.035
        };
        // 숲 그늘에는 얼음이 많다
        if self.forest && noise(self.seed, 11, row as f64 / 25.0) > 0.55 {
            density *= 3.0;
        }
        // 길이 12 m, 폭 4.5 m 조각
        let patch = hash(self.seed, 12 + bin as u32 / 3, row as u32 / 3);
        f64::from(u8::from(patch < density))
    }

    pub fn ground(&self, row: usize, bin: usize) -> Ground {
        let row = row.min(self.marks.len() - 1);
        let bin = bin.min(BINS - 1);
        Ground {
            wet: self.wetness(),
            snow: self.snow_depth(),
            pack: self.pack(row, bin),
            ice: self.ice(row, bin),
        }
    }

    /// 바퀴가 `(i, d)`를 `dist` m 지나갔다.
    pub(crate) fn mark(&mut self, i: usize, d: f64, dist: f64) {
        if d.abs() >= BIN * BINS as f64 / 2.0 {
            return;
        }
        let row = self.row_of(i);
        let bin = WeatherState::bin_of(d);
        let pack = (self.pack(row, bin) + PER_PASS * dist / ROW).min(1.0);
        self.marks[row][bin] = Mark {
            pack: pack as f32,
            at: self.t as f32,
        };
    }

    /// 트랙 샘플 `i`, 횡위치 `d`에서의 미끄러움. `off`는 오프로드 타이어 정도 0..1.
    pub fn slick(&self, i: usize, d: f64, off: f64) -> Slick {
        let g = self.ground(self.row_of(i), WeatherState::bin_of(d));
        slick_of(g, off)
    }
}

/// 노면 상태의 접지력 손실, 부드러운 미끄러짐, 저항.
pub fn slick_of(g: Ground, off: f64) -> Slick {
    let off = off.clamp(0.0, 1.0);
    let by = |road: f64, rally: f64| road + (rally - road) * off;
    // 남은 접지력
    let wet = 1.0 - g.wet * by(0.25, 0.17);
    let packed = by(0.55, 0.65);
    let loose = by(0.45, 0.54);
    let cover = (g.snow / 0.3).clamp(0.0, 1.0) * (1.0 - 0.45 * g.pack);
    let soft_snow = ((g.snow - 0.3) / 0.5).clamp(0.0, 1.0) * (1.0 - g.pack);
    let snow = packed + (loose - packed) * soft_snow;
    let mut grip = wet + (snow - wet) * cover;
    // 젖은 흙은 다져진 자국이 조금 낫다
    if g.snow == 0.0 {
        grip += 0.04 * g.wet * g.pack;
    }
    grip += (by(0.28, 0.33) - grip).min(0.0) * g.ice;
    Slick {
        loss: 1.0 - grip,
        soft: ((1.0 - grip) / 0.5).clamp(0.0, 1.0),
        drag: by(0.09, 0.05) * soft_snow * g.snow,
    }
}

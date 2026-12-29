//! `assets/tracks.json`의 원본 트랙 데이터.
//!
//! 좌표 배열은 앞 값과의 차이를 정수로 저장한다. 여기서는 원본 `track.js`의
//! `undelta`와 `/10` 복원을 맡고, 트랙 생성은 [`crate::track`]이 한다.

use serde::Deserialize;

/// 빌드에 포함한 트랙 데이터.
///
/// 지오메트리 출처: TUMFTM racetrack-database (LGPL-3.0).
/// 고저차와 폴 기록 출처: TracingInsights (Apache-2.0).
pub const TRACKS_JSON: &str = include_str!("../../../assets/tracks.json");

/// JSON에 적힌 그대로의 서킷 하나.
#[derive(Debug, Clone, Deserialize)]
pub struct RawTrack {
    pub id: String,
    /// 서킷 길이 (m).
    #[serde(rename = "L")]
    pub length: f64,
    /// 원본 샘플 수.
    pub n: usize,
    /// 폴 랩 (초).
    pub pole: f64,
    #[serde(rename = "poleNote", default)]
    pub pole_note: Option<String>,
    /// 차분 부호화, 1/50 단위.
    pub x: Vec<i32>,
    /// 차분 부호화, 1/50 단위.
    pub y: Vec<i32>,
    /// 차분 부호화, 1/50 단위. 높이 값이다.
    pub z: Vec<i32>,
    /// 차분 부호화, 1/50 단위. 레이싱 라인의 횡방향 위치.
    pub line: Vec<i32>,
    /// 오른쪽 폭, 1/10 단위.
    pub wr: Vec<i32>,
    /// 왼쪽 폭, 1/10 단위.
    pub wl: Vec<i32>,
    /// 코너 위치 (시작점부터의 거리, m).
    pub corners: Vec<f64>,
    /// 코너 번호.
    pub cnum: Vec<String>,
    /// 점프대와 노면 구간 (오프로드 코스만).
    #[serde(skip)]
    pub off: Option<OffData>,
}

/// 점프대 또는 연속 둔덕.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jump {
    /// 조절점 좌표의 위치.
    pub p: [f64; 2],
    pub up: f64,
    pub h: f64,
    pub top: f64,
    pub dn: f64,
    /// 넘을 때 알맞은 속도 (km/h).
    pub v: f64,
    /// 연속 둔덕 수. 0이면 점프대.
    pub n: f64,
    /// 둔덕 간격.
    pub l: f64,
    /// 시작 위치 s (m).
    pub s: f64,
}

/// 노면 구간: s `a..b` m.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub a: f64,
    pub b: f64,
    pub s: u8,
}

/// 오프로드 코스의 추가 데이터.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OffData {
    pub jumps: Vec<Jump>,
    pub zones: Vec<Zone>,
}

/// 부호화를 푼 배열. 좌표계는 원본 데이터 그대로다 (`z`가 높이).
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedSamples {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    pub line: Vec<f64>,
    pub wr: Vec<f64>,
    pub wl: Vec<f64>,
}

/// 누적 합을 구한 뒤 `k`로 나눈다 (`track.js`의 `undelta`).
pub fn undelta(a: &[i32], k: f64) -> Vec<f64> {
    let mut sum = 0.0_f64;
    a.iter()
        .map(|&d| {
            sum += f64::from(d);
            sum / k
        })
        .collect()
}

impl RawTrack {
    pub fn decode(&self) -> DecodedSamples {
        let tenth = |a: &[i32]| a.iter().map(|&v| f64::from(v) / 10.0).collect();
        DecodedSamples {
            x: undelta(&self.x, 50.0),
            y: undelta(&self.y, 50.0),
            z: undelta(&self.z, 50.0),
            line: undelta(&self.line, 50.0),
            wr: tenth(&self.wr),
            wl: tenth(&self.wl),
        }
    }
}

/// `tracks.json` 형식의 문자열을 읽는다.
pub fn parse(json: &str) -> Result<Vec<RawTrack>, serde_json::Error> {
    serde_json::from_str(json)
}

/// 게임이 쓰는 모든 원본 트랙: 서킷 11개와 오프로드 2개 (`main.js`와 같은 순서).
pub fn all_raw() -> Vec<RawTrack> {
    let mut raw = parse(TRACKS_JSON).expect("assets/tracks.json");
    raw.extend(crate::offtracks::off_raw());
    raw
}

/// 메뉴에 나오는 모든 트랙: [`all_raw`]에 도시 서킷을 더한다.
pub fn game_raw() -> Vec<RawTrack> {
    let mut raw = all_raw();
    raw.push(crate::city::street::raw());
    raw.push(crate::city::street::roam_raw());
    raw
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_eleven_circuits() {
        let tracks = parse(TRACKS_JSON).expect("tracks.json");
        assert_eq!(tracks.len(), 11);
        for t in &tracks {
            for a in [&t.x, &t.y, &t.z, &t.line, &t.wr, &t.wl] {
                assert_eq!(a.len(), t.n, "{}", t.id);
            }
            assert_eq!(t.corners.len(), t.cnum.len(), "{}", t.id);
        }
    }

    #[test]
    fn undelta_accumulates_then_scales() {
        assert_eq!(undelta(&[100, -50, 25], 50.0), [2.0, 1.0, 1.5]);
    }
}

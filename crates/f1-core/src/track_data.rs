//! `assets/tracks.json`의 원본 트랙 데이터.
//!
//! 좌표 배열은 앞 값과의 차이를 정수로 저장한다. 여기서는 원본 `track.js`의
//! `undelta`와 `/10` 복원만 옮겼다. 2배 업샘플, 가우시안 평활화 같은 트랙
//! 생성 단계는 아직 없다.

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

//! 도시 설계도: 격자선, 묶은 블록, 용도, 고가와 지하차도의 경로.
//!
//! 좌표는 격자 좌표 `(u, v)` (m). `u`는 동쪽, `v`는 남쪽이고 바다는 남쪽에 있다.

/// 격자선: 위치와 차도 반폭.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub at: f64,
    pub half: f64,
}

const fn l(at: f64, half: f64) -> Line {
    Line { at, half }
}

/// 간선, 이면 도로, 고가나 지하차도를 품은 대로의 반폭.
const A: f64 = 10.0;
const S: f64 = 6.5;
const W: f64 = 17.0;

/// 남북 방향 거리 (`u` 고정).
pub const COLS: [Line; 17] = [
    l(-1440.0, A),
    l(-1240.0, S),
    l(-1040.0, S),
    l(-840.0, W),
    l(-660.0, A),
    l(-480.0, A),
    l(-300.0, A),
    l(-150.0, S),
    l(0.0, 11.0),
    l(150.0, S),
    l(300.0, A),
    l(480.0, A),
    l(660.0, S),
    l(840.0, W),
    l(1040.0, S),
    l(1240.0, S),
    l(1440.0, A),
];

/// 동서 방향 거리 (`v` 고정). 마지막이 해안로다.
pub const ROWS: [Line; 10] = [
    l(-960.0, A),
    l(-800.0, S),
    l(-640.0, S),
    l(-480.0, W),
    l(-340.0, A),
    l(-200.0, S),
    l(-60.0, W),
    l(80.0, S),
    l(220.0, A),
    l(360.0, 11.0),
];

/// 해안 산책로, 백사장, 물가가 끝나는 `v`.
pub const PROMENADE: f64 = 468.0;
pub const SHORE: f64 = 560.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// 도심 고층.
    Tower,
    /// 상가와 간판.
    Shops,
    /// 아파트 단지.
    Flats,
    /// 낮은 주택.
    Houses,
    /// 창고와 컨테이너.
    Harbour,
    Park,
    /// 광장.
    Plaza,
    /// 돔 경기장.
    Dome,
    /// 해안 산책로.
    Waterfront,
}

/// 묶은 블록: 칸 `[i0, i1) x [j0, j1)`.
pub struct Merge {
    pub cells: [usize; 4],
    pub zone: Zone,
}

const fn m(cells: [usize; 4], zone: Zone) -> Merge {
    Merge { cells, zone }
}

pub const MERGES: [Merge; 7] = [
    m([8, 10, 6, 8], Zone::Park),
    m([0, 2, 7, 9], Zone::Dome),
    m([11, 13, 5, 6], Zone::Plaza),
    m([14, 16, 6, 9], Zone::Harbour),
    m([2, 3, 0, 2], Zone::Park),
    m([13, 15, 0, 2], Zone::Flats),
    m([7, 8, 4, 6], Zone::Plaza),
];

/// 한 칸의 용도.
pub fn zone(i: usize, j: usize) -> Zone {
    let u = (COLS[i].at + COLS[i + 1].at) * 0.5;
    let v = (ROWS[j].at + ROWS[j + 1].at) * 0.5;
    if u > 1040.0 && v > -200.0 {
        return Zone::Harbour;
    }
    let core = ((u - 60.0) / 430.0).powi(2) + ((v + 230.0) / 330.0).powi(2);
    if core < 1.0 {
        Zone::Tower
    } else if v > 200.0 && u.abs() < 900.0 || core < 2.3 {
        Zone::Shops
    } else if u < -840.0 && v > -480.0 || v < -640.0 && u > -500.0 {
        Zone::Flats
    } else if u > 480.0 && v < 0.0 && u < 1040.0 {
        Zone::Shops
    } else {
        Zone::Houses
    }
}

/// 지도에 적는 이름과 자리 `(u, v)`.
pub const PLACES: [(&str, f64, f64); 21] = [
    ("은하 도심", 60.0, -270.0),
    ("시청 광장", 420.0, -40.0),
    ("한빛 공원", 150.0, 80.0),
    ("해온 돔", -1240.0, 220.0),
    ("북항", 1240.0, 100.0),
    ("노을 해변", -1010.0, 525.0),
    ("달빛 해안로", -900.0, 410.0),
    ("솔마루", -940.0, -800.0),
    ("푸른마을", -1140.0, -270.0),
    ("새빛동", -200.0, -800.0),
    ("윗바람동", 1040.0, -800.0),
    ("골목시장", 750.0, -270.0),
    ("큰바퀴", -560.0, 465.0),
    ("해온대교", 1600.0, 455.0),
    ("노을 로터리", -1800.0, 290.0),
    ("해돋이 로터리", 1830.0, 255.0),
    ("서해온 나들목", -1800.0, -430.0),
    ("동해온 나들목", 1800.0, -430.0),
    ("북해온 나들목", 0.0, -1430.0),
    ("굽은 해안도로", -2060.0, 60.0),
    ("굽은 해안도로", 2060.0, 60.0),
];

/// 꺾임점 `[u, v, 반지름]`. 반지름만큼 둥글게 돈다.
pub type Corner = [f64; 3];

/// 해안 고가도로: 북쪽 대로에서 올라가 동쪽을 지나 해안로로 내려온다.
pub const SKYWAY: [Corner; 6] = [
    [500.0, -480.0, 0.0],
    [840.0, -480.0, 115.0],
    [840.0, 430.0, 115.0],
    [610.0, 430.0, 170.0],
    [390.0, 360.0, 170.0],
    [330.0, 360.0, 0.0],
];
pub const SKYWAY_HALF: f64 = 9.0;
pub const SKYWAY_H: f64 = 9.5;

/// 시청 지하차도: `v = -60` 대로의 가운데 차로가 두 교차로 밑을 지난다.
pub const TUNNEL: [Corner; 2] = [[-452.0, -60.0, 0.0], [-38.0, -60.0, 0.0]];
pub const TUNNEL_HALF: f64 = 8.2;
pub const TUNNEL_D: f64 = 6.4;
/// 지붕이 있는 `u` 구간.
pub const TUNNEL_ROOF: [f64; 2] = [-368.0, -122.0];

/// 시가지 서킷의 중심선 `[u, v, 반지름, 최대 반폭]`. 해안로에서 서쪽으로 출발한다.
pub const STREET: [[f64; 4]; 21] = [
    [-100.0, 360.0, 0.0, 7.2],
    [-660.0, 360.0, 19.0, 7.2],
    [-660.0, 220.0, 19.0, 7.0],
    [-480.0, 220.0, 18.0, 7.0],
    [-480.0, -60.0, 18.0, 6.4],
    [0.0, -60.0, 18.0, 7.2],
    [0.0, -340.0, 18.0, 6.6],
    [172.0, -340.0, 26.0, 5.0],
    [198.0, -344.4, 26.0, 5.0],
    [232.0, -335.6, 26.0, 5.0],
    [258.0, -340.0, 26.0, 5.6],
    [480.0, -340.0, 18.0, 7.0],
    [480.0, -480.0, 18.0, 7.2],
    [840.0, -480.0, 115.0, 7.2],
    [840.0, 430.0, 115.0, 7.2],
    [610.0, 430.0, 170.0, 7.2],
    [390.0, 360.0, 170.0, 7.2],
    [250.0, 360.0, 0.0, 7.2],
    [130.0, 360.0, 0.0, 7.2],
    [60.0, 360.0, 0.0, 7.2],
    [-20.0, 360.0, 0.0, 7.2],
];

/// 서킷이 지나는 거리 조각에 두는 관중석: `[u0, v0, u1, v1]`. 건물을 비운다.
pub const RESERVED: [[f64; 4]; 5] = [
    [-420.0, 300.0, 200.0, 360.0],
    [-720.0, 360.0, -600.0, 470.0],
    [-480.0, 140.0, -420.0, 260.0],
    [440.0, -360.0, 520.0, -300.0],
    [270.0, 380.0, 700.0, 470.0],
];

/// 꺾은선의 모서리를 둥글게 해서 약 `step` m 간격의 점으로 만든다. 값은 `[u, v, 3번째]`.
pub fn round_path(p: &[[f64; 4]], closed: bool, step: f64) -> Vec<[f64; 3]> {
    use crate::jsmath::{atan2, cos, hypot, sin, tan};
    let n = p.len();
    let mut out: Vec<[f64; 3]> = Vec::new();
    let mut push = |q: [f64; 3]| {
        if let Some(l) = out.last().copied() {
            let d = hypot(q[0] - l[0], q[1] - l[1]);
            if d < 1e-6 {
                return;
            }
            let k = (d / step).ceil().max(1.0) as usize;
            for i in 1..k {
                let f = i as f64 / k as f64;
                out.push(std::array::from_fn(|c| l[c] + (q[c] - l[c]) * f));
            }
        }
        out.push(q);
    };
    for i in 0..n {
        let [x, y, r, w] = p[i];
        let end = !closed && (i == 0 || i + 1 == n);
        let (a, b) = (p[(i + n - 1) % n], p[(i + 1) % n]);
        let (la, lb) = (hypot(a[0] - x, a[1] - y), hypot(b[0] - x, b[1] - y));
        let (d0, d1) = (
            [(a[0] - x) / la, (a[1] - y) / la],
            [(b[0] - x) / lb, (b[1] - y) / lb],
        );
        let turn = atan2(d0[0] * d1[1] - d0[1] * d1[0], d0[0] * d1[0] + d0[1] * d1[1]).abs();
        if end || r <= 0.0 || std::f64::consts::PI - turn < 1e-3 {
            push([x, y, w]);
            continue;
        }
        // 모서리에서 접점까지의 거리와 호의 중심
        let t = r / tan(turn * 0.5);
        let h = r / sin(turn * 0.5);
        let (mx, my) = (d0[0] + d1[0], d0[1] + d1[1]);
        let ml = hypot(mx, my);
        let c = [x + mx / ml * h, y + my / ml * h];
        let s = [x + d0[0] * t, y + d0[1] * t];
        let e = [x + d1[0] * t, y + d1[1] * t];
        let a0 = atan2(s[1] - c[1], s[0] - c[0]);
        let mut da = atan2(e[1] - c[1], e[0] - c[0]) - a0;
        let pi = std::f64::consts::PI;
        if da > pi {
            da -= 2.0 * pi;
        }
        if da < -pi {
            da += 2.0 * pi;
        }
        let k = ((da.abs() * r / step).ceil() as usize).max(3);
        for q in 0..=k {
            let a = a0 + da * q as f64 / k as f64;
            push([c[0] + cos(a) * r, c[1] + sin(a) * r, w]);
        }
    }
    if closed {
        let first = out[0];
        let last = out[out.len() - 1];
        let d = hypot(first[0] - last[0], first[1] - last[1]);
        let k = (d / step).ceil() as usize;
        for i in 1..k {
            let f = i as f64 / k as f64;
            out.push(std::array::from_fn(|c| last[c] + (first[c] - last[c]) * f));
        }
    }
    out
}

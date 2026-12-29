//! 층 도로: 땅과 따로 높이를 갖는 고가, 램프, 지하차도, 교외 도로.

use crate::jsmath::hypot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripKind {
    /// 땅 위로 솟은 길. 옆에 난간이 있다.
    Deck,
    /// 땅 아래로 내려간 길. 옹벽과 지붕이 있다.
    Cut,
    /// 땅에 붙은 교외 도로. 벽이 없다.
    Rural,
}

/// 층 도로 하나. 배열 길이는 모두 같다.
#[derive(Debug, Clone)]
pub struct Strip {
    pub name: &'static str,
    pub kind: StripKind,
    pub half: f64,
    /// 점이 늘어선 쪽으로만 달리는 길.
    pub one_way: bool,
    pub p: Vec<[f64; 3]>,
    /// 진행 방향 (x, z).
    pub t: Vec<[f64; 2]>,
    pub slope: Vec<f64>,
    pub s: Vec<f64>,
    /// 왼쪽과 오른쪽 벽이 있는 조각.
    pub wall: [Vec<bool>; 2],
    /// 지붕이 있는 조각 (땅이 그 위로 이어진다).
    pub roof: Vec<bool>,
}

/// 층 도로 위의 자리.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct On {
    pub seg: usize,
    pub f: f64,
    /// 왼쪽이 +.
    pub d: f64,
    pub h: f64,
    pub slope: f64,
    pub t: [f64; 2],
}

impl Strip {
    /// 높이를 채운 점에서 만든다.
    pub fn new(name: &'static str, kind: StripKind, half: f64, p: Vec<[f64; 3]>) -> Strip {
        let n = p.len();
        let (mut t, mut slope, mut s) = (Vec::new(), Vec::new(), vec![0.0]);
        for i in 0..n {
            let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(n - 1)]);
            let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
            let l = hypot(dx, dz);
            t.push([dx / l, dz / l]);
            slope.push((b[1] - a[1]) / l);
            if i > 0 {
                s.push(s[i - 1] + hypot(p[i][0] - p[i - 1][0], p[i][2] - p[i - 1][2]));
            }
        }
        Strip {
            name,
            kind,
            half,
            one_way: false,
            t,
            slope,
            s,
            wall: [
                vec![kind != StripKind::Rural; n],
                vec![kind != StripKind::Rural; n],
            ],
            roof: vec![false; n],
            p,
        }
    }

    pub fn len(&self) -> usize {
        self.p.len()
    }

    pub fn is_empty(&self) -> bool {
        self.p.is_empty()
    }

    /// `(x, z)`가 조각 `k` 위면 그 자리. 폭을 `pad`만큼 넓혀 본다.
    pub fn on(&self, k: usize, x: f64, z: f64, pad: f64) -> Option<On> {
        let (a, b) = (self.p[k], self.p[k + 1]);
        let (ta, tb) = (self.t[k], self.t[k + 1]);
        let t0 = (x - a[0]) * ta[0] + (z - a[2]) * ta[1];
        let t1 = (x - b[0]) * tb[0] + (z - b[2]) * tb[1];
        if t0 < 0.0 || t1 >= 0.0 {
            return None;
        }
        let f = t0 / (t0 - t1);
        let mix = |a: f64, b: f64| a + (b - a) * f;
        let (cx, cz) = (mix(a[0], b[0]), mix(a[2], b[2]));
        let (tx, tz) = (mix(ta[0], tb[0]), mix(ta[1], tb[1]));
        let d = (x - cx) * tz - (z - cz) * tx;
        if d.abs() > self.half + pad {
            return None;
        }
        let l = self.s[k + 1] - self.s[k];
        let (m0, m1) = (self.slope[k] * l, self.slope[k + 1] * l);
        let (f2, f3) = (f * f, f * f * f);
        Some(On {
            seg: k,
            f,
            d,
            h: (2.0 * f3 - 3.0 * f2 + 1.0) * a[1]
                + (f3 - 2.0 * f2 + f) * m0
                + (3.0 * f2 - 2.0 * f3) * b[1]
                + (f3 - f2) * m1,
            slope: ((6.0 * f2 - 6.0 * f) * (a[1] - b[1])
                + (3.0 * f2 - 4.0 * f + 1.0) * m0
                + (3.0 * f2 - 2.0 * f) * m1)
                / l,
            t: [tx, tz],
        })
    }

    /// 점 `i`에서 옆으로 `d`만큼 떨어진 자리.
    pub fn side(&self, i: usize, d: f64) -> [f64; 3] {
        let (p, t) = (self.p[i], self.t[i]);
        [p[0] + t[1] * d, p[1], p[2] - t[0] * d]
    }
}

//! 직접 만든 코스의 조절점을 측량 서킷과 같은 형식의 데이터로 바꾼다
//! (`rawgen.js`): 중심선 4 m 간격, 레이싱 라인, 코너.

use crate::jsmath::{self, hypot};
use crate::track_data::RawTrack;

/// [`build_raw`]의 설정.
#[derive(Debug, Clone, Copy)]
pub struct RawOpts<'a> {
    pub id: &'a str,
    /// 기본 반폭. 원본은 조절점에 반폭이 없을 때만 쓰며, 여기서는 항상 있다.
    pub w: f64,
    /// 중심선 평활 횟수 (원본 기본 6).
    pub sm: usize,
    /// 높이 평활 횟수 (원본 기본 14).
    pub sz: usize,
    /// 코너로 볼 곡률. `None`이면 1/95.
    pub corner: Option<f64>,
    /// 출발선 위치.
    pub start: Option<[f64; 2]>,
}

fn cr(a: f64, b: f64, c: f64, d: f64, t: f64) -> f64 {
    0.5 * (2.0 * b
        + (c - a) * t
        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
        + (3.0 * b - a - 3.0 * c + d) * t * t * t)
}

fn smooth3(a: &mut [f64], k: usize) {
    let n = a.len();
    for _ in 0..k {
        let b = a.to_vec();
        for i in 0..n {
            a[i] = b[i] * 0.5 + (b[(i + 1) % n] + b[(i + n - 1) % n]) * 0.25;
        }
    }
}

/// 닫힌 조절점 `[x, y, 높이, 반폭]`에서 원본 트랙 데이터를 만든다.
pub fn build_raw(p: &[[f64; 4]], o: RawOpts<'_>) -> RawTrack {
    let m = p.len();
    let mut dense: Vec<[f64; 4]> = Vec::new();
    for i in 0..m {
        let (a, b, c, d) = (p[(i + m - 1) % m], p[i], p[(i + 1) % m], p[(i + 2) % m]);
        let q = jsmath::max(6.0, (hypot(c[0] - b[0], c[1] - b[1]) / 0.8).ceil()) as usize;
        for k in 0..q {
            let t = k as f64 / q as f64;
            dense.push(std::array::from_fn(|j| cr(a[j], b[j], c[j], d[j], t)));
        }
    }
    let len = dense.len();
    let mut s = vec![0.0];
    for i in 0..len {
        let (a, b) = (dense[i], dense[(i + 1) % len]);
        s.push(s[i] + hypot(b[0] - a[0], b[1] - a[1]));
    }
    let l0 = s[len];
    let n = jsmath::round(l0 / 4.0) as usize;
    let mut cols: [Vec<f64>; 4] = Default::default();
    let mut k = 0;
    for i in 0..n {
        let at = i as f64 / n as f64 * l0;
        while s[k + 1] < at {
            k += 1;
        }
        let f = (at - s[k]) / (s[k + 1] - s[k]);
        let (a, b) = (dense[k], dense[(k + 1) % len]);
        for (j, col) in cols.iter_mut().enumerate() {
            col.push(a[j] + (b[j] - a[j]) * f);
        }
    }
    if let Some(start) = o.start {
        let (mut best, mut m2) = (0, 1e18);
        for i in 0..n {
            let (dx, dy) = (cols[0][i] - start[0], cols[1][i] - start[1]);
            let q = dx * dx + dy * dy;
            if q < m2 {
                m2 = q;
                best = i;
            }
        }
        for col in &mut cols {
            col.rotate_left(best);
        }
    }
    let [mut x, mut y, mut z, mut w] = cols;
    smooth3(&mut x, o.sm);
    smooth3(&mut y, o.sm);
    smooth3(&mut z, o.sz);
    smooth3(&mut w, 6);
    let mut total = 0.0;
    for i in 0..n {
        total += hypot(x[(i + 1) % n] - x[i], y[(i + 1) % n] - y[i]);
    }
    // 왼쪽 법선
    let (mut nx, mut ny) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let (a, b) = ((i + n - 1) % n, (i + 1) % n);
        let (dx, dy) = (x[b] - x[a], y[b] - y[a]);
        let l = hypot(dx, dy);
        nx.push(-dy / l);
        ny.push(dx / l);
    }
    // 라인: 꺾임이 가장 작은 길
    let mut d = vec![0.0_f64; n];
    for (h, rounds) in [(14, 60), (9, 60), (6, 80), (4, 80), (3, 60), (2, 40)] {
        for r in 0..rounds {
            for j in 0..n {
                let i = if r % 2 != 0 { n - 1 - j } else { j };
                let (a, b) = ((i + n - h) % n, (i + h) % n);
                let (a2, b2) = ((i + n - 2 * h) % n, (i + 2 * h) % n);
                let px = |i: usize| x[i] + nx[i] * d[i];
                let py = |i: usize| y[i] + ny[i] * d[i];
                let mx = (4.0 * (px(a) + px(b)) - px(a2) - px(b2)) / 6.0 - x[i];
                let my = (4.0 * (py(a) + py(b)) - py(a2) - py(b2)) / 6.0 - y[i];
                let q = d[i] + (mx * nx[i] + my * ny[i] - d[i]) * 0.5;
                let limit = w[i] - 1.5;
                d[i] = jsmath::max(-limit, jsmath::min(limit, q));
            }
        }
    }
    smooth3(&mut d, 3);
    let mut kk: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = ((i + n - 1) % n, (i + 1) % n);
            let (ax, ay) = (x[i] - x[a], y[i] - y[a]);
            let (bx, by) = (x[b] - x[i], y[b] - y[i]);
            (2.0 * (ax * by - ay * bx) / (hypot(ax, ay) * hypot(bx, by) * hypot(ax + bx, ay + by)))
                .abs()
        })
        .collect();
    smooth3(&mut kk, 4);
    let th = o.corner.unwrap_or(1.0 / 95.0);
    let mut corners: Vec<f64> = Vec::new();
    for i in 0..n {
        if kk[i] > th && kk[i] >= kk[(i + 1) % n] && kk[i] > kk[(i + n - 1) % n] {
            let at = i as f64 / n as f64 * total;
            match corners.last_mut() {
                Some(last) if at - *last < 34.0 => {
                    if kk[i] > kk[jsmath::round(*last / total * n as f64) as usize % n] {
                        *last = jsmath::round(at);
                    }
                }
                _ => corners.push(jsmath::round(at)),
            }
        }
    }
    let delta = |a: &[f64]| {
        let mut prev = 0;
        a.iter()
            .map(|&v| {
                let q = jsmath::round(v * 50.0) as i32;
                let r = q - prev;
                prev = q;
                r
            })
            .collect::<Vec<i32>>()
    };
    let width: Vec<i32> = w.iter().map(|&v| jsmath::round(v * 10.0) as i32).collect();
    RawTrack {
        id: o.id.to_string(),
        length: jsmath::round(total),
        n,
        pole: 0.0,
        pole_note: None,
        x: delta(&x),
        y: delta(&y),
        z: delta(&z),
        line: delta(&d),
        wr: width.clone(),
        wl: width,
        cnum: (1..=corners.len()).map(|i| i.to_string()).collect(),
        corners,
        off: None,
    }
}

/// 조절점 근처의 s (m) (`sNear`). 원본처럼 차분을 하나씩 나눈 뒤 더한다.
pub fn s_near(raw: &RawTrack, x: f64, y: f64) -> f64 {
    let (mut px, mut py, mut best, mut m) = (0.0, 0.0, 0, 1e18);
    for i in 0..raw.n {
        px += f64::from(raw.x[i]) / 50.0;
        py += f64::from(raw.y[i]) / 50.0;
        let q = (px - x) * (px - x) + (py - y) * (py - y);
        if q < m {
            m = q;
            best = i;
        }
    }
    best as f64 / raw.n as f64 * raw.length
}

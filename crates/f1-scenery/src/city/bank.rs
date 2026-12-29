//! 은행 안: 창구, 대기 줄, 둥근 금고 문과 그 안의 돈.

use f1_core::city::venue::{Venue, VAULT_HALF, VAULT_WALL};
use f1_core::jsmath::{cos, sin};

use super::venues::{plant, Shell};
use crate::builder::*;

/// 금고 입구의 가운데 높이와 반지름.
const EYE: f64 = 1.55;
const R: f64 = 1.5;

const STEEL: &str = "#8d979e";
const DARK: &str = "#3c444a";
const BRASS: &str = "#c9a45c";
const WOOD: &str = "#6b4a30";

/// 세워 둔 원판의 자리: 가운데, 가로 방향, 앞 방향.
struct Wheel {
    c: [f64; 3],
    d: [f64; 2],
    n: [f64; 2],
}

impl Wheel {
    /// 가로 `u`, 세로 `y`, 앞으로 `w`.
    fn at(&self, u: f64, y: f64, w: f64) -> [f64; 3] {
        [
            self.c[0] + self.d[0] * u + self.n[0] * w,
            self.c[1] + y,
            self.c[2] + self.d[1] * u + self.n[1] * w,
        ]
    }

    /// 반지름 `r0`에서 `r1`까지, 앞뒤 `w`의 고리. 양쪽 면이 다 있다.
    fn ring(&self, o: &mut Shell, r: [f64; 2], w: [f64; 2], c: [f32; 3]) {
        const N: usize = 36;
        let p = |i: usize, r: f64, w: f64| {
            let a = i as f64 / N as f64 * std::f64::consts::TAU;
            self.at(cos(a) * r, sin(a) * r, w)
        };
        for i in 0..N {
            let j = i + 1;
            let sides = [
                [
                    p(i, r[0], w[1]),
                    p(i, r[1], w[1]),
                    p(j, r[1], w[1]),
                    p(j, r[0], w[1]),
                ],
                [
                    p(j, r[0], w[0]),
                    p(j, r[1], w[0]),
                    p(i, r[1], w[0]),
                    p(i, r[0], w[0]),
                ],
                [
                    p(i, r[1], w[0]),
                    p(j, r[1], w[0]),
                    p(j, r[1], w[1]),
                    p(i, r[1], w[1]),
                ],
            ];
            for q in sides {
                o.face(q, c);
                o.face([q[3], q[2], q[1], q[0]], c);
            }
        }
    }

    /// 가운데에서 뻗은 막대.
    fn spoke(&self, o: &mut Shell, a: f64, r: [f64; 2], half: f64, w: f64, c: [f32; 3]) {
        let (s, k) = (sin(a), cos(a));
        let p = |r: f64, t: f64| self.at(k * r - s * t, s * r + k * t, w);
        let q = [p(r[0], -half), p(r[1], -half), p(r[1], half), p(r[0], half)];
        o.face(q, c);
        o.face([q[3], q[2], q[1], q[0]], c);
    }
}

/// `room`은 가구, `glow`는 등, `glass`는 창구 유리.
pub(super) fn inside(room: &mut Shell, glow: &mut Shell, glass: &mut Shell, v: &Venue) {
    counters(room, glow, glass, v);
    hall(room, glow, v);
    vault(room, glow, v);
}

fn counters(room: &mut Shell, glow: &mut Shell, glass: &mut Shell, v: &Venue) {
    let hx = v.half[0];
    for side in [-1.0, 1.0] {
        let (mid, half) = (side * (hx + 3.0) * 0.5, (hx - 3.0) * 0.5);
        room.cube([mid, -3.0], [half, 0.36], [0.0, 1.04], hex(WOOD));
        room.cube(
            [mid, -2.98],
            [half + 0.04, 0.46],
            [1.04, 1.1],
            hex("#e9e4da"),
        );
        room.cube([mid, -2.62], [half, 0.02], [0.12, 0.2], hex(BRASS));
        room.cube([mid, -3.0], [half, 0.09], [2.42, 2.78], hex("#0d3b66"));
        glow.cube([mid, -2.9], [half, 0.03], [2.4, 2.44], [1.0; 3]);
        for k in 0..=4 {
            let x = side * (3.0 + (hx - 3.0) * f64::from(k) / 4.0);
            room.cube([x, -3.0], [0.05, 0.12], [1.1, 2.42], hex(STEEL));
            if k == 4 {
                continue;
            }
            // 유리 밑으로 돈이 드나드는 틈이 있다
            let mid = x + side * (hx - 3.0) / 8.0;
            let w = (hx - 3.0) / 8.0 - 0.06;
            let pane = [
                [mid - w, 1.3, -3.0],
                [mid + w, 1.3, -3.0],
                [mid + w, 2.42, -3.0],
                [mid - w, 2.42, -3.0],
            ];
            glass.face(pane, [1.0; 3]);
            glow.cube([mid, -2.9], [0.32, 0.03], [2.5, 2.7], [0.55, 0.8, 1.0]);
            // 화면과 자판
            let x = mid + 0.55;
            room.cube([x, -3.32], [0.05, 0.05], [1.1, 1.24], hex(DARK));
            room.cube([x, -3.32], [0.29, 0.03], [1.22, 1.6], hex("#15181b"));
            glow.cube([x, -3.36], [0.26, 0.012], [1.25, 1.57], [0.16, 0.36, 0.6]);
            room.cube([x, -3.62], [0.22, 0.08], [1.04, 1.07], hex("#22262a"));
            room.cube([mid, -3.56], [0.85, 0.32], [0.98, 1.04], hex("#d8d2c6"));
            // 의자
            room.cube([mid, -4.75], [0.26, 0.26], [0.42, 0.5], hex("#23364f"));
            room.cube([mid, -5.0], [0.24, 0.04], [0.5, 1.05], hex("#23364f"));
            room.cube([mid, -4.75], [0.04, 0.04], [0.0, 0.42], hex(DARK));
        }
    }
}

fn hall(room: &mut Shell, glow: &mut Shell, v: &Venue) {
    let [hx, hz] = v.half;
    // 문에서 금고까지의 깔개
    room.cube([0.0, 3.6], [1.7, 9.6], [0.0, 0.022], hex("#17406b"));
    for x in [-1.62, 1.62] {
        room.cube([x, 3.6], [0.05, 9.6], [0.0, 0.026], hex(BRASS));
    }
    // 대기 줄
    for side in [-1.0, 1.0] {
        for z in [0.9, 2.4] {
            for k in 0..3 {
                let x = side * (7.0 + 1.7 * f64::from(k));
                room.cube([x, z], [0.17, 0.17], [0.0, 0.04], hex(BRASS));
                room.cube([x, z], [0.035, 0.035], [0.04, 0.98], hex(BRASS));
                if k < 2 {
                    room.cube(
                        [x + side * 0.85, z],
                        [0.82, 0.012],
                        [0.82, 0.92],
                        hex("#8a1c28"),
                    );
                }
            }
        }
        // 기둥
        let x = side * 8.0;
        room.cube([x, 5.0], [0.35, 0.35], [0.0, v.h], hex("#efe7d6"));
        room.cube([x, 5.0], [0.42, 0.42], [0.0, 0.3], hex("#8a7a62"));
        room.cube([x, 5.0], [0.42, 0.42], [v.h - 0.4, v.h - 0.1], hex(BRASS));
        // 걸상
        let x = side * (hx - 1.1);
        room.cube([x, 6.5], [0.45, 2.2], [0.12, 0.46], hex("#2f5574"));
        room.cube(
            [x + side * 0.5, 6.5],
            [0.09, 2.2],
            [0.12, 0.98],
            hex("#2f5574"),
        );
        for z in [3.4, 9.6] {
            plant(room, [x, z]);
        }
        plant(room, [side * 3.4, hz - 1.2]);
        // 벽의 나무 띠와 그 위의 조명
        let x = side * (hx - 0.06);
        room.cube([x, 5.0], [0.05, 8.0], [0.0, 1.2], hex(WOOD));
        room.cube([x, 5.0], [0.07, 8.0], [1.2, 1.27], hex(BRASS));
        for k in 0..3 {
            let z = 1.0 + 4.4 * f64::from(k);
            glow.cube([x, z], [0.1, 0.12], [2.5, 3.3], [1.0; 3]);
        }
    }
    // 현금 인출기
    for k in 0..3 {
        let x = 4.9 + 1.3 * f64::from(k);
        let z = hz - 0.55;
        room.cube([x, z], [0.42, 0.3], [0.0, 1.75], hex("#0d3b66"));
        room.cube([x, z - 0.31], [0.34, 0.02], [0.75, 0.95], hex(STEEL));
        glow.cube([x, z - 0.32], [0.26, 0.012], [1.1, 1.45], [0.25, 0.62, 0.8]);
    }
    // 매단 등
    for x in [-4.6, 4.6] {
        for z in [-0.6, 6.8] {
            room.cube([x, z], [0.01, 0.01], [4.6, v.h], hex(DARK));
            room.cube([x, z], [1.5, 0.14], [4.6, 4.68], hex(BRASS));
            glow.cube([x, z], [1.45, 0.11], [4.52, 4.6], [1.0; 3]);
        }
    }
}

fn vault(room: &mut Shell, glow: &mut Shell, v: &Venue) {
    let ([hx, hz], h) = (v.half, v.h);
    let pale = hex("#d9cdb6");
    let (z0, z1) = (VAULT_WALL - 0.3, VAULT_WALL + 0.1);
    // 둥근 구멍이 난 벽
    for side in [-1.0, 1.0] {
        let (a, b) = (1.95, hx - 0.02);
        room.cube(
            [side * (a + b) * 0.5, (z0 + z1) * 0.5],
            [(b - a) * 0.5, (z1 - z0) * 0.5],
            [0.0, h],
            pale,
        );
    }
    const N: usize = 26;
    let steel = hex("#6f7a82");
    for i in 0..N {
        let x = |i: usize| -1.95 + 3.9 * i as f64 / N as f64;
        let (a, b) = (x(i), x(i + 1));
        let mid = (a + b) * 0.5;
        let open = R * R - mid * mid;
        let (y0, y1) = if open > 0.0 {
            let k = open.sqrt();
            (if mid.abs() < 0.95 { 0.0 } else { EYE - k }, EYE + k)
        } else {
            (EYE, EYE)
        };
        for (z, flip) in [(z1, false), (z0, true)] {
            for (lo, hi) in [(0.0, y0), (y1, h)] {
                if hi - lo < 1e-3 {
                    continue;
                }
                let c = if hi > 3.4 && lo > 3.4 { pale } else { steel };
                let q = [[a, lo, z], [b, lo, z], [b, hi, z], [a, hi, z]];
                room.face(if flip { [q[1], q[0], q[3], q[2]] } else { q }, c);
            }
        }
    }
    let frame = Wheel {
        c: [0.0, EYE, z1],
        d: [1.0, 0.0],
        n: [0.0, 1.0],
    };
    frame.ring(room, [R, R + 0.34], [0.0, 0.14], hex(STEEL));
    frame.ring(room, [R - 0.02, R], [z0 - z1, 0.14], hex(DARK));
    room.cube([0.0, VAULT_WALL], [0.95, 0.5], [0.0, 0.03], hex(DARK));
    // 활짝 열린 문
    let (d, n) = ([-0.75, 0.6614], [0.6614, 0.75]);
    let door = Wheel {
        c: [-1.9 + d[0] * R, EYE + 0.02, z1 + 0.25 + d[1] * R],
        d,
        n,
    };
    door.ring(room, [0.0, R], [0.0, 0.2], hex(STEEL));
    door.ring(room, [0.0, R - 0.16], [-0.16, 0.36], hex("#aab3b9"));
    door.ring(room, [R - 0.36, R - 0.24], [0.36, 0.4], hex(BRASS));
    door.ring(room, [0.0, 0.2], [0.36, 0.56], hex(DARK));
    door.ring(room, [0.5, 0.58], [0.5, 0.58], hex(BRASS));
    for k in 0..12 {
        let a = f64::from(k) / 12.0 * std::f64::consts::TAU;
        door.spoke(room, a, [R - 0.62, R + 0.1], 0.05, 0.41, hex(DARK));
        if k % 4 == 1 {
            door.spoke(room, a, [0.1, 0.55], 0.035, 0.55, hex(BRASS));
        }
    }
    // 안쪽 방
    let w = VAULT_HALF;
    let back = -hz + 0.05;
    let deep = (z0 + back) * 0.5;
    let long = (z0 - back) * 0.5;
    let metal = hex("#7d868c");
    for side in [-1.0, 1.0] {
        room.cube([side * (w + 0.1), deep], [0.1, long], [0.0, h], metal);
        // 대여 금고
        for i in 0..9 {
            for j in 0..7 {
                let z = back + 0.4 + (2.0 * long - 0.6) * (f64::from(i) + 0.5) / 9.0;
                let y = 0.25 + 0.42 * f64::from(j);
                let at = [side * (w - 0.02), z];
                let c = if (i * 5 + j * 3) % 7 == 0 {
                    BRASS
                } else {
                    STEEL
                };
                room.cube(at, [0.03, 0.25], [y, y + 0.36], hex(c));
                room.cube(
                    [at[0] - side * 0.04, z],
                    [0.02, 0.03],
                    [y + 0.14, y + 0.22],
                    hex(DARK),
                );
            }
        }
    }
    room.cube([0.0, back], [w, 0.04], [0.0, h], metal);
    room.face(
        [[-w, 3.5, back], [w, 3.5, back], [w, 3.5, z0], [-w, 3.5, z0]],
        hex("#c9ced1"),
    );
    for x in [-2.0, 2.0] {
        glow.cube([x, deep], [0.12, long * 0.8], [3.4, 3.49], [1.0; 3]);
    }
    room.cube([0.0, deep], [w, long], [0.0, 0.02], hex("#5a6268"));
    // 돈 선반과 가운데 탁자
    for y in [0.7, 1.35, 2.0] {
        room.cube([0.0, back + 0.34], [w - 0.3, 0.3], [y - 0.05, y], hex(DARK));
        for k in 0..15 {
            let x = -3.35 + 0.48 * f64::from(k);
            cash(
                room,
                [x, back + 0.36],
                y,
                1 + (k * 7 + (y * 9.0) as i32) % 4,
            );
        }
    }
    room.cube([0.0, -12.45], [1.3, 0.4], [0.7, 0.76], hex(STEEL));
    for x in [-1.2, 1.2] {
        for z in [-12.75, -12.15] {
            room.cube([x, z], [0.04, 0.04], [0.0, 0.7], hex(DARK));
        }
    }
    for k in 0..5 {
        for z in [-12.63, -12.3] {
            cash(room, [-1.0 + 0.42 * f64::from(k), z], 0.76, 2 + (k * 5) % 3);
        }
    }
    // 금괴
    for (side, rows) in [(-1.0, 4), (1.0, 5)] {
        room.cube(
            [side * 2.9, -11.4],
            [0.55, 0.75],
            [0.0, 0.14],
            hex("#8a623c"),
        );
        for j in 0..rows {
            let n = rows - j;
            for i in 0..n {
                let z = -11.4 + 0.24 * (f64::from(i) - f64::from(n - 1) * 0.5);
                let y = 0.14 + 0.13 * f64::from(j);
                room.cube([side * 2.9, z], [0.42, 0.1], [y, y + 0.12], hex("#e0a92e"));
            }
        }
    }
}

/// 띠로 묶은 지폐 더미.
fn cash(o: &mut Shell, at: [f64; 2], y: f64, high: i32) {
    for j in 0..high {
        let y = y + 0.105 * f64::from(j);
        let c = if (j + (at[0] * 3.0) as i32) % 3 == 0 {
            "#c9a04a"
        } else {
            "#4f8a5b"
        };
        o.cube(at, [0.17, 0.12], [y, y + 0.1], hex(c));
        o.cube(at, [0.04, 0.124], [y, y + 0.102], hex("#f1ede2"));
    }
}

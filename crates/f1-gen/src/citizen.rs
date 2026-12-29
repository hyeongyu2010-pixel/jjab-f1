//! People of the city: one light mesh that a shader dresses and walks.

use std::f32::consts::TAU;

/// A mesh for f1-render: positions, normals, `(limb, zone, side)` and
/// triangles. Feet at y = 0, 1.75 m tall, forward -Z.
#[derive(Default)]
pub struct Citizen {
    pub position: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
    pub part: Vec<[f32; 4]>,
    pub index: Vec<u32>,
}

/// Limbs of `shaders/citizen.wgsl`.
const BODY: f32 = 0.0;
const LEG: f32 = 1.0;
const ARM: f32 = 2.0;
const HEAD: f32 = 3.0;

/// Zones of the shader.
const TOP: f32 = 0.0;
const TROUSERS: f32 = 1.0;
const SKIN: f32 = 2.0;
const HAIR: f32 = 3.0;
const SHOES: f32 = 4.0;
const LONG_HAIR: f32 = 5.0;
const SKIRT: f32 = 6.0;
const BAG: f32 = 7.0;
const PHONE: f32 = 8.0;

impl Citizen {
    /// Stacked ellipses `[y, x, z, radius x, radius z]`, capped at both ends.
    fn stack(&mut self, rings: &[[f32; 5]], n: usize, limb: f32, zone: f32, side: f32) {
        let base = self.position.len() as u32;
        let part = [limb, zone, side, 0.0];
        for (k, r) in rings.iter().enumerate() {
            let a = rings[k.saturating_sub(1)];
            let b = rings[(k + 1).min(rings.len() - 1)];
            let rise = (b[0] - a[0]).abs().max(1e-4);
            let grow = ((b[3] - a[3]) + (b[4] - a[4])) * 0.5 * (b[0] - a[0]).signum();
            for i in 0..n {
                let (s, c) = (i as f32 / n as f32 * TAU).sin_cos();
                self.position.push([r[1] + s * r[3], r[0], r[2] + c * r[4]]);
                let (nx, nz) = (s / r[3].max(0.01), c / r[4].max(0.01));
                let l = nx.hypot(nz);
                let ny = -grow / rise;
                let m = (1.0 + ny * ny).sqrt();
                self.normal.push([nx / l / m, ny / m, nz / l / m]);
                self.part.push(part);
            }
        }
        let n = n as u32;
        for k in 0..rings.len() as u32 - 1 {
            for i in 0..n {
                let j = (i + 1) % n;
                let (a, b) = (base + k * n, base + (k + 1) * n);
                self.index
                    .extend([a + i, a + j, b + i, b + i, a + j, b + j]);
            }
        }
        for (k, up) in [(0, false), (rings.len() - 1, true)] {
            let r = rings[k];
            let c = self.position.len() as u32;
            self.position.push([r[1], r[0], r[2]]);
            self.normal.push([0.0, if up { 1.0 } else { -1.0 }, 0.0]);
            self.part.push(part);
            let a = base + k as u32 * n;
            for i in 0..n {
                let j = (i + 1) % n;
                if up {
                    self.index.extend([a + i, a + j, c]);
                } else {
                    self.index.extend([a + j, a + i, c]);
                }
            }
        }
    }

    /// `n` sides around the body; `fine` adds the small parts.
    pub fn new(n: usize, fine: bool) -> Citizen {
        let mut g = Citizen::default();
        g.stack(
            &[
                [0.86, 0.0, 0.0, 0.155, 0.11],
                [0.96, 0.0, 0.0, 0.165, 0.118],
                [1.1, 0.0, 0.0, 0.145, 0.102],
                [1.28, 0.0, -0.006, 0.172, 0.118],
                [1.4, 0.0, 0.004, 0.178, 0.105],
                [1.455, 0.0, 0.01, 0.12, 0.078],
                [1.49, 0.0, 0.01, 0.062, 0.058],
            ],
            n + n / 3,
            BODY,
            TOP,
            0.0,
        );
        for s in [-1.0f32, 1.0] {
            g.stack(
                &[
                    [0.94, s * 0.085, 0.0, 0.088, 0.1],
                    [0.72, s * 0.092, 0.0, 0.08, 0.086],
                    [0.5, s * 0.096, -0.004, 0.058, 0.064],
                    [0.32, s * 0.098, 0.008, 0.055, 0.062],
                    [0.08, s * 0.1, 0.012, 0.044, 0.05],
                ],
                n,
                LEG,
                TROUSERS,
                s,
            );
            g.stack(
                &[
                    [0.0, s * 0.102, -0.045, 0.045, 0.125],
                    [0.04, s * 0.102, -0.045, 0.05, 0.132],
                    [0.085, s * 0.102, -0.005, 0.044, 0.075],
                    [0.115, s * 0.101, 0.012, 0.04, 0.046],
                ],
                n,
                LEG,
                SHOES,
                s,
            );
            g.stack(
                &[
                    [1.43, s * 0.19, 0.005, 0.05, 0.056],
                    [1.38, s * 0.205, 0.005, 0.056, 0.06],
                    [1.16, s * 0.225, 0.01, 0.043, 0.046],
                    [0.93, s * 0.24, 0.002, 0.034, 0.038],
                ],
                n,
                ARM,
                TOP,
                s,
            );
            g.stack(
                &[
                    [0.95, s * 0.241, 0.0, 0.026, 0.03],
                    [0.88, s * 0.244, -0.006, 0.024, 0.042],
                    [0.79, s * 0.244, -0.01, 0.016, 0.032],
                ],
                n.min(8),
                ARM,
                SKIN,
                s,
            );
        }
        g.stack(
            &[
                [1.46, 0.0, 0.012, 0.05, 0.052],
                [1.54, 0.0, 0.005, 0.047, 0.05],
                [1.57, 0.0, -0.022, 0.05, 0.066],
                [1.62, 0.0, -0.014, 0.07, 0.09],
                [1.69, 0.0, -0.006, 0.077, 0.096],
                [1.745, 0.0, 0.0, 0.062, 0.078],
                [1.775, 0.0, 0.0, 0.026, 0.034],
            ],
            n,
            HEAD,
            SKIN,
            0.0,
        );
        // hair sits back so that the face stays free
        g.stack(
            &[
                [1.6, 0.0, 0.05, 0.062, 0.05],
                [1.66, 0.0, 0.034, 0.082, 0.078],
                [1.705, 0.0, 0.012, 0.086, 0.102],
                [1.755, 0.0, 0.004, 0.072, 0.09],
                [1.8, 0.0, 0.006, 0.03, 0.04],
            ],
            n,
            HEAD,
            HAIR,
            0.0,
        );
        g.stack(
            &[
                [1.36, 0.0, 0.085, 0.075, 0.026],
                [1.5, 0.0, 0.07, 0.086, 0.045],
                [1.66, 0.0, 0.045, 0.086, 0.07],
            ],
            n.min(8),
            HEAD,
            LONG_HAIR,
            0.0,
        );
        g.stack(
            &[
                [0.52, 0.0, 0.0, 0.2, 0.17],
                [0.8, 0.0, 0.0, 0.178, 0.14],
                [1.0, 0.0, 0.0, 0.162, 0.116],
            ],
            n + n / 3,
            BODY,
            SKIRT,
            0.0,
        );
        if fine {
            g.stack(
                &[
                    [1.02, 0.0, 0.165, 0.12, 0.055],
                    [1.06, 0.0, 0.175, 0.135, 0.07],
                    [1.34, 0.0, 0.17, 0.13, 0.066],
                    [1.41, 0.0, 0.15, 0.09, 0.04],
                ],
                n,
                BODY,
                BAG,
                0.0,
            );
            g.stack(
                &[
                    [0.76, 0.244, -0.035, 0.034, 0.007],
                    [0.9, 0.244, -0.035, 0.034, 0.007],
                ],
                4,
                ARM,
                PHONE,
                1.0,
            );
        }
        g
    }
}

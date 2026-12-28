//! The part of `ai.js` `lapSim` that the scenery uses: the speed profile of
//! the default F1 car on soft tyres with the default grip preset. It darkens
//! the racing rubber and places the braking boards. Stored as `f32`, like the
//! original.

use f1_core::jsmath::{self, clamp, pow};
use f1_core::track::Track;

const G: f64 = 9.81;
const RHO: f64 = 1.2;
const MUX: f64 = 2.04;
const MUY: f64 = 2.03;
// `SPEC` of physics.js.
const ICE: f64 = 400.0;
const MGU: f64 = 350.0;
const MASS: f64 = 778.0;
const CLA: f64 = 4.5;
const CDA: f64 = 1.3;
const ACTIVE_AERO: f64 = 1.0;
/// `GRIPS.high`.
const LAT: f64 = 1.32;
const BRK: f64 = 1.25;
const SURF_MU: [f64; 8] = [1.0, 0.96, 0.5, 0.56, 0.95, 0.76, 0.52, 0.56];

fn mu_load(fz: f64) -> f64 {
    jsmath::max(0.62, 1.0 - 0.072 * (fz - 3200.0) / 3200.0)
}

fn mgu_limit(kmh: f64) -> f64 {
    let v = if kmh < 340.0 {
        1800.0 - 5.0 * kmh
    } else {
        6900.0 - 20.0 * kmh
    };
    clamp(v, 0.0, 350.0) / 350.0
}

/// Straight mode (active aero open) zones (`zones`).
fn zones(t: &Track) -> Vec<f32> {
    let n = t.n;
    let mut z = vec![0f32; n];
    let ok = |i: usize| f64::from(t.lk[i % n]).abs() < 1.0 / 900.0;
    let mut i = 0;
    while i < n && ok(i) {
        i += 1;
    }
    let st = i;
    let mut c = 0;
    while c < n {
        let a = (st + c) % n;
        if !ok(a) {
            c += 1;
            continue;
        }
        let mut l = 0;
        while c + l < n && ok(a + l) {
            l += 1;
        }
        if l as f64 * t.ds > 330.0 {
            let from = jsmath::round(25.0 / t.ds) as i64;
            let to = l as i64 - jsmath::round(20.0 / t.ds) as i64;
            for q in from..to {
                z[(a + q as usize) % n] = 1.0;
            }
        }
        c += l;
    }
    z
}

/// Speed limit along the racing line in m/s.
pub fn speed_profile(t: &Track) -> Vec<f32> {
    let n = t.n;
    let mu0 = 0.955;
    let vmax = 125.0;
    let my = MUY * LAT;
    let bk_k = BRK;
    // Off-road surface grip; the default car has no off-road tyres.
    let rm: Option<Vec<f32>> =
        t.rs.as_ref()
            .map(|rs| rs.iter().map(|&s| SURF_MU[s as usize] as f32).collect());
    let rm = |i: usize| rm.as_ref().map_or(1.0, |m| f64::from(m[i]));
    let kv = if t.dirt != 0.0 { 0.4 } else { 1.0 };
    let ml = |nn: f64| mu_load(nn / 4.0);
    let straight = zones(t);
    let f = |a: &[f32], i: usize| f64::from(a[i]);

    let cap = |i: usize| {
        let lk = f(&t.lk, i);
        let k = lk.abs();
        let bank = -jsmath::sign(lk) * f(&t.bank, i);
        let ok = |u: f64| {
            let q = 0.5 * RHO * u * u;
            let nf = jsmath::max(
                0.0,
                MASS * (G + u * u * f(&t.lkv, i) * kv + u * u * k * bank)
                    + jsmath::min(1e12, q * CLA * (1.0 - 0.5 * ACTIVE_AERO * f(&straight, i))),
            );
            MASS * (u * u * k - G * bank) <= nf * mu0 * rm(i) * my * ml(nf)
        };
        let (mut lo, mut hi) = (8.0, vmax);
        if ok(hi) {
            return hi;
        }
        for _ in 0..18 {
            let c = (lo + hi) / 2.0;
            if ok(c) {
                lo = c;
            } else {
                hi = c;
            }
        }
        lo
    };
    let mut vm = vec![0f32; n];
    let mut im = 0;
    for i in 0..n {
        vm[i] = cap(i) as f32;
        if let Some(vcap) = &t.vcap {
            vm[i] = jsmath::min(f64::from(vm[i]), f(vcap, i) * 0.8) as f32;
        }
        if vm[i] < vm[im] {
            im = i;
        }
    }
    let env = |i: usize, u: f64| {
        let q = 0.5 * RHO * u * u;
        let k = f(&t.lk, i).abs();
        let nf = jsmath::max(
            500.0,
            MASS * (G + u * u * f(&t.lkv, i) * kv)
                + jsmath::min(1e12, q * CLA * (1.0 - 0.5 * ACTIVE_AERO * f(&straight, i))),
        );
        let mu = mu0 * rm(i) * ml(nf);
        let ay = MASS * u * u * k / (nf * mu * my);
        (
            nf * mu * MUX,
            jsmath::max(0.0, 1.0 - jsmath::min(1.0, ay * ay)).sqrt(),
            q,
        )
    };
    let mut v = vm;
    let e = 1.0;
    let split = clamp(MGU / 350.0, 0.3, 3.0);
    for _ in 0..2 {
        for j in 0..n {
            let i = (im + j) % n;
            let b = (i + 1) % n;
            let u = f(&v, i);
            let (force, el, q) = env(i, u);
            let kmh = u * 3.6;
            let dep = mgu_limit(kmh)
                * clamp(
                    1.05 - jsmath::max(0.0, kmh - 175.0) / 215.0 * split,
                    0.12,
                    e,
                );
            let p = (ICE * 0.955 + MGU * dep) * 1000.0;
            let rear = 0.56 + 0.1 * el;
            let a = (jsmath::min(p / jsmath::max(u, 9.0), force * rear * el * 0.97)
                - q * CDA * (1.0 - 0.37 * ACTIVE_AERO * f(&straight, i)))
                / MASS
                - G * f(&t.slope, i)
                - 0.13;
            let nv = jsmath::max(36.0, u * u + 2.0 * a * f(&t.lds, i)).sqrt();
            if nv < f(&v, b) {
                v[b] = nv as f32;
            }
        }
    }
    for _ in 0..2 {
        for j in 0..n {
            let i = (im + n * 2 - j) % n;
            let a0 = (i + n - 1) % n;
            let u = f(&v, i);
            let (force, el, q) = env(i, u);
            let lim = 30500.0 * clamp(0.62 + q * CLA / (MASS * G) * 0.44, 0.62, 1.3);
            let a = (jsmath::min(force * 0.86, lim) * bk_k * el * (0.8 + 0.2 * el) + q * CDA)
                / MASS
                + G * f(&t.slope, i);
            let nv = (pow(u, 2.0) + 2.0 * jsmath::max(2.0, a) * f(&t.lds, a0)).sqrt();
            if nv < f(&v, a0) {
                v[a0] = nv as f32;
            }
        }
    }
    v
}

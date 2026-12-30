//! `tex.js` `baseTextures`: the noise texture and the asphalt, gravel and
//! grass normal maps. Byte exact with the original.

use f1_core::jsmath::{self, Lcg};

use crate::types::Texture;

const S: usize = 512;

/// Periodic value noise on a `per` x `per` lattice.
fn vn(per: usize, seed: u32) -> impl Fn(f64, f64) -> f64 {
    let mut rng = Lcg(seed * 7919 + 13);
    let g: Vec<f32> = (0..per * per).map(|_| rng.next_f64() as f32).collect();
    move |x: f64, y: f64| {
        let (i, j) = (x.floor(), y.floor());
        let (f, h) = (x - i, y - j);
        let u = f * f * (3.0 - 2.0 * f);
        let v = h * h * (3.0 - 2.0 * h);
        let p = per as i64;
        let a = (i as i64).rem_euclid(p) as usize;
        let b = (a + 1) % per;
        let c = (j as i64).rem_euclid(p) as usize * per;
        let d = (j as i64 + 1).rem_euclid(p) as usize * per;
        let g = |k: usize| f64::from(g[k]);
        (g(c + a) * (1.0 - u) + g(c + b) * u) * (1.0 - v)
            + (g(d + a) * (1.0 - u) + g(d + b) * u) * v
    }
}

fn field(oct: u32, base: usize, seed: u32, gain: f64) -> Vec<f32> {
    let mut o = vec![0f32; S * S];
    let (mut a, mut total, mut p) = (1.0, 0.0, base);
    for k in 0..oct {
        let n = vn(p, seed + k);
        for y in 0..S {
            for x in 0..S {
                let v = n(
                    x as f64 / S as f64 * p as f64,
                    y as f64 / S as f64 * p as f64,
                );
                o[y * S + x] = (f64::from(o[y * S + x]) + a * v) as f32;
            }
        }
        total += a;
        a *= gain;
        p *= 2;
    }
    for v in &mut o {
        *v = (f64::from(*v) / total) as f32;
    }
    o
}

/// Worley cells: distance falloff to the nearest of `n` x `n` jittered points.
fn cells(n: usize, seed: u32) -> Vec<f32> {
    let mut rng = Lcg(seed);
    let px: Vec<[f64; 3]> = (0..n * n)
        .map(|i| {
            let x = ((i % n) as f64 + rng.next_f64()) / n as f64;
            let y = ((i / n) as f64 + rng.next_f64()) / n as f64;
            [x, y, rng.next_f64()]
        })
        .collect();
    let mut o = vec![0f32; S * S];
    for y in 0..S {
        for x in 0..S {
            let (u, v) = (x as f64 / S as f64, y as f64 / S as f64);
            let a = (u * n as f64).floor() as i64;
            let b = (v * n as f64).floor() as i64;
            let (mut m, mut h) = (9.0, 0.0);
            let nn = n as i64;
            for i in -1..=1 {
                for j in -1..=1 {
                    let q = px[((b + j + nn) % nn * nn + (a + i + nn) % nn) as usize];
                    let (mut dx, mut dy) = ((q[0] - u).abs(), (q[1] - v).abs());
                    dx = dx.min(1.0 - dx);
                    dy = dy.min(1.0 - dy);
                    let d = dx * dx + dy * dy;
                    if d < m {
                        m = d;
                        h = q[2];
                    }
                }
            }
            o[y * S + x] =
                (jsmath::max(0.0, 1.0 - m.sqrt() * n as f64 * 1.25) * (0.55 + 0.45 * h)) as f32;
        }
    }
    o
}

fn data(name: &'static str, rgba: Vec<u8>, aniso: u32) -> Texture {
    Texture {
        name,
        width: S as u32,
        height: S as u32,
        rgba,
        srgb: false,
        repeat: true,
        mipmaps: true,
        anisotropy: aniso,
        canvas: false,
    }
}

/// `Uint8Array` assignment: truncate.
fn byte(v: f64) -> u8 {
    v as i64 as u8
}

fn normals(h: &[f32], k: f64) -> Vec<u8> {
    let mut d = vec![0u8; S * S * 4];
    let at = |i: usize| f64::from(h[i]);
    for y in 0..S {
        for x in 0..S {
            let i = y * S + x;
            let a = (at(y * S + (x + 1) % S) - at(y * S + (x + S - 1) % S)) * k;
            let b = (at((y + 1) % S * S + x) - at((y + S - 1) % S * S + x)) * k;
            let l = 1.0 / jsmath::hypot3(a, b, 1.0);
            d[i * 4..i * 4 + 4].copy_from_slice(&[
                byte(127.5 - a * l * 127.0),
                byte(127.5 - b * l * 127.0),
                byte(127.5 + l * 127.0),
                byte(at(i) * 255.0),
            ]);
        }
    }
    d
}

fn noise_tex(aniso: u32, f1: &[f32], f2: &[f32]) -> Texture {
    let c1 = cells(40, 5);
    let f3 = field(6, 8, 21, 0.6);
    let mut n = vec![0u8; S * S * 4];
    let level = |v: f32, k: f64| byte(jsmath::clamp((f64::from(v) - 0.5) * k + 127.0, 0.0, 255.0));
    for i in 0..S * S {
        n[i * 4] = level(f1[i], 340.0);
        n[i * 4 + 1] = level(f2[i], 380.0);
        n[i * 4 + 2] = byte(f64::from(c1[i]) * 255.0);
        n[i * 4 + 3] = level(f3[i], 380.0);
    }
    data("noise", n, aniso)
}

/// `[noise, asphalt, gravel, grass]`.
pub fn base_textures(aniso: u32) -> [Texture; 4] {
    let f1 = field(5, 4, 3, 0.5);
    let f2 = field(3, 64, 9, 0.7);
    let mix = |a: &[f32], b: &[f32]| -> Vec<f32> {
        a.iter()
            .zip(b)
            .map(|(&a, &b)| (f64::from(a) * 0.7 + f64::from(b) * 0.3) as f32)
            .collect()
    };
    let noise = || noise_tex(aniso, &f1, &f2);
    let gravel = || {
        let c2 = cells(90, 11);
        let c3 = cells(34, 77);
        let gr: Vec<f32> = (0..S * S)
            .map(|i| {
                jsmath::max(f64::from(c3[i]), f64::from(c2[(i + 9000) % (S * S)]) * 0.6) as f32
            })
            .collect();
        let asphalt = data("asphalt", normals(&mix(&c2, &f2), 2.2), aniso);
        (asphalt, data("gravel", normals(&gr, 3.4), aniso))
    };
    let grass = || {
        data(
            "grass",
            normals(&mix(&field(3, 90, 5, 0.7), &f2), 3.2),
            aniso,
        )
    };
    // A browser has no threads.
    #[cfg(target_family = "wasm")]
    {
        let (asphalt, gravel) = gravel();
        [noise(), asphalt, gravel, grass()]
    }
    #[cfg(not(target_family = "wasm"))]
    std::thread::scope(|s| {
        let noise = s.spawn(noise);
        let gravel = s.spawn(gravel);
        let grass = s.spawn(grass);
        let noise = noise.join().expect("noise");
        let (asphalt, gravel) = gravel.join().expect("asphalt");
        [noise, asphalt, gravel, grass.join().expect("grass")]
    })
}

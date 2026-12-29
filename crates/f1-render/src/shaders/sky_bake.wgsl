// sky.js FS. Output: hemisphere panorama, u = azimuth, v = sqrt(y),
// alpha = cloud transmittance.
struct Sky {
    sun: vec4f,      // xyz, w: how dark the night is
    params: vec4f,   // cov, haze, seed, steps
    size: vec4f,     // width, height, cumulus
}
@group(0) @binding(0) var<uniform> sk: Sky;
@group(0) @binding(1) var n3: texture_3d<f32>;
@group(0) @binding(2) var n3s: sampler;

const PI: f32 = 3.14159265;
const RE: f32 = 6360e3;
const RA: f32 = 6420e3;
const BR: vec3f = vec3f(5.8e-6, 13.5e-6, 33.1e-6);
const EXPO: f32 = 19.0;
const SUNK: f32 = 1.55;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn rs(o: vec3f, d: vec3f, r: f32) -> vec2f {
    let b = dot(o, d);
    let c = dot(o, o) - r * r;
    var h = b * b - c;
    if h < 0.0 { return vec2f(1e9, -1e9); }
    h = sqrt(h);
    return vec2f(-b - h, -b + h);
}

fn atm(d: vec3f, mx: f32) -> vec3f {
    let sun = sk.sun.xyz;
    let haze = sk.params.y;
    let o = vec3f(0.0, RE + 60.0, 0.0);
    let t1 = min(rs(o, d, RA).y, mx);
    let ds = t1 / 18.0;
    let mu = dot(d, sun);
    let pr = 3.0 / (16.0 * PI) * (1.0 + mu * mu);
    let gm = 0.77;
    let pm = 3.0 / (8.0 * PI) * ((1.0 - gm * gm) * (1.0 + mu * mu))
        / ((2.0 + gm * gm) * pow(max(1.0 + gm * gm - 2.0 * gm * mu, 1e-4), 1.5));
    let bm = 17e-6 * haze * haze;
    var sr = vec3f(0.0);
    var sm = vec3f(0.0);
    var od_r = 0.0;
    var od_m = 0.0;
    var t = 0.0;
    for (var i = 0; i < 18; i++) {
        let p = o + d * (t + ds * 0.5);
        let h = length(p) - RE;
        let hr = exp(-h / 8000.0) * ds;
        let hm = exp(-h / 1300.0) * ds;
        od_r += hr;
        od_m += hm;
        let tl = rs(p, sun, RA).y / 7.0;
        var q = 0.0;
        var lr = 0.0;
        var lm = 0.0;
        for (var j = 0; j < 7; j++) {
            let hl = max(length(p + sun * (q + tl * 0.5)) - RE, 0.0);
            lr += exp(-hl / 8000.0) * tl;
            lm += exp(-hl / 1300.0) * tl;
            q += tl;
        }
        let a = exp(-(BR * (od_r + lr) + bm * 1.1 * (od_m + lm) + vec3f(0.65e-6, 1.88e-6, 0.085e-6) * (od_r + lr)));
        sr += a * hr;
        sm += a * hm;
        t += ds;
    }
    var c = (sr * BR * pr + sm * bm * pm) * EXPO;
    c += BR / BR.b * (1.0 - exp(-od_r * 1.2e-5)) * EXPO * vec3f(0.0068, 0.0074, 0.0082) * (0.35 + 0.65 * sun.y);
    return c;
}

fn noise(p: vec3f) -> vec2f {
    return textureSampleLevel(n3, n3s, p, 0.0).rg;
}

fn den(p: vec3f, h: f32, fine: bool) -> f32 {
    let cov = sk.params.x;
    let seed = sk.params.z;
    let q = p / 9000.0 + vec3f(seed, 0.0, seed * 0.37);
    let big = noise(vec3f(q.x * 0.42, seed * 0.13, q.z * 0.42)).r;
    let s = noise(vec3f(q.x * 1.7, p.y / 5200.0 + seed, q.z * 1.7)).r;
    let gr = smoothstep(0.0, 0.10, h) * (1.0 - smoothstep(0.28, 1.0, h));
    var d = (s * 0.62 + big * 0.5) * mix(0.86, 1.0, gr) * gr - (1.0 - cov);
    if d <= 0.0 { return 0.0; }
    if fine {
        let e = noise(p / 1150.0 + seed).g * 0.65 + noise(p / 420.0 + seed).g * 0.35;
        d -= (1.0 - e) * 0.17 * (1.2 - 0.6 * h);
    }
    return clamp(d * 4.2, 0.0, 1.0);
}

fn hg(mu: f32, gm: f32) -> f32 {
    return (1.0 - gm * gm) / pow(1.0 + gm * gm - 2.0 * gm * mu, 1.5) / (4.0 * PI);
}

@fragment
fn fs(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let sun = sk.sun.xyz;
    let haze = sk.params.y;
    let seed = sk.params.z;
    let steps = i32(sk.params.w);
    let u = frag.xy / sk.size.xy;
    let az = (u.x - 0.5) * 2.0 * PI;
    let y = u.y * u.y;
    let d = vec3f(cos(az) * sqrt(1.0 - y * y), y, sin(az) * sqrt(1.0 - y * y));
    var sky = atm(d, 1e9);
    {
        let l = dot(sky, vec3f(0.2126, 0.7152, 0.0722));
        sky = mix(sky, l * vec3f(0.90, 1.0, 1.13), 0.8 * exp(-d.y * 11.0));
    }
    let o = vec3f(0.0, RE + 60.0, 0.0);
    let mu = dot(d, sun);
    var tr = 1.0;
    var radiance = vec3f(0.0);
    let sun_c = exp(-(BR * 8000.0 + 17e-6 * haze * haze * 1300.0) / max(sun.y, 0.08)) * SUNK;
    let amb = vec3f(0.34, 0.44, 0.62) * 0.95;
    let grd = vec3f(0.20, 0.21, 0.18);
    // cirrus
    {
        let t = rs(o, d, RE + 8200.0).y;
        let p = o + d * t;
        let q = p.xz / 26000.0;
        let a = noise(vec3f(q.x * 0.55, seed * 0.5, q.y * 1.9)).r;
        let b = noise(vec3f(q.x * 2.1 + a * 0.35, 0.3, q.y * 5.0)).g;
        let c = smoothstep(0.52, 0.92, a * 0.8 + b * 0.34) * 0.34 * smoothstep(0.03, 0.25, d.y);
        radiance += tr * c * (sun_c * (0.20 + 0.5 * hg(mu, 0.6)) + amb * 0.35);
        tr *= 1.0 - c * 0.75;
    }
    // `Look::cumulus`
    if sk.size.z > 0.5 && d.y > 0.012 {
        let base = 1350.0;
        let thick = 1500.0;
        let t0 = rs(o, d, RE + base).y;
        let t1 = rs(o, d, RE + base + thick).y;
        let mxl = min(t1 - t0, 7000.0);
        let dt = mxl / f32(steps);
        let jitter = fract(sin(dot(frag.xy, vec2f(12.9898, 78.233))) * 43758.5453);
        var t = t0 + dt * jitter;
        var tc = 1.0;
        var lc = vec3f(0.0);
        let ph = mix(hg(mu, 0.72), hg(mu, -0.18), 0.42) * 1.1 + 0.055;
        var wd = 0.0;
        var ws = 0.0;
        for (var i = 0; i < steps; i++) {
            let p = o + d * t;
            let h = (length(p) - RE - base) / thick;
            let q = den(vec3f(p.x, h * thick, p.z), h, true);
            if q > 0.004 {
                var od = 0.0;
                var sl = 55.0;
                var lp = p;
                for (var k = 0; k < 6; k++) {
                    lp += sun * sl;
                    let lh = (length(lp) - RE - base) / thick;
                    if lh > 1.0 { break; }
                    od += den(vec3f(lp.x, lh * thick, lp.z), lh, k < 3) * sl;
                    sl *= 1.65;
                }
                od *= 0.014;
                let be = exp(-od) * 0.70 + exp(-od * 0.2) * 0.30 + 0.05;
                let pw = 1.0 - exp(-q * 2.6 - od * 1.4) * 0.55;
                let sg = q * 0.017;
                let s = sun_c * be * pw * ph * 15.0 + mix(grd * 0.8, amb, h * 0.6 + 0.4) * (0.62 + 0.5 * h);
                let a = exp(-sg * dt);
                lc += tc * s * (1.0 - a);
                wd += tc * (1.0 - a) * t;
                ws += tc * (1.0 - a);
                tc *= a;
                if tc < 0.012 { break; }
            }
            t += dt;
        }
        var dist = t0;
        if ws > 0.0 { dist = wd / ws; }
        let fade = exp(-dist / (26000.0 / haze)) * smoothstep(0.012, 0.06, d.y);
        let air = atm(d, dist);
        lc = lc * exp(-dist * vec3f(9.0, 14.0, 24.0) * 1e-6 * haze) + air * (1.0 - tc);
        radiance = radiance * tc + lc * fade;
        tr *= mix(1.0, tc, fade);
    }
    var c = sky * tr + radiance;
    if sk.sun.w > 0.0 {
        // moonlit clouds over the glow of the city
        let l = dot(c, vec3f(0.2126, 0.7152, 0.0722));
        let glow = vec3f(0.030, 0.021, 0.017) * exp(-d.y * 5.0) + vec3f(0.0060, 0.0078, 0.0155);
        let moonlit = l * vec3f(0.0052, 0.0072, 0.0125) + glow * (1.0 + 0.8 * (1.0 - tr));
        c = mix(c, moonlit, sk.sun.w);
    }
    return vec4f(max(c, vec3f(0.0)), tr);
}

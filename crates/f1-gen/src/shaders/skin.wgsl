// The face, eyes and lids of human.js as an f1-render surface hook.
// Roughness 0.5, no FLAG_MAP. a.x is aZ (0 on the head, which has none).
//   user[0]  skin.rgb, beard amount
//   user[1]  hair.rgb, brow amount (0.7 + brow * 0.6)
//   user[2]  iris.rgb, 1 when bald
// Eyes and lids are drawn double sided.
// The warm light wrap and indirect tint are exact; the sheen is the sun's lobe
// only (unshadowed).

fn hu_ss(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn hu_hash(q: vec3f) -> f32 {
    var p = fract(q * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}

fn hu_noise(p: vec3f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(hu_hash(i), hu_hash(i + vec3f(1.0, 0.0, 0.0)), f.x),
            mix(hu_hash(i + vec3f(0.0, 1.0, 0.0)), hu_hash(i + vec3f(1.0, 1.0, 0.0)), f.x), f.y),
        mix(mix(hu_hash(i + vec3f(0.0, 0.0, 1.0)), hu_hash(i + vec3f(1.0, 0.0, 1.0)), f.x),
            mix(hu_hash(i + vec3f(0.0, 1.0, 1.0)), hu_hash(i + vec3f(1.0, 1.0, 1.0)), f.x), f.y),
        f.z);
}

fn hu_g(a: f32, b: f32) -> f32 {
    return exp(-a * a / (b * b));
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let skin = m.user[0].rgb;
    let beard = m.user[0].w;
    let hair = m.user[1].rgb;
    let brow = m.user[1].w;
    let iris = m.user[2].rgb;
    let bald = m.user[2].w;
    let z = i32(i.a.x + 0.5);
    let p = i.local;
    let X = abs(p.x);
    var c = skin;
    var rough = 0.52;
    var bump = 0.0;

    if z < 20 || z >= 23 {
        let mo = hu_noise(p * 70.0) * 0.6 + hu_noise(p * 190.0) * 0.4;
        c *= 0.92 + 0.16 * mo;
        let red = hu_g(X - 0.044, 0.02) * hu_g(p.y - 0.078, 0.018) * 0.5
            + hu_g(p.x, 0.014) * hu_g(p.y - 0.076, 0.016) * step(p.z, -0.085) * 0.6
            + hu_ss(0.07, 0.082, X) * 0.5;
        c = mix(c, c * vec3f(1.12, 0.74, 0.68), red * 0.6);
        c = mix(c, c * vec3f(0.72, 0.62, 0.62), hu_g(X - 0.031, 0.017) * hu_g(p.y - 0.0915, 0.012) * step(p.z, -0.055) * 0.42);
        if p.z < -0.066 && z == 0 {
            // lips
            let lx = p.x / 0.0262;
            let ax = abs(lx);
            let up = 0.0532 - 0.0035 * lx * lx - 0.0022 * hu_g(p.x, 0.0035) - 0.0048 * ax * ax * ax;
            let lo = 0.0358 + 0.0072 * lx * lx;
            let lip = hu_ss(-0.0008, 0.0008, up - p.y) * hu_ss(-0.0008, 0.0008, p.y - lo) * (1.0 - hu_ss(0.92, 1.02, ax));
            let lc = mix(c * vec3f(0.88, 0.52, 0.5), c * vec3f(0.7, 0.42, 0.42), step(0.0458, p.y));
            c = mix(c, lc, lip * 0.78);
            rough = mix(rough, 0.34, lip);
            bump += lip * hu_noise(vec3f(p.x * 900.0, p.y * 80.0, 1.0)) * 0.25;
            c *= 1.0 - 0.5 * hu_g(p.y - 0.0458 - lx * lx * 0.0006, 0.0011) * (1.0 - hu_ss(0.85, 1.0, ax));
        }
        // brows
        let bx = (X - 0.012) / 0.036;
        let by = 0.1178 + 0.006 * sin(clamp(bx, 0.0, 1.0) * 2.4) - 0.0035 * bx * bx;
        let bh = 0.0036 * brow * (1.0 - 0.55 * hu_ss(0.45, 1.0, bx));
        var bw = (1.0 - hu_ss(bh * 0.55, bh, abs(p.y - by))) * hu_ss(-0.06, 0.06, bx) * (1.0 - hu_ss(0.92, 1.04, bx)) * step(p.z, -0.035);
        let bs = hu_noise(vec3f(p.x * 900.0 + p.y * 700.0, p.y * 260.0, 3.0));
        bw *= hu_ss(0.22, 0.5, bs + 0.22);
        if z == 0 || z == 23 { c = mix(c, hair * 0.8 + 0.01, clamp(bw, 0.0, 1.0) * 0.9); }
        // beard
        var bd = hu_ss(0.074, 0.05, p.y - 0.25 * max(p.z + 0.03, 0.0) * 0.0) * hu_ss(0.028, -0.0, p.z) * hu_ss(-0.012, 0.004, p.y);
        bd = max(bd, hu_ss(0.0, 0.03, 0.03 - abs(X - 0.066)) * step(p.y, 0.12) * hu_ss(0.02, -0.01, abs(p.z)) * 0.6);
        bd *= 1.0 - hu_g(X - 0.047, 0.02) * hu_g(p.y - 0.066, 0.014) * 0.8;
        let mu = hu_g(p.y - 0.0585, 0.0045) * (1.0 - hu_ss(0.018, 0.027, X)) * step(p.z, -0.07);
        bd = max(bd, mu);
        let st = hu_noise(p * 900.0);
        c = mix(c, hair * 0.7 + 0.012, clamp(bd * beard * (0.35 + 0.9 * st), 0.0, 0.9));
        bump += bd * beard * st * 0.5;
        if bald > 0.5 {
            let hl = hu_ss(0.16, 0.18, p.y + max(p.z, 0.0) * 0.7);
            c = mix(c, hair * 0.5 + skin * 0.25, hl * 0.38 * (0.5 + 0.7 * st));
        }
        bump += (hu_noise(p * 620.0) - 0.5) * 0.09 + (hu_noise(p * 1500.0) - 0.5) * 0.05;
        rough += 0.1 * (mo - 0.5);
        if z == 23 || z == 24 {
            // lids: lash line and fold
            c *= vec3f(0.93, 0.84, 0.82);
            let ed = 1.0 - (i.a.x - f32(z)) / 0.4;
            c = mix(c, c * vec3f(0.42, 0.26, 0.24), hu_ss(0.72, 0.93, ed) * 0.6);
            let upper = z == 23;
            c = mix(c, vec3f(0.012, 0.009, 0.008),
                hu_ss(select(0.93, 0.86, upper), select(1.0, 0.95, upper), ed) * select(0.5, 0.92, upper));
            c *= 1.0 - 0.28 * hu_g(ed - 0.42, 0.13) * step(f32(z), 23.5);
        }
        c *= 1.0 - 0.35 * hu_ss(-0.03, -0.075, p.y);
    } else {
        // eyeballs
        let e = vec3f(select(-0.0318, 0.0318, z == 21), 0.0988, -0.0676);
        let q = (p - e) / 0.0122;
        let r = length(q.xy);
        c = vec3f(0.66, 0.62, 0.59) - vec3f(0.05, 0.16, 0.16) * hu_ss(0.45, 0.95, r);
        if q.z < 0.0 {
            let ir = 1.0 - hu_ss(0.455, 0.485, r);
            let pu = 1.0 - hu_ss(0.17, 0.2, r);
            let an = atan2(q.y, q.x);
            let ic = iris * (0.55 + 0.9 * hu_noise(vec3f(an * 9.0, r * 6.0, 2.0))) * (1.4 - 1.1 * hu_ss(0.3, 0.47, r));
            c = mix(c, ic, ir);
            c = mix(c, vec3f(0.004), pu);
        }
        c *= 0.62 + 0.38 * hu_ss(0.75, -0.05, q.y);
        rough = 0.06;
    }

    let normal = (*s).normal;
    let dx = dpdx(i.world);
    let dy = -dpdy(i.world);
    let hx = dpdx(bump) * 0.0011;
    let hy = -dpdy(bump) * 0.0011;
    let r1 = cross(dy, normal);
    let r2 = cross(normal, dx);
    let dt = dot(dx, r1);
    let bumped = abs(dt) * normal - sign(dt) * (hx * r1 + hy * r2);
    if dot(bumped, bumped) > 0.0 { (*s).normal = normalize(bumped); }

    (*s).base = vec4f(c, 1.0);
    (*s).roughness = rough;

    if rough > 0.2 {
        (*s).diffuse_scale = vec3f(1.1, 0.97, 0.93);
        let n = (*s).normal;
        // i.world is camera relative
        let v = normalize(-i.world);
        let nv = clamp(dot(n, v), 0.0, 1.0);
        var light = c * vec3f(0.34, 0.09, 0.05) * 0.22 * 1.4 * (1.0 - nv);
        // Charlie sheen, roughness 0.5: 0.25 * linear #ffd9c4
        let l = g.sun.xyz;
        let nl = clamp(dot(n, l), 0.0, 1.0);
        let nh = clamp(dot(n, normalize(l + v)), 0.0, 1.0);
        let sin2 = max(1.0 - nh * nh, 0.0078125);
        let d = 6.0 * sin2 * sin2 / 6.2831853;
        let vis = 1.0 / (4.0 * max(nl + nv - nl * nv, 0.001));
        light += vec3f(0.25, 0.1728, 0.138) * d * min(vis, 1.0) * nl * g.sun_color.rgb;
        (*s).emissive += light;
    }
}

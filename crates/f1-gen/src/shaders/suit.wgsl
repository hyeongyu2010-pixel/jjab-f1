// The racing suit of human.js (body_geo) as an f1-render surface hook.
// Roughness 0.8, no FLAG_MAP. a.x is aZ. user[0..3].rgb are the three suit
// colours (linear); t0 is human::suit_texture.

fn hu_ss(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn hu_hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hu_noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hu_hash(i), hu_hash(i + vec2f(1.0, 0.0)), f.x),
        mix(hu_hash(i + vec2f(0.0, 1.0)), hu_hash(i + vec2f(1.0, 1.0)), f.x), f.y);
}

fn hu_line(d: f32, w: f32) -> f32 {
    return 1.0 - hu_ss(w, w + 0.0012, abs(d));
}

fn hu_bell(x: f32, at: f32, w: f32) -> f32 {
    let d = (x - at) / w;
    return exp(-d * d);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let C1 = m.user[0].rgb;
    let C2 = m.user[1].rgb;
    let C3 = m.user[2].rgb;
    let z = i32(i.a.x + 0.5);
    let p = i.local;
    let n = normalize(i.local_normal);
    let X = abs(p.x);
    var c = C1;
    var rough = 0.82;
    var bump = 0.0;

    // back print on the left half, chest print on the right
    var q = vec2f(p.x / 0.36 + 0.5, (p.y - 1.08) / 0.4);
    if n.z < 0.0 { q.x = 1.0 - q.x; }
    let u = q.x * 0.5 + select(0.5, 0.0, n.z < 0.0);
    let print = textureSample(t0, s0, vec2f(u, 1.0 - q.y));

    if z == 0 {
        let arm = (X > 0.2 && p.y > 0.86) || (X > 0.186 && p.y > 1.2);
        if !arm {
            let pan = hu_ss(0.0, 0.002, X - (0.118 + 0.03 * sin(p.y * 5.0)) - select(0.0, -0.03, p.y < 0.9));
            if p.y > 0.88 {
                c = mix(c, C2, pan * step(p.y, 1.36));
            } else {
                let w = 0.02 * hu_ss(0.2, 0.8, p.y);
                c = mix(c, C2, hu_ss(0.0, 0.0015, X - 0.128 + w));
                c = mix(c, C3, hu_line(X - 0.126 + w, 0.0025));
            }
            c = mix(c, C3, hu_ss(0.0, 0.002, p.y - 1.405 + X * 0.12));
            c = mix(c, vec3f(0.05), hu_line(p.y - 1.405 + X * 0.12, 0.0012));
            if n.z < 0.0 { c = mix(c, vec3f(0.03), hu_line(p.x, 0.0022) * step(1.09, p.y)); }
            if p.y > 1.1 && p.y < 1.46 && X < 0.165 { c = mix(c, print.rgb, print.a * step(0.12, abs(n.z))); }
        } else {
            let ay = p.y;
            c = mix(c, C3, hu_ss(0.0, 0.002, ay - 1.385));
            c = mix(c, C2, hu_ss(0.0, 0.0015, 0.022 - abs(ay - 1.30)));
            c = mix(c, C2, hu_ss(1.0, 0.998, ay));
            c = mix(c, vec3f(0.05), hu_line(ay - 1.15, 0.0012) * 0.6);
        }
        // fabric folds, stronger at the joints
        let fo = hu_noise(vec2f(p.x * 22.0 + p.z * 9.0, p.y * 46.0)) * 0.6
            + hu_noise(vec2f(p.z * 26.0, p.y * 70.0 + p.x * 30.0)) * 0.4;
        let joints = hu_bell(p.y, 0.5, 0.07) + hu_bell(p.y, 1.15, 0.07) * f32(arm) + hu_bell(p.y, 0.17, 0.06)
            + hu_bell(p.y, 1.12, 0.06) + hu_bell(p.y, 0.9, 0.05);
        bump = (fo - 0.5) * (0.35 + 1.1 * min(joints, 1.3));
        c *= 0.86 + 0.26 * fo;
        c *= 1.0 + 0.04 * sin(p.x * 1800.0 + p.y * 300.0) * sin(p.y * 1800.0);
    } else if z == 2 {
        c = mix(C2, C1, hu_line(p.y - 1.505, 0.006));
    } else if z == 3 {
        c = vec3f(0.028);
        if X < 0.035 && n.z < 0.0 {
            c = vec3f(0.42);
            rough = 0.35;
        }
    } else if z == 4 {
        c = mix(vec3f(0.025), C2, step(0.905, p.y) * 0.9);
        c = mix(c, C3, hu_line(p.y - 0.93, 0.006));
        rough = 0.72;
        bump = (hu_noise(p.xy * 180.0) - 0.5) * 0.35;
    } else if z == 5 {
        c = mix(C2, vec3f(0.03), step(p.y, 0.07) * step(-0.02, -p.z));
        c = mix(c, C3, hu_line(p.y - 0.13, 0.006));
        rough = 0.55;
    } else if z == 6 {
        c = vec3f(0.03);
        rough = 0.9;
    }

    // bump from screen derivatives
    let normal = (*s).normal;
    let dx = dpdx(i.world);
    let dy = -dpdy(i.world);
    let hx = dpdx(bump) * 0.008;
    let hy = -dpdy(bump) * 0.008;
    let r1 = cross(dy, normal);
    let r2 = cross(normal, dx);
    let dt = dot(dx, r1);
    let bumped = abs(dt) * normal - sign(dt) * (hx * r1 + hy * r2);
    if dot(bumped, bumped) > 0.0 { (*s).normal = normalize(bumped); }

    (*s).base = vec4f(c, 1.0);
    (*s).roughness = rough;
}

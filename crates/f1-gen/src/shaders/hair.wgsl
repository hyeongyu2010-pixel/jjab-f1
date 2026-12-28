// The hair of human.js as an f1-render surface hook. Roughness 0.62, no
// FLAG_MAP. user[1].rgb is the hair colour (the same block as skin.wgsl).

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

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let p = i.local;
    let fl = atan2(p.x, p.y - 0.10) + 3.0;
    let a1 = fl * 70.0 + p.z * 55.0;
    let wd = fwidth(a1 * 2.6);
    let st = hu_noise(vec2f(a1, p.z * 22.0 + p.y * 14.0)) * 0.55
        + mix(hu_noise(vec2f(a1 * 2.6, p.z * 40.0 + p.y * 20.0)), 0.5, hu_ss(0.35, 1.1, wd)) * 0.45;
    let bump = st * (1.0 - hu_ss(0.3, 1.0, wd) * 0.7);

    let normal = (*s).normal;
    let dx = dpdx(i.world);
    let dy = -dpdy(i.world);
    let hx = dpdx(bump) * 0.0013;
    let hy = -dpdy(bump) * 0.0013;
    let r1 = cross(dy, normal);
    let r2 = cross(normal, dx);
    let dt = dot(dx, r1);
    let bumped = abs(dt) * normal - sign(dt) * (hx * r1 + hy * r2);
    if dot(bumped, bumped) > 0.0 { (*s).normal = normalize(bumped); }

    (*s).base = vec4f(m.user[1].rgb * (0.4 + 1.15 * st) + 0.005, 1.0);
}

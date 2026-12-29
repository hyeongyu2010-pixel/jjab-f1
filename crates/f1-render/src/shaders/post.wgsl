// gfx.js post passes. uv has its origin at the top left. Scene depth is reversed
// (1 near, 0 far); 1 - depth equals the original's GL window depth.
struct Post {
    inv_vp: mat4x4f,     // this frame, camera relative
    prev_vp: mat4x4f,    // previous frame, taking this frame's relative positions
    res: vec4f,          // main width, height, ao width, height
    a: vec4f,            // blur, time, fade, flash
    b: vec4f,            // use ao, use rays, saturation, warp
    c: vec4f,            // fxaa, damage, lens, exposure
    d: vec4f,            // dof strength, dof distance, near, far
    e: vec4f,            // sun uv, ray strength, tan(fov / 2)
    f: vec4f,            // aspect, ao samples
}
struct Pass {
    px: vec4f,           // texel step, first pass flag
}
@group(0) @binding(0) var<uniform> u: Post;
@group(0) @binding(1) var<uniform> q: Pass;
@group(0) @binding(2) var t: texture_2d<f32>;       // primary input
@group(0) @binding(3) var t_b: texture_2d<f32>;     // bloom or second input
@group(0) @binding(4) var t_d: texture_2d<f32>;     // resolved depth (r32float)
@group(0) @binding(5) var t_ao: texture_2d<f32>;
@group(0) @binding(6) var t_ry: texture_2d<f32>;
@group(0) @binding(7) var lin: sampler;
@group(0) @binding(8) var near_s: sampler;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return VsOut(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

fn tex(p: vec2f) -> vec4f { return textureSampleLevel(t, lin, p, 0.0); }
fn depth_at(p: vec2f) -> f32 { return textureSampleLevel(t_d, near_s, p, 0.0).r; }
// View distance from reversed depth.
fn lz(z: f32) -> f32 { return u.d.z * u.d.w / (u.d.z + z * (u.d.w - u.d.z)); }
fn ign(p: vec2f) -> f32 { return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715)))); }

// --- bloom -----------------------------------------------------------------
fn down_sample(uv: vec2f, o: vec2f) -> vec3f {
    var c = min(tex(uv + o * q.px.xy).rgb, vec3f(40.0));
    if q.px.z > 0.5 {
        let l = max(c.r, max(c.g, c.b));
        c *= smoothstep(1.05, 2.6, l);
        c /= 1.0 + l * 0.06;
    }
    return c;
}

@fragment
fn fs_down(i: VsOut) -> @location(0) vec4f {
    let p = i.uv;
    let c = down_sample(p, vec2f(0.0)) * 0.25
        + (down_sample(p, vec2f(-1.0, -1.0)) + down_sample(p, vec2f(1.0, -1.0)) + down_sample(p, vec2f(-1.0, 1.0)) + down_sample(p, vec2f(1.0, 1.0))) * 0.125
        + (down_sample(p, vec2f(-2.0, 0.0)) + down_sample(p, vec2f(2.0, 0.0)) + down_sample(p, vec2f(0.0, 2.0)) + down_sample(p, vec2f(0.0, -2.0))) * 0.0625;
    return vec4f(c, 1.0);
}

@fragment
fn fs_up(i: VsOut) -> @location(0) vec4f {
    var c = vec3f(0.0);
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            let w = select(1.0, 2.0, x == 0) * select(1.0, 2.0, y == 0) / 16.0;
            c += tex(i.uv + vec2f(f32(x), f32(y)) * q.px.xy).rgb * w;
        }
    }
    return vec4f(c * 0.85 + textureSampleLevel(t_b, lin, i.uv, 0.0).rgb, 1.0);
}

// --- SSAO ------------------------------------------------------------------
fn view_pos(at: vec2f) -> vec3f {
    // At half resolution `at` is the corner of four depth texels, where
    // nearest sampling picks one or another row by row and bands flat ground.
    // Take one of them, always the same, and reconstruct from its centre.
    let dim = vec2f(textureDimensions(t_d));
    let p = (floor(at * dim + 0.25) + 0.5) / dim;
    let z = lz(depth_at(p));
    let n = vec2f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0);
    return vec3f(n.x * u.f.x * u.e.w * z, n.y * u.e.w * z, -z);
}

@fragment
fn fs_ao(i: VsOut) -> @location(0) vec4f {
    let p = view_pos(i.uv);
    if -p.z > 220.0 { return vec4f(1.0); }
    let e = 1.0 / u.res.xy;
    let r = view_pos(i.uv + vec2f(e.x, 0.0));
    let l = view_pos(i.uv - vec2f(e.x, 0.0));
    let top = view_pos(i.uv - vec2f(0.0, e.y));
    let bottom = view_pos(i.uv + vec2f(0.0, e.y));
    var dx = p - l;
    if abs(r.z - p.z) < abs(p.z - l.z) { dx = r - p; }
    var dy = p - bottom;
    if abs(top.z - p.z) < abs(p.z - bottom.z) { dy = top - p; }
    let n = normalize(cross(dx, dy));
    let a0 = ign(i.clip.xy) * 6.2831;
    let radius = clamp(0.35 - p.z * 0.02, 0.35, 1.8);
    let sr = min(radius / (u.e.w * -p.z) * 0.5, 0.18);
    let count = i32(u.f.y);
    var oc = 0.0;
    for (var k = 0; k < count; k++) {
        let f = (f32(k) + 0.5) / f32(count);
        let a = a0 + f32(k) * 2.39996;
        let o = vec2f(cos(a) / u.f.x, -sin(a)) * sr * sqrt(f);
        let v = view_pos(i.uv + o) - p;
        let dl = length(v);
        oc += max(0.0, dot(n, v) / (dl + 0.001) - 0.06) * (1.0 - smoothstep(radius * 0.2, radius * 1.6, dl));
    }
    let ao = 1.0 - clamp(oc / f32(count) * 2.3, 0.0, 0.93);
    return vec4f(vec3f(mix(ao, 1.0, smoothstep(120.0, 220.0, -p.z))), 1.0);
}

// --- god rays --------------------------------------------------------------
@fragment
fn fs_ray(i: VsOut) -> @location(0) vec4f {
    var c = vec3f(0.0);
    let o = (u.e.xy - i.uv) / 28.0;
    var p = i.uv;
    var w = 1.0;
    for (var k = 0; k < 28; k++) {
        p += o;
        // Original: GL depth > .99999.
        if depth_at(p) < 0.00001 {
            let s = tex(p).rgb;
            c += min(s, vec3f(6.0)) * w * smoothstep(0.55, 2.2, max(s.r, s.g));
        }
        w *= 0.955;
    }
    return vec4f(c / 28.0 * u.e.z, 1.0);
}

// --- composite -------------------------------------------------------------
fn agx(c_in: vec3f, sat: f32) -> vec3f {
    let a = mat3x3f(0.6274, 0.0691, 0.0164, 0.3293, 0.9195, 0.0880, 0.0433, 0.0113, 0.8956);
    let b = mat3x3f(1.6605, -0.1246, -0.0182, -0.5876, 1.1329, -0.1006, -0.0728, -0.0083, 1.1187);
    let inset = mat3x3f(0.856627153315983, 0.137318972929847, 0.11189821299995,
        0.0951212405381588, 0.761241990602591, 0.0767994186031903,
        0.0482516061458583, 0.101439036467562, 0.811302368396859);
    let outset = mat3x3f(1.1271005818144368, -0.1413297634984383, -0.14132976349843826,
        -0.11060664309660323, 1.157823702216272, -0.11060664309660294,
        -0.016493938717834573, -0.016493938717834257, 1.2519364065950405);
    var c = inset * (a * c_in);
    c = clamp((log2(max(c, vec3f(1e-10))) + 12.47393) / 16.5, vec3f(0.0), vec3f(1.0));
    let x2 = c * c;
    let x4 = x2 * x2;
    c = 15.5 * x4 * x2 - 40.14 * x4 * c + 31.96 * x4 - 6.868 * x2 * c + 0.4298 * x2 + 0.1191 * c - 0.00232;
    c = pow(max(c, vec3f(0.0)), vec3f(1.56));
    let l = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    c = l + (c - l) * sat;
    c = outset * c;
    c = pow(max(c, vec3f(0.0)), vec3f(2.2));
    return clamp(b * c, vec3f(0.0), vec3f(1.0));
}

fn fxaa(p: vec2f) -> vec3f {
    let e = 1.0 / u.res.xy;
    let m = tex(p).rgb;
    let a = tex(p + vec2f(-e.x, -e.y) * 0.75).rgb;
    let b = tex(p + vec2f(e.x, -e.y) * 0.75).rgb;
    let c = tex(p + vec2f(-e.x, e.y) * 0.75).rgb;
    let d = tex(p + e * 0.75).rgb;
    let w = vec3f(0.3, 0.59, 0.11);
    let la = dot(min(a, vec3f(4.0)), w);
    let lb = dot(min(b, vec3f(4.0)), w);
    let lc = dot(min(c, vec3f(4.0)), w);
    let ld = dot(min(d, vec3f(4.0)), w);
    let lm = dot(min(m, vec3f(4.0)), w);
    let mn = min(lm, min(min(la, lb), min(lc, ld)));
    let mx = max(lm, max(max(la, lb), max(lc, ld)));
    if mx - mn < 0.06 * mx { return m; }
    var dir = vec2f(-((la + lb) - (lc + ld)), (la + lc) - (lb + ld));
    let rd = 1.0 / (min(abs(dir.x), abs(dir.y)) + 0.03);
    dir = clamp(dir * rd, vec2f(-6.0), vec2f(6.0)) * e;
    return 0.5 * (tex(p + dir * -0.1667).rgb + tex(p + dir * 0.1667).rgb);
}

fn to_linear(c: vec3f) -> vec3f {
    return select(c / 12.92, pow((c + 0.055) / 1.055, vec3f(2.4)), c > vec3f(0.04045));
}

// A drop or a snow fleck stuck to the lens near `uv`: xy points from its
// centre in screen uv, z is how much of it covers this pixel. A few cells near
// the edges hold one at a time.
fn lens_spot(uv: vec2f, aspect: f32, time: f32, amount: f32) -> vec3f {
    let grid = vec2f(aspect, 1.0) * 7.0;
    let q = uv * grid;
    let cell = floor(q);
    let h = fract(sin(vec3f(dot(cell, vec2f(127.1, 311.7)), dot(cell, vec2f(269.5, 183.3)), dot(cell, vec2f(419.2, 371.9)))) * 43758.5453);
    let life = fract(time * (0.1 + 0.12 * h.z) + h.x * 7.0);
    let edge = smoothstep(0.2, 0.55, length(uv - 0.5));
    let born = floor(time * (0.1 + 0.12 * h.z) + h.x * 7.0);
    if fract(h.y * 13.7 + born * 0.37) > amount * 0.35 * edge { return vec3f(0.0); }
    let centre = cell + 0.25 + 0.5 * h.xy;
    let size = 0.05 + 0.09 * h.z;
    let d = q - centre;
    let mask = (1.0 - smoothstep(size * 0.55, size, length(d))) * (1.0 - smoothstep(0.6, 1.0, life));
    return vec3f(d / grid, mask);
}

@fragment
fn fs_out(i: VsOut) -> @location(0) vec4f {
    let res = u.res.xy;
    let blur = u.a.x;
    let lens = u.c.z;
    let c0 = i.uv - 0.5;
    var p = i.uv - c0 * dot(c0, c0) * u.b.w;
    var spot = vec3f(0.0);
    if u.f.w != 0.0 {
        spot = lens_spot(i.uv, res.x / res.y, u.a.y, abs(u.f.w));
        // a water drop is a small lens: it shows the picture upside down
        if u.f.w > 0.0 { p -= spot.xy * 1.6 * spot.z; }
    }
    let m = tex(p);
    var c = m.rgb;
    if u.c.x > 0.5 { c = fxaa(p); }
    if lens > 0.5 {
        let o = c0 * dot(c0, c0) * 0.0016;
        c.r = tex(p - o).r;
        c.b = tex(p + o).b;
        let e = 1.0 / res;
        let bl = tex(p + vec2f(e.x, 0.0)).rgb + tex(p - vec2f(e.x, 0.0)).rgb + tex(p + vec2f(0.0, e.y)).rgb + tex(p - vec2f(0.0, e.y)).rgb;
        c = max(vec3f(0.0), c + clamp(c - min(bl * 0.25, c * 2.0 + 0.2), -0.12 * c - 0.01, 0.12 * c + 0.01) * 0.7);
    }
    let z = depth_at(p);
    let dof_k = u.d.x;
    if dof_k > 0.0001 {
        let dof_f = u.d.y;
        let z0 = lz(z);
        let c1 = min(dof_k * abs(z0 - dof_f) / z0, 0.022);
        var s = c;
        var n = 1.0;
        let a0 = ign(i.clip.xy) * 6.283;
        let asp = res.x / res.y;
        for (var k = 0; k < 40; k++) {
            let r = sqrt((f32(k) + 0.5) / 40.0);
            let a = a0 + f32(k) * 2.39996;
            let o = vec2f(cos(a) / asp, -sin(a)) * r * max(c1, 0.0135);
            let zz = lz(depth_at(p + o));
            let cc = min(dof_k * abs(zz - dof_f) / zz, 0.022);
            let rr = r * max(c1, 0.0135);
            var limit = min(cc, c1);
            if zz < z0 - 0.15 { limit = cc; }
            let w = smoothstep(rr - 0.0012, rr + 0.0012, limit);
            s += min(tex(p + o).rgb, vec3f(24.0)) * w;
            n += w;
        }
        c = s / n;
    }
    if blur > 0.001 {
        var w = u.inv_vp * vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, z, 1.0);
        // The far plane (sky) keeps w near zero; the homogeneous point is fine.
        let prev = u.prev_vp * w;
        let prev_uv = vec2f(prev.x / prev.w * 0.5 + 0.5, 0.5 - prev.y / prev.w * 0.5);
        var v = (p - prev_uv) * blur * m.a;
        let l = length(v * vec2f(res.x / res.y, 1.0));
        v *= min(1.0, 0.06 / max(l, 1e-5));
        if l > 0.0012 {
            let j = ign(i.clip.xy) - 0.5;
            var s = c;
            var n = 1.0;
            for (var k = 1; k < 9; k++) {
                let o = p + v * ((f32(k) + j) / 8.0 - 0.5);
                let tap = tex(o);
                let kw = mix(0.02, 1.0, tap.a);
                s += min(tap.rgb, vec3f(30.0)) * kw;
                n += kw;
            }
            c = s / n;
        }
    }
    if u.b.x > 0.5 {
        var a = 0.0;
        var n = 0.0;
        let e = 1.0 / u.res.zw;
        let zc = 1.0 / (z + 1e-6);
        for (var x = -1; x <= 2; x++) {
            for (var y = -1; y <= 2; y++) {
                let o = p + (vec2f(f32(x), f32(y)) - 0.5) * e;
                let z2 = 1.0 / (depth_at(o) + 1e-6);
                let wt = 1.0 / (1.0 + abs(z2 - zc) / zc * 60.0);
                a += textureSampleLevel(t_ao, lin, o, 0.0).r * wt;
                n += wt;
            }
        }
        a /= n;
        c *= mix(1.0, a, 0.82 * (1.0 - smoothstep(1.2, 3.5, max(c.r, c.g))));
    }
    c += textureSampleLevel(t_b, lin, p, 0.0).rgb * 0.085;
    if u.b.y > 0.5 { c += textureSampleLevel(t_ry, lin, p, 0.0).rgb * vec3f(1.0, 0.86, 0.66) * 0.16 * (1.0 - u.f.z); }
    c *= 1.0 - dot(c0, c0) * 0.55;
    // weather grade: less colour, a little colder (nothing when f.z is 0)
    c = mix(c, vec3f(dot(c, vec3f(0.2126, 0.7152, 0.0722))), u.f.z * 0.45);
    c *= mix(vec3f(1.0), vec3f(0.9, 0.99, 1.13), u.f.z);
    c = agx(c * u.c.w, u.b.z);
    c += vec3f(u.a.w) * vec3f(1.0, 0.95, 0.85);
    if u.f.w < 0.0 { c = mix(c, vec3f(0.75, 0.8, 0.88), spot.z * 0.45); }
    if u.f.w > 0.0 { c += vec3f(0.05) * spot.z; }
    let dmg = u.c.y;
    let tint = 1.0 - dmg * (0.3 + dot(c0, c0) * 2.4);
    c = vec3f(c.r, c.g * tint, c.b * tint);
    c *= u.a.z;
    c = mix(c * 12.92, 1.055 * pow(max(c, vec3f(1e-5)), vec3f(1.0 / 2.4)) - 0.055, step(vec3f(0.0031308), c));
    let lm = dot(c, vec3f(0.3, 0.59, 0.11));
    let time = u.a.y;
    c += (ign(i.clip.xy + fract(time * 7.0) * 61.0) + ign(i.clip.yx * 1.3 + fract(time * 3.0) * 97.0) - 1.0)
        * (0.0045 + 0.011 * lens * (1.0 - lm) * sqrt(max(lm, 0.0)));
    // The target view is sRGB and encodes on write.
    return vec4f(to_linear(clamp(c, vec3f(0.0), vec3f(1.0))), 1.0);
}

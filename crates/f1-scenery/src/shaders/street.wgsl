// City streets, pavements and lots.
// extra a: d (m from the centre line, + right for the side driving toward +s),
//   s (m from the junction), half width, kind (see city/ground.rs).
//   Pavements: a.x metres from the kerb, a.y 1 on the kerb's side face.
// extra b: length between junctions, 1 crossing at the start + 2 at the end
// textures: 0 noise, 1 asphalt normals

fn band(x: f32, a: f32, b: f32, fw: f32) -> f32 {
    let f = fw * 0.75 + 0.002;
    return smoothstep(a - f, a + f, x) * (1.0 - smoothstep(b - f, b + f, x));
}

fn hash2(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.547);
}

fn dash(s: f32, on: f32, period: f32, fw: f32) -> f32 {
    let x = fract(s / period) * period;
    let w = band(x, 0.0001, on, fw);
    return mix(w, on / period, smoothstep(period * 0.3, period, fw));
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let kind = i.a.w;
    let w = i.world.xz + g.camera.xz;
    let gx = dpdx(i.world.xz);
    let gy = dpdy(i.world.xz);
    let fd = fwidth(i.a.x);
    let fs = fwidth(i.a.y);
    let dist = length(i.world);
    let nr = 1.0 - smoothstep(12.0, 60.0, dist);
    let n1 = textureSampleGrad(t0, s0, w * 0.021, gx * 0.021, gy * 0.021);
    let n2 = textureSampleGrad(t0, s0, w * 0.137 + 0.3, gx * 0.137, gy * 0.137);
    let n3 = textureSampleGrad(t0, s0, w * 0.0041, gx * 0.0041, gy * 0.0041);
    let fine = textureSampleGrad(t0, s0, w * 0.9, gx * 0.9, gy * 0.9).g;
    let chip = textureSampleGrad(t0, s0, w * 2.6, gx * 2.6, gy * 2.6).b;
    let na = textureSampleGrad(t1, s1, w * 1.7, gx * 1.7, gy * 1.7).xy * 2.0 - 1.0;
    let fw2 = max(length(gx), length(gy));

    var c = vec3f(0.115, 0.116, 0.119) * (0.92 + 0.30 * (n1.a - 0.5) + 0.42 * (n3.r - 0.5) + 0.24 * (fine - 0.5) * nr);
    c *= 1.0 + nr * smoothstep(0.45, 0.85, chip) * 0.4;
    var R = 0.90;
    var nk = 0.5 * nr;

    if kind < 0.5 || kind > 6.5 {
        let d = i.a.x;
        let q = abs(d);
        let half_w = i.a.z;
        let sa = i.a.y;
        let len = i.b.x;
        var paint = 0.0;
        var yellow = 0.0;
        // worn wheel tracks and repairs
        c *= 1.0 - 0.10 * smoothstep(0.55, 0.75, textureSampleGrad(t0, s0, w * 0.009, gx * 0.009, gy * 0.009).a);
        if kind > 7.5 {
            // one-way: d is measured to the right
            yellow = band(-d, half_w - 0.55, half_w - 0.4, fd);
            paint = band(d, half_w - 0.55, half_w - 0.4, fd);
            if half_w > 4.0 { paint += band(q, -0.01, 0.075, fd) * dash(sa, 5.0, 13.0, fs); }
        } else if kind > 6.5 {
            yellow = band(q, 0.12, 0.26, fd);
            paint = band(q, half_w - 0.75, half_w - 0.6, fd);
            if half_w > 7.0 { paint += band(q, 4.4, 4.55, fd) * dash(sa, 5.0, 13.0, fs); }
        } else {
            let lanes = select(select(3.4, 3.3, half_w < 10.5), 3.4, half_w < 7.0);
            // distance from each end, for crossings and stop lines
            let a0 = sa;
            let a1 = len - sa;
            let f0 = floor(i.b.y - 2.0 * floor(i.b.y / 2.0) + 0.5);
            let f1 = floor(i.b.y / 2.0 + 0.01);
            var e = 1e3;
            if f0 > 0.5 { e = min(e, a0); }
            if f1 > 0.5 { e = min(e, a1); }
            let mid = step(8.6, e);
            yellow = band(q, 0.10, 0.24, fd) * mid;
            var line = 0.0;
            if half_w > 7.0 {
                line = band(abs(q - lanes), -0.01, 0.075, fd);
                if half_w > 10.5 { line += band(abs(q - lanes * 2.0), -0.01, 0.075, fd); }
                if half_w > 14.0 {
                    line = band(abs(q - 12.9), -0.01, 0.075, fd) + band(abs(q - 3.3), -0.01, 0.075, fd);
                    paint += band(q, 9.05, 9.2, fd) * mid;
                }
            }
            paint += line * mid * max(dash(sa, 3.0, 8.0, fs), step(e, 22.0));
            paint += band(q, half_w - 0.45, half_w - 0.33, fd) * mid;
            // zebra crossing and stop line
            let bars = dash(d + 0.25, 0.5, 1.0, fd);
            paint += band(e, 2.2, 6.2, fs) * bars * step(q, half_w - 0.5);
            let approach = select(step(0.3, d), step(0.3, -d), a0 < a1);
            paint += band(e, 7.6, 8.05, fs) * approach * step(q, half_w - 0.4);
        }
        let wear = (0.80 + 0.2 * n2.r) * (1.0 - 0.45 * smoothstep(0.5, 0.8, n1.g));
        c = mix(c, vec3f(0.70), clamp(paint, 0.0, 1.0) * wear);
        c = mix(c, vec3f(0.62, 0.40, 0.045), clamp(yellow, 0.0, 1.0) * wear);
        R = mix(R, 0.6, clamp(paint + yellow, 0.0, 1.0));
        // gutter dirt
        c *= 1.0 - 0.25 * smoothstep(half_w - 1.2, half_w, q);
    } else if kind > 1.5 && kind < 2.5 {
        let e = i.a.x;
        let tile = w * 1.6;
        let seam = min(abs(fract(tile.x) - 0.5), abs(fract(tile.y) - 0.5));
        let id = floor(tile + 0.5);
        var p = vec3f(0.33, 0.32, 0.30) * (0.86 + 0.24 * hash2(id) * nr + 0.35 * (n1.r - 0.5) + 0.2 * (n3.a - 0.5));
        p *= 1.0 - 0.32 * (1.0 - smoothstep(0.0, 0.03 + fw2, seam)) * (1.0 - smoothstep(0.1, 0.5, fw2));
        // tactile strip
        let tac = band(e, 1.05, 1.65, fwidth(e));
        p = mix(p, vec3f(0.52, 0.36, 0.07) * (0.85 + 0.3 * n2.r), tac * 0.9);
        let kerb = 1.0 - smoothstep(0.17, 0.19, e);
        c = mix(p, vec3f(0.42, 0.415, 0.40) * (0.8 + 0.35 * n2.r), kerb);
        c *= 1.0 - 0.35 * i.a.y;
        R = 0.86;
        nk = 0.2 * nr;
    } else if kind > 2.5 && kind < 3.5 {
        c = vec3f(0.24, 0.238, 0.23) * (0.8 + 0.4 * n1.r + 0.3 * (n2.g - 0.5));
    } else if kind > 3.5 && kind < 4.5 {
        let n4 = textureSampleGrad(t0, s0, w * 0.6, gx * 0.6, gy * 0.6).g;
        c = vec3f(0.085, 0.125, 0.045) * (0.62 + 0.62 * n1.r + 0.34 * (n2.g - 0.5) + 0.5 * (n3.a - 0.5)) * (0.72 + 0.5 * n4);
        R = 0.96;
        nk = 0.8 * nr;
    } else if kind > 4.5 && kind < 5.5 {
        // planked promenade and squares
        let tile = w / 1.2;
        let seam = min(abs(fract(tile.x) - 0.5), abs(fract(tile.y) - 0.5));
        let id = floor(tile + 0.5);
        let big = floor(tile / 6.0 + 0.5);
        c = mix(vec3f(0.36, 0.33, 0.29), vec3f(0.27, 0.26, 0.255), step(0.5, hash2(big))) * (0.85 + 0.2 * hash2(id) + 0.3 * (n1.r - 0.5));
        c *= 1.0 - 0.35 * (1.0 - smoothstep(0.0, 0.02 + fw2, seam)) * (1.0 - smoothstep(0.1, 0.6, fw2));
        R = 0.8;
        nk = 0.15 * nr;
    } else if kind > 5.5 {
        let y = i.world.y + g.camera.y;
        let wet = 1.0 - smoothstep(0.15, 0.75, y + (n1.r - 0.5) * 0.4);
        c = vec3f(0.52, 0.44, 0.32) * (0.84 + 0.3 * n1.r + 0.2 * (n2.g - 0.5));
        c = mix(c, vec3f(0.24, 0.19, 0.13), wet);
        R = mix(0.96, 0.35, wet);
        nk = nr * (1.0 - wet);
    }
    (*s).base = vec4f(c, 1.0);
    (*s).roughness = R;
    (*s).normal = normalize(normalize(i.normal) + vec3f(na.x, 0.0, -na.y) * nk);
}

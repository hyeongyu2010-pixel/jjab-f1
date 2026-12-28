// Road ribbon surface (scenery.js 'road').
// extra a: d (lateral m, + left), s (m along), e (m outside the white line), d - racing line
// extra b: kerb 0..1, gravel, run-off, signed s from the start line (9999 far away)
// extra c: rubber 0..1, pit side, 1 mud / 2 sand
// user[0..3]: rgb kerb colours K1, K2, K3 and turf; w = pit off0, off1, a, b
// user[4]: rgb rock colour, w dirt (0 paved); [5] verge tint; [6], [7] dirt colours
// textures: 0 noise, 1 asphalt normals, 2 gravel normals, 3 grass normals

fn band(x: f32, a: f32, b: f32, fw: f32) -> f32 {
    let f = fw * 0.75 + 0.002;
    return smoothstep(a - f, a + f, x) * (1.0 - smoothstep(b - f, b + f, x));
}

fn sq(x: f32) -> f32 {
    return x * x;
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let d = i.a.x;
    let sa = i.a.y;
    let e = i.a.z;
    let lo = i.a.w;
    let kb = i.b.x;
    let gw = i.b.y;
    let rw = i.b.z;
    let from_line = i.b.w;
    let rb = i.c.x;
    let sd = i.c.y;
    let uDirt = m.user[4].w;
    let uGrass = m.user[3].rgb;
    let uRock = m.user[4].rgb;
    let uPc = m.user[5].rgb;
    let uDa = m.user[6].rgb;
    let uDb = m.user[7].rgb;
    let uPit = vec4f(m.user[0].w, m.user[1].w, m.user[2].w, m.user[3].w);

    let w = i.world.xz + g.camera.xz;
    let gx = dpdx(i.world.xz);
    let gy = dpdy(i.world.xz);
    let ds_ = vec2f(d, sa);
    let ax = dpdx(ds_);
    let ay = dpdy(ds_);
    let fe = fwidth(e);
    let fd = fwidth(d);
    let fs0 = fwidth(from_line);
    let fbl = fwidth(sa / 2.2) + 0.001;

    let dist = length(i.world);
    let nr = 1.0 - smoothstep(12.0, 60.0, dist);
    let n1 = textureSampleGrad(t0, s0, w * 0.021, gx * 0.021, gy * 0.021);
    let n2 = textureSampleGrad(t0, s0, w * 0.137 + 0.3, gx * 0.137, gy * 0.137);
    let n3 = textureSampleGrad(t0, s0, w * 0.0041, gx * 0.0041, gy * 0.0041);
    let st = textureSampleGrad(t0, s0, vec2f(d * 0.37, sa * 0.0052), ax * vec2f(0.37, 0.0052), ay * vec2f(0.37, 0.0052));
    let fine = textureSampleGrad(t0, s0, w * 0.9, gx * 0.9, gy * 0.9).g;
    let n63 = textureSampleGrad(t0, s0, w * 0.63, gx * 0.63, gy * 0.63).g;
    let chip = textureSampleGrad(t0, s0, w * 2.6, gx * 2.6, gy * 2.6).b;
    let chip2 = textureSampleGrad(t0, s0, w * 1.37 + 0.5, gx * 1.37, gy * 1.37).b;

    let lane = floor(d / 3.7 + 0.5);
    let pour = floor(sa / 86.0 + lane * 0.37);
    let hv = fract(sin(lane * 12.9 + pour * 7.13) * 4375.5);
    var asp = vec3f(0.132, 0.133, 0.136) * (0.80 + 0.30 * (n1.a - 0.5) + 0.38 * (n3.r - 0.5) + 0.24 * (fine - 0.5) * nr + 0.16 * (hv - 0.5) + 0.12);
    asp *= 1.0 + nr * (smoothstep(0.45, 0.85, chip) * 0.55 - smoothstep(0.55, 0.9, chip2) * 0.42) * (1.0 - smoothstep(4.0, 26.0, dist) * 0.75);
    let jx = abs(fract(d / 3.7) - 0.5) * 3.7 + (n2.r - 0.5) * 0.035;
    let joint = exp(-jx * jx / 0.0007) * 0.5 * smoothstep(0.25, 0.5, n1.r + 0.2);
    asp *= 1.0 - joint;
    let cw = (n1.a - 0.5) * 2.2 + (n2.g - 0.5) * 0.5;
    let ck = abs(fract(sa * 0.043 + cw + lane * 0.31) - 0.5) / 0.043;
    let ck2 = abs(fract(d * 0.19 + (n1.r - 0.5) * 2.6 + (n2.a - 0.5) * 0.7) - 0.5) / 0.19;
    let crk = max(exp(-ck * ck / 0.0011) * step(0.66, fract(hv * 3.7)),
        exp(-ck2 * ck2 / 0.0009) * step(0.8, fract(hv * 5.3)) * smoothstep(0.45, 0.7, n3.g)) * (1.0 - smoothstep(24.0, 70.0, dist));
    asp = mix(asp, vec3f(0.034, 0.034, 0.036), crk * 0.72);
    asp = mix(asp, asp * vec3f(1.12, 1.06, 0.96) + vec3f(0.009, 0.007, 0.004), smoothstep(-1.4, 0.1, e) * (0.35 + 0.5 * n1.r));
    let patchA = textureSampleGrad(t0, s0, vec2f(d * 0.011, sa * 0.0031), ax * vec2f(0.011, 0.0031), ay * vec2f(0.011, 0.0031)).a;
    let patchy = smoothstep(0.70, 0.72, patchA);
    asp = mix(asp, asp * 0.80, patchy);
    let core = exp(-lo * lo / 2.2);
    let tyre = exp(-sq(abs(lo) - 0.8) / 0.13);
    let rub = clamp((core * 0.55 + tyre * 0.5) * rb * (0.45 + 1.1 * st.r), 0.0, 1.0);
    asp = mix(asp, vec3f(0.026, 0.026, 0.028), rub * 0.85);
    let marb = smoothstep(1.8, 4.2, abs(lo)) * smoothstep(0.62, 0.8, fine) * nr * 0.5;
    asp = mix(asp, vec3f(0.03), marb * rb);
    var R = 0.90 - 0.30 * rub - 0.08 * patchy - 0.12 * crk;
    var na = textureSampleGrad(t1, s1, w * 1.7, gx * 1.7, gy * 1.7).xy * 2.0 - 1.0;
    var nk = 0.5 * nr;
    var wl = 0.0;
    if uDirt <= 0.5 { wl = band(e, -0.24, -0.07, fe); }
    wl *= 0.82 + 0.18 * n2.r;
    wl *= 1.0 - 0.35 * smoothstep(0.55, 0.8, n1.g);
    asp = mix(asp, vec3f(0.78), wl * 0.95);
    R = mix(R, 0.55, wl);
    if from_line < 900.0 {
        let a = -from_line;
        let gl_ = band(from_line, -0.35, 0.35, fs0);
        asp = mix(asp, vec3f(0.85), gl_ * step(e, -0.2));
        if a > 6.0 && a < 172.0 {
            let k = floor((a - 5.0) / 8.0);
            let t = a - 5.0 - k * 8.0;
            let sg = select(-1.0, 1.0, k - 2.0 * floor(k / 2.0) < 0.5);
            let q = abs(d - sg * 3.2);
            let fr = band(t, 0.75, 0.95, fs0) * step(q, 1.25) + band(q, 1.12, 1.25, fd) * band(t, 0.75, 1.9, fs0);
            asp = mix(asp, vec3f(0.82), clamp(fr, 0.0, 1.0) * step(e, -0.3) * 0.92);
        }
    }

    var c = asp;
    if uDirt > 0.5 {
        // Dirt: wheel ruts, pebbles, puddles where wet.
        var md = select(0.0, 1.0, i.c.z > 0.5 && i.c.z < 1.5);
        let sn = select(0.0, 1.0, i.c.z > 1.5);
        md *= smoothstep(0.0, 0.6, -e + 0.4);
        let stk = textureSampleGrad(t0, s0, vec2f(d * 0.55, sa * 0.011), ax * vec2f(0.55, 0.011), ay * vec2f(0.55, 0.011));
        let stk2 = textureSampleGrad(t0, s0, vec2f(d * 1.7 + 0.3, sa * 0.019), ax * vec2f(1.7, 0.019), ay * vec2f(1.7, 0.019));
        var rt = exp(-sq(abs(lo) - 0.82) / 0.16) + 0.55 * exp(-sq(abs(lo + 0.55 * (n3.r - 0.5) * 4.0) - 0.9) / 0.3);
        rt = clamp(rt * (0.55 + 0.7 * stk.r), 0.0, 1.2);
        var drt = mix(uDb, uDa, clamp(0.28 + 0.75 * n1.r + 0.35 * (n3.a - 0.5) + 0.30 * (stk.r - 0.5) + 0.24 * (n2.g - 0.5), 0.0, 1.0));
        drt *= 0.86 + 0.30 * n63;
        let peb = smoothstep(0.62, 0.86, chip) * nr;
        drt = mix(drt, uDa * 1.32, peb * 0.55 * (1.0 - rt * 0.7));
        drt *= 1.0 - 0.30 * rt * (0.6 + 0.5 * stk2.g);
        drt = mix(drt, drt * 1.16 + uDa * 0.05, smoothstep(-1.6, 0.2, e) * (0.4 + 0.5 * n2.r));
        drt = mix(drt, uDa * 1.22 * (0.72 + 0.5 * n1.r + 0.18 * sin(sa * 2.3 + n1.a * 9.0 + d * 0.6) * nr), sn * 0.92);
        var R2 = 0.97 - 0.06 * rt;
        if md > 0.0 {
            let mc = uDb * (0.62 + 0.5 * n2.r);
            drt = mix(drt, mc, md * 0.85);
            let pud = smoothstep(0.50, 0.60, n1.r * 0.55 + n2.a * 0.22 + rt * 0.30 + 0.10 * (n3.g - 0.5)) * md;
            drt = mix(drt, vec3f(0.030, 0.026, 0.020), pud * 0.85);
            R2 = mix(mix(R2, 0.62, md), 0.045, pud);
            nk = nr * mix(1.1, 0.02, pud);
        } else {
            nk = nr * (0.35 + 0.75 * smoothstep(0.35, 0.7, n2.r)) * (1.0 - 0.45 * rt);
        }
        na = textureSampleGrad(t2, s2, w * 0.7, gx * 0.7, gy * 0.7).xy * 2.0 - 1.0;
        var g2 = 0.0;
        if from_line < 900.0 { g2 = band(from_line, -0.35, 0.35, fs0) * step(e, -0.2); }
        c = mix(drt, vec3f(0.72, 0.70, 0.66), g2 * (0.5 + 0.5 * n2.r));
        R = R2;
    }

    // Kerbs.
    let kz = kb * step(0.0, e);
    if kz > 0.02 && e < 2.7 {
        let bl = fract(sa / 2.2);
        let p = smoothstep(0.5 - fbl, 0.5 + fbl, bl) * (1.0 - smoothstep(1.0 - fbl, 1.0, bl));
        var kc = mix(m.user[0].rgb, m.user[1].rgb, p);
        let saw = abs(fract(sa * 1.1) - 0.5) * 2.0;
        kc *= 0.72 + 0.28 * saw + 0.25 * (n2.a - 0.5);
        kc = mix(kc, vec3f(0.05), 0.38 * smoothstep(0.35, 0.8, n1.a) * (1.0 - smoothstep(0.1, 1.2, e)));
        let on = (1.0 - smoothstep(1.3, 1.36, e)) * smoothstep(0.3, 0.6, kb);
        let vg = m.user[2].rgb * (0.7 + 0.4 * n2.r);
        c = mix(mix(asp, vg, step(1.3, e) * step(e, 2.7)), kc, on);
        R = 0.62;
        nk *= 0.4;
    }

    // Grass, gravel, run-off.
    let je = (n1.a - 0.5) * 1.3 + (n2.a - 0.5) * 0.5;
    let edge = select(0.0, 2.6, kb > 0.4);
    let off = smoothstep(edge - 0.02, edge + 0.05, e);
    let gravelN = textureSampleGrad(t3, s3, w * 0.9, gx * 0.9, gy * 0.9).xy;
    let gravelG = textureSampleGrad(t2, s2, w * 0.8, gx * 0.8, gy * 0.8).xy;
    let n55 = textureSampleGrad(t0, s0, w * 0.55, gx * 0.55, gy * 0.55).b;
    let skidA = textureSampleGrad(t0, s0, vec2f(d * 0.09, sa * 0.012), ax * vec2f(0.09, 0.012), ay * vec2f(0.09, 0.012)).a;
    if off > 0.0 {
        var gr = uGrass * (0.62 + 0.62 * n1.r + 0.34 * (n2.g - 0.5) + 0.5 * (n3.a - 0.5));
        gr = mix(gr, uPc, smoothstep(0.60, 0.92, n3.g * 0.5 + n1.a * 0.6) * 0.34);
        gr *= 1.0 + select(0.13, 0.0, uDirt > 0.5) * (step(0.5, fract(sa / 14.0)) - 0.5) * (1.0 - smoothstep(4.0, 30.0, abs(e - 6.0)));
        gr *= 0.72 + 0.5 * n63;
        let dirt = uRock * 0.32 * (0.7 + 0.6 * n2.r);
        gr = mix(gr, dirt, (1.0 - smoothstep(0.1, 0.9, e + je * 0.5 - edge)) * 0.75);
        let gvz = smoothstep(0.46, 0.54, gw + (n1.r - 0.5) * 0.25) * smoothstep(3.1, 3.5, e + je * 0.7);
        let gv = mix(uRock, vec3f(0.62, 0.58, 0.5), 0.35) * (0.42 + 0.6 * n55 + 0.35 * (n1.r - 0.5));
        let rnz = smoothstep(0.46, 0.54, rw) * step(0.3, e);
        var rn = vec3f(0.155, 0.156, 0.16) * (0.74 + 0.34 * n1.a + 0.3 * (n3.r - 0.5) + 0.2 * (fine - 0.5) * nr);
        rn = mix(rn, vec3f(0.05), smoothstep(0.62, 0.8, skidA) * 0.35);
        if uDirt > 0.5 {
            rn = mix(uDb, uDa, clamp(0.35 + 0.7 * n1.r + 0.4 * (n2.a - 0.5), 0.0, 1.0)) * (0.85 + 0.3 * n63);
        }
        var o = mix(gr, gv, gvz);
        var oR = mix(0.95, 0.98, gvz);
        var on2 = mix(gravelN, gravelG, gvz) * 2.0 - 1.0;
        var ok = mix(0.95, 1.3, gvz) * (0.25 + 0.75 * nr);
        if rnz > 0.0 {
            o = mix(o, rn, rnz);
            oR = mix(oR, 0.86, rnz);
            on2 = mix(on2, na, rnz);
            ok = mix(ok, 0.5 * nr, rnz);
        }
        // Pit lane paint.
        if from_line > uPit.z - 40.0 && from_line < uPit.w + 40.0 && sd > 0.5 && uDirt < 0.5 {
            var ln = band(e, uPit.x + 4.9, uPit.x + 5.05, fe) + band(e, uPit.x + 0.55, uPit.x + 0.68, fe) * step(uPit.z, from_line) * step(from_line, uPit.w);
            ln += band(e, uPit.x + 5.6, uPit.x + 12.4, fe) * band(abs(fract(from_line / 12.0) - 0.5) * 12.0, 0.0, 0.09, fs0);
            o = mix(o, vec3f(0.8), clamp(ln, 0.0, 1.0) * 0.85);
        }
        c = mix(c, o, off);
        R = mix(R, oR, off);
        na = mix(na, on2, off);
        nk = mix(nk, ok, off);
    }
    (*s).base = vec4f(c, 1.0);
    (*s).roughness = clamp(R, 0.05, 1.0);
    (*s).normal = normalize(normalize(i.normal) + vec3f(na.x, 0.0, -na.y) * nk);
}

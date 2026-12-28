// Canyon walls, mesas and arches (offscene.js 'rock'), world-space mesh,
// vertex colored, double sided. textures: 0 noise, 2 gravel normals (slot 2
// so the standard normal mapping of slot 1 stays off).

fn hash1(x: f32) -> f32 {
    return fract(sin(x * 91.7) * 4373.1);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let p = i.local;
    let a = abs(normalize(i.local_normal));
    let side = select(p.x, p.z, a.x > a.z);
    let q = mix(vec2f(side, p.y), p.xz, step(0.72, a.y));
    let dist = length(i.world);
    let nr = 1.0 - smoothstep(25.0, 140.0, dist);
    let n1 = textureSample(t0, s0, q * 0.031);
    let n2 = textureSample(t0, s0, q * 0.17 + 0.3);
    let n3 = textureSample(t0, s0, vec2f(side * 0.022, p.y * 0.31));
    let n4 = textureSample(t0, s0, q * 0.8);
    let st = p.y * 0.62 + (n1.r - 0.5) * 1.5 + (n3.a - 0.5) * 0.9;
    let l = abs(fract(st) - 0.5) * 2.0;
    let lay = smoothstep(0.0, 0.28, l);
    let ck = abs(textureSample(t0, s0, vec2f(side * 0.045, p.y * 0.013)).r - 0.5);
    let crk = smoothstep(0.0, 0.028, ck);
    // Slot 0 is the noise, so the standard map multiply in base is discarded.
    var c = m.color.rgb * i.color.rgb * (0.66 + 0.55 * n1.r + 0.34 * (n2.a - 0.5) + 0.30 * (n4.g - 0.5) * nr)
        * mix(0.62, 1.05, lay) * mix(0.55, 1.0, crk) * (0.8 + 0.4 * hash1(floor(st)));
    let gy = dot(c, vec3f(0.33));
    c = mix(vec3f(gy), c, 0.86);
    let e = textureSample(t2, s2, q * 0.33).xy * 2.0 - 1.0;
    let e2 = textureSample(t2, s2, q * 0.09 + 0.4).xy * 2.0 - 1.0;
    let t = e * 0.7 * nr + e2 * 0.75;
    var bump = select(vec3f(t.x, t.y, 0.0), vec3f(0.0, t.y, t.x), a.x > a.z);
    if a.y > 0.72 {
        bump = vec3f(t.x, 0.0, t.y);
    }
    bump.y -= (1.0 - lay) * 0.5;
    (*s).base = vec4f(c, 1.0);
    (*s).normal = normalize((*s).normal + bump);
}

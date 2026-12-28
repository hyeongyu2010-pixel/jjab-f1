// Distant ground and mountains (scenery.js 'back'). Mesh is in world space,
// vertex colored. user[0].x: snow line height. textures: 0 noise.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let p = i.local;
    let a = textureSample(t0, s0, p.xz * 0.0011);
    let b = textureSample(t0, s0, p.xz * 0.0067);
    let r = textureSample(t0, s0, vec2f(p.x + p.z, p.y * 2.2) * 0.0031);
    let q = p.xz * 0.0042;
    let h0 = textureSample(t0, s0, q).r;
    let hx = textureSample(t0, s0, q + vec2f(0.004, 0.0)).r;
    let hz = textureSample(t0, s0, q + vec2f(0.0, 0.004)).r;
    let up = normalize(i.local_normal).y;
    // Slot 0 is the noise, so the standard map multiply in base is discarded.
    var c = m.color.rgb * i.color.rgb * (0.62 + 0.5 * a.r + 0.36 * (b.a - 0.5) + 0.5 * (r.a - 0.5) * (1.0 - up));
    let snow = smoothstep(-60.0, 140.0, p.y - m.user[0].x + (a.a - 0.5) * 420.0 + (b.r - 0.5) * 160.0)
        * smoothstep(0.52, 0.74, up + (b.a - 0.5) * 0.22);
    c = mix(c, vec3f(0.74, 0.77, 0.82), snow);
    (*s).base = vec4f(c, 1.0);
    (*s).normal = normalize(normalize(i.normal) - vec3f(hx - h0, 0.0, hz - h0) * 3.0);
}

// Cast concrete of bridges and underpasses, coloured per vertex.
// textures: 0 noise

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let w = i.world + g.camera.xyz;
    let n = abs(normalize(i.normal));
    let q = select(vec2f(w.x + w.z, w.y), w.xz, n.y > 0.6);
    let gx = dpdx(q);
    let gy = dpdy(q);
    let n1 = textureSampleGrad(t0, s0, q * vec2f(0.05, 0.02), gx * vec2f(0.05, 0.02), gy * vec2f(0.05, 0.02));
    let n2 = textureSampleGrad(t0, s0, q * 0.4, gx * 0.4, gy * 0.4);
    let fw = max(length(gx), length(gy));
    var c = i.color.rgb * (0.78 + 0.34 * n1.r + 0.2 * (n2.g - 0.5));
    // formwork joints and rain streaks
    let seam = abs(fract(q.x / 4.0) - 0.5) * 4.0;
    c *= 1.0 - 0.28 * (1.0 - smoothstep(0.0, 0.03 + fw, 2.0 - seam)) * (1.0 - smoothstep(0.1, 0.8, fw));
    let streak = textureSampleGrad(t0, s0, q * vec2f(0.31, 0.012), gx * vec2f(0.31, 0.012), gy * vec2f(0.31, 0.012)).a;
    c *= 1.0 - 0.3 * smoothstep(0.55, 0.85, streak) * (1.0 - n.y);
    (*s).base = vec4f(c, 1.0);
}

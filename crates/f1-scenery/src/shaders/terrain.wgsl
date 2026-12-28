// Terrain grid (scenery.js 'terr'). extra a.x: tree density around the point.
// user as road.wgsl ([3] turf, [4] rock, [5] verge tint).
// textures: 0 noise, 1 grass normals

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let w = i.world.xz + g.camera.xz;
    let gx = dpdx(i.world.xz);
    let gy = dpdy(i.world.xz);
    let dist = length(i.world);
    let nr = 1.0 - smoothstep(20.0, 110.0, dist);
    let n1 = textureSampleGrad(t0, s0, w * 0.017, gx * 0.017, gy * 0.017);
    let n2 = textureSampleGrad(t0, s0, w * 0.11, gx * 0.11, gy * 0.11);
    let n3 = textureSampleGrad(t0, s0, w * 0.0029, gx * 0.0029, gy * 0.0029);
    let n4 = textureSampleGrad(t0, s0, w * 0.6, gx * 0.6, gy * 0.6);
    var col = m.user[3].rgb * (0.56 + 0.7 * n1.r + 0.5 * (n3.a - 0.5) + 0.32 * (n2.g - 0.5));
    col = mix(col, m.user[5].rgb, smoothstep(0.56, 0.9, n3.g * 0.45 + n1.a * 0.65) * 0.4);
    col *= 0.7 + 0.55 * n4.g;
    let sl = 1.0 - normalize(i.normal).y;
    col = mix(col, m.user[4].rgb * (0.35 + 0.4 * n2.a), smoothstep(0.16, 0.34, sl + (n1.a - 0.5) * 0.12));
    let t = clamp(i.a.x, 0.0, 1.0);
    col = mix(col, vec3f(0.045, 0.05, 0.022) * (0.6 + 0.9 * n2.r), t * 0.78);
    let na = textureSampleGrad(t1, s1, w * 0.7, gx * 0.7, gy * 0.7).xy * 2.0 - 1.0;
    (*s).base = vec4f(col, 1.0);
    (*s).normal = normalize(normalize(i.normal) + vec3f(na.x, 0.0, -na.y) * (0.25 + 0.8 * nr));
}

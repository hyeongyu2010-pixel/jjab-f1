// Sea and river plane (scenery.js 'water'). textures: 2 ripple normals (slot 2
// so the standard normal mapping of slot 1 stays off).

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let w = i.world.xz + g.camera.xz;
    let t = g.camera.w;
    let n = textureSample(t2, s2, w * 0.018 + t * 0.006).xy
        + textureSample(t2, s2, w * 0.047 - t * 0.009).xy - 1.0;
    (*s).normal = normalize((*s).normal + vec3f(n.x, 0.0, n.y) * 0.35);
}

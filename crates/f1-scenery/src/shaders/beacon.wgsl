// Map target light column (bigmap.js), additive. Local y: 0..46 m.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let h = i.local.y;
    let fade = pow(max(1.0 - h / 46.0, 0.0), 2.0) * (0.55 + 0.25 * sin(h * 1.6 - g.camera.w * 7.0));
    (*s).base = vec4f(vec3f(0.10, 0.42, 1.3) * fade, 0.0);
    (*s).emissive = vec3f(0.0);
    (*s).unlit = true;
    (*s).fog = false;
}

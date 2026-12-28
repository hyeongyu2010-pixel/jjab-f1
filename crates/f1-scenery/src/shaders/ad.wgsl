// Advertising boards (scenery.js 'ad'): the front face of the strip is bare
// metal, the print is on the back. textures: 0 ad sheet.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    // The geometric normal faces the camera on front faces.
    if dot(i.normal, i.world) < 0.0 {
        (*s).base = vec4f(0.34, 0.35, 0.36, (*s).base.a);
    }
}

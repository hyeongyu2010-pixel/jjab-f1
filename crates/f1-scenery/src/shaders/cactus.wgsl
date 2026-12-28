// Saguaro ribs (offscene.js 'cactus'), from the object-space normal.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let a = atan2(i.local_normal.z, i.local_normal.x);
    let rib = 0.55 + 0.6 * smoothstep(-0.3, 0.6, cos(a * 11.0));
    (*s).base = vec4f((*s).base.rgb * rib, (*s).base.a);
}

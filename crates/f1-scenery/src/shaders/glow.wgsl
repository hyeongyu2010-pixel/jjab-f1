// Signs, lamps and lit rooms: brighter at night.
// user[0]: how many times the glow grows, how much of the colour is added.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let k = m.user[0].xy * g.night.x;
    (*s).emissive = (*s).emissive * (1.0 + k.x) + (*s).base.rgb * k.y;
}

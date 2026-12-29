// Everything else: snow on upward faces, a wet film in the rain. Cars get a
// thinner cover that grows with the snow depth.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    base_hook(s, i);
    if (*s).unlit || (*s).base.a < 0.05 { return; }
    let w = i.world.xz + g.camera.xz;
    let wet = g.weather.y;
    (*s).base = vec4f((*s).base.rgb * (1.0 - 0.2 * wet), (*s).base.a);
    (*s).roughness = mix((*s).roughness, (*s).roughness * 0.45, wet);
    let top = smoothstep(0.55, 0.9, normalize(i.normal).y + (wx_noise(w * 2.3) - 0.5) * 0.3);
    if WX_COVER >= 1.0 { wx_frost(s, i, w); }
    let depth = smoothstep(0.0, 0.9, g.weather.x);
    if WX_COVER >= 1.0 {
        wx_snow(s, i, w, top * depth);
    } else {
        // cars move: a smooth coat only, since world-space grain would crawl
        // and speckle on them
        let k = smoothstep(0.65, 0.95, normalize(i.normal).y) * depth * WX_COVER;
        (*s).base = vec4f(mix((*s).base.rgb, vec3f(0.78, 0.81, 0.87), k), (*s).base.a);
        (*s).roughness = mix((*s).roughness, 0.7, k);
        (*s).clearcoat *= 1.0 - k;
    }
}

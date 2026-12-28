// The ground beside the track: snow by slope, dark and wet in the rain.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    base_hook(s, i);
    let w = i.world.xz + g.camera.xz;
    let wet = g.weather.y;
    (*s).base = vec4f((*s).base.rgb * (1.0 - 0.35 * wet), 1.0);
    (*s).roughness = mix((*s).roughness, 0.6, wet * 0.5);
    let steep = normalize(i.normal).y + (wx_noise(w * 0.11) - 0.5) * 0.25;
    let ragged = (wx_noise(w * 0.45) - 0.5) * 0.3;
    wx_frost(s, i, w);
    wx_snow(s, i, w, smoothstep(0.02, 0.4, g.weather.x + ragged * step(0.02, g.weather.x)) * smoothstep(0.62, 0.86, steep));
}

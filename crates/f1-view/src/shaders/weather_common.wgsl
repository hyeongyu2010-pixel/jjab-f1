// Shared by the weather variants of the surface hooks. `base_hook` (the dry
// surface) is defined before this file.

fn wx_hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn wx_noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(wx_hash(i), wx_hash(i + vec2f(1.0, 0.0)), f.x),
        mix(wx_hash(i + vec2f(0.0, 1.0)), wx_hash(i + vec2f(1.0, 1.0)), f.x), f.y);
}

// Snow cover `k` over the surface. `w` is the world xz position.
fn wx_snow(s: ptr<function, Surface>, i: VsOut, w: vec2f, k: f32) {
    if k <= 0.0 { return; }
    let n = (*s).normal;
    let v = normalize(-i.world);
    let fine = 1.0 - smoothstep(8.0, 45.0, length(i.world));
    // lumpy drifts
    let e = 0.35;
    let h = wx_noise(w * 1.9) + 0.35 * wx_noise(w * 7.0);
    let hx = wx_noise((w + vec2f(e, 0.0)) * 1.9) + 0.35 * wx_noise((w + vec2f(e, 0.0)) * 7.0);
    let hz = wx_noise((w + vec2f(0.0, e)) * 1.9) + 0.35 * wx_noise((w + vec2f(0.0, e)) * 7.0);
    let bumped = normalize(n + vec3f(h - hx, 0.0, h - hz) * 0.35 * fine);
    // hollows are bluer: light scattered inside the snow
    let hollow = 1.0 - clamp(h * 0.75, 0.0, 1.0);
    let white = mix(vec3f(0.80, 0.83, 0.88), vec3f(0.56, 0.66, 0.84), hollow * 0.45);
    (*s).base = vec4f(mix((*s).base.rgb, white, k), (*s).base.a);
    (*s).roughness = mix((*s).roughness, 0.72, k);
    (*s).metalness *= 1.0 - k;
    (*s).clearcoat *= 1.0 - k;
    (*s).normal = normalize(mix(n, bumped, k));
    // subsurface glow on the side away from the sun
    let away = 1.0 - clamp(dot((*s).normal, g.sun.xyz), 0.0, 1.0);
    (*s).emissive += vec3f(0.012, 0.022, 0.045) * away * k;
    // sparkle: a few ice crystals that catch the eye
    let cell = floor(w * 45.0);
    let facet = normalize(vec3f(wx_hash(cell) - 0.5, 0.45, wx_hash(cell + 17.0) - 0.5));
    let glint = pow(max(dot(reflect(-v, facet), g.sun.xyz), 0.0), 60.0);
    (*s).emissive += g.sun_color.rgb * glint * step(0.93, wx_hash(cell + 5.0)) * fine * k * 0.5;
}

// Upright rock, walls and trunks: snow caught on ledges and a thin rime.
fn wx_frost(s: ptr<function, Surface>, i: VsOut, w: vec2f) {
    let depth = g.weather.x;
    if depth <= 0.0 { return; }
    let h = i.world.y + g.camera.y;
    let ledge = smoothstep(0.55, 0.72, wx_noise(vec2f((w.x + w.y) * 0.05, h * 0.9)));
    let grain = wx_noise(vec2f((w.x - w.y) * 2.1, h * 3.0));
    let upright = 1.0 - smoothstep(0.55, 0.85, normalize(i.normal).y);
    let k = depth * upright * (0.22 + 0.55 * ledge * (0.5 + grain));
    (*s).base = vec4f(mix((*s).base.rgb, vec3f(0.66, 0.71, 0.8), clamp(k, 0.0, 0.85)), (*s).base.a);
}

// Mirror the surroundings: puddles and ice use the reflection cube when there
// is one, the environment light otherwise.
fn wx_mirror(s: ptr<function, Surface>, i: VsOut, k: f32) {
    if g.fog_sun.w < 0.5 { return; }
    let v = normalize(-i.world);
    let n = (*s).normal;
    let r = reflect(-v, n);
    let seen = textureSampleLevel(probe_map, env_sampler, vec3f(-r.x, r.y, r.z), 0.0).rgb;
    let fr = 0.02 + 0.98 * pow(1.0 - clamp(dot(v, n), 0.0, 1.0), 5.0);
    (*s).specular_override = vec4f(seen * fr, clamp(k, 0.0, 1.0));
}

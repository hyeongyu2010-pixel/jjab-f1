// The dirt track under weather. extra a: d (lateral m, + left), s (m along).
// `weather_map` holds [snow, wet, pack, ice] per 1.5 m x 4 m cell.

fn wx_cell(x: i32, y: i32) -> vec4f {
    let rows = i32(g.weather.w);
    return textureLoad(weather_map, vec2i(clamp(x, 0, 15), ((y % rows) + rows) % rows), 0);
}

// Bilinear over cell centres. `p` is (bin, row) in cell units.
fn wx_ground(p: vec2f) -> vec4f {
    let q = p - 0.5;
    let i = vec2i(floor(q));
    let f = fract(q);
    return mix(mix(wx_cell(i.x, i.y), wx_cell(i.x + 1, i.y), f.x),
        mix(wx_cell(i.x, i.y + 1), wx_cell(i.x + 1, i.y + 1), f.x), f.y);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    base_hook(s, i);
    if g.weather.w < 1.0 { return; }
    let d = i.a.x;
    let along = i.a.y;
    let w = i.world.xz + g.camera.xz;
    let p = vec2f(d / 1.5 + 8.0, along / 4.0);
    let c = wx_ground(p);
    let wet = c.y;
    // derivatives for the rut normals, outside the branches
    let dp1 = dpdx(i.world);
    let dp2 = dpdy(i.world);
    let across = dp1 * dpdx(d) + dp2 * dpdy(d);
    let pack = c.z;
    // wheels run in two grooves where a car has passed
    let lane = fract((d + 0.75) / 1.5) - 0.5;
    let groove = exp(-pow((abs(lane) - 0.27) / 0.09, 2.0));
    // the road itself is driven on: two worn lines that wander a little
    let wander = (wx_noise(vec2f(along * 0.035, 3.0)) - 0.5) * 1.6;
    let line = abs(abs(d - wander) - 0.85);
    let worn = exp(-pow(line / 0.28, 2.0)) * (0.55 + 0.45 * wx_noise(w * 0.6));
    let rut = max(pack * groove, worn * 0.75);

    // wet dirt darkens and shines; puddles in the hollows and ruts
    let hollow = wx_noise(w * 0.23) * 0.7 + wx_noise(w * 0.9) * 0.3 + rut * 0.25;
    let puddle = smoothstep(0.62, 0.70, hollow) * smoothstep(0.35, 0.8, wet) * (1.0 - step(0.05, c.x));
    let dark = 1.0 - 0.45 * wet;
    (*s).base = vec4f((*s).base.rgb * dark, 1.0);
    (*s).roughness = mix((*s).roughness, 0.45, wet * 0.8);
    (*s).base = vec4f(mix((*s).base.rgb, vec3f(0.018, 0.016, 0.013), puddle), 1.0);
    (*s).roughness = mix((*s).roughness, 0.04, puddle);
    (*s).normal = normalize(mix((*s).normal, normalize(i.normal), puddle));
    if puddle > 0.01 { wx_mirror(s, i, puddle); }

    // snow by depth, thinner where it is packed
    let ragged = (wx_noise(w * 1.3) - 0.5) * 0.35;
    let cover = smoothstep(0.02, 0.3, c.x + ragged * step(0.02, c.x));
    wx_snow(s, i, w, cover * (1.0 - 0.35 * rut));
    if cover > 0.0 {
        // compacted, greyer tracks, with the groove walls from the gradient
        // dirt shows through where the wheels dig deepest
        let soil = vec3f(0.16, 0.12, 0.09);
        let grey = mix(vec3f(0.36, 0.38, 0.42), soil,
            smoothstep(0.45, 0.95, rut * (0.4 + wx_noise(w * 2.7))));
        (*s).base = vec4f(mix((*s).base.rgb, grey, clamp(rut * 0.9, 0.0, 1.0) * cover), 1.0);
        (*s).roughness = mix((*s).roughness, 0.45, rut * cover);
        let out = d - wander;
        let slope = sign(lane) * (abs(lane) - 0.27) / 0.09 * groove * pack * cover
            + sign(out) * (abs(out) - 0.85) / 0.28 * worn * 0.7 * cover;
        // `across` is the lateral axis in world space
        let len = length(across);
        if len > 0.0 {
            (*s).normal = normalize((*s).normal - across / len * clamp(slope, -1.0, 1.0) * 0.45);
        }
    }

    // glossy ice patches
    // dark blue glass with a frosted white rim: unlike anything else on the road
    let sheet = c.w + (wx_noise(w * 0.8) - 0.5) * 0.3;
    let ice = smoothstep(0.42, 0.58, sheet);
    let rim = smoothstep(0.16, 0.34, sheet) * (1.0 - ice);
    (*s).base = vec4f(mix((*s).base.rgb, vec3f(0.85, 0.92, 1.0), rim), 1.0);
    if ice > 0.0 {
        let streak = wx_noise(vec2f(d * 0.6, along * 2.5));
        let glass = mix(vec3f(0.008, 0.05, 0.1), vec3f(0.04, 0.14, 0.24), wx_noise(w * 0.9));
        (*s).base = vec4f(mix((*s).base.rgb, glass, ice), 1.0);
        (*s).roughness = mix((*s).roughness, 0.05, ice);
        (*s).normal = normalize(mix((*s).normal, normalize(i.normal), ice));
        (*s).emissive *= 1.0 - ice;
        // the sky lies in it, strongest far ahead, where the warning is needed
        let v = normalize(-i.world);
        let graze = pow(1.0 - clamp(dot(v, (*s).normal), 0.0, 1.0), 3.0);
        (*s).emissive += (g.fog_color.rgb * vec3f(0.55, 0.85, 1.15) * (0.05 + 0.22 * graze)
            + vec3f(0.25, 0.4, 0.5) * smoothstep(0.72, 0.95, streak) * 0.35) * ice;
        wx_mirror(s, i, ice);
    }
}

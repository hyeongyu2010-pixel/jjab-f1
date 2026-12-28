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
    let rut = pack * groove;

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
        let grey = vec3f(0.34, 0.36, 0.39);
        (*s).base = vec4f(mix((*s).base.rgb, grey, clamp(rut * 0.85, 0.0, 1.0) * cover), 1.0);
        (*s).roughness = mix((*s).roughness, 0.45, rut * cover);
        let slope = sign(lane) * (abs(lane) - 0.27) / 0.09 * groove * pack * cover;
        // `across` is the lateral axis in world space
        let len = length(across);
        if len > 0.0 {
            (*s).normal = normalize((*s).normal - across / len * clamp(slope, -1.0, 1.0) * 0.45);
        }
    }

    // glossy ice patches
    let ice = smoothstep(0.35, 0.65, c.w + (wx_noise(w * 0.8) - 0.5) * 0.4) * (1.0 - 0.5 * rut);
    if ice > 0.0 {
        (*s).base = vec4f(mix((*s).base.rgb, vec3f(0.16, 0.24, 0.32) + 0.1 * wx_noise(w * 5.0), ice * 0.85), 1.0);
        (*s).roughness = mix((*s).roughness, 0.06, ice);
        (*s).normal = normalize(mix((*s).normal, normalize(i.normal), ice * 0.9));
        wx_mirror(s, i, ice);
    }
}

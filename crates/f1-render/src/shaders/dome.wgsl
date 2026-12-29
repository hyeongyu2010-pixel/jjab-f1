// sky.js DOME_FS, drawn as a full-screen triangle behind the opaque scene.
@group(0) @binding(5) var sky_map: texture_2d<f32>;
@group(0) @binding(6) var sky_sampler: sampler;

struct DomeOut {
    @builtin(position) clip: vec4f,
    @location(0) ndc: vec2f,
}

@vertex
fn vs_dome(@builtin(vertex_index) i: u32) -> DomeOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    // Depth 0 is the far plane with reversed depth.
    return DomeOut(vec4f(p, 0.0, 1.0), p);
}

fn sky_color(d: vec3f, disc: bool) -> vec3f {
    let uv = vec2f(atan2(d.z, d.x) / 6.2831853 + 0.5, sqrt(max(d.y, 0.0)));
    let s = textureSampleLevel(sky_map, sky_sampler, uv, 0.0);
    var c = s.rgb;
    let mu = dot(d, g.sun.xyz);
    let dark = clamp(g.night.x * 2.0 - 1.0, 0.0, 1.0);
    if disc && dark > 0.0 {
        c += vec3f(0.92, 0.95, 1.0) * s.a * s.a
            * (smoothstep(0.99992, 0.99995, mu) * 2.4 + pow(max(mu, 0.0), 900.0) * 0.05);
        let p = d * 190.0;
        let cell = floor(p);
        let h = fract(sin(vec3f(dot(cell, vec3f(127.1, 311.7, 74.7)), dot(cell, vec3f(269.5, 183.3, 246.1)), dot(cell, vec3f(113.5, 271.9, 124.6)))) * 43758.5453);
        let star = 1.0 - smoothstep(0.05, 0.16, length(p - cell - 0.25 - 0.5 * h));
        c += vec3f(0.85, 0.92, 1.0) * star * step(0.965, h.x) * (0.15 + 0.6 * h.y * h.y) * s.a * smoothstep(0.03, 0.35, d.y);
    } else if disc {
        c += vec3f(1.0, 0.93, 0.82) * s.a * s.a
            * (smoothstep(0.99996, 0.999975, mu) * 160.0 + pow(max(mu, 0.0), 2600.0) * 5.0 + pow(max(mu, 0.0), 320.0) * 0.5);
    }
    if d.y < 0.0 {
        c = mix(c, g.ground.rgb, smoothstep(0.0, 0.05, -d.y));
    }
    return c;
}

@fragment
fn fs_dome(i: DomeOut) -> @location(0) vec4f {
    // The unprojected point is already relative to the camera.
    let p = g.inv_view_proj * vec4f(i.ndc, 1.0, 1.0);
    let d = normalize(p.xyz / p.w);
    var c = sky_color(d, g.weather.z < 0.5);
    // an overcast sky keeps the clouds' shapes, without their colour
    let lum = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    let grey = vec3f(0.24, 0.26, 0.29) + lum * 0.45;
    c = mix(c, mix(grey, g.fog_color.rgb, 1.0 - smoothstep(0.0, 0.35, d.y)), g.weather.z);
    return vec4f(c, 1.0);
}

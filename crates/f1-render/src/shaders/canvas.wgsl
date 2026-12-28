// 2D shapes in sRGB space, straight alpha.
@group(0) @binding(0) var<uniform> screen: vec4f;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var ramps: texture_2d<f32>;
@group(0) @binding(3) var image: texture_2d<f32>;
@group(0) @binding(4) var samp: sampler;

struct Vertex {
    @location(0) position: vec2f,
    @location(1) local: vec2f,
    @location(2) color: vec4f,
    @location(3) shape: vec4f,
    @location(4) uv: vec2f,
    @location(5) clip: vec4f,
    @location(6) clip_radius: f32,
    @location(7) mode: u32,
    @location(8) row: u32,
}

struct VsOut {
    @builtin(position) position: vec4f,
    @location(0) local: vec2f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) shape: vec4f,
    @location(3) uv: vec2f,
    @location(4) @interpolate(flat) clip: vec4f,
    @location(5) @interpolate(flat) clip_radius: f32,
    @location(6) @interpolate(flat) mode: u32,
    @location(7) @interpolate(flat) row: u32,
}

@vertex
fn vs(v: Vertex) -> VsOut {
    let p = v.position / screen.xy * 2.0 - 1.0;
    return VsOut(vec4f(p.x, -p.y, 0.0, 1.0), v.local, v.color, v.shape, v.uv, v.clip, v.clip_radius, v.mode, v.row);
}

fn box_distance(p: vec2f, half: vec2f, radius: f32) -> f32 {
    let q = abs(p) - half + radius;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

fn ramp(t: f32, row: u32) -> vec4f {
    let u = (clamp(t, 0.0, 1.0) * 255.0 + 0.5) / 256.0;
    return textureSampleLevel(ramps, samp, vec2f(u, (f32(row) + 0.5) / 256.0), 0.0);
}

@fragment
fn fs(i: VsOut) -> @location(0) vec4f {
    var color = i.color;
    var mode = i.mode;
    let width = fwidth(i.local);
    // Glyphs carry the paint mode in the upper row bits and its
    // coordinate in `local`.
    var coord = i.uv;
    let row = i.row & 0xffffu;
    var paint = mode;
    if mode == 3u {
        paint = i.row >> 16u;
        coord = i.local;
        color.a *= textureSampleLevel(atlas, samp, i.uv, 0.0).r;
    }
    if paint == 1u {
        color *= ramp(coord.x, row);
    } else if paint == 2u {
        var inner = i.shape.z;
        if mode == 3u { inner = 0.0; }
        color *= ramp(length(coord) - inner, row);
    } else if mode == 4u {
        color *= textureSampleLevel(image, samp, i.uv, 0.0);
    }
    if i.shape.x > 0.0 {
        var d = box_distance(i.local, i.shape.xy, i.shape.z);
        if i.shape.w > 0.0 { d = abs(d) - i.shape.w * 0.5; }
        let pixel = max(max(width.x, width.y), 1e-4);
        color.a *= clamp(0.5 - d / pixel, 0.0, 1.0);
    }
    let half = (i.clip.zw - i.clip.xy) * 0.5;
    let clip = box_distance(i.position.xy - (i.clip.xy + half), half, i.clip_radius);
    color.a *= clamp(0.5 - clip, 0.0, 1.0);
    return color;
}

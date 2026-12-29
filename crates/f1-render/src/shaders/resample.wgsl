// The composite filtered to an output of another size: an area average when
// shrinking, Catmull-Rom when enlarging. The source is sRGB, so both work on
// linear light.
@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var lin: sampler;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return VsOut(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

fn tap(x: f32, y: f32) -> vec3f { return textureSampleLevel(t, lin, vec2f(x, y), 0.0).rgb; }

@fragment
fn fs(i: VsOut) -> @location(0) vec4f {
    let dims = vec2f(textureDimensions(t));
    // source texels per output pixel
    let ratio = fwidth(i.uv) * dims;
    if max(ratio.x, ratio.y) > 1.001 {
        // bilinear taps at most one texel apart over the pixel's footprint
        let n = vec2u(clamp(ceil(ratio - 0.001), vec2f(1.0), vec2f(4.0)));
        var c = vec3f(0.0);
        for (var y = 0u; y < n.y; y++) {
            for (var x = 0u; x < n.x; x++) {
                let o = (vec2f(f32(x), f32(y)) + 0.5) / vec2f(n) - 0.5;
                let p = i.uv + o * ratio / dims;
                c += tap(p.x, p.y);
            }
        }
        return vec4f(c / f32(n.x * n.y), 1.0);
    }
    // Catmull-Rom in nine bilinear taps
    let pos = i.uv * dims;
    let base = floor(pos - 0.5) + 0.5;
    let f = pos - base;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let a = (base - 1.0) / dims;
    let b = (base + w2 / w12) / dims;
    let d = (base + 2.0) / dims;
    let c = (tap(a.x, a.y) * w0.x + tap(b.x, a.y) * w12.x + tap(d.x, a.y) * w3.x) * w0.y
        + (tap(a.x, b.y) * w0.x + tap(b.x, b.y) * w12.x + tap(d.x, b.y) * w3.x) * w12.y
        + (tap(a.x, d.y) * w0.x + tap(b.x, d.y) * w12.x + tap(d.x, d.y) * w3.x) * w3.y;
    return vec4f(max(c, vec3f(0.0)), 1.0);
}

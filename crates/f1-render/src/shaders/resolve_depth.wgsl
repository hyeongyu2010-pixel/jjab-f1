// Copies the first depth sample into an r32float texture for the post passes.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@group(0) @binding(0) var single: texture_depth_2d;
@group(0) @binding(1) var multi: texture_depth_multisampled_2d;

@fragment
fn fs_single(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return vec4f(textureLoad(single, vec2i(p.xy), 0), 0.0, 0.0, 1.0);
}

@fragment
fn fs_multi(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return vec4f(textureLoad(multi, vec2i(p.xy), 0), 0.0, 0.0, 1.0);
}

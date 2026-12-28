// three.js r180 PMREMGenerator: render the sky into LOD 0 of the cube-UV atlas,
// then fill the other LODs with its separable spherical Gaussian blur.
struct Region {
    origin: vec4f,   // region x, y in the atlas, face size, mip level of the source
    blur: vec4f,     // dTheta, sample count, latitudinal, unused
    pole: vec4f,
    weights: array<vec4f, 5>,
}
@group(1) @binding(0) var<uniform> r: Region;
@group(1) @binding(1) var source: texture_2d<f32>;
@group(1) @binding(2) var source_sampler: sampler;

@vertex
fn vs_region(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn face_direction(uv_in: vec2f, face: i32) -> vec3f {
    let uv = 2.0 * uv_in - 1.0;
    switch face {
        case 0: { return vec3f(1.0, uv.y, uv.x); }
        case 1: { return vec3f(-uv.x, 1.0, -uv.y); }
        case 2: { return vec3f(-uv.x, uv.y, 1.0); }
        case 3: { return vec3f(-1.0, uv.y, -uv.x); }
        case 4: { return vec3f(-uv.x, -1.0, uv.y); }
        default: { return vec3f(uv.x, uv.y, -1.0); }
    }
}

// The direction stored at a fragment: faces 0..2 on the lower rows, 3..5 above,
// with a one texel border on each side.
fn output_direction(frag: vec2f) -> vec3f {
    let size = r.origin.z;
    let local = frag - r.origin.xy;
    let col = min(floor(local.x / size), 2.0);
    let row = min(floor(local.y / size), 1.0);
    let t = local / size - vec2f(col, row);
    let uv = (t * size - 1.0) / (size - 2.0);
    return face_direction(uv, i32(row) * 3 + i32(col));
}

@fragment
fn fs_sky(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let d = normalize(output_direction(frag.xy));
    return vec4f(sky_color(d, false), 1.0);
}

fn weight(i: i32) -> f32 {
    return r.weights[i / 4][i % 4];
}

fn get_sample(d: vec3f, theta: f32, axis: vec3f) -> vec3f {
    let c = cos(theta);
    let s = d * c + cross(axis, d) * sin(theta) + axis * dot(axis, d) * (1.0 - c);
    return bilinear_cube_uv(source, source_sampler, s, r.origin.w);
}

@fragment
fn fs_blur(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let d = output_direction(frag.xy);
    var axis = r.pole.xyz;
    if r.blur.z < 0.5 { axis = cross(r.pole.xyz, d); }
    if all(axis == vec3f(0.0)) { axis = vec3f(d.z, 0.0, -d.x); }
    axis = normalize(axis);
    var color = weight(0) * get_sample(d, 0.0, axis);
    let samples = i32(r.blur.y);
    for (var i = 1; i < 20; i++) {
        if i >= samples { break; }
        let theta = r.blur.x * f32(i);
        color += weight(i) * get_sample(d, -theta, axis);
        color += weight(i) * get_sample(d, theta, axis);
    }
    return vec4f(color, 1.0);
}

// Test stand-in for the declarations f1-render puts in front of a hook.
struct Globals {
    view_proj: mat4x4f,
    view: mat4x4f,
    inv_view_proj: mat4x4f,
    camera: vec4f,
    sun: vec4f,
    sun_color: vec4f,
    fog_color: vec4f,
    fog_sun: vec4f,
    ground: vec4f,
    shadow: vec4f,
    cascade: array<vec4f, 4>,
    shadow_matrix: array<mat4x4f, 4>,
    weather: vec4f,
    wind: vec4f,
    night: vec4f,
}
@group(0) @binding(0) var<uniform> g: Globals;

struct MaterialU {
    color: vec4f,
    emissive_rough: vec4f,
    params: vec4f,
    uv: vec4f,
    flags: vec4u,
    user: array<vec4f, 8>,
}
@group(1) @binding(0) var<uniform> m: MaterialU;
@group(1) @binding(1) var t0: texture_2d<f32>;
@group(1) @binding(2) var t1: texture_2d<f32>;
@group(1) @binding(3) var t2: texture_2d<f32>;
@group(1) @binding(4) var t3: texture_2d<f32>;
@group(1) @binding(5) var s0: sampler;
@group(1) @binding(6) var s1: sampler;
@group(1) @binding(7) var s2: sampler;
@group(1) @binding(8) var s3: sampler;

struct VertexData {
    position: vec3f,
    normal: vec3f,
    uv: vec2f,
    color: vec4f,
    a: vec4f,
    b: vec4f,
    c: vec4f,
}
struct InstanceData {
    model: mat4x4f,
    color: vec4f,
    param: vec4f,
}
struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) a: vec4f,
    @location(5) b: vec4f,
    @location(6) c: vec4f,
    @location(7) local: vec3f,
    @location(8) local_normal: vec3f,
    @location(9) @interpolate(flat) param: vec4f,
}
struct Surface {
    base: vec4f,
    normal: vec3f,
    roughness: f32,
    metalness: f32,
    emissive: vec3f,
    ao: f32,
    clearcoat: f32,
    clearcoat_roughness: f32,
    unlit: bool,
    fog: bool,
}

@fragment
fn fs_main(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    var s: Surface;
    surface_hook(&s, i);
    return s.base;
}

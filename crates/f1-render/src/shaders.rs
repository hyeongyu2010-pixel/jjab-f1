//! WGSL sources and the composition of the mesh shader variants.

pub const GLOBALS: &str = include_str!("shaders/globals.wgsl");
pub const CUBE_UV: &str = include_str!("shaders/cube_uv.wgsl");
pub const MESH: &str = include_str!("shaders/mesh.wgsl");
pub const SKY_BAKE: &str = include_str!("shaders/sky_bake.wgsl");
pub const DOME: &str = include_str!("shaders/dome.wgsl");
pub const PMREM: &str = include_str!("shaders/pmrem.wgsl");
pub const POST: &str = include_str!("shaders/post.wgsl");
pub const RESOLVE_DEPTH: &str = include_str!("shaders/resolve_depth.wgsl");
pub const RESAMPLE: &str = include_str!("shaders/resample.wgsl");

const VERTEX_HOOK: &str = "fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {}\n";
const SURFACE_HOOK: &str = "fn surface_hook(s: ptr<function, Surface>, i: VsOut) {}\n";

/// A full mesh module: the standard shader, the vertex layout and the hooks.
pub fn mesh_module(hooks: &str, extra: bool, skin: bool) -> String {
    let mut input = String::from(
        "struct VertexInput {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(9) model0: vec4f,
    @location(10) model1: vec4f,
    @location(11) model2: vec4f,
    @location(12) model3: vec4f,
    @location(13) instance_color: vec4f,
    @location(14) param: vec4f,
",
    );
    if extra {
        input.push_str(
            "    @location(4) a: vec4f,\n    @location(5) b: vec4f,\n    @location(6) c: vec4f,\n",
        );
    }
    if skin {
        input.push_str("    @location(7) joints: vec4u,\n    @location(8) weights: vec4f,\n");
    }
    input.push_str("}\n");
    let abc = if extra {
        "input.a, input.b, input.c"
    } else {
        "vec4f(0.0), vec4f(0.0), vec4f(0.0)"
    };
    input.push_str(&format!(
        "fn load_vertex(input: VertexInput) -> VertexData {{
    return VertexData(input.position, input.normal, input.uv, input.color, {abc});
}}
"
    ));
    if skin {
        input.push_str(
            "@group(2) @binding(0) var<storage, read> bones: array<mat4x4f>;
fn skin_vertex(v: ptr<function, VertexData>, input: VertexInput, inst: InstanceData) {
    let o = u32(inst.param.x);
    let w = input.weights;
    let j = input.joints;
    let m = bones[o + j.x] * w.x + bones[o + j.y] * w.y + bones[o + j.z] * w.z + bones[o + j.w] * w.w;
    (*v).position = (m * vec4f((*v).position, 1.0)).xyz;
    (*v).normal = (m * vec4f((*v).normal, 0.0)).xyz;
}
",
        );
    } else {
        input.push_str(
            "fn skin_vertex(v: ptr<function, VertexData>, input: VertexInput, inst: InstanceData) {}\n",
        );
    }
    let mut source = [GLOBALS, CUBE_UV, MESH, &input, hooks].concat();
    if !hooks.contains("fn vertex_hook") {
        source.push_str(VERTEX_HOOK);
    }
    if !hooks.contains("fn surface_hook") {
        source.push_str(SURFACE_HOOK);
    }
    source
}

/// Parse and validate WGSL without a device, for tests of shader hooks.
#[cfg(test)]
pub(crate) fn validate(source: &str) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_module_is_valid() {
        for extra in [false, true] {
            for skin in [false, true] {
                validate(&mesh_module("", extra, skin));
            }
        }
        validate(SKY_BAKE);
        validate(&[GLOBALS, DOME].concat());
        validate(&[GLOBALS, CUBE_UV, DOME, PMREM].concat());
        validate(POST);
        validate(RESOLVE_DEPTH);
        validate(RESAMPLE);
        for hooks in [crate::fx::PARTICLE_HOOKS, crate::fx::LINE_HOOKS] {
            validate(&mesh_module(hooks, false, false));
        }
    }
}

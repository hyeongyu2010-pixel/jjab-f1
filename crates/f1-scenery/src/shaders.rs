//! Surface hooks in the form `f1_render::Renderer::add_shader` takes:
//! `vertex_hook` and/or `surface_hook` over its `VertexData`, `InstanceData`,
//! `VsOut` and `Surface` types. Inputs are documented at the top of each file.
//!
//! The GLSL they come from injects into three.js shaders (MIT, see
//! `LICENSE-three`).

use crate::types::Shader;

/// `None` for the standard material.
pub fn source(shader: Shader) -> Option<&'static str> {
    Some(match shader {
        Shader::Road => include_str!("shaders/road.wgsl"),
        Shader::Terrain => include_str!("shaders/terrain.wgsl"),
        Shader::Ad => include_str!("shaders/ad.wgsl"),
        Shader::Crowd => include_str!("shaders/crowd.wgsl"),
        Shader::Leaf => include_str!("shaders/leaf.wgsl"),
        Shader::Mountains => include_str!("shaders/mountains.wgsl"),
        Shader::Water => include_str!("shaders/water.wgsl"),
        Shader::Grass => include_str!("shaders/grass.wgsl"),
        Shader::Rock => include_str!("shaders/rock.wgsl"),
        Shader::Cactus => include_str!("shaders/cactus.wgsl"),
        Shader::RacingLine => include_str!("shaders/racing_line.wgsl"),
        Shader::Beacon => include_str!("shaders/beacon.wgsl"),
        Shader::Street => include_str!("shaders/street.wgsl"),
        Shader::Facade => include_str!("shaders/facade.wgsl"),
        Shader::Concrete => include_str!("shaders/concrete.wgsl"),
        Shader::Glow => include_str!("shaders/glow.wgsl"),
        Shader::Standard => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The part of `f1-render`'s `globals.wgsl` / `mesh.wgsl` hooks can see.
    const PRELUDE: &str = include_str!("../tests/prelude.wgsl");

    pub(crate) fn check(shader: Shader, hooks: &str) {
        let mut src = [PRELUDE, hooks].concat();
        if !hooks.contains("fn vertex_hook") {
            src.push_str("fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {}\n");
        }
        if !hooks.contains("fn surface_hook") {
            src.push_str("fn surface_hook(s: ptr<function, Surface>, i: VsOut) {}\n");
        }
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{shader:?}: {}", e.emit_to_string(&src)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{shader:?}: {}", e.emit_to_string(&src)));
    }

    #[test]
    fn hooks_are_valid_wgsl() {
        let all = [
            Shader::Road,
            Shader::Terrain,
            Shader::Ad,
            Shader::Crowd,
            Shader::Leaf,
            Shader::Mountains,
            Shader::Water,
            Shader::Grass,
            Shader::Rock,
            Shader::Cactus,
            Shader::RacingLine,
            Shader::Beacon,
            Shader::Street,
            Shader::Facade,
            Shader::Concrete,
        ];
        for s in all {
            if let Some(src) = source(s) {
                check(s, src);
            }
        }
    }
}

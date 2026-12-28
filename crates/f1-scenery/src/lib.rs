//! Procedural circuit surroundings (`scenery.js`, `offscene.js`, `tex.js`) as
//! CPU data with no GPU dependency.
//!
//! [`build`] returns retained mesh chunks with bounds, instance groups with LOD
//! distances, RGBA textures and materials. Materials with a non-standard
//! [`Shader`] use the WGSL in [`shaders`].
//!
//! Ported from a game built on three.js; see `LICENSE-three`.

// The original's literal constants (6.28, 6.283, 3.14) are kept.
#![allow(clippy::approx_constant)]
// Helpers for the parts still being ported.
#![allow(dead_code)]

mod builder;
pub mod canvas;
mod laps;
pub mod prims;
mod road;
pub mod shaders;
pub mod tex;
mod types;

use builder::Builder;
use f1_core::terrain::Terrain;
use f1_core::track::Track;
pub use laps::speed_profile;
pub use types::*;

/// Everything retained for one circuit.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub chunks: Vec<Chunk>,
    pub groups: Vec<InstanceGroup>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
}

impl Scene {
    /// Triangles of chunks and of every instance at its nearest LOD.
    pub fn triangles(&self) -> (usize, usize) {
        (
            self.chunks.iter().map(|c| c.mesh.triangles()).sum(),
            self.groups.iter().map(InstanceGroup::triangles).sum(),
        )
    }

    pub fn instance_count(&self) -> usize {
        self.groups.iter().map(|g| g.instances.len()).sum()
    }
}

/// `new Scenery(gfx, T, G).build()`.
pub fn build(track: &Track, terrain: &Terrain, detail: Detail) -> Scene {
    let mut b = Builder::new(track, terrain, detail);
    let prof = std::thread::scope(|s| {
        let prof = s.spawn(|| laps::speed_profile(track));
        for t in tex::base_textures(detail.aniso) {
            b.tex(t);
        }
        prof.join().expect("speed profile")
    });
    road::road(&mut b, &prof);
    road::terrain(&mut b);
    Scene {
        chunks: b.chunks,
        groups: b.groups,
        materials: b.materials,
        textures: b.textures,
    }
}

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

mod backdrop;
mod barriers;
mod builder;
pub mod canvas;
mod city;
pub mod dynamic;
pub mod grass;
mod laps;
mod offroad;
mod pit;
pub mod prims;
mod road;
pub mod shaders;
mod stands;
mod strip;
pub mod tex;
mod trees;
mod types;

use builder::Builder;
use f1_core::terrain::Terrain;
use f1_core::track::Track;
pub use laps::speed_profile;
pub use types::*;

/// Groups of street things light enough to be knocked away.
pub const LIGHT: [&str; 5] = ["hydrants", "bins", "easels", "cafe tables", "scooters"];

/// Everything retained for one circuit.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub chunks: Vec<Chunk>,
    pub groups: Vec<InstanceGroup>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// Grass tuft drawn for [grass::cell] instances, unless grass is off.
    pub grass: Option<Lod>,
    /// The five start light materials, left to right; lit means
    /// `emissive = LAMP_ON`.
    pub lamps: Vec<MaterialId>,
    /// Emissive map of the trackside screen ([`canvas::leaderboard`]).
    pub board: Option<TextureId>,
    /// The street lamps' light, for the night.
    pub lights: Option<Lights>,
}

/// Light on the ground seen from above (`f1_render::LampMap`).
#[derive(Clone, Debug, Default)]
pub struct Lights {
    pub size: [u32; 2],
    pub rect: [f32; 4],
    pub heights: [f32; 2],
    pub texels: Vec<[u8; 4]>,
}

/// Linear emissive of a lit start light (`#ff1204` at intensity 9).
pub const LAMP_ON: [f32; 3] = [9.0, 0.054, 0.036];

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
    // A browser has no threads.
    #[cfg(target_family = "wasm")]
    let prof = {
        for t in tex::base_textures(detail.aniso) {
            b.tex(t);
        }
        laps::speed_profile(track)
    };
    #[cfg(not(target_family = "wasm"))]
    let prof = std::thread::scope(|s| {
        let prof = s.spawn(|| laps::speed_profile(track));
        for t in tex::base_textures(detail.aniso) {
            b.tex(t);
        }
        prof.join().expect("speed profile")
    });
    if let Some(city) = track.city.as_ref().filter(|_| track.roam) {
        city::roam(&mut b, city);
        let grass = (detail.grass > 0.0).then(|| grass::lod(&mut b));
        return Scene {
            chunks: b.chunks,
            groups: b.groups,
            materials: b.materials,
            textures: b.textures,
            grass,
            ..Scene::default()
        };
    }
    // A circuit placed around the city shares the city's sky and hills.
    let placed = track.gate.is_some();
    road::road(&mut b, &prof);
    if let Some(city) = &track.city {
        city::race(&mut b, city);
    } else {
        road::terrain(&mut b);
    }
    b.tex(canvas::ads(detail.aniso));
    // Walled circuits are the off-road tracks.
    let walled = track.meta.wall.is_some();
    if walled {
        offroad::walls(&mut b);
    } else {
        barriers::barriers(&mut b);
    }
    stands::stands(&mut b);
    if walled {
        offroad::pit(&mut b);
        offroad::marks(&mut b);
    } else {
        pit::pit(&mut b);
    }
    let props = pit::props(&mut b, &prof);
    pit::paints(&mut b);
    if track.city.is_none() {
        trees::trees(&mut b);
        if !placed {
            backdrop::backdrop(&mut b);
            backdrop::landmark(&mut b);
        }
    }
    let grass = (detail.grass > 0.0).then(|| grass::lod(&mut b));
    Scene {
        chunks: b.chunks,
        groups: b.groups,
        materials: b.materials,
        textures: b.textures,
        grass,
        lamps: props.lamps,
        board: Some(props.board),
        lights: b.lights,
    }
}

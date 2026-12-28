//! Adapter between `f1-scenery`'s CPU scene and the renderer: upload once per
//! circuit, then queue it every frame. Replace with `f1_view`'s scenery view
//! when that exists.

use f1_core::track::{Loc, Track};
use f1_core::world::World;
use f1_render as fr;
use f1_render::glam::{DMat4, DVec3};
use f1_scenery as sc;
use std::collections::HashMap;

/// The blade distance of the grass tufts (`f1_scenery::grass`).
const GRASS_CELLS_PER_FRAME: usize = 1;

struct Chunk {
    mesh: fr::MeshId,
    material: fr::MaterialId,
    transform: DMat4,
    wheel: bool,
}

/// Shadow flags are per material in the renderer and per part in the scenery.
type Key = (usize, bool, bool);

#[derive(Default)]
struct Materials {
    source: Vec<sc::Material>,
    textures: Vec<fr::TextureId>,
    shaders: HashMap<sc::Shader, fr::ShaderId>,
    made: HashMap<Key, fr::MaterialId>,
}

impl Materials {
    fn get(&mut self, r: &mut fr::Renderer, key: Key) -> fr::MaterialId {
        if let Some(&id) = self.made.get(&key) {
            return id;
        }
        let m = &self.source[key.0];
        let shader = sc::shaders::source(m.shader).map_or(fr::ShaderId::STANDARD, |src| {
            *self
                .shaders
                .entry(m.shader)
                .or_insert_with(|| r.add_shader(src))
        });
        let id = r.add_material(fr::Material {
            shader,
            color: m.color,
            roughness: m.roughness,
            metalness: m.metalness,
            emissive: m.emissive,
            textures: m
                .textures
                .map(|t| t.and_then(|t| self.textures.get(t.0).copied())),
            user: m.user,
            blend: match m.blend {
                sc::Blend::Opaque => fr::Blend::Opaque,
                sc::Blend::Mask => fr::Blend::Mask,
                sc::Blend::Alpha => fr::Blend::Alpha,
                sc::Blend::Additive => fr::Blend::Additive,
            },
            alpha_cutoff: m.alpha_cutoff,
            double_sided: m.double_sided,
            unlit: m.unlit,
            fog: m.fog,
            cast_shadow: key.1,
            receive_shadow: key.2,
            depth_write: (!m.depth_write).then_some(false),
            depth_bias: m.depth_bias,
            order: m.order,
            ..Default::default()
        });
        self.made.insert(key, id);
        id
    }

    fn set_emissive(&self, r: &mut fr::Renderer, index: usize, emissive: [f32; 3]) {
        for (key, &id) in &self.made {
            if key.0 == index {
                if let Some(m) = r.material_mut(id) {
                    m.emissive = emissive;
                }
            }
        }
    }
}

fn mesh(m: sc::Mesh) -> fr::MeshData {
    fr::MeshData {
        vertices: m
            .vertices
            .iter()
            .map(|v| fr::Vertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                color: v.color,
            })
            .collect(),
        extra: m
            .extra
            .iter()
            .map(|e| fr::Extra {
                a: e.a,
                b: e.b,
                c: e.c,
            })
            .collect(),
        skin: Vec::new(),
        indices: m.indices,
    }
}

fn instance(i: &sc::Instance) -> fr::Instance {
    fr::Instance {
        transform: i.transform,
        color: i.color,
        param: i.param,
    }
}

/// Sky, sun and fog of a circuit (`gfx.setLook`).
pub fn look(track: &Track) -> fr::Look {
    let l = &track.meta.look;
    fr::Look {
        sun: l.sun.map(|v| v as f32),
        broken: matches!(l.sky, f1_core::circuits::Sky::Broken),
        haze: l.haze as f32,
        fog: l.fog.map(|v| v as f32),
        grass: l.grass.map(|v| v as f32),
    }
}

struct Grass {
    lod: fr::Lod,
    cells: HashMap<usize, Option<fr::InstanceSetId>>,
    near: Loc,
}

pub struct Stage {
    detail: sc::Detail,
    materials: Materials,
    meshes: Vec<fr::MeshId>,
    textures: Vec<fr::TextureId>,
    chunks: Vec<Chunk>,
    sets: Vec<fr::InstanceSetId>,
    lamps: Vec<usize>,
    lit: u32,
    grass: Option<Grass>,
    wheel: f64,
}

impl Stage {
    pub fn new(r: &mut fr::Renderer, scene: sc::Scene, detail: sc::Detail) -> Self {
        let textures: Vec<_> = scene
            .textures
            .into_iter()
            .map(|t| {
                r.add_texture(fr::TextureData {
                    width: t.width,
                    height: t.height,
                    rgba: t.rgba,
                    srgb: t.srgb,
                    repeat: t.repeat,
                    mipmaps: t.mipmaps,
                })
            })
            .collect();
        let mut materials = Materials {
            source: scene.materials,
            textures: textures.clone(),
            ..Default::default()
        };
        let mut meshes = Vec::new();
        let chunks = scene
            .chunks
            .into_iter()
            .map(|c| {
                let id = r.add_mesh(mesh(c.mesh));
                meshes.push(id);
                Chunk {
                    mesh: id,
                    material: materials.get(r, (c.material.0, c.cast_shadow, c.receive_shadow)),
                    transform: c.transform,
                    wheel: c.anim == sc::Anim::Wheel,
                }
            })
            .collect();
        let mut sets = Vec::new();
        for g in scene.groups {
            let lods: Vec<fr::Lod> = g
                .lods
                .into_iter()
                .map(|l| {
                    let id = r.add_mesh(mesh(l.mesh));
                    meshes.push(id);
                    fr::Lod {
                        mesh: id,
                        material: materials.get(r, (l.material.0, g.cast_shadow, g.receive_shadow)),
                        distance: l.distance,
                    }
                })
                .collect();
            let instances: Vec<_> = g.instances.iter().map(instance).collect();
            sets.push(r.add_instances(&lods, &instances));
        }
        let grass = scene.grass.map(|l| {
            let id = r.add_mesh(mesh(l.mesh));
            meshes.push(id);
            Grass {
                lod: fr::Lod {
                    mesh: id,
                    material: materials.get(r, (l.material.0, false, true)),
                    distance: l.distance,
                },
                cells: HashMap::new(),
                near: Loc::default(),
            }
        });
        Self {
            detail,
            materials,
            meshes,
            textures,
            chunks,
            sets,
            lamps: scene.lamps.iter().map(|m| m.0).collect(),
            lit: 0,
            grass,
            wheel: 0.,
        }
    }

    /// Start lights: the first `n` lamps are on.
    pub fn set_lights(&mut self, r: &mut fr::Renderer, n: u32) {
        if n == self.lit {
            return;
        }
        self.lit = n;
        for (i, &m) in self.lamps.iter().enumerate() {
            let on = (i as u32) < n;
            self.materials
                .set_emissive(r, m, if on { sc::LAMP_ON } else { [0.; 3] });
        }
    }

    pub fn lights(&mut self, r: &mut fr::Renderer, world: &World) {
        self.set_lights(r, world.lights);
    }

    fn grow(&mut self, r: &mut fr::Renderer, track: &Track, cameras: &[DVec3]) {
        let Some(g) = &mut self.grass else { return };
        let mut wanted = Vec::new();
        for c in cameras {
            let hint = g.near.i;
            track.locate(c.x, c.z, hint, &mut g.near);
            wanted.extend(sc::grass::cells_around(track, g.near.i));
        }
        g.cells.retain(|k, set| {
            let keep = wanted.contains(k);
            if !keep {
                if let Some(id) = set.take() {
                    r.remove_instances(id);
                }
            }
            keep
        });
        let mut built = 0;
        for k in wanted {
            if built >= GRASS_CELLS_PER_FRAME * cameras.len() {
                break;
            }
            g.cells.entry(k).or_insert_with(|| {
                built += 1;
                let list: Vec<_> = sc::grass::cell(track, self.detail, k)
                    .iter()
                    .map(instance)
                    .collect();
                (!list.is_empty()).then(|| r.add_instances(std::slice::from_ref(&g.lod), &list))
            });
        }
    }

    pub fn draw(&mut self, r: &mut fr::Renderer, track: &Track, cameras: &[DVec3], dt: f64) {
        self.wheel += dt * 0.03;
        for c in &self.chunks {
            let t = if c.wheel {
                c.transform * DMat4::from_rotation_z(self.wheel)
            } else {
                c.transform
            };
            r.draw(c.mesh, c.material, t);
        }
        for &s in &self.sets {
            r.draw_instances(s);
        }
        self.grow(r, track, cameras);
        if let Some(g) = &self.grass {
            for &s in g.cells.values().flatten() {
                r.draw_instances(s);
            }
        }
    }

    pub fn remove(self, r: &mut fr::Renderer) {
        for s in self.sets {
            r.remove_instances(s);
        }
        for s in self
            .grass
            .into_iter()
            .flat_map(|g| g.cells)
            .filter_map(|c| c.1)
        {
            r.remove_instances(s);
        }
        for m in self.meshes {
            r.remove_mesh(m);
        }
        for m in self.materials.made.into_values() {
            r.remove_material(m);
        }
        for t in self.textures {
            r.remove_texture(t);
        }
    }
}

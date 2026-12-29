//! Circuit surroundings: an [`f1_scenery::Scene`] retained in `f1-render`,
//! plus what `scenery.js` `update` and `fx.js` move every frame.
//!
//! Build the CPU scene with [`detail`] (cheap to do on a worker thread), then
//! either [`SceneryView::new`] in one call or [`SceneryLoader::step`] once per
//! loading screen frame.

use std::collections::HashMap;

use f1_core::track::{Loc, Track};
use f1_core::world::Loose;
use f1_render::glam::{DMat4, DVec3, Mat3, Quat};
use f1_render::{
    Blend, Camera, DrawItem, Extra, Instance, InstanceSetId, Lod, Material, MaterialId, MeshData,
    MeshId, Quality, Renderer, ShaderId, TextureData, TextureId, Vertex,
};
use f1_scenery::{self as scenery, dynamic, grass, Scene, Shader};

/// The build detail that matches a graphics preset.
pub fn detail(quality: &Quality) -> scenery::Detail {
    use scenery::Detail;
    match quality {
        q if q.trees < 0.6 => Detail::LOW,
        q if q.trees < 0.9 => Detail::MID,
        q if q.tree_near < 200. => Detail::HIGH,
        q if q.tree_near < 300. => Detail::ULTRA,
        _ => Detail::EXTREME,
    }
}

/// What moves this frame.
#[derive(Default)]
pub struct SceneryFrame<'a> {
    pub dt: f32,
    /// One camera, or two for split screen (as `Renderer::views`).
    pub cameras: &'a [Camera],
    /// `[car speed, car distance]` of each view's racing line, if shown.
    pub lines: [Option<[f32; 2]>; 2],
    /// Start lights lit, 0..=5.
    pub lights: u32,
    /// Map target marker.
    pub beacon: Option<DVec3>,
    /// Street things knocked away.
    pub loose: &'a [Loose],
    /// The car the tow rope can hook (view 1).
    pub aim: Option<DVec3>,
}

struct ChunkDraw {
    mesh: MeshId,
    material: MaterialId,
    transform: DMat4,
    anim: scenery::Anim,
    bounds: scenery::Aabb,
}

struct Level {
    set: InstanceSetId,
    distance: f32,
}

/// What it takes to rebuild a group without the things that were knocked away.
struct Light {
    group: usize,
    mesh: MeshId,
    material: MaterialId,
    instances: Vec<Instance>,
}

struct GroupDraw {
    /// One set per level of detail; the whole group switches together.
    levels: Vec<Level>,
    center: DVec3,
    cast: bool,
    casting: bool,
}

#[derive(Default)]
struct GrassState {
    lod: Option<(MeshId, MaterialId)>,
    cells: HashMap<usize, InstanceSetId>,
    hint: [Option<usize>; 2],
}

/// Everything of one circuit that is in the renderer.
#[derive(Default)]
pub struct SceneryView {
    meshes: Vec<MeshId>,
    textures: Vec<TextureId>,
    materials: Vec<MaterialId>,
    /// Indexed like `Scene::materials`, then extra shadow variants.
    base: Vec<Material>,
    variants: HashMap<(usize, bool, bool), MaterialId>,
    chunks: Vec<ChunkDraw>,
    groups: Vec<GroupDraw>,
    light: Vec<Light>,
    /// Knocked away: the item, its place in `light` and the instance.
    flung: Vec<(usize, usize, usize)>,
    grass: GrassState,
    detail: Option<scenery::Detail>,
    lamps: Vec<MaterialId>,
    lamp_sources: Vec<usize>,
    lit: u32,
    board: Option<TextureId>,
    line: Option<(MeshId, [MaterialId; 2])>,
    line_mesh: Option<f1_scenery::Mesh>,
    beacon: Option<(MeshId, MaterialId)>,
    aim: Option<(MeshId, MaterialId)>,
    wheel: f64,
    time: f64,
    shadow_far: f32,
    /// The circuit around the city whose stand-in is hidden.
    pub shown: Option<u8>,
}

/// Feeds a scene into the renderer a piece at a time.
pub struct SceneryLoader {
    view: SceneryView,
    step: usize,
}

impl SceneryLoader {
    pub fn new(scene: &Scene, quality: &Quality) -> Self {
        Self {
            view: SceneryView {
                detail: Some(detail(quality)),
                shadow_far: detail(quality).shadow_far as f32,
                textures: Vec::with_capacity(scene.textures.len()),
                ..Default::default()
            },
            step: 0,
        }
    }

    fn steps(scene: &Scene) -> usize {
        scene.textures.len() + 1 + scene.chunks.len() + scene.groups.len() + 1
    }

    /// 0..=1.
    pub fn progress(&self, scene: &Scene) -> f32 {
        (self.step as f32 / Self::steps(scene) as f32).min(1.)
    }

    /// Add one texture, mesh or instance group. True when everything is in.
    /// Call `Renderer::flush_uploads` afterwards to spread the GPU uploads too.
    pub fn step(&mut self, r: &mut Renderer, scene: &Scene, track: &Track) -> bool {
        let mut i = self.step;
        if i >= Self::steps(scene) {
            return true;
        }
        self.step += 1;
        let view = &mut self.view;
        if i < scene.textures.len() {
            view.add_texture(r, &scene.textures[i]);
            return false;
        }
        i -= scene.textures.len();
        if i == 0 {
            view.add_materials(r, scene);
            return false;
        }
        i -= 1;
        if i < scene.chunks.len() {
            view.add_chunk(r, &scene.chunks[i]);
            return false;
        }
        i -= scene.chunks.len();
        if i < scene.groups.len() {
            view.add_group(r, &scene.groups[i]);
            return false;
        }
        view.add_extras(r, scene, track);
        true
    }

    pub(crate) fn empty() -> Self {
        Self {
            view: SceneryView::default(),
            step: 0,
        }
    }

    /// The loaded view; call after `step` returned true.
    pub fn finish(self) -> SceneryView {
        self.view
    }
}

fn mesh_data(mesh: &f1_scenery::Mesh) -> MeshData {
    MeshData {
        vertices: mesh
            .vertices
            .iter()
            .map(|v| Vertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                color: v.color,
            })
            .collect(),
        extra: mesh
            .extra
            .iter()
            .map(|e| Extra {
                a: e.a,
                b: e.b,
                c: e.c,
            })
            .collect(),
        skin: Vec::new(),
        indices: mesh.indices.clone(),
    }
}

fn texture_data(t: &f1_scenery::Texture) -> TextureData {
    TextureData {
        width: t.width,
        height: t.height,
        rgba: t.rgba.clone(),
        srgb: t.srgb,
        repeat: t.repeat,
        mipmaps: t.mipmaps,
    }
}

impl SceneryView {
    /// Load in one go.
    pub fn new(r: &mut Renderer, scene: &Scene, track: &Track, quality: &Quality) -> Self {
        let mut loader = SceneryLoader::new(scene, quality);
        while !loader.step(r, scene, track) {}
        loader.finish()
    }

    fn add_texture(&mut self, r: &mut Renderer, t: &f1_scenery::Texture) {
        let id = r.add_texture(texture_data(t));
        r.set_texture_anisotropy(id, t.anisotropy.max(1) as u16);
        self.textures.push(id);
    }

    fn convert(
        &self,
        r: &mut Renderer,
        shaders: &mut HashMap<Shader, ShaderId>,
        m: &f1_scenery::Material,
    ) -> Material {
        let shader = match scenery::shaders::source(m.shader) {
            Some(source) => *shaders
                .entry(m.shader)
                .or_insert_with(|| r.add_shader(source)),
            None => ShaderId::STANDARD,
        };
        let mut textures = m.textures.map(|t| t.map(|t| self.textures[t.0]));
        // Slot 2 is free on the only material with an emissive map.
        let emissive_map = m.emissive_map.map(|t| {
            textures[2] = Some(self.textures[t.0]);
            2
        });
        Material {
            shader,
            color: m.color,
            roughness: m.roughness,
            metalness: m.metalness,
            emissive: m.emissive,
            textures,
            emissive_map,
            user: m.user,
            blend: match m.blend {
                scenery::Blend::Opaque => Blend::Opaque,
                scenery::Blend::Mask => Blend::Mask,
                scenery::Blend::Alpha => Blend::Alpha,
                scenery::Blend::Additive => Blend::Additive,
            },
            alpha_cutoff: m.alpha_cutoff,
            double_sided: m.double_sided,
            unlit: m.unlit,
            fog: m.fog,
            depth_write: Some(m.depth_write),
            depth_test: m.depth_test,
            depth_bias: m.depth_bias,
            order: m.order,
            flat: m.flat,
            ..Default::default()
        }
    }

    fn add_materials(&mut self, r: &mut Renderer, scene: &Scene) {
        let mut shaders = HashMap::new();
        self.base = scene
            .materials
            .iter()
            .map(|m| self.convert(r, &mut shaders, m))
            .collect();
        self.lamp_sources = scene.lamps.iter().map(|id| id.0).collect();
        self.lamps = scene
            .lamps
            .iter()
            .map(|id| self.variant(r, id.0, false, true))
            .collect();
        self.board = scene.board.map(|t| self.textures[t.0]);
    }

    /// `f1-render` keeps the shadow flags on materials.
    fn variant(&mut self, r: &mut Renderer, index: usize, cast: bool, receive: bool) -> MaterialId {
        if let Some(&id) = self.variants.get(&(index, cast, receive)) {
            return id;
        }
        let id = r.add_material(Material {
            cast_shadow: cast,
            receive_shadow: receive,
            ..self.base[index].clone()
        });
        self.variants.insert((index, cast, receive), id);
        self.materials.push(id);
        id
    }

    fn add_mesh(
        &mut self,
        r: &mut Renderer,
        mesh: &f1_scenery::Mesh,
        material: MaterialId,
    ) -> MeshId {
        let mut data = mesh_data(mesh);
        data.weld();
        let material = r.material(material);
        if material.is_some_and(|m| !m.blend.transparent()) {
            data.order_for_cache();
        }
        let id = r.add_mesh(data);
        self.meshes.push(id);
        id
    }

    fn add_chunk(&mut self, r: &mut Renderer, c: &f1_scenery::Chunk) {
        // The start lights are switched by material: keep their variant.
        let material = if self.lamp_sources.contains(&c.material.0) {
            self.variant(r, c.material.0, false, true)
        } else {
            self.variant(r, c.material.0, c.cast_shadow, c.receive_shadow)
        };
        let mesh = self.add_mesh(r, &c.mesh, material);
        self.chunks.push(ChunkDraw {
            mesh,
            material,
            transform: c.transform,
            anim: c.anim,
            bounds: c.bounds,
        });
    }

    fn add_group(&mut self, r: &mut Renderer, g: &f1_scenery::InstanceGroup) {
        let instances: Vec<Instance> = g
            .instances
            .iter()
            .map(|i| Instance {
                transform: i.transform,
                color: i.color,
                param: i.param,
            })
            .collect();
        let levels = g
            .lods
            .iter()
            .map(|lod| {
                let material = self.variant(r, lod.material.0, g.cast_shadow, g.receive_shadow);
                let mesh = self.add_mesh(r, &lod.mesh, material);
                let set = r.add_instances(
                    &[Lod {
                        mesh,
                        material,
                        distance: f32::MAX,
                    }],
                    &instances,
                );
                let coarser: Vec<_> = g
                    .coarser
                    .iter()
                    .map(|(mesh, pixels)| (self.add_mesh(r, mesh, material), *pixels))
                    .collect();
                r.set_instance_detail(set, &coarser);
                Level {
                    set,
                    distance: lod.distance,
                }
            })
            .collect();
        if scenery::LIGHT.contains(&g.label) {
            let lod = &g.lods[0];
            let material = self.variant(r, lod.material.0, g.cast_shadow, g.receive_shadow);
            self.light.push(Light {
                group: self.groups.len(),
                mesh: self.meshes[self.meshes.len() - 1 - g.coarser.len()],
                material,
                instances,
            });
        }
        self.groups.push(GroupDraw {
            levels,
            center: g.center,
            cast: g.cast_shadow,
            casting: true,
        });
    }

    /// Grass, racing line, beacon and aim marker.
    fn add_extras(&mut self, r: &mut Renderer, scene: &Scene, track: &Track) {
        let mut shaders = HashMap::new();
        if let Some(lod) = &scene.grass {
            let material = self.variant(r, lod.material.0, false, true);
            let mesh = self.add_mesh(r, &lod.mesh, material);
            self.grass.lod = Some((mesh, material));
        }
        // Nobody races a line through the open city.
        if !track.roam {
            let (mut line, material) = dynamic::racing_line(track);
            dynamic::set_line_profile(&mut line, &scenery::speed_profile(track));
            let material = self.convert(r, &mut shaders, &material);
            let materials = [0, 1].map(|_| r.add_material(material.clone()));
            self.materials.extend(materials);
            self.line = Some((self.add_mesh(r, &line, materials[0]), materials));
            self.line_mesh = Some(line);
        } else {
            (self.line, self.line_mesh) = (None, None);
        }
        for (marker, (mesh, material)) in
            [dynamic::beacon(), dynamic::aim()].into_iter().enumerate()
        {
            let material = self.convert(r, &mut shaders, &material);
            let material = r.add_material(Material {
                cast_shadow: false,
                ..material
            });
            self.materials.push(material);
            let entry = Some((self.add_mesh(r, &mesh, material), material));
            if marker == 0 {
                self.beacon = entry;
            } else {
                self.aim = entry;
            }
        }
    }

    /// Target speed per track sample for the racing line colors.
    pub fn set_line_speeds(&mut self, r: &mut Renderer, speeds: &[f32]) {
        if let (Some((mesh, _)), Some(data)) = (self.line, &mut self.line_mesh) {
            dynamic::set_line_profile(data, speeds);
            r.update_mesh(mesh, mesh_data(data));
        }
    }

    /// Redraw the trackside screen (`f1_scenery::canvas::leaderboard`).
    pub fn set_board(&mut self, r: &mut Renderer, texture: &f1_scenery::Texture) {
        if let Some(id) = self.board {
            r.update_texture(id, texture_data(texture));
        }
    }

    /// Add this frame's draws. Call after `Renderer::clear_frame`.
    pub fn update(&mut self, r: &mut Renderer, track: &Track, frame: &SceneryFrame) {
        self.time += f64::from(frame.dt);
        self.wheel += f64::from(frame.dt) * 0.03;
        let lights = frame.lights.min(self.lamps.len() as u32);
        if lights != self.lit {
            self.lit = lights;
            for (i, &id) in self.lamps.iter().enumerate() {
                if let Some(m) = r.material_mut(id) {
                    m.emissive = if (i as u32) < lights {
                        scenery::LAMP_ON
                    } else {
                        [0.; 3]
                    };
                }
            }
        }
        for c in &self.chunks {
            let transform = match c.anim {
                scenery::Anim::Wheel => c.transform * DMat4::from_rotation_z(self.wheel),
                scenery::Anim::StandIn(k) if self.shown == Some(k) => continue,
                scenery::Anim::Near(limit) => {
                    let away = |p: DVec3| p.distance(p.clamp(c.bounds.min, c.bounds.max)) as f32;
                    if frame.cameras.iter().all(|q| away(q.position) > limit) {
                        continue;
                    }
                    c.transform
                }
                _ => c.transform,
            };
            r.draw(c.mesh, c.material, transform);
        }
        self.draw_loose(r, track, frame.loose);
        self.draw_groups(r, frame.cameras);
        self.draw_grass(r, track, frame.cameras);
        self.draw_markers(r, frame);
    }

    /// Takes knocked away things out of their groups and draws them where they fly.
    fn draw_loose(&mut self, r: &mut Renderer, track: &Track, loose: &[Loose]) {
        let Some(city) = track.city.as_ref().filter(|_| !self.light.is_empty()) else {
            return;
        };
        let mut stale: Vec<usize> = Vec::new();
        self.flung.retain(|&(item, light, _)| {
            let away = loose.iter().any(|l| l.item == item);
            if !away {
                stale.push(light);
            }
            away
        });
        for l in loose {
            if self.flung.iter().any(|f| f.0 == l.item) {
                continue;
            }
            let p = DVec3::from_array(city.furniture[l.item].p);
            let found = self.light.iter().enumerate().find_map(|(k, q)| {
                let near = |i: &Instance| i.transform.w_axis.truncate().distance(p) < 0.01;
                q.instances.iter().position(near).map(|i| (k, i))
            });
            if let Some((k, i)) = found {
                self.flung.push((l.item, k, i));
                stale.push(k);
            }
        }
        stale.sort_unstable();
        stale.dedup();
        for k in stale {
            let q = &self.light[k];
            let gone = |i: usize| self.flung.iter().any(|f| f.1 == k && f.2 == i);
            let left: Vec<Instance> = q
                .instances
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let mut v = *v;
                    if gone(i) {
                        v.transform *= DMat4::from_scale(DVec3::splat(1e-4));
                    }
                    v
                })
                .collect();
            let level = &mut self.groups[q.group].levels[0];
            r.remove_instances(level.set);
            level.set = r.add_instances(
                &[Lod {
                    mesh: q.mesh,
                    material: q.material,
                    distance: f32::MAX,
                }],
                &left,
            );
        }
        for l in loose {
            let Some(&(_, k, _)) = self.flung.iter().find(|f| f.0 == l.item) else {
                continue;
            };
            let (s, c) = l.axis.sin_cos();
            // Lying on its side it rests on its width, not on its axis.
            let up = 0.2 * l.lean.sin().abs();
            let m = DMat4::from_translation(DVec3::from_array(l.p) + DVec3::Y * up)
                * DMat4::from_axis_angle(DVec3::new(c, 0., -s), l.lean)
                * DMat4::from_rotation_y(l.yaw);
            r.draw(self.light[k].mesh, self.light[k].material, m);
        }
    }

    /// `scenery.js` `update`: trees switch level a whole cell at a time.
    fn draw_groups(&mut self, r: &mut Renderer, cameras: &[Camera]) {
        for g in &mut self.groups {
            if let [only] = &g.levels[..] {
                // Half a cell of instances around the centre.
                let reach = only.distance + 75.;
                let near = |c: &Camera| (g.center.distance(c.position) as f32) < reach;
                if cameras.iter().any(near) {
                    r.draw_instances(only.set);
                }
                continue;
            }
            let nearest = cameras
                .iter()
                .map(|c| g.center.distance(c.position) as f32)
                .fold(f32::MAX, f32::min);
            let casting = g.cast && nearest - 110. < self.shadow_far;
            if casting != g.casting {
                g.casting = casting;
                for level in &g.levels {
                    r.set_instance_shadows(level.set, casting);
                }
            }
            for (view, camera) in cameras.iter().enumerate() {
                let d = g.center.distance(camera.position) as f32;
                if let Some(level) = g.levels.iter().find(|l| d < l.distance) {
                    r.draw_instances_in(level.set, 1 << view);
                }
            }
        }
    }

    fn draw_grass(&mut self, r: &mut Renderer, track: &Track, cameras: &[Camera]) {
        let (Some((mesh, material)), Some(detail)) = (self.grass.lod, self.detail) else {
            return;
        };
        let mut built = false;
        for (view, camera) in cameras.iter().take(2).enumerate() {
            let p = camera.position;
            let hint = self.grass.hint[view].unwrap_or_else(|| nearest_sample(track, p));
            let mut loc = Loc::default();
            track.locate(p.x, p.z, hint, &mut loc);
            // The walk is local; a camera cut needs a fresh search.
            if loc.d.abs() > 90. {
                let fresh = nearest_sample(track, p);
                track.locate(p.x, p.z, fresh, &mut loc);
            }
            self.grass.hint[view] = Some(loc.i);
            if loc.d.abs() > 90. {
                continue;
            }
            for k in grass::cells_around(track, loc.i) {
                let set = match self.grass.cells.get(&k) {
                    Some(&set) => set,
                    None if !built => {
                        built = true;
                        let instances: Vec<Instance> = grass::cell(track, detail, k)
                            .iter()
                            .map(|i| Instance {
                                transform: i.transform,
                                color: i.color,
                                param: i.param,
                            })
                            .collect();
                        let set = r.add_instances(
                            &[Lod {
                                mesh,
                                material,
                                distance: 62.,
                            }],
                            &instances,
                        );
                        self.grass.cells.insert(k, set);
                        set
                    }
                    None => continue,
                };
                r.draw_instances_in(set, 1 << view);
            }
        }
    }

    fn draw_markers(&mut self, r: &mut Renderer, frame: &SceneryFrame) {
        if let Some((mesh, materials)) = self.line {
            for (view, state) in frame.lines.iter().enumerate() {
                let Some([speed, distance]) = *state else {
                    continue;
                };
                if let Some(m) = r.material_mut(materials[view]) {
                    m.user[0][0] = speed;
                    m.user[0][1] = distance;
                }
                r.draw_item(DrawItem {
                    mesh,
                    material: materials[view],
                    instance: DMat4::IDENTITY.into(),
                    views: 1 << view,
                });
            }
        }
        if let (Some((mesh, material)), Some(at)) = (self.beacon, frame.beacon) {
            r.draw(mesh, material, DMat4::from_translation(at));
        }
        if let (Some((mesh, material)), Some(car), Some(camera)) =
            (self.aim, frame.aim, frame.cameras.first())
        {
            let rotation = Quat::from_mat3(&Mat3::from_mat4(camera.view()).transpose());
            r.draw_item(DrawItem {
                mesh,
                material,
                instance: dynamic::aim_transform(
                    car.to_array(),
                    camera.position,
                    rotation.as_dquat(),
                    self.time,
                )
                .into(),
                views: 1,
            });
        }
    }

    /// Remove everything from the renderer (track change).
    pub fn unload(self, r: &mut Renderer) {
        for g in &self.groups {
            for level in &g.levels {
                r.remove_instances(level.set);
            }
        }
        for &set in self.grass.cells.values() {
            r.remove_instances(set);
        }
        self.meshes.into_iter().for_each(|id| r.remove_mesh(id));
        self.materials
            .into_iter()
            .for_each(|id| r.remove_material(id));
        self.textures
            .into_iter()
            .for_each(|id| r.remove_texture(id));
    }
}

fn nearest_sample(track: &Track, p: DVec3) -> usize {
    let d =
        |i: usize| (f64::from(track.px[i]) - p.x).powi(2) + (f64::from(track.pz[i]) - p.z).powi(2);
    (0..track.n)
        .step_by(4)
        .min_by(|&a, &b| d(a).total_cmp(&d(b)))
        .unwrap_or(0)
}

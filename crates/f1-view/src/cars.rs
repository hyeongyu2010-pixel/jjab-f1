//! The scene side of `carview.js` and its calls in `main.js`.
//!
//! [`Garage`] owns what cars share (meshes, atlases, shadow quads, debris);
//! [`CarView`] is one car. Every frame call [`CarView::update`], which queues
//! the car's draws, then [`Garage::update_debris`] once.

use std::collections::HashMap;
use std::rc::Rc;

use f1_core::paint::{Paint, PATTERNS};
use f1_core::people::TEAMS;
use f1_core::physics::{Car, DriverKind};
use f1_core::vehicles::VehicleId;
use f1_core::world::{Entry, Pilot};
use f1_gen::carmodel::{decal, Model};
use f1_gen::carview::{self, Anim, Body, CarPaint, DashInfo, Debris, Flight, Lights, Node, Pose};
use f1_gen::paint::Color;
use f1_gen::roadcars::{design, draw_atlas};
use f1_render::glam::{DMat3, DMat4, DQuat, DVec3};
use f1_render::{
    Blend, DrawItem, Instance, Material, MaterialId, MeshId, Renderer, ShaderId, TextureId,
    PROBE_VIEW,
};

use crate::upload;

/// How a car is painted and labelled.
#[derive(Clone, Debug, PartialEq)]
pub struct CarLook {
    pub id: VehicleId,
    pub team: usize,
    /// Custom or online livery.
    pub livery: Option<[String; 3]>,
    /// The local player's own F1 colours.
    pub mine: Option<[String; 3]>,
    pub cheat: bool,
    pub name: String,
    pub no: u32,
    pub team_name: String,
    /// The F1 driver's helmet colour.
    pub helmet: Option<String>,
    /// City traffic: shares its paint with every car that looks the same.
    pub civil: bool,
    /// The car's own paint, over its livery.
    pub paint: Option<Paint>,
}

impl CarLook {
    pub fn new(id: VehicleId) -> CarLook {
        CarLook {
            id,
            team: 0,
            livery: None,
            mine: None,
            cheat: false,
            name: String::new(),
            no: 0,
            team_name: TEAMS[0].name.to_string(),
            helmet: None,
            civil: false,
            paint: None,
        }
    }

    pub fn pilot(mut self, p: &Pilot) -> CarLook {
        self.team = p.team % TEAMS.len();
        self.name = p.name.clone();
        self.no = p.no;
        self.team_name = TEAMS[self.team].name.to_string();
        self.helmet = p.helmet.clone();
        self
    }

    /// The look of a car in a race.
    pub fn entry(car: &Car, entry: &Entry) -> CarLook {
        let mut look = CarLook::new(car.kind);
        look.paint = entry.paint;
        match &entry.home {
            Some(home) => look.pilot(home),
            None => look,
        }
    }

    /// The paint in use: the gold car keeps its gold.
    fn own_paint(&self) -> Option<Paint> {
        self.paint.filter(|_| !self.cheat)
    }

    pub fn colors(&self) -> [String; 3] {
        if let Some(p) = self.own_paint() {
            return p.colors();
        }
        let refs = |c: &[String; 3]| [c[0].clone(), c[1].clone(), c[2].clone()];
        let livery = self.livery.as_ref().map(refs);
        let mine = self.mine.as_ref().map(refs);
        fn strs(c: &[String; 3]) -> [&str; 3] {
            [c[0].as_str(), c[1].as_str(), c[2].as_str()]
        }
        carview::colors(
            self.id,
            TEAMS[self.team % TEAMS.len()].c,
            livery.as_ref().map(strs),
            self.cheat,
            mine.as_ref().map(strs),
        )
    }
}

/// Meshes of one vehicle at one level of detail.
struct Level {
    model: Rc<Model>,
    body: MeshId,
    front: Option<MeshId>,
    rear: Option<MeshId>,
    wf: MeshId,
    wr: MeshId,
    helm: MeshId,
    pilot: Option<MeshId>,
    bed: Option<MeshId>,
    inner: Option<MeshId>,
    /// The folding wing and its mirror image.
    winglet: Option<[MeshId; 2]>,
}

impl Level {
    fn new(r: &mut Renderer, model: Model) -> Level {
        let mut add = |g: &f1_gen::geom::Geo| r.add_mesh(upload::welded(g));
        let body = add(&model.body);
        let front = model.front.as_ref().map(&mut add);
        let rear = model.rear.as_ref().map(&mut add);
        let wf = add(&model.wf);
        let wr = add(&model.wr);
        let helm = add(&model.helm);
        let pilot = model.pilot.as_ref().map(&mut add);
        let bed = model.bed.as_ref().map(&mut add);
        let inner = model.inner.as_ref().map(&mut add);
        let winglet = model.winglet.as_ref().map(|g| {
            let mut mirrored = upload::welded(g);
            for v in &mut mirrored.vertices {
                v.position[0] = -v.position[0];
                v.normal[0] = -v.normal[0];
            }
            for t in mirrored.indices.as_chunks_mut::<3>().0 {
                t.swap(1, 2);
            }
            [r.add_mesh(upload::welded(g)), r.add_mesh(mirrored)]
        });
        Level {
            model: Rc::new(model),
            body,
            front,
            rear,
            wf,
            wr,
            helm,
            pilot,
            bed,
            inner,
            winglet,
        }
    }
}

struct Shadow {
    mesh: MeshId,
    material: MaterialId,
}

struct Flying {
    mesh: MeshId,
    material: MaterialId,
    flight: Flight,
}

/// Cars further than this are not drawn.
const HIDE: f64 = 1500.0;
const DEBRIS_LIMIT: usize = 70;

/// Model quality and switch distances of a preset (`main.js` `car`, `carLod`).
fn preset(r: &Renderer) -> (f64, f64) {
    use f1_render::Quality as Q;
    let name = r.quality().name;
    [
        (Q::LOW, 0.55, 12.0),
        (Q::MID, 1.0, 45.0),
        (Q::HIGH, 1.2, 70.0),
        (Q::ULTRA, 1.5, 110.0),
        (Q::EXTREME, 1.8, 180.0),
    ]
    .into_iter()
    .find(|(q, _, _)| q.name == name)
    .map_or((1.2, 70.0), |(_, car, lod)| (car, lod))
}

/// How many sets of paint textures [`Garage::trim`] lets stand.
const KEPT_PAINTS: usize = 6;

pub struct Garage {
    pub shader: ShaderId,
    quality: f64,
    lod_distance: f64,
    levels: HashMap<(VehicleId, bool), Rc<Level>>,
    atlases: HashMap<String, [TextureId; 2]>,
    decals: HashMap<String, TextureId>,
    civil: HashMap<(VehicleId, usize), Rc<Level>>,
    /// Shared materials of the city's cars, by vehicle and colours.
    fleet: HashMap<String, [MaterialId; 2]>,
    shadows: HashMap<VehicleId, Shadow>,
    fsd: HashMap<VehicleId, MeshId>,
    fsd_material: Option<MaterialId>,
    debris: Vec<Flying>,
    seed: u32,
}

impl Garage {
    /// Frees the paint textures once many have piled up (each colour or number
    /// tried in the menu makes its own). Call only while no car view is alive.
    pub fn trim(&mut self, r: &mut Renderer) {
        if self.atlases.len() + self.decals.len() <= KEPT_PAINTS {
            return;
        }
        for t in self.atlases.drain().flat_map(|(_, t)| t) {
            r.remove_texture(t);
        }
        for (_, t) in self.decals.drain() {
            r.remove_texture(t);
        }
        for m in self.fleet.drain().flat_map(|(_, m)| m) {
            r.remove_material(m);
        }
    }

    /// Registers the car shader. `quality` is the renderer's preset.
    pub fn new(r: &mut Renderer) -> Garage {
        let (quality, lod_distance) = preset(r);
        Garage {
            shader: r.add_shader(f1_gen::shaders::CAR),
            quality,
            lod_distance,
            levels: HashMap::new(),
            atlases: HashMap::new(),
            decals: HashMap::new(),
            civil: HashMap::new(),
            fleet: HashMap::new(),
            shadows: HashMap::new(),
            fsd: HashMap::new(),
            fsd_material: None,
            debris: Vec::new(),
            seed: 0x2545_f491,
        }
    }

    fn random(seed: &mut u32) -> f64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        f64::from(*seed) / 4_294_967_296.0
    }

    fn level(&mut self, r: &mut Renderer, id: VehicleId, low: bool) -> Rc<Level> {
        let q = if low {
            carview::lod_quality(id, self.quality)
        } else {
            self.quality
        };
        self.levels
            .entry((id, low))
            .or_insert_with(|| Rc::new(Level::new(r, carview::model(id, q))))
            .clone()
    }

    fn civil_level(&mut self, r: &mut Renderer, id: VehicleId, step: usize) -> Rc<Level> {
        self.civil
            .entry((id, step))
            .or_insert_with(|| Rc::new(Level::new(r, carview::civil_model(id, step))))
            .clone()
    }

    /// Queues a parked car that only needs to be seen.
    pub fn draw_still(&mut self, r: &mut Renderer, still: &Still, root: DMat4, distance: f64) {
        let near = distance < 34.0;
        let level = &still.levels[usize::from(!near)];
        let shadow = f64::from(r.quality().shadow_far) * 1.1;
        let material = still.materials[usize::from(distance >= shadow)];
        let d = still.id.def();
        r.draw(level.body, material, root);
        for (k, (x, z)) in [
            (-d.tf / 2.0, -d.a),
            (d.tf / 2.0, -d.a),
            (-d.tr / 2.0, d.b),
            (d.tr / 2.0, d.b),
        ]
        .into_iter()
        .enumerate()
        {
            let mesh = if k < 2 { level.wf } else { level.wr };
            let turn = if x < 0.0 { std::f64::consts::PI } else { 0.0 };
            let at = root
                * DMat4::from_translation(DVec3::new(x, d.rw, z))
                * DMat4::from_rotation_y(turn);
            r.draw(mesh, material, at);
        }
    }

    /// The paint material of a car or helmet.
    pub fn paint_material(&self, paint: &CarPaint, textures: [Option<TextureId>; 4]) -> Material {
        let [x, y, z] = paint.helmet_at.map(|v| v as f32);
        Material {
            shader: self.shader,
            roughness: CarPaint::ROUGHNESS,
            clearcoat: CarPaint::CLEARCOAT,
            clearcoat_roughness: CarPaint::CLEARCOAT_ROUGHNESS,
            color: paint.color(),
            uv_scale: paint.codes().0,
            normal_scale: paint.codes().1,
            emissive: [x, y, z],
            textures,
            user: paint.uniforms(),
            motion_mask: true,
            ..Default::default()
        }
    }

    /// Moves the flying pieces and queues them. `ground` is the terrain height.
    pub fn update_debris(
        &mut self,
        r: &mut Renderer,
        dt: f64,
        mut ground: impl FnMut(DVec3) -> f64,
    ) {
        for d in &mut self.debris {
            d.flight.step(dt, &mut ground);
            let f = &d.flight;
            let turn = DQuat::from_euler(
                f1_render::glam::EulerRot::XYZ,
                f.angle.x,
                f.angle.y,
                f.angle.z,
            );
            r.draw(
                d.mesh,
                d.material,
                DMat4::from_rotation_translation(turn, f.at),
            );
        }
    }

    pub fn clear_debris(&mut self, r: &mut Renderer) {
        for d in self.debris.drain(..) {
            r.remove_mesh(d.mesh);
        }
    }

    fn fling(&mut self, r: &mut Renderer, piece: &Debris, car: &Car, material: MaterialId) {
        let seed = &mut self.seed;
        let flight = Flight::new(piece, carview::root_matrix(car), car.v, || {
            Self::random(seed)
        });
        self.debris.push(Flying {
            mesh: r.add_mesh(upload::welded(&piece.geo)),
            material,
            flight,
        });
        if self.debris.len() > DEBRIS_LIMIT {
            let old = self.debris.remove(0);
            r.remove_mesh(old.mesh);
        }
    }
}

/// The shared looks of a car standing at the kerb.
pub struct Still {
    id: VehicleId,
    levels: [Rc<Level>; 2],
    materials: [MaterialId; 2],
}

impl Still {
    pub fn new(garage: &mut Garage, r: &mut Renderer, car: &Car, colors: [String; 3]) -> Still {
        let mut look = CarLook::new(car.kind);
        look.livery = Some(colors);
        look.civil = true;
        let view = CarView::new(garage, r, car, &look);
        Still {
            id: car.kind,
            levels: [view.far.clone(), garage.civil_level(r, car.kind, 2)],
            materials: view.materials,
        }
    }
}

/// Per-frame inputs that are not part of the car.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub dt: f64,
    /// 0 is the state given to [`CarView::capture`], 1 the current one.
    pub alpha: f64,
    pub camera: DVec3,
    /// A local player's car: always the near level.
    pub mine: bool,
    /// Seen from inside, so the seated figure replaces the pilot mesh.
    pub inside: bool,
    /// Bit `i` draws in view `i`.
    pub views: u8,
}

impl Default for Frame {
    fn default() -> Frame {
        Frame {
            dt: 1.0 / 60.0,
            alpha: 1.0,
            camera: DVec3::ZERO,
            mine: false,
            inside: false,
            views: !0,
        }
    }
}

struct Deformed {
    state: Body,
    /// Own copies of body, far body, front, rear and interior.
    meshes: [Option<MeshId>; 5],
    revision: u64,
}

struct Dash {
    texture: Option<TextureId>,
    count: u32,
}

pub struct CarView {
    kind: VehicleId,
    own_paint: Option<Paint>,
    near: Rc<Level>,
    far: Rc<Level>,
    /// The third level of a car in city traffic.
    tiny: Option<Rc<Level>>,
    /// The materials belong to the garage's fleet.
    shared: bool,
    paint: CarPaint,
    /// Shadow casting and not.
    materials: [MaterialId; 2],
    anim: Anim,
    tyre: &'static str,
    deformed: Option<Deformed>,
    fixed: u32,
    previous: Option<([f64; 3], [f64; 4], [f64; 4])>,
    dash: Dash,
    /// The player's car mirrors `Renderer::probe` and is left out of it.
    reflects: bool,
    inside: bool,
    root: DMat4,
    pose: Option<Pose>,
}

impl CarView {
    pub fn new(garage: &mut Garage, r: &mut Renderer, car: &Car, look: &CarLook) -> CarView {
        let id = car.kind;
        let near = garage.level(r, id, false);
        let (far, tiny) = if look.civil {
            (
                garage.civil_level(r, id, 1),
                Some(garage.civil_level(r, id, 2)),
            )
        } else {
            (garage.level(r, id, true), None)
        };
        let colors = look.colors();
        let tyre = car.compound().col;
        let own = look.own_paint();
        let mut paint = CarPaint::new(
            id,
            &near.model,
            colors.clone(),
            look.team,
            tyre,
            look.helmet.as_deref(),
            look.cheat,
        );
        paint.custom = own;
        let c = [colors[0].as_str(), colors[1].as_str(), colors[2].as_str()];
        let mut textures = [None; 4];
        if paint.decal {
            let key = format!(
                "{}|{}|{}|{c:?}|{}|{}",
                look.name,
                look.no,
                look.team_name,
                look.cheat,
                own.is_some()
            );
            textures[2] = Some(*garage.decals.entry(key).or_insert_with(|| {
                let image = decal(
                    &look.name,
                    look.no,
                    &look.team_name,
                    c,
                    look.cheat,
                    own.is_some(),
                );
                r.add_texture(upload::texture(image, true))
            }));
        }
        if let Some(d) = design(id.key()) {
            let size = if garage.quality > 0.9 && !look.civil {
                2048
            } else {
                1024
            };
            let no = if look.no == 0 || look.civil {
                17
            } else {
                look.no
            };
            // a plain paint leaves no graphics in the other two colours
            let plain = own.is_some_and(|p| PATTERNS[usize::from(p.pattern)] == "없음");
            let c = if plain { [c[0]; 3] } else { c };
            let key = format!("{}|{c:?}|{size}|{no}|{}", id.key(), own.is_some());
            let _ = d;
            let [colour, mask] = *garage.atlases.entry(key).or_insert_with(|| {
                draw_atlas(id.key(), id.def().name, c, size, no, own.is_some())
                    .map(|i| r.add_texture(upload::texture(i, true)))
            });
            textures[2] = Some(colour);
            textures[3] = Some(mask);
        }
        let key = look.civil.then(|| format!("{}|{c:?}", id.key()));
        let fleet = key.as_ref().and_then(|k| garage.fleet.get(k)).copied();
        let materials = fleet.unwrap_or_else(|| {
            let mut material = garage.paint_material(&paint, textures);
            let cast = r.add_material(material.clone());
            material.cast_shadow = false;
            [cast, r.add_material(material)]
        });
        if let Some(k) = key {
            garage.fleet.insert(k, materials);
        }
        garage.shadows.entry(id).or_insert_with(|| {
            let (image, quad) = carview::contact_shadow(car);
            let texture = r.add_texture(upload::texture(image, false));
            Shadow {
                mesh: r.add_mesh(upload::welded(&quad)),
                material: r.add_material(Material {
                    textures: [Some(texture), None, None, None],
                    unlit: true,
                    fog: false,
                    blend: Blend::Alpha,
                    depth_write: Some(false),
                    depth_bias: 6,
                    double_sided: true,
                    cast_shadow: false,
                    order: 4,
                    ..Default::default()
                }),
            }
        });
        CarView {
            kind: id,
            own_paint: look.paint,
            near,
            far,
            tiny,
            shared: look.civil,
            paint,
            materials,
            anim: Anim::default(),
            tyre,
            deformed: None,
            fixed: car.fixed,
            previous: None,
            reflects: false,
            dash: Dash {
                texture: None,
                count: 0,
            },
            inside: false,
            root: DMat4::IDENTITY,
            pose: None,
        }
    }

    /// Whether this view was built with that paint.
    pub fn painted(&self, paint: Option<Paint>) -> bool {
        self.own_paint == paint
    }

    /// The vehicle this view was built for.
    pub fn kind(&self) -> VehicleId {
        self.kind
    }

    pub fn remove(self, r: &mut Renderer) {
        for m in self.materials.into_iter().filter(|_| !self.shared) {
            r.remove_material(m);
        }
        for m in self.deformed.iter().flat_map(|d| d.meshes).flatten() {
            r.remove_mesh(m);
        }
        if let Some(t) = self.dash.texture {
            r.remove_texture(t);
        }
    }

    /// Gives the car materials of its own before one is changed.
    fn own(&mut self, r: &mut Renderer) {
        if self.shared {
            self.shared = false;
            self.materials = self.materials.map(|m| {
                let copy = r.material_mut(m).cloned().unwrap_or_default();
                r.add_material(copy)
            });
        }
    }

    /// Marks the car the reflection cube is centred on.
    pub fn set_reflect(&mut self, r: &mut Renderer, reflects: bool) {
        if self.reflects == reflects {
            return;
        }
        self.own(r);
        self.reflects = reflects;
        for id in self.materials {
            if let Some(m) = r.material_mut(id) {
                m.user[7][3] = f32::from(u8::from(reflects));
            }
        }
    }

    /// The near model, for seating the driver.
    pub fn model(&self) -> &Model {
        &self.near.model
    }

    /// Car frame to world, as of the last [`CarView::update`].
    pub fn root(&self) -> DMat4 {
        self.root
    }

    /// Steering wheel frame to world.
    pub fn helm(&self) -> DMat4 {
        let [pitch, roll] = self.pose.as_ref().map_or([-0.35, 0.0], |p| p.helm);
        let turn = DMat3::from_rotation_x(pitch) * DMat3::from_rotation_z(roll);
        self.root
            * DMat4::from_translation(DVec3::from_array(self.near.model.wheel_at))
            * DMat4::from_mat3(turn)
    }

    /// Remembers the state before a simulation step, for interpolation.
    pub fn capture(&mut self, car: &Car) {
        let rot = [0, 1, 2, 3].map(|i| car.wh[i].rot);
        self.previous = Some((car.p, car.q, rot));
    }

    fn placement(&self, car: &Car, alpha: f64) -> (DMat4, [f64; 4]) {
        let now = [0, 1, 2, 3].map(|i| car.wh[i].rot);
        let current = carview::root_matrix(car);
        let Some((p, q, rot)) = self.previous.filter(|_| alpha < 1.0) else {
            return (current, now);
        };
        let turn = DQuat::from_array(q)
            .normalize()
            .slerp(DQuat::from_array(car.q).normalize(), alpha);
        let at = DVec3::from_array(p).lerp(DVec3::from_array(car.p), alpha)
            - turn * DVec3::Y * car.hcg();
        let wheels = [0, 1, 2, 3].map(|i| rot[i] + (now[i] - rot[i]) * alpha);
        (DMat4::from_rotation_translation(turn, at), wheels)
    }

    /// Draws the gear and speed screen on the steering wheel. Call each frame
    /// while the driver's view is inside the car.
    pub fn dash(&mut self, r: &mut Renderer, info: &DashInfo) {
        self.dash.count += 1;
        if self.dash.texture.is_some() && self.dash.count % 3 != 0 {
            return;
        }
        let texture = r.add_texture(upload::texture(carview::dash(info), false));
        if self.paint.screen.is_none() {
            self.paint = self.paint.clone().with_screen(self.near.model.eye);
        }
        let user = self.paint.uniforms();
        self.own(r);
        for m in self.materials {
            if let Some(m) = r.material_mut(m) {
                m.textures[0] = Some(texture);
                m.user[5] = user[5];
            }
        }
        if let Some(old) = self.dash.texture.replace(texture) {
            r.remove_texture(old);
        }
    }

    fn damage(&mut self, garage: &mut Garage, r: &mut Renderer, car: &Car) {
        if self.deformed.is_none() {
            if car.dents.is_empty() && !car.lost.iter().any(|&l| l) {
                self.fixed = car.fixed;
                return;
            }
            self.deformed = Some(Deformed {
                state: Body::new(&self.near.model, &self.far.model, self.fixed),
                meshes: [None; 5],
                revision: 0,
            });
        }
        let Some(d) = &mut self.deformed else { return };
        let seed = &mut garage.seed;
        let debris = d.state.sync(car, &self.near.model, || Garage::random(seed));
        if d.revision != d.state.revision {
            d.revision = d.state.revision;
            let meshes = [
                Some(&d.state.body),
                Some(&d.state.body_lo),
                d.state.front.as_ref(),
                d.state.rear.as_ref(),
                d.state.inner.as_ref(),
            ];
            for (slot, geo) in d.meshes.iter_mut().zip(meshes) {
                let Some(geo) = geo else { continue };
                match slot {
                    Some(id) => r.update_mesh(*id, upload::mesh(geo)),
                    None => *slot = Some(r.add_mesh(upload::welded(geo))),
                }
            }
        }
        for piece in &debris {
            garage.fling(r, piece, car, self.materials[0]);
        }
    }

    /// Queues this frame's draws.
    pub fn update(&mut self, garage: &mut Garage, r: &mut Renderer, car: &Car, f: Frame) {
        let distance = DVec3::from_array(car.p).distance(f.camera);
        let (root, rot) = self.placement(car, f.alpha);
        self.root = root;
        if car.fixed != self.fixed && self.deformed.is_none() {
            self.fixed = car.fixed;
        }
        self.damage(garage, r, car);
        let mut pose = carview::pose(car, &self.near.model, &mut self.anim, f.dt, distance);
        for (i, spin) in pose.spin.iter_mut().enumerate() {
            spin[0] = if i % 2 == 1 { -rot[i] } else { rot[i] };
        }
        let tyre = car.compound().col;
        if tyre != self.tyre {
            self.tyre = tyre;
            self.own(r);
            self.paint.tyre = tyre.to_string();
            let color = Color::parse(tyre).linear();
            for m in self.materials {
                if let Some(m) = r.material_mut(m) {
                    m.user[4][..3].copy_from_slice(&color);
                }
            }
        }
        if f.inside != self.inside {
            self.inside = f.inside;
            self.own(r);
            let cab = self.near.model.cab.filter(|_| f.inside);
            let value = cab.map_or([0.0; 4], |[a, b, w]| [a as f32, b as f32, w as f32, 1.0]);
            for m in self.materials {
                if let Some(m) = r.material_mut(m) {
                    m.user[6] = value;
                }
            }
        }
        self.pose = Some(pose);
        if distance < HIDE {
            self.queue(garage, r, car, f, distance);
        }
    }

    fn queue(&self, garage: &mut Garage, r: &mut Renderer, car: &Car, f: Frame, distance: f64) {
        let Some(pose) = &self.pose else { return };
        let step = if self.tiny.is_some() {
            garage.lod_distance.min(18.0)
        } else {
            garage.lod_distance
        };
        let low = !(f.mine || distance < step);
        let tiny = self.tiny.as_ref().filter(|_| !f.mine && distance > 45.0);
        let level = match tiny {
            Some(t) => t,
            None if low => &self.far,
            None => &self.near,
        };
        let model = &self.near.model;
        let shadows = f64::from(r.quality().shadow_far) * 1.1;
        let material = self.materials[usize::from(distance >= shadows)];
        let root = self.root;
        let Lights {
            brake,
            rain,
            heat,
            head,
        } = pose.lights;
        let param = [brake, rain, heat, head];
        let views = if self.reflects {
            f.views & !PROBE_VIEW
        } else {
            f.views
        };
        let item = |mesh, material, at, alpha| DrawItem {
            mesh,
            material,
            instance: Instance {
                transform: at,
                color: [1.0, 1.0, 1.0, alpha],
                param,
            },
            views,
        };
        let draw = |r: &mut Renderer, mesh: MeshId, material: MaterialId, at: DMat4| {
            r.draw_item(item(mesh, material, at, 1.0));
        };
        let own = |slot: usize, shared: Option<MeshId>| {
            shared.map(|s| {
                self.deformed
                    .as_ref()
                    .and_then(|d| d.meshes[slot])
                    .unwrap_or(s)
            })
        };
        let shift = |p: [f64; 3]| root * DMat4::from_translation(DVec3::from_array(p));

        let body = if low { 1 } else { 0 };
        if let Some(mesh) = own(body, Some(level.body)) {
            draw(r, mesh, material, root);
        }
        let nose_gone = self.deformed.as_ref().is_some_and(|d| d.state.nose_gone());
        if !nose_gone {
            // the far flaps keep their shape, as in the original
            if let Some(mesh) = if low {
                level.front
            } else {
                own(2, level.front)
            } {
                let at = shift(model.front_at) * DMat4::from_rotation_x(pose.flaps[0]);
                draw(r, mesh, material, at);
            }
        }
        if let Some(mesh) = if low { level.rear } else { own(3, level.rear) } {
            let at = shift(model.rear_at) * DMat4::from_rotation_x(pose.flaps[1]);
            draw(r, mesh, material, at);
        }
        if let (Some(mesh), Some((pitch, at))) = (level.bed, pose.bed) {
            let at = root * DMat4::from_translation(at) * DMat4::from_rotation_x(pitch);
            draw(r, mesh, material, at);
        }
        if f.inside && !low {
            if let Some(mesh) = own(4, level.inner) {
                draw(r, mesh, self.materials[1], root);
            }
        }
        if !low {
            draw(r, level.helm, material, self.helm());
        }
        let driven = car.driver != DriverKind::None || f.mine;
        if let (Some(mesh), true) = (level.pilot, driven && !f.inside) {
            draw(r, mesh, material, root);
        }
        for (i, wheel) in pose.wheels.iter().enumerate() {
            if !wheel.visible {
                continue;
            }
            let mesh = if car.wh[i].front { level.wf } else { level.wr };
            let [pitch, yaw] = pose.spin[i];
            let at = root
                * Node::matrix(wheel)
                * DMat4::from_rotation_y(yaw)
                * DMat4::from_rotation_x(pitch);
            // the alpha tells the shader this is a wheel, for the rim colour
            r.draw_item(item(mesh, material, at, 0.5));
        }
        if let (Some(wings), Some(folds)) = (level.winglet, pose.winglets) {
            if self.anim.fold > 0.02 {
                for (k, [scale, roll]) in folds.into_iter().enumerate() {
                    let s = if k == 0 { 1.0 } else { -1.0 };
                    let at = root
                        * DMat4::from_translation(carview::winglet_hinge(s))
                        * DMat4::from_rotation_z(roll)
                        * DMat4::from_scale(DVec3::new(scale.abs(), 1.0, 1.0));
                    draw(r, wings[k], material, at);
                }
            }
        }
        if car.d.auto && car.fsd > 0 && distance < 400.0 {
            if let Some(pod) = design(car.kind.key()).and_then(|d| d.pod) {
                let mesh = *garage.fsd.entry(car.kind).or_insert_with(|| {
                    r.add_mesh(upload::welded(&carview::fsd_light(pod, car.d.hl)))
                });
                let light = *garage.fsd_material.get_or_insert_with(|| {
                    let [x, y, z] = carview::FSD_COLOR;
                    r.add_material(Material {
                        color: [x, y, z, 1.0],
                        unlit: true,
                        fog: false,
                        ..Default::default()
                    })
                });
                draw(r, mesh, light, root);
            }
        }
        if pose.shadow_visible {
            if let Some(s) = garage.shadows.get(&car.kind) {
                draw(r, s.mesh, s.material, shift([0.0, 0.015, 0.0]));
            }
        }
    }
}

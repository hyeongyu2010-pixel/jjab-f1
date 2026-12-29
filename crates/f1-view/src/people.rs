//! The drivers: on foot, or seated in the cockpit (`human.js` and its use in
//! `main.js`).

use std::collections::HashMap;

use f1_core::ped::Ped;
use f1_core::people::{Face, TEAMS};
use f1_core::physics::Car;
use f1_core::world::Pilot;
use f1_gen::carview::CarPaint;
use f1_gen::geom::Geo;
use f1_gen::human::{self, Bone, Rig, Seat};
use f1_gen::paint::Color;
use f1_render::glam::{DMat3, DMat4, DQuat, DVec3};
use f1_render::{DrawItem, Instance, Material, MaterialId, MeshId, Renderer, ShaderId, TextureId};

use crate::cars::{CarView, Garage};
use crate::upload;

#[derive(Clone, Debug, PartialEq)]
pub struct DriverLook {
    pub name: String,
    pub no: u32,
    pub team_name: String,
    pub colors: [String; 3],
    pub face: Face,
    pub helmet: String,
    pub cheat: bool,
    /// The fine head mesh (players), not the coarse one.
    pub fine: bool,
}

impl DriverLook {
    pub fn pilot(p: &Pilot) -> DriverLook {
        let team = &TEAMS[p.team % TEAMS.len()];
        DriverLook {
            name: p.name.clone(),
            no: p.no,
            team_name: team.name.to_string(),
            colors: team.c.map(str::to_string),
            face: p.face.unwrap_or(human::FACE0),
            helmet: p.helmet.clone().unwrap_or_else(|| team.c[2].to_string()),
            cheat: false,
            fine: true,
        }
    }
}

struct Head {
    head: MeshId,
    hair: Option<MeshId>,
}

/// Meshes and shaders shared by all drivers.
pub struct People {
    suit: ShaderId,
    skin: ShaderId,
    hair: ShaderId,
    body: MeshId,
    eyes: MeshId,
    lids: [MeshId; 2],
    helmet: MeshId,
    heads: HashMap<String, Head>,
    suits: HashMap<String, TextureId>,
    seed: u64,
}

impl People {
    pub fn new(r: &mut Renderer) -> People {
        let mut add = |g: &Geo| r.add_mesh(upload::mesh(g));
        let body = add(&human::body_geo());
        let eyes = add(&human::eye_geo());
        let lids = [add(&human::lid_geo(true)), add(&human::lid_geo(false))];
        let mut shell = human::helmet_geo();
        if shell.attr("aO").is_none() {
            shell.fill("aO", 1.0);
        }
        let helmet = add(&shell);
        People {
            suit: r.add_shader(f1_gen::shaders::SUIT),
            skin: r.add_shader(f1_gen::shaders::SKIN),
            hair: r.add_shader(f1_gen::shaders::HAIR),
            body,
            eyes,
            lids,
            helmet,
            heads: HashMap::new(),
            suits: HashMap::new(),
            seed: 0x9e37_79b9_7f4a_7c15,
        }
    }

    fn random(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub struct HumanView {
    pub rig: Rig,
    /// Feet and facing, or the seat frame.
    pub root: DMat4,
    pub helmet_on: bool,
    /// False in the cockpit view, where the camera is inside the head.
    pub head_visible: bool,
    head: MeshId,
    hair: Option<MeshId>,
    /// Suit, skin, double sided skin, hair, helmet.
    materials: [MaterialId; 5],
}

fn rgb(c: &str, w: f32) -> [f32; 4] {
    let [r, g, b] = Color::parse(c).linear();
    [r, g, b, w]
}

impl HumanView {
    pub fn new(
        people: &mut People,
        garage: &Garage,
        r: &mut Renderer,
        look: &DriverLook,
    ) -> HumanView {
        let face = look.face;
        let key = format!("{face:?}{}", look.fine);
        let head = people.heads.entry(key).or_insert_with(|| Head {
            head: r.add_mesh(upload::mesh(&human::head_geo(&face, look.fine))),
            hair: human::hair_geo(&face, look.fine).map(|g| r.add_mesh(upload::mesh(&g))),
        });
        let (head, hair) = (head.head, head.hair);
        let c = [0, 1, 2].map(|i| look.colors[i].as_str());
        let key = format!(
            "{}|{}|{}|{c:?}|{}",
            look.name, look.no, look.team_name, look.cheat
        );
        let print = *people.suits.entry(key).or_insert_with(|| {
            let image = human::suit_texture(&look.name, look.no, &look.team_name, c, look.cheat);
            r.add_texture(upload::texture(image, true))
        });

        let mut suit = Material {
            shader: people.suit,
            roughness: 0.8,
            textures: [Some(print), None, None, None],
            ..Default::default()
        };
        for i in 0..3 {
            suit.user[i] = rgb(c[i], 0.0);
        }
        let pick = |list: &[&str], i: u8| list[usize::from(i) % list.len()].to_string();
        let mut user = [[0.0; 4]; 8];
        user[0] = rgb(&pick(&human::SKINS, face.skin), face.beard as f32);
        user[1] = rgb(
            &pick(&human::HAIRC, face.hc),
            (0.7 + face.brow * 0.6) as f32,
        );
        user[2] = rgb(
            &pick(&human::EYEC, face.eye),
            if face.hair == 4 { 1.0 } else { 0.0 },
        );
        let skin = Material {
            shader: people.skin,
            roughness: 0.5,
            user,
            ..Default::default()
        };
        let wet = Material {
            double_sided: true,
            ..skin.clone()
        };
        let hairs = Material {
            shader: people.hair,
            roughness: 0.62,
            user,
            ..Default::default()
        };
        // the helmet uses the car paint, centred on itself
        let paint = CarPaint {
            colors: look.colors.clone(),
            pattern: 0,
            decal: false,
            atlas: false,
            atlas_kind: 0,
            arch: None,
            helmet_at: [0.0; 3],
            helmet: look.helmet.clone(),
            tyre: "#e8332a".to_string(),
            gold: false,
            screen: None,
            custom: None,
            split: 0.0,
        };
        let mut shell = garage.paint_material(&paint, [None; 4]);
        shell.motion_mask = false;
        HumanView {
            rig: Rig::new(people.random() * 10.0),
            root: DMat4::IDENTITY,
            helmet_on: false,
            head_visible: true,
            head,
            hair,
            materials: [suit, skin, wet, hairs, shell].map(|m| r.add_material(m)),
        }
    }

    pub fn remove(self, r: &mut Renderer) {
        for m in self.materials {
            r.remove_material(m);
        }
    }

    /// Poses the figure from the walking state. `look` is where the head turns,
    /// `[yaw, pitch]`.
    pub fn walk(&mut self, people: &mut People, ped: &Ped, look: [f64; 2], dt: f64) {
        let roll = people.random();
        self.rig.update(ped, look, dt, || roll);
        self.root = DMat4::from_translation(DVec3::from_array(self.rig.position))
            * DMat4::from_rotation_y(self.rig.yaw);
        self.head_visible = true;
    }

    /// Both hands go out in turn for something in front at table height.
    /// Call after [`HumanView::walk`].
    pub fn grab(&mut self, time: f64) {
        for (left, s) in [(true, -1.0), (false, 1.0)] {
            let u = 0.5 + 0.5 * (time * 6.0).sin() * s;
            let at = DVec3::new(s * (0.13 + 0.05 * u), 0.98 + 0.1 * u, -0.24 - 0.24 * u);
            self.rig.hand(left, at, DVec3::new(s * 0.6, 0.7, 0.25));
        }
    }

    /// Seats the figure in a car: head at the eye point, hands on the wheel.
    /// Call after [`CarView::update`].
    pub fn sit(&mut self, view: &CarView, car: &Car) {
        let model = view.model();
        let single = car.kind.key() == "f1" || model.lm;
        self.rig.seat(
            1.0,
            1.0,
            Seat {
                f1: single,
                y: 0.2,
                hands: true,
            },
        );
        let frame = view.root();
        let turn = DQuat::from_mat3(&DMat3::from_mat4(frame)).normalize();
        let head = turn * self.rig.world()[Bone::Head as usize].w_axis.truncate();
        let [x, y, z] = model.eye;
        let eye = frame.transform_point3(DVec3::new(x, y - 0.115, z + 0.1));
        self.root = DMat4::from_rotation_translation(turn, eye - head);
        let wheel = view.helm();
        let local = self.root.inverse();
        let spread = if car.kind.key() == "f1" { 1.0 } else { 1.15 };
        for (left, s) in [(true, -1.0), (false, 1.0)] {
            let grip = wheel.transform_point3(DVec3::new(s * 0.15 * spread, 0.0, 0.035));
            self.rig.hand(
                left,
                local.transform_point3(grip),
                DVec3::new(s * 0.6, 0.55, 0.1),
            );
        }
    }

    pub fn draw(&self, people: &People, r: &mut Renderer, views: u8) {
        let item = |mesh, material, at: DMat4| DrawItem {
            mesh,
            material,
            instance: Instance::from(at),
            views,
        };
        let [suit, skin, wet, hair, shell] = self.materials;
        let bones = self.rig.skin_matrices().map(|m| m.as_mat4());
        r.draw_skinned(item(people.body, suit, self.root), &bones);
        if !self.head_visible {
            return;
        }
        let hold = self.root
            * self.rig.world()[Bone::Head as usize]
            * DMat4::from_translation(DVec3::from_array(human::HOLD));
        r.draw_item(item(self.head, skin, hold));
        r.draw_item(item(people.eyes, wet, hold));
        let [y, z] = self.rig.lid;
        r.draw_item(item(
            people.lids[0],
            wet,
            hold * DMat4::from_translation(DVec3::new(0.0, y, z)),
        ));
        r.draw_item(item(people.lids[1], wet, hold));
        if self.helmet_on {
            let at = DVec3::from_array(human::HELMET_AT);
            r.draw_item(item(
                people.helmet,
                shell,
                hold * DMat4::from_translation(at),
            ));
        } else if let Some(mesh) = self.hair {
            r.draw_item(item(mesh, hair, hold));
        }
    }
}

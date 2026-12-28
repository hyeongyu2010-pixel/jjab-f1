//! The car shader parses, and damage, pose and textures behave.

use f1_core::physics::{Car, Dent, DentKind};
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_gen::carview::{self, Anim, Body, DashInfo};

const STUBS: &str = "
struct VertexData { position: vec3f, normal: vec3f, uv: vec2f, color: vec4f, a: vec4f, b: vec4f, c: vec4f }
struct VsOut { @builtin(position) clip: vec4f, @location(0) world: vec3f, @location(1) normal: vec3f,
  @location(2) uv: vec2f, @location(3) color: vec4f, @location(4) a: vec4f, @location(5) b: vec4f,
  @location(6) c: vec4f, @location(7) local: vec3f, @location(8) local_normal: vec3f,
  @location(9) @interpolate(flat) param: vec4f }
struct Surface { base: vec4f, normal: vec3f, roughness: f32, metalness: f32, emissive: vec3f, ao: f32,
  clearcoat: f32, clearcoat_roughness: f32, unlit: bool, fog: bool,
  clearcoat_normal: vec3f, diffuse_scale: vec3f, specular_scale: f32, clearcoat_scale: f32,
  specular_override: vec4f, clearcoat_override: vec4f }
struct MaterialU { color: vec4f, emissive_rough: vec4f, params: vec4f, uv: vec4f, flags: vec4u, user: array<vec4f, 8> }
struct Globals { camera: vec4f, sun: vec4f, sun_color: vec4f, fog_sun: vec4f, view: mat4x4f }
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(4) var env_sampler: sampler;
@group(0) @binding(7) var probe_map: texture_cube<f32>;
@group(1) @binding(0) var<uniform> m: MaterialU;
@group(1) @binding(1) var t0: texture_2d<f32>;
@group(1) @binding(6) var s1: sampler;
@group(1) @binding(3) var t2: texture_2d<f32>;
@group(1) @binding(4) var t3: texture_2d<f32>;
@group(1) @binding(5) var s0: sampler;
@group(1) @binding(7) var s2: sampler;
@group(1) @binding(8) var s3: sampler;
@fragment fn main(i: VsOut) -> @location(0) vec4f {
  var s: Surface;
  surface_hook(&s, i);
  return s.base;
}
";

#[test]
fn shaders_are_valid() {
    for hook in [
        f1_gen::shaders::CAR,
        f1_gen::shaders::SUIT,
        f1_gen::shaders::SKIN,
        f1_gen::shaders::HAIR,
    ] {
        let source = format!("{STUBS}{hook}");
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
    }
}

fn car(id: VehicleId) -> Car {
    Car::new(SpecPatch::EMPTY, TyreId::ALL[0], id)
}

#[test]
fn dents_deform_and_repair_restores() {
    let id = VehicleId::ALL[0];
    let model = carview::model(id, 0.42);
    let mut car = car(id);
    let mut body = Body::new(&model, &model, car.fixed);
    car.dents.push(Dent {
        kind: DentKind::Front,
        x: 0.0,
        y: 0.3,
        z: -2.5,
        dx: 0.0,
        dz: 1.0,
        s: 14.0,
        vt: 0.0,
        wall: None,
        sd: Some(1.5),
    });
    car.lost[0] = true;
    let debris = body.sync(&car, &model, || 0.5);
    assert!(debris.iter().any(|d| d.wheel.is_some()));
    assert!(debris.len() > 1);
    assert_ne!(body.body.positions(), model.body.positions());
    assert!(body.body.positions().iter().all(|v| v.is_finite()));
    car.fixed += 1;
    car.dents.clear();
    car.lost = [false; 4];
    body.sync(&car, &model, || 0.5);
    assert_eq!(body.body.positions(), model.body.positions());
}

#[test]
fn pose_shadow_and_dash() {
    let id = VehicleId::ALL[0];
    let model = carview::model(id, 0.42);
    let car = car(id);
    let pose = carview::pose(&car, &model, &mut Anim::default(), 0.016, 10.0);
    assert!(pose.wheels.iter().all(|w| w.visible && w.at.is_finite()));
    let (image, quad) = carview::contact_shadow(&car);
    assert_eq!(image.rgba.len(), 48 * 112 * 4);
    assert_eq!(quad.count(), 4);
    let dash = carview::dash(&DashInfo {
        gear: "3".into(),
        rev: 0.9,
        lap: "1/3".into(),
        battery: 0.5,
        speed_kmh: 212.0,
    });
    assert_eq!((dash.width, dash.height), (384, 224));
}

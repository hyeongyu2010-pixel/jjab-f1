//! `WorldView` against a real world. Only the CPU side of the renderer runs.

use f1_core::circuits::circuit;
use f1_core::physics::{Car, PhysicsContext};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_core::world::{Pilot, Rng, World, WorldOptions};
use f1_render::{Camera, Quality, Renderer};
use f1_view::people::DriverLook;
use f1_view::world::{Draw, Eye, WorldView};
use std::sync::Arc;

#[test]
fn follows_a_world() {
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == "monza").unwrap();
    let track = Arc::new(Track::new(raw, circuit("monza").unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    let options = WorldOptions {
        me: Pilot::new("P1", 1),
        ..WorldOptions::default()
    };
    let mut world = World::new(
        track,
        terrain,
        options,
        PhysicsContext::default(),
        Rng::new(1),
    );

    let mut r = Renderer::new(Quality::HIGH);
    let mut view = WorldView::new(&mut r);
    let colors = ["#ff0000", "#ffffff", "#000000"].map(String::from);
    let at = f1_render::DVec3::from_array(world.cars[0].p);
    let eyes = [Eye {
        camera: Camera {
            position: at + f1_render::DVec3::new(0., 3., 8.),
            target: at,
            ..Camera::default()
        },
        inside: true,
    }];
    let draw = |view: &mut WorldView, r: &mut Renderer, world: &World| {
        r.clear_frame();
        view.draw(
            r,
            world,
            &Draw {
                eyes: &eyes,
                colors: &colors,
                dt: 1. / 60.,
                alpha: 0.5,
            },
        );
    };
    draw(&mut view, &mut r, &world);
    view.capture(&world);
    draw(&mut view, &mut r, &world);
    let player = world.players[0].car.and_then(|id| world.car(id)).unwrap();
    let centre = r.probe.expect("reflection probe");
    assert!((centre.y - player.p[1] - 0.45).abs() < 1e-9);

    // a car that left the world loses its view
    world.cars.pop();
    world.entries.pop();
    draw(&mut view, &mut r, &world);

    view.clear(&mut r);
    assert!(r.probe.is_none());
}

/// The menu's car keeps one id whatever it is, so its view must follow the
/// vehicle, not the id.
#[test]
fn the_menu_car_takes_the_model_of_the_vehicle_picked() {
    let mut r = Renderer::new(Quality::HIGH);
    let mut view = WorldView::new(&mut r);
    let me = DriverLook::pilot(&Pilot::new("P1", 1));
    let mut show = |kind: VehicleId| {
        let car = Car::new(SpecPatch::EMPTY, TyreId::Soft, kind);
        view.showcase(
            &mut r,
            &car,
            &me,
            "#ffffff",
            None,
            f1_render::DVec3::ZERO,
            0.,
        );
        view.eye(car.id)
    };
    let f1 = show(VehicleId::F1);
    let tow = show(VehicleId::Tow);
    assert_ne!(f1, tow, "still the old model");
    assert_eq!(show(VehicleId::F1), f1);
}

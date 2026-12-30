//! The circuits around the open city: the nearest one is built on a thread,
//! fed into the renderer a little each frame and dropped again far away.

use std::sync::{mpsc, Arc};
use web_time::Instant;

use f1_core::city::City;
use f1_render::{Quality, Renderer};
use f1_scenery::Scene;

use crate::scenery::{detail, SceneryFrame, SceneryLoader, SceneryView};

/// Distance from a circuit's area to start loading it, and to drop it.
const NEAR: f64 = 420.;
const FAR: f64 = 900.;
/// Time per frame for uploads.
const BUDGET: u128 = 3;

enum Stage {
    Building(mpsc::Receiver<Scene>),
    Loading(Box<(Scene, SceneryLoader)>),
    Ready(Box<SceneryView>),
}

#[derive(Default)]
pub struct Plots {
    active: Option<(usize, Stage)>,
}

impl Plots {
    /// The circuit on screen, whose stand-in the city should hide.
    pub fn shown(&self) -> Option<u8> {
        match self.active {
            Some((k, Stage::Ready(_))) => Some(k as u8),
            _ => None,
        }
    }

    pub fn clear(&mut self, r: &mut Renderer) {
        match self.active.take() {
            Some((_, Stage::Ready(view))) => view.unload(r),
            Some((_, Stage::Loading(l))) => l.1.finish().unload(r),
            _ => {}
        }
    }

    /// `block` waits for the thread, for runs that must not depend on it.
    pub fn update(
        &mut self,
        r: &mut Renderer,
        city: &Arc<City>,
        quality: &Quality,
        frame: &SceneryFrame,
        block: bool,
    ) {
        let away = |k: usize| {
            let c = &city.circuits[k];
            frame
                .cameras
                .iter()
                .map(|q| -c.depth(q.position.x, q.position.z))
                .fold(f64::MAX, f64::min)
        };
        let nearest = (0..city.circuits.len()).min_by(|&a, &b| away(a).total_cmp(&away(b)));
        if let Some((k, _)) = self.active {
            let other = nearest.is_some_and(|n| n != k && away(n) < 0.);
            if away(k) > FAR || other {
                self.clear(r);
            }
        }
        if self.active.is_none() {
            let Some(k) = nearest.filter(|&k| away(k) < NEAR) else {
                return;
            };
            let (send, receive) = mpsc::channel();
            let (track, terrain) = (
                city.circuits[k].track.clone(),
                city.circuits[k].terrain.clone(),
            );
            let detail = detail(quality);
            let build = move || {
                // Nobody waits for it any more if this fails.
                let _ = send.send(f1_scenery::build(&track, &terrain, detail));
            };
            // A browser has no threads: the circuit is built in this frame.
            #[cfg(target_family = "wasm")]
            build();
            #[cfg(not(target_family = "wasm"))]
            if std::thread::Builder::new()
                .name("plot".into())
                .spawn(build)
                .is_err()
            {
                return;
            }
            self.active = Some((k, Stage::Building(receive)));
        }
        let Some((k, stage)) = &mut self.active else {
            return;
        };
        let track = &city.circuits[*k].track;
        if let Stage::Building(from) = stage {
            let scene = if block {
                from.recv().ok()
            } else {
                from.try_recv().ok()
            };
            let Some(scene) = scene else { return };
            let loader = SceneryLoader::new(&scene, quality);
            *stage = Stage::Loading(Box::new((scene, loader)));
        }
        if let Stage::Loading(l) = stage {
            let start = Instant::now();
            let (scene, loader) = &mut **l;
            loop {
                if loader.step(r, scene, track) {
                    let view = std::mem::replace(loader, SceneryLoader::empty()).finish();
                    *stage = Stage::Ready(Box::new(view));
                    break;
                }
                if !block && start.elapsed().as_millis() >= BUDGET {
                    return;
                }
            }
        }
        if let Stage::Ready(view) = stage {
            let frame = SceneryFrame {
                dt: frame.dt,
                cameras: frame.cameras,
                ..Default::default()
            };
            view.update(r, track, &frame);
        }
    }
}

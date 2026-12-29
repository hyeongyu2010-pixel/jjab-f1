//! Render every screen to PNG: `cargo run -p f1-ui --example screens -- DIR [WxH] [name]`.
use f1_core::circuits::circuit;
use f1_core::physics::PhysicsContext;
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::world::{Rng, SecondPlayer, World, WorldOptions};
use f1_render::{Quality, RenderTarget, Renderer, Vec2};
use f1_ui::menu::{Results, Tab};
use f1_ui::settings::Settings;
use f1_ui::{FrameInfo, Screen, Ui};
use std::sync::Arc;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

struct Gpu {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Gpu {
    fn new() -> Result<Gpu, String> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: f1_render::optional_features(&adapter),
            required_limits: f1_render::required_limits(&adapter, wgpu::Limits::default()),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        Ok(Gpu {
            adapter,
            device,
            queue,
        })
    }

    fn save(&self, r: &mut Renderer, size: [u32; 2], path: &str) -> Result<(), String> {
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        r.render(
            RenderTarget {
                adapter: &self.adapter,
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                view: &view,
                format: FORMAT,
                size,
            },
            1. / 60.,
        )?;
        let row = (size[0] * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * size[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            extent,
        );
        self.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        let data = buffer.get_mapped_range(..).map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity((size[0] * size[1] * 4) as usize);
        for line in data.chunks(row as usize) {
            pixels.extend_from_slice(&line[..size[0] as usize * 4]);
        }
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut png = png::Encoder::new(std::io::BufWriter::new(file), size[0], size[1]);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.write_header()
            .and_then(|mut w| w.write_image_data(&pixels))
            .map_err(|e| e.to_string())
    }
}

struct Built {
    track: Arc<Track>,
    terrain: Arc<Terrain>,
}

#[allow(clippy::field_reassign_with_default)]
fn world(b: &Built, two: bool, seconds: f32, ui: &mut Ui) -> World {
    let mut o = WorldOptions::default();
    o.tyre_sim = ui.settings.tyre_sim;
    o.warmup_lap = ui.settings.warmup_lap;
    if two {
        o.p2 = Some(SecondPlayer {
            car: o.car,
            spec: o.spec,
            tyre: o.tyre,
            me: f1_core::world::Pilot::new("2P", 2),
            livery: None,
        });
    }
    let mut w = World::new(
        b.track.clone(),
        b.terrain.clone(),
        o,
        PhysicsContext::default(),
        Rng::new(7),
    );
    ui.begin_race(&w);
    for i in 0..(seconds * 60.) as u32 {
        for p in &mut w.players {
            p.input.thr = if i > 60 { 1. } else { 0. };
        }
        w.update(1. / 60.);
        let events = w.take_events();
        ui.world_events(&w, &events);
        for h in &mut ui.huds {
            h.tick(1. / 60.);
        }
    }
    w
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().cloned().unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let size: [u32; 2] = args
        .get(1)
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
        .unwrap_or([1280, 720]);
    let only = args.get(2);
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == "spa").ok_or("no spa")?;
    let track = Arc::new(Track::new(raw, circuit("spa").ok_or("no spa")?));
    let terrain = Arc::new(Terrain::new(&track));
    let built = Built { track, terrain };
    let gpu = Gpu::new()?;
    let mut renderer = Renderer::new(Quality::HIGH);
    renderer.scene = false;
    let mut settings = Settings::default();
    settings.best.insert("spa_f1".into(), 104.512);
    settings.best.insert("spa_gt".into(), 139.004);
    let mut ui = Ui::new(&mut renderer.canvas, settings, &raws)?;
    ui.devices.resize(Vec2::new(size[0] as f32, size[1] as f32));
    let names = [
        "car", "track", "driver", "race", "online", "graphics", "keys", "pause", "results",
        "records", "cheat", "loading", "hud", "split", "bigmap", "lights", "warmup",
    ];
    for name in names {
        if only.is_some_and(|o| o != name) {
            continue;
        }
        ui.end_race();
        ui.menu.tab = match name {
            "track" => Tab::Track,
            "driver" => Tab::Driver,
            "race" => Tab::Race,
            "online" => Tab::Online,
            _ => Tab::Car,
        };
        ui.settings.two.on = name == "split";
        ui.settings.warmup_lap = name == "warmup";
        let w = match name {
            "hud" | "pause" | "results" | "bigmap" => Some(world(&built, false, 16., &mut ui)),
            "split" => Some(world(&built, true, 12., &mut ui)),
            "lights" => Some(world(&built, false, 4., &mut ui)),
            "warmup" => Some(world(&built, false, 12., &mut ui)),
            _ => None,
        };
        match name {
            "graphics" => ui.menu.open_graphics(),
            "keys" => ui.menu.open_keys(),
            "records" => ui.menu.open_records(),
            "cheat" => ui.menu.open_cheat(),
            "pause" => ui.pause(false, false),
            "results" => {
                if let Some(w) = &w {
                    let f = |v: f1_core::vehicles::VehicleId| v.def().name.to_string();
                    ui.menu.open_results(Results::from_world(w, &f));
                }
            }
            "bigmap" => ui.bigmap.on = true,
            _ => {}
        }
        for _ in 0..3 {
            renderer.clear_frame();
            let screen = match (&w, name) {
                (Some(world), _) => Screen::Race {
                    world,
                    names: &[],
                    feed: &[],
                    yaw: [0.; 2],
                },
                (None, "loading") => Screen::Loading {
                    text: "차량 배치",
                    progress: 0.55,
                    lite: false,
                },
                _ => Screen::Menu {
                    track: Some(&built.track),
                },
            };
            if w.is_none() {
                let s = Vec2::new(size[0] as f32, size[1] as f32);
                renderer
                    .canvas
                    .fill_rect(Vec2::ZERO, s, f1_ui::paint::rgb(0x24272a));
            } else {
                let s = Vec2::new(size[0] as f32, size[1] as f32);
                renderer
                    .canvas
                    .fill_rect(Vec2::ZERO, s, f1_ui::paint::rgb(0x6d7f62));
            }
            ui.frame(
                &mut renderer.canvas,
                screen,
                FrameInfo {
                    dt: 1. / 60.,
                    gpu_info: "그래픽 카드 · 1280×720 · 초당 60프레임",
                    screen: [1280, 720],
                    max_texture: 8192,
                    fps: 60.,
                },
            );
        }
        gpu.save(&mut renderer, size, &format!("{dir}/{name}.png"))?;
        println!("{name}");
    }
    Ok(())
}

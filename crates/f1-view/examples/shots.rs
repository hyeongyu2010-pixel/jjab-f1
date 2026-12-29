//! Renders every vehicle and the driver offscreen on DX12:
//! `cargo run -p f1-view --example shots -- <out> [original shots] [vehicle]`.
//! With the original's shots (docs-port/golden-models/view.mjs) it also writes
//! `sheet_<view>.png` with each vehicle as original | port.

use std::path::{Path, PathBuf};

use f1_core::circuits::circuit;
use f1_core::ped::Ped;
use f1_core::people::DRIVERS;
use f1_core::physics::{Car, Dent, DentKind, DriverKind};
use f1_core::rope::{Rope, RopeState};
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_core::world::Pilot;
use f1_gen::carview::DashInfo;
use f1_render::glam::{DMat4, DVec3};
use f1_render::material::hex_linear;
use f1_render::PROBE_VIEW;
use f1_render::{Camera, Look, Material, MeshData, Quality, RenderTarget, Renderer, Vertex};
use f1_view::cars::{CarLook, CarView, Frame, Garage};
use f1_view::people::{DriverLook, HumanView, People};
use f1_view::ropes::{RopeAssets, RopeView};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const W: u32 = 720;
const H: u32 = 405;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Gpu {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Gpu {
    fn new() -> Result<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
        println!("{}", adapter.get_info().name);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: f1_render::optional_features(&adapter),
                required_limits: f1_render::required_limits(&adapter, wgpu::Limits::default()),
                ..Default::default()
            }))?;
        Ok(Gpu {
            adapter,
            device,
            queue,
        })
    }

    fn frame(&self, r: &mut Renderer) -> Result<Vec<u8>> {
        let extent = wgpu::Extent3d {
            width: W,
            height: H,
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
            texture_binding_view_dimension: Default::default(),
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
                size: [W, H],
            },
            1. / 60.,
        )?;
        let row = (W * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * H),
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
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        let data = buffer.get_mapped_range(..)?;
        let mut pixels = Vec::with_capacity((W * H * 4) as usize);
        for line in data.chunks(row as usize) {
            pixels.extend_from_slice(&line[..W as usize * 4]);
        }
        Ok(pixels)
    }
}

fn save(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut png = png::Encoder::new(file, w, h);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(rgba)?;
    Ok(())
}

fn load(path: &Path) -> Option<Vec<u8>> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    (info.width == W && info.height == H && info.color_type == png::ColorType::Rgba).then_some(data)
}

struct Stage {
    gpu: Gpu,
    r: Renderer,
    floor: (f1_render::MeshId, f1_render::MaterialId),
    out: PathBuf,
}

impl Stage {
    /// Renders what `add` queues, twice (the first frame bakes the sky).
    fn shot(
        &mut self,
        name: &str,
        eye: DVec3,
        target: DVec3,
        fov: f32,
        add: &mut dyn FnMut(&mut Renderer),
    ) -> Result<()> {
        let mut pixels = Vec::new();
        for _ in 0..2 {
            self.r.clear_frame();
            self.r.views[0].camera = Camera {
                position: eye,
                target,
                fov,
                near: 0.05,
                ..Default::default()
            };
            self.r.views[0].cut = true;
            self.r.draw(self.floor.0, self.floor.1, DMat4::IDENTITY);
            add(&mut self.r);
            pixels = self.gpu.frame(&mut self.r)?;
        }
        save(&self.out.join(format!("{name}.png")), W, H, &pixels)
    }
}

fn floor() -> MeshData {
    let vertex = |x: f32, z: f32| Vertex {
        position: [x, 0.0, z],
        ..Default::default()
    };
    MeshData {
        vertices: vec![
            vertex(-100.0, -100.0),
            vertex(-100.0, 100.0),
            vertex(100.0, 100.0),
            vertex(100.0, -100.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Default::default()
    }
}

fn parked(id: VehicleId) -> Car {
    let mut car = Car::new(SpecPatch::EMPTY, TyreId::Soft, id);
    car.p = [0.0, car.hcg(), 0.0];
    car.q = [0.0, 0.0, 0.0, 1.0];
    car.r = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for w in &mut car.wh {
        w.x = if w.front { car.sag_f } else { car.sag_r };
        w.fz = 1000.0;
        w.rot = 0.0;
    }
    car.driver = DriverKind::Ai;
    car.v_f = 59.0;
    car
}

fn dents(car: &Car) -> Vec<Dent> {
    let dent = |kind, x, y, z, dx, dz, s, sd| Dent {
        kind,
        x,
        y,
        z,
        dx,
        dz,
        s,
        vt: 0.0,
        wall: None,
        sd: Some(sd),
    };
    vec![
        dent(DentKind::Front, 0.5, 0.4, -car.d.hl, 0.0, 1.0, 16.0, 1.5),
        dent(DentKind::Side, -car.d.hw, 0.5, 0.3, 1.0, 0.0, 13.0, 4.2),
    ]
}

fn me() -> Pilot {
    let d = &DRIVERS[0];
    let mut p = Pilot::new(d.name, d.no);
    p.team = d.team;
    p.face = Some(d.face);
    p
}

const VIEWS: [&str; 7] = [
    "front", "side", "rear", "far", "cockpit", "seated", "damaged",
];

fn car_shots(s: &mut Stage, garage: &mut Garage, people: &mut People, id: VehicleId) -> Result<()> {
    let key = id.key();
    let mut car = parked(id);
    let look = CarLook::new(id).pilot(&me());
    let mut view = CarView::new(garage, &mut s.r, &car, &look);
    let to = DVec3::new(0.0, 0.55, 0.0);
    let drive = |s: &mut Stage,
                 garage: &mut Garage,
                 view: &mut CarView,
                 car: &Car,
                 name: &str,
                 eye: DVec3,
                 target: DVec3,
                 fov: f32| {
        s.shot(&format!("{key}_{name}"), eye, target, fov, &mut |r| {
            view.update(
                garage,
                r,
                car,
                Frame {
                    camera: eye,
                    ..Default::default()
                },
            );
        })
    };
    let front = DVec3::new(-4.2, 1.7, -5.2);
    drive(s, garage, &mut view, &car, "front", front, to, 34.0)?;
    drive(
        s,
        garage,
        &mut view,
        &car,
        "side",
        DVec3::new(-8.4, 1.0, 0.0),
        to,
        30.0,
    )?;
    drive(
        s,
        garage,
        &mut view,
        &car,
        "rear",
        DVec3::new(2.6, 1.7, 6.2),
        to,
        32.0,
    )?;
    let far = DVec3::new(-46.2, 13.2, -57.2);
    drive(s, garage, &mut view, &car, "far", far, to, 3.4)?;

    let mut driver = HumanView::new(people, garage, &mut s.r, &DriverLook::pilot(&me()));
    let eye = DVec3::from_array(view.model().eye);
    let info = DashInfo {
        gear: "3".into(),
        rev: 0.9,
        lap: "2".into(),
        battery: 0.6,
        speed_kmh: car.v_f * 3.6,
    };
    for (name, camera, target, fov) in [
        ("cockpit", eye, eye + DVec3::new(0.0, -0.55, -3.0), 72.0),
        (
            "seated",
            DVec3::new(-2.6, 2.0, -1.2),
            DVec3::new(0.0, 0.7, 0.0),
            38.0,
        ),
    ] {
        driver.head_visible = name == "seated";
        driver.helmet_on = name == "seated";
        s.shot(&format!("{key}_{name}"), camera, target, fov, &mut |r| {
            for _ in 0..3 {
                view.dash(r, &info);
            }
            view.update(
                garage,
                r,
                &car,
                Frame {
                    camera,
                    mine: true,
                    inside: true,
                    ..Default::default()
                },
            );
            driver.sit(&view, &car);
            driver.draw(people, r, !0);
        })?;
    }
    driver.remove(&mut s.r);

    car.dents = dents(&car);
    drive(s, garage, &mut view, &car, "damaged", front, to, 34.0)?;
    car.dents.clear();
    mirror_shot(s, garage, &car)?;
    view.remove(&mut s.r);
    garage.clear_debris(&mut s.r);
    Ok(())
}

/// The reflection cube, the tow rope and the hook marker.
fn mirror_shot(s: &mut Stage, garage: &mut Garage, car: &Car) -> Result<()> {
    // the gold car is all mirror
    let mut look = CarLook::new(car.kind);
    look.cheat = true;
    let mut view = CarView::new(garage, &mut s.r, car, &look);
    let key = car.kind.key();
    let mut other = parked(VehicleId::ALL[1]);
    other.p = [-3.6, other.p[1], -1.0];
    let mut second = CarView::new(garage, &mut s.r, &other, &CarLook::new(other.kind));
    let assets = RopeAssets::new(&mut s.r);
    let mut rope = RopeView::default();
    let mut line = Rope::new(0, car, &other);
    line.k = RopeState::On;
    line.point_a(car);
    line.point_b(&other);
    line.len = 8.0;
    view.set_reflect(&mut s.r, true);
    s.r.probe = Some(DVec3::from_array(car.p) + DVec3::new(0.0, 0.45, 0.0));
    let eye = DVec3::new(3.4, 2.1, -6.4);
    let target = DVec3::new(-1.2, 0.5, 0.0);
    s.shot(&format!("{key}_mirror"), eye, target, 40.0, &mut |r| {
        let frame = Frame {
            camera: eye,
            mine: true,
            ..Default::default()
        };
        view.update(garage, r, car, frame);
        second.update(garage, r, &other, frame);
        rope.update(r, &assets, &line, 1.0 / 60.0);
        let camera = r.views[0].camera;
        assets.aim(r, &other, &camera, 0.0, !PROBE_VIEW);
    })?;
    s.r.probe = None;
    view.remove(&mut s.r);
    second.remove(&mut s.r);
    rope.remove(&mut s.r);
    Ok(())
}

fn driver_shots(s: &mut Stage, garage: &Garage, people: &mut People) -> Result<()> {
    let mut h = HumanView::new(people, garage, &mut s.r, &DriverLook::pilot(&me()));
    h.rig = f1_gen::human::Rig::new(5.0);
    let shots = [
        (
            "front",
            0.0,
            false,
            [-0.5, 1.3, -3.6],
            [0.0, 0.95, 0.0],
            32.0,
        ),
        ("back", 0.0, false, [1.2, 1.5, 3.4], [0.0, 0.95, 0.0], 32.0),
        (
            "face",
            0.0,
            false,
            [-0.22, 1.66, -0.75],
            [0.0, 1.63, 0.0],
            28.0,
        ),
        ("run", 5.0, false, [-3.4, 1.3, -1.2], [0.0, 0.95, 0.0], 34.0),
        (
            "helmet",
            0.0,
            true,
            [-0.7, 1.75, -1.1],
            [0.0, 1.55, 0.0],
            30.0,
        ),
    ];
    let mut ped = Ped::new();
    ped.p = [0.0; 3];
    ped.yaw = 0.0;
    let mut posed = None;
    for (name, speed, helmet, eye, target, fov) in shots {
        // the original poses once per speed
        if posed != Some(speed) || helmet {
            ped.sp = speed;
            ped.phase = if speed > 0.0 { 0.3 } else { 0.1 };
            for _ in 0..61 {
                h.rig.update(&ped, [0.0; 2], 0.05, || 0.5);
            }
            posed = Some(speed);
        }
        h.root = DMat4::from_translation(DVec3::from_array(h.rig.position))
            * DMat4::from_rotation_y(h.rig.yaw);
        h.helmet_on = helmet;
        s.shot(
            &format!("driver_{name}"),
            eye.into(),
            target.into(),
            fov,
            &mut |r| h.draw(people, r, !0),
        )?;
    }
    h.remove(&mut s.r);
    Ok(())
}

/// Rows of `original | port` pairs, three pairs wide.
fn sheet(out: &Path, original: &Path, names: &[String], file: &str) -> Result<()> {
    let pairs: Vec<_> = names
        .iter()
        .filter_map(|n| {
            Some((
                load(&original.join(format!("{n}.png")))?,
                load(&out.join(format!("{n}.png")))?,
            ))
        })
        .collect();
    if pairs.is_empty() {
        return Ok(());
    }
    let columns = 3.min(pairs.len() as u32);
    let rows = (pairs.len() as u32).div_ceil(columns);
    let gap = 8;
    let (w, h) = (columns * (2 * W + gap), rows * (H + gap));
    let mut canvas = vec![255u8; (w * h * 4) as usize];
    for (i, (a, b)) in pairs.iter().enumerate() {
        let (cx, cy) = (i as u32 % columns, i as u32 / columns);
        for (k, image) in [a, b].into_iter().enumerate() {
            let x = cx * (2 * W + gap) + k as u32 * W;
            for y in 0..H {
                let to = (((cy * (H + gap) + y) * w + x) * 4) as usize;
                let from = (y * W * 4) as usize;
                canvas[to..to + W as usize * 4]
                    .copy_from_slice(&image[from..from + W as usize * 4]);
            }
        }
    }
    save(&out.join(file), w, h, &canvas)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(
        args.first()
            .ok_or("usage: shots <out> [original] [vehicle]")?,
    );
    std::fs::create_dir_all(&out)?;
    let only = args.get(2).map(String::as_str);
    let l = circuit("redbullring").ok_or("no circuit")?.look;
    let mut quality = Quality::HIGH;
    quality.blur = 0.0;
    let mut r = Renderer::new(quality);
    r.look = Look {
        sun: l.sun.map(|v| v as f32),
        haze: l.haze as f32,
        fog: l.fog.map(|v| v as f32),
        grass: l.grass.map(|v| v as f32),
        broken: false,
        cumulus: false,
        night: 0.,
    };
    let floor = (
        r.add_mesh(floor()),
        r.add_material(Material::standard(hex_linear(0x5b5c5e), 0.8, 0.0)),
    );
    let mut garage = Garage::new(&mut r);
    let mut people = People::new(&mut r);
    let mut s = Stage {
        gpu: Gpu::new()?,
        r,
        floor,
        out: out.clone(),
    };
    for id in VehicleId::ALL {
        if only.is_none_or(|o| o == id.key()) {
            car_shots(&mut s, &mut garage, &mut people, id)?;
            println!("{}", id.key());
        }
    }
    if only.is_none_or(|o| o == "driver") {
        driver_shots(&mut s, &garage, &mut people)?;
    }
    if let Some(original) = args.get(1).map(Path::new) {
        for view in VIEWS {
            let names: Vec<_> = VehicleId::ALL
                .iter()
                .map(|id| format!("{}_{view}", id.key()))
                .collect();
            sheet(&out, original, &names, &format!("sheet_{view}.png"))?;
        }
        let names = ["front", "back", "face", "run", "helmet"].map(|v| format!("driver_{v}"));
        sheet(&out, original, &names, "sheet_driver.png")?;
    }
    Ok(())
}

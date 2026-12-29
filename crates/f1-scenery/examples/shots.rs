//! Renders circuits from fixed cameras on DX12 and times them:
//! `cargo run --release -p f1-scenery --example shots -- <out> [id|all] [original shots]`.
//! Writes `cams.json` (for the original), `<id>_<view>.png`, and with the
//! original's shots `sheet_<id>_<view>.png` as original | port.

use std::path::{Path, PathBuf};
use std::time::Instant;

use f1_core::circuits::{circuit, Sky};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_render::glam::DVec3;
use f1_render::{wgpu, Camera, Look, Quality, RenderTarget, Renderer};
use f1_view::scenery::{detail, SceneryFrame, SceneryLoader, SceneryView};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Gpu {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

struct Target {
    texture: wgpu::Texture,
    size: [u32; 2],
}

impl Gpu {
    fn new() -> Result<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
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

    fn target(&self, size: [u32; 2]) -> Target {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: Default::default(),
        });
        Target { texture, size }
    }

    fn wait(&self) -> Result<()> {
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        Ok(())
    }

    fn frame(&self, r: &mut Renderer, target: &Target) -> Result<()> {
        let view = target.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        r.render(
            RenderTarget {
                adapter: &self.adapter,
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                view: &view,
                format: FORMAT,
                size: target.size,
            },
            1. / 60.,
        )?;
        self.queue.submit([encoder.finish()]);
        Ok(())
    }

    fn read(&self, target: &Target) -> Result<Vec<u8>> {
        let [w, h] = target.size;
        let row = (w * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            target.texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        self.wait()?;
        let data = buffer.get_mapped_range(..)?;
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for line in data.chunks(row as usize) {
            pixels.extend_from_slice(&line[..w as usize * 4]);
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

fn load(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    (info.color_type == png::ColorType::Rgba).then_some((info.width, info.height, data))
}

/// `[name, eye, target, fov]`.
type Cam = (&'static str, DVec3, DVec3, f32);

/// Start grid, a stand, open country, the pit lane and an overview.
fn cameras(t: &Track, scene: &f1_scenery::Scene) -> [Cam; 5] {
    let at = |s: f64, d: f64, up: f64| {
        let p = t.at(s.rem_euclid(t.len) / t.ds, d);
        DVec3::new(p.x, p.y + up, p.z)
    };
    let crowd = scene
        .groups
        .iter()
        .filter(|g| g.label == "crowd")
        .max_by_key(|g| g.instances.len())
        .map_or(DVec3::ZERO, |g| g.center);
    let near = (0..t.n)
        .min_by(|&a, &b| {
            let d = |i: usize| {
                DVec3::new(f64::from(t.px[i]), crowd.y, f64::from(t.pz[i])).distance(crowd)
            };
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(0);
    let stand = near as f64 * t.ds;
    let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for i in 0..t.n {
        let p = DVec3::new(f64::from(t.px[i]), f64::from(t.py[i]), f64::from(t.pz[i]));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let mid = (lo + hi) * 0.5;
    let size = (hi - lo).x.max((hi - lo).z);
    let pit = (t.pit.a + t.pit.b) * 0.5;
    let lane = t.pit.side * 15.;
    [
        ("grid", at(-45., 2., 4.), at(20., 0., 1.), 60.),
        ("stand", at(stand - 45., 0., 3.5), crowd, 55.),
        (
            "country",
            at(t.len * 0.4, 0., 2.5),
            at(t.len * 0.4 + 60., 0., 1.5),
            65.,
        ),
        (
            "pit",
            at(pit - 50., lane, 3.5),
            at(pit + 20., lane, 1.),
            60.,
        ),
        (
            "over",
            mid + DVec3::new(0., size * 0.45, size * 0.6),
            mid,
            50.,
        ),
    ]
}

/// Views of the city: grid position, height above the ground and the target.
fn city_cameras() -> Vec<Cam> {
    use f1_core::city::{city, warp};
    let c = city();
    let at = |[u, v, h]: [f64; 3], level: f64| {
        let [x, z] = warp(u, v);
        DVec3::new(x, c.ground(x, z, level).h + h, z)
    };
    #[rustfmt::skip]
    let list: [(&'static str, [f64; 3], [f64; 3], f64, f32); 13] = [
        ("overview", [-900.0, 1150.0, 420.0], [60.0, -150.0, 0.0], 5.0, 55.0),
        ("top", [0.0, 20.0, 1500.0], [0.0, -140.0, 0.0], 5.0, 60.0),
        ("start", [30.0, 362.0, 2.6], [-200.0, 361.0, 2.0], 5.0, 60.0),
        ("pits", [-40.0, 420.0, 26.0], [-300.0, 365.0, 0.0], 5.0, 60.0),
        ("harbourside", [-480.0, 190.0, 1.8], [-480.0, 0.0, 6.0], 5.0, 62.0),
        ("ramp_down", [-470.0, -60.0, 2.2], [-330.0, -60.0, -3.0], 20.0, 62.0),
        ("tunnel", [-330.0, -60.0, 1.6], [-150.0, -60.0, 1.5], 0.0, 65.0),
        ("downtown", [0.0, -90.0, 1.8], [0.0, -330.0, 12.0], 20.0, 65.0),
        ("shops", [309.0, 120.0, 1.7], [292.0, -20.0, 5.0], 20.0, 62.0),
        ("deck", [840.0, -200.0, 1.7], [842.0, 0.0, 0.5], 40.0, 65.0),
        ("under", [852.0, 150.0, 1.7], [836.0, -60.0, 5.0], 5.0, 62.0),
        ("beach", [300.0, 462.0, 1.7], [-100.0, 455.0, 6.0], 5.0, 62.0),
        ("junction", [282.0, 238.0, 6.0], [310.0, 200.0, 0.0], 5.0, 65.0),
    ];
    list.iter()
        .map(|&(name, eye, to, level, fov)| (name, at(eye, level), at(to, level), fov))
        .collect()
}

fn camera(c: &Cam) -> Camera {
    Camera {
        position: c.1,
        target: c.2,
        fov: c.3,
        near: 0.3,
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    gpu: &Gpu,
    r: &mut Renderer,
    view: &mut SceneryView,
    track: &Track,
    cam: Camera,
    target: &Target,
    frames: usize,
) -> Result<()> {
    for i in 0..frames {
        r.clear_frame();
        r.views[0].camera = cam;
        r.views[0].cut = i == 0;
        view.update(
            r,
            track,
            &SceneryFrame {
                dt: 1. / 60.,
                cameras: &[cam],
                ..Default::default()
            },
        );
        gpu.frame(r, target)?;
    }
    gpu.wait()
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(args.first().ok_or("usage: shots <out> [id] [original]")?);
    std::fs::create_dir_all(&out)?;
    let which = args.get(1).map_or("all", String::as_str);
    let original = args.get(2).map(PathBuf::from);
    let gpu = Gpu::new()?;
    println!("{}", gpu.adapter.get_info().name);
    let shot = gpu.target([1280, 720]);
    let full = gpu.target([1920, 1080]);
    let quality = Quality::HIGH;
    let mut r = Renderer::new(quality);
    let mut json = Vec::new();
    for raw in f1_core::track_data::game_raw() {
        if which != "all" && !which.split(',').any(|w| w == raw.id) {
            continue;
        }
        let meta = circuit(&raw.id).ok_or("no circuit")?;
        let t0 = Instant::now();
        let track = Track::new(&raw, meta);
        let terrain = Terrain::new(&track);
        let t1 = Instant::now();
        let scene = f1_scenery::build(&track, &terrain, detail(&quality));
        let t2 = Instant::now();
        r.look = Look {
            sun: meta.look.sun.map(|v| v as f32),
            broken: matches!(meta.look.sky, Sky::Broken),
            haze: meta.look.haze as f32,
            fog: meta.look.fog.map(|v| v as f32),
            grass: meta.look.grass.map(|v| v as f32),
            cumulus: false,
            night: 0.,
        };
        let mut loader = SceneryLoader::new(&scene, &quality);
        let mut slowest = (0f64, 0.);
        loop {
            let s = Instant::now();
            let done = loader.step(&mut r, &scene, &track);
            r.flush_uploads(&gpu.device, &gpu.queue);
            let ms = s.elapsed().as_secs_f64() * 1e3;
            if ms > slowest.0 {
                slowest = (ms, loader.progress(&scene));
            }
            if done {
                break;
            }
        }
        let mut view = loader.finish();
        println!(
            "{}: track+terrain {} ms, scenery {} ms, upload {} ms (longest step {:.0} ms at {:.2})",
            raw.id,
            (t1 - t0).as_millis(),
            (t2 - t1).as_millis(),
            t2.elapsed().as_millis(),
            slowest.0,
            slowest.1,
        );
        let cams = if track.city.is_some() {
            city_cameras()
        } else {
            cameras(&track, &scene).to_vec()
        };
        for cam in cams {
            let name = format!("{}_{}", raw.id, cam.0);
            json.push(format!(
                "{{\"id\":\"{}\",\"view\":\"{}\",\"eye\":{:?},\"to\":{:?},\"fov\":{}}}",
                raw.id,
                cam.0,
                cam.1.to_array(),
                cam.2.to_array(),
                cam.3
            ));
            draw(&gpu, &mut r, &mut view, &track, camera(&cam), &shot, 14)?;
            let pixels = gpu.read(&shot)?;
            save(&out.join(format!("{name}.png")), 1280, 720, &pixels)?;
            if let Some(a) = original
                .as_ref()
                .and_then(|o| load(&o.join(format!("{name}.png"))))
            {
                // 640x360 each, original on the left.
                let mut sheet = vec![255u8; 1280 * 360 * 4];
                let port = (1280, 720, pixels);
                for (side, (w, h, image)) in [&a, &port].into_iter().enumerate() {
                    let (w, h) = (*w as usize, *h as usize);
                    for y in 0..360 {
                        for x in 0..640 {
                            for c in 0..3 {
                                let p = |dx, dy| {
                                    let px = (x * 4 + dx) * w / 2560;
                                    let py = (y * 4 + dy) * h / 1440;
                                    u32::from(image[(py * w + px) * 4 + c])
                                };
                                sheet[(y * 1280 + side * 640 + x) * 4 + c] =
                                    ((p(1, 1) + p(3, 1) + p(1, 3) + p(3, 3)) / 4) as u8;
                            }
                        }
                    }
                }
                save(&out.join(format!("sheet_{name}.png")), 1280, 360, &sheet)?;
            }
            // Timing: warm, then 5 frames back to back.
            draw(&gpu, &mut r, &mut view, &track, camera(&cam), &full, 3)?;
            let s = Instant::now();
            draw(&gpu, &mut r, &mut view, &track, camera(&cam), &full, 5)?;
            let ms = s.elapsed().as_secs_f64() * 1e3 / 5.;
            let st = r.stats();
            println!(
                "  {:8} {ms:5.1} ms  {:5.2} Mtris  {} draws  {} instances",
                cam.0,
                st.triangles as f64 / 1e6,
                st.draw_calls,
                st.instances
            );
        }
        view.unload(&mut r);
    }
    std::fs::write(out.join("cams.json"), format!("[{}]", json.join(",\n")))?;
    Ok(())
}

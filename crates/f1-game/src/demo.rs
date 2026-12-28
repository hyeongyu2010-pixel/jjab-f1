//! `--render-demo`: test objects for every part of `f1-render`.
use crate::gpu::{FrameInfo, Hook};
use engine::{
    audio::{AudioControl, Mixer, Profile},
    gpu::SharedGpuRenderer,
    graphics::Canvas,
    host::{Action, Flow, Options},
    runtime::{Game, Runtime, Tick},
    world::World,
};
use f1_render::{
    fx::{Emit, Fx, Kind},
    material::hex_linear,
    Blend, Camera, Color, DMat4, DVec3, DrawItem, FontId, ImageId, Instance, InstanceSetId,
    LineCap, LineJoin, Lod, Look, Mat4, Material, MaterialId, MeshData, MeshId, Paint, PathBuilder,
    Quality, Renderer, Skin, Split, TextureData, Vec2, Vec3, View,
};
use std::{cell::RefCell, rc::Rc};

const FONT: &[u8] =
    include_bytes!("../../../vendor/engine/crates/engine/fonts/NanumGothic-Bold.ttf");

#[derive(Clone)]
pub struct DemoOptions {
    pub quality: Quality,
    pub split: Split,
    pub capture: Option<(u32, u32, std::ffi::CString)>,
    /// Frames before the capture or exit; 0 is 120 for captures, else no limit.
    pub frames: u32,
    pub ui: bool,
    /// Only the objects of the three.js comparison page.
    pub plain: bool,
    pub auto_resolution: bool,
    /// Depth of field and a fast orbit for motion blur.
    pub effects: bool,
}

impl Default for DemoOptions {
    fn default() -> Self {
        Self {
            quality: Quality::HIGH,
            split: Split::None,
            capture: None,
            frames: 0,
            ui: true,
            plain: false,
            auto_resolution: false,
            effects: false,
        }
    }
}

struct Demo {
    renderer: Rc<RefCell<Renderer>>,
    info: Rc<RefCell<FrameInfo>>,
    hook: Option<SharedGpuRenderer>,
    options: DemoOptions,
    fixed: Vec<(MeshId, MaterialId, DMat4)>,
    trees: InstanceSetId,
    column: (MeshId, MaterialId),
    fx: Fx,
    font: FontId,
    image: ImageId,
    ticks: u32,
    done: u32,
}

fn hash(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.
}

fn texture(size: u32, srgb: bool, f: impl Fn(u32, u32) -> [u8; 4]) -> TextureData {
    TextureData {
        width: size,
        height: size,
        rgba: (0..size * size)
            .flat_map(|i| f(i % size, i / size))
            .collect(),
        srgb,
        repeat: true,
        mipmaps: true,
    }
}

fn at(x: f64, y: f64, z: f64) -> DMat4 {
    DMat4::from_translation(DVec3::new(x, y, z))
}

fn standard(hex: u32, roughness: f32, metalness: f32) -> Material {
    Material::standard(hex_linear(hex), roughness, metalness)
}

/// A column bent by two bones.
fn skinned_column() -> MeshData {
    let mut mesh = MeshData::grid(16, 12, |u, v| {
        let a = u * std::f32::consts::TAU;
        let n = Vec3::new(a.cos(), 0., -a.sin());
        (n * 0.25 + Vec3::Y * v * 3., n)
    });
    mesh.skin = mesh
        .vertices
        .iter()
        .map(|v| {
            let upper = ((v.position[1] - 1.) / 1.).clamp(0., 1.);
            Skin {
                joints: [0, 1, 0, 0],
                weights: [1. - upper, upper, 0., 0.],
            }
        })
        .collect();
    mesh
}

impl Demo {
    fn new(options: DemoOptions) -> Result<Self, String> {
        let mut r = Renderer::new(options.quality);
        r.look = Look {
            sun: [34., 140.],
            ..Default::default()
        };
        r.auto_resolution = options.auto_resolution;
        let mut fixed = Vec::new();

        let grass = r.add_texture(texture(256, true, |x, y| {
            let n = hash(x, y) * 0.3 + hash(x / 8, y / 8) * 0.3 + 0.7;
            let c = |v: f32| (v * n).min(255.) as u8;
            [c(78.), c(104.), c(48.), 255]
        }));
        let ground = r.add_material(Material {
            textures: [Some(grass), None, None, None],
            uv_scale: [60., 60.],
            ..standard(0xffffff, 0.95, 0.)
        });
        let ground_mesh = r.add_mesh(MeshData::plane(300., 30, 1.));
        if !options.plain {
            fixed.push((ground_mesh, ground, at(0., 0., 0.)));
        } else {
            let flat = r.add_material(standard(0x4a6030, 0.95, 0.));
            fixed.push((ground_mesh, flat, at(0., 0., 0.)));
        }

        // Roughness across, dielectric and metal.
        let sphere = r.add_mesh(MeshData::sphere(0.5, 48, 32));
        for row in 0..2 {
            for i in 0..6 {
                let m = r.add_material(standard(
                    if row == 0 { 0xb52018 } else { 0xd9c08a },
                    i as f32 / 5.,
                    row as f32,
                ));
                fixed.push((
                    sphere,
                    m,
                    at(f64::from(i) * 1.25 - 3.1, 0.55 + f64::from(row) * 1.2, 0.),
                ));
            }
        }
        let paint = r.add_material(Material {
            clearcoat: 1.,
            clearcoat_roughness: 0.05,
            ..standard(0x0a3fbf, 0.45, 0.6)
        });
        fixed.push((
            sphere,
            paint,
            at(0., 1., 3.) * DMat4::from_scale(DVec3::new(3., 1.6, 1.6)),
        ));
        let cube = r.add_mesh(MeshData::cuboid(Vec3::splat(0.5)));
        let white = r.add_material(standard(0xe8e4da, 0.6, 0.));
        fixed.push((cube, white, at(-5., 0.5, 2.) * DMat4::from_rotation_y(0.6)));
        let pole = r.add_mesh(MeshData::cylinder(0.12, 4., 24));
        let steel = r.add_material(standard(0x9aa4ad, 0.35, 1.));
        for x in [-6.5, 6.5] {
            fixed.push((pole, steel, at(x, 0., -2.)));
        }

        // Road with a normal map.
        let bumps = r.add_texture(texture(256, false, |x, y| {
            let n = |x, y| hash(x % 256, y % 256);
            let dx = n(x + 1, y) - n(x, y);
            let dy = n(x, y + 1) - n(x, y);
            [(128. + dx * 90.) as u8, (128. + dy * 90.) as u8, 230, 255]
        }));
        let asphalt = r.add_material(Material {
            textures: [None, Some(bumps), None, None],
            uv_scale: [3., 40.],
            depth_bias: 1,
            ..standard(0x3a3b40, 0.8, 0.)
        });
        let mut road = MeshData::plane(1., 40, 1.);
        road.transform(Mat4::from_scale(Vec3::new(4., 1., 60.)));
        let road = r.add_mesh(road);
        if !options.plain {
            fixed.push((road, asphalt, at(11., 0.01, 0.)));

            // Alpha tested fence, glass and an emissive bar.
            let fence = r.add_texture(texture(64, true, |x, y| {
                let wire = (x + y) % 16 < 2 || (x + 64 - y) % 16 < 2;
                [200, 205, 210, if wire { 255 } else { 0 }]
            }));
            let fence = r.add_material(Material {
                textures: [Some(fence), None, None, None],
                uv_scale: [6., 2.],
                blend: Blend::Mask,
                double_sided: true,
                ..standard(0xffffff, 0.5, 0.5)
            });
            let mut panel =
                MeshData::grid(1, 1, |u, v| (Vec3::new(u * 6. - 3., v * 2., 0.), Vec3::Z));
            panel
                .vertices
                .iter_mut()
                .for_each(|v| v.uv[1] = 1. - v.uv[1]);
            let panel = r.add_mesh(panel);
            fixed.push((panel, fence, at(-5., 0., -4.)));
            let glass = r.add_material(Material {
                blend: Blend::Alpha,
                color: [0.3, 0.6, 0.8, 0.35],
                roughness: 0.05,
                double_sided: true,
                cast_shadow: false,
                ..Default::default()
            });
            fixed.push((
                panel,
                glass,
                at(4.5, 0., 2.5) * DMat4::from_rotation_y(-0.7),
            ));
            let lamp = r.add_material(Material {
                emissive: [14., 6., 1.5],
                cast_shadow: false,
                ..standard(0x222222, 0.5, 0.)
            });
            fixed.push((
                cube,
                lamp,
                at(-6.5, 4.1, -2.) * DMat4::from_scale(DVec3::splat(0.35)),
            ));
        }

        // Instanced trees with two levels of detail, casting cascaded shadows.
        let leaf = r.add_material(standard(0x2f5a24, 0.9, 0.));
        let near = r.add_mesh(MeshData::sphere(1., 20, 14));
        let far = r.add_mesh(MeshData::sphere(1., 8, 6));
        let instances: Vec<Instance> = (0..400)
            .map(|i| {
                let a = hash(i, 1) * std::f32::consts::TAU;
                let d = 18. + hash(i, 2) * 220.;
                let s = 0.9 + hash(i, 3) * 1.6;
                let shade = 0.6 + hash(i, 4) * 0.7;
                Instance {
                    transform: at(f64::from(a.cos() * d), f64::from(s), f64::from(a.sin() * d))
                        * DMat4::from_scale(DVec3::new(
                            f64::from(s),
                            f64::from(s * 1.4),
                            f64::from(s),
                        )),
                    color: [shade, shade, shade, 1.],
                    ..Default::default()
                }
            })
            .collect();
        let trees = r.add_instances(
            &[
                Lod {
                    mesh: near,
                    material: leaf,
                    distance: 60.,
                },
                Lod {
                    mesh: far,
                    material: leaf,
                    distance: 2000.,
                },
            ],
            &instances,
        );

        let column = (
            r.add_mesh(skinned_column()),
            r.add_material(standard(0xe07a10, 0.5, 0.)),
        );

        let mut fx = Fx::new(&mut r, false);
        // A tyre mark circle and the racing line along the road.
        for i in 0..200 {
            let a = f64::from(i) * 0.03;
            let p = DVec3::new(11. + a.cos() * 2.5, 0.012, 2. + a.sin() * 4.);
            fx.skid(
                0,
                p,
                Vec3::new(a.cos() as f32, 0., a.sin() as f32),
                0.14,
                0.6,
            );
        }
        let line: Vec<_> = (0..300)
            .map(|i| {
                let z = 30. - f64::from(i) * 0.5;
                let x = 11. + (z * 0.08).sin();
                (
                    DVec3::new(x - 0.17, 0.01, z),
                    DVec3::new(x + 0.17, 0.01, z),
                    i as f32 * 0.5,
                )
            })
            .collect();
        fx.set_line(&mut r, &line, 150.);
        let speeds: Vec<f32> = (0..300)
            .map(|i| if i % 140 > 70 { 20. } else { 75. })
            .collect();
        fx.set_profile(&mut r, &speeds);

        let font = r.canvas.add_font(FONT.to_vec())?;
        let pixels = (0..64u32 * 64)
            .flat_map(|i| {
                let on = (i % 64 / 8 + i / 64 / 8) % 2 == 0;
                if on {
                    [255, 255, 255, 255]
                } else {
                    [30, 30, 36, 255]
                }
            })
            .collect();
        let image = r.canvas.add_image(64, 64, pixels);
        let renderer = Rc::new(RefCell::new(r));
        let info = Rc::new(RefCell::new(FrameInfo {
            size: options.capture.as_ref().map_or([1280, 720], |c| [c.0, c.1]),
            ..Default::default()
        }));
        let hook: SharedGpuRenderer = Rc::new(RefCell::new(Hook {
            renderer: renderer.clone(),
            info: info.clone(),
            step: options.capture.as_ref().map(|_| 1. / 60.),
            last: None,
        }));
        Ok(Self {
            renderer,
            info,
            hook: Some(hook),
            options,
            fixed,
            trees,
            column,
            fx,
            font,
            image,
            ticks: 0,
            done: 0,
        })
    }

    fn hud(&self, r: &mut Renderer) {
        let [w, h] = self.info.borrow().size;
        let width = w as f32 * 720. / h.max(1) as f32;
        let (stats, quality, scale) = (r.stats(), r.quality(), r.dynamic_scale());
        let c = &mut r.canvas;
        let white = Color::hex(0xfff5df);
        c.round_rect(
            Vec2::new(20., 18.),
            Vec2::new(480., 108.),
            16.,
            Paint::Linear {
                from: Vec2::new(20., 18.),
                to: Vec2::new(500., 18.),
                stops: vec![
                    (0., Color::hex(0x10141c).alpha(0.82)),
                    (1., Color::hex(0x10141c).alpha(0.25)),
                ],
            },
        );
        c.stroke_rect(
            Vec2::new(20., 18.),
            Vec2::new(480., 108.),
            16.,
            1.5,
            white.alpha(0.35),
        );
        c.text(
            self.font,
            30.,
            Vec2::new(38., 58.),
            "JJAB F1 서킷 레이서 · 렌더 데모",
            white,
        );
        c.text(
            self.font,
            15.,
            Vec2::new(38., 84.),
            "한글 글꼴: 타이어 마모, 피트 인 안내, 다람쥐 헌 쳇바퀴",
            Color::hex(0xffc57b),
        );
        let line = format!(
            "{}  {}×{}  MSAA {}  배율 {:.2}  드로우 {}  삼각형 {}",
            quality.name,
            stats.internal_size[0],
            stats.internal_size[1],
            stats.msaa,
            scale,
            stats.draw_calls,
            stats.triangles
        );
        c.text(
            self.font,
            13.,
            Vec2::new(38., 110.),
            &line,
            white.alpha(0.8),
        );

        // A speed dial from paths and a radial gradient.
        let center = Vec2::new(width - 110., 610.);
        c.circle(center, 92., Color::hex(0x0b0e14).alpha(0.7));
        let mut arc = PathBuilder::default();
        arc.arc(center, 76., 2.35, 2.35 + 4.7);
        c.stroke_path(&arc, 8., LineCap::Round, LineJoin::Round, white.alpha(0.2));
        let t = 0.5 + 0.4 * (self.ticks as f32 / 60.).sin();
        let mut arc = PathBuilder::default();
        arc.arc(center, 76., 2.35, 2.35 + 4.7 * t);
        c.stroke_path(
            &arc,
            8.,
            LineCap::Round,
            LineJoin::Round,
            Paint::Linear {
                from: center - Vec2::X * 76.,
                to: center + Vec2::X * 76.,
                stops: vec![
                    (0., Color::hex(0x38e06a)),
                    (0.6, Color::hex(0xffc53a)),
                    (1., Color::hex(0xff3b30)),
                ],
            },
        );
        let speed = format!("{:.0}", t * 340.);
        let half = c.measure(self.font, 40., &speed) / 2.;
        c.text(
            self.font,
            40.,
            center + Vec2::new(-half, 12.),
            &speed,
            white,
        );
        c.text(
            self.font,
            14.,
            center + Vec2::new(-18., 36.),
            "km/h",
            white.alpha(0.6),
        );
        c.round_rect(
            Vec2::new(24., 640.),
            Vec2::new(56., 56.),
            28.,
            Paint::Radial {
                center: Vec2::new(52., 668.),
                inner: 0.,
                outer: 30.,
                stops: vec![(0., Color::hex(0xffffff)), (1., Color::hex(0xd01818))],
            },
        );
        c.save();
        c.clip_rect(Vec2::new(96., 640.), Vec2::new(56., 56.), 12.);
        c.translate(Vec2::new(124., 668.));
        c.rotate(self.ticks as f32 / 90.);
        c.image(self.image, Vec2::splat(-40.), Vec2::splat(80.), 1.);
        c.restore();
        let mut star = PathBuilder::default();
        for i in 0..10 {
            let a = i as f32 * std::f32::consts::PI / 5. - std::f32::consts::FRAC_PI_2;
            let p =
                Vec2::new(196., 668.) + Vec2::from_angle(a) * if i % 2 == 0 { 30. } else { 13. };
            if i == 0 {
                star.move_to(p);
            } else {
                star.line_to(p);
            }
        }
        star.close();
        c.fill_path(&star, Color::hex(0xffd23a));
    }
}

impl Game for Demo {
    fn tick(&mut self, _: &mut World, t: Tick<'_>, _: &mut AudioControl) -> Flow {
        if t.buttons.pressed(Action::Back) {
            return Flow::Stop;
        }
        self.ticks = self.ticks.wrapping_add(1);
        Flow::Present
    }

    fn gpu_renderer(&mut self) -> Option<SharedGpuRenderer> {
        self.hook.clone()
    }

    fn prepare_render(&mut self, _: &World, _: f32) {
        let renderer = self.renderer.clone();
        let mut r = renderer.borrow_mut();
        let time = self.ticks as f32 / 60.;
        let steps = self.ticks.saturating_sub(self.done);
        self.done = self.ticks;
        // Smoke, sparks and a flame beside the road.
        if !self.options.plain {
            for step in 0..steps.min(10) {
                let n = self.ticks - step;
                self.fx.emit(Emit {
                    kind: Kind::Smoke,
                    position: DVec3::new(8., 0.3, 3.),
                    velocity: Vec3::new(hash(n, 1) - 0.5, 0.8 + hash(n, 2), hash(n, 3) - 0.5),
                    life: 2.,
                    size: 0.3,
                    growth: 0.8,
                    color: [0.85, 0.86, 0.9, 0.5],
                });
                for k in 0..3 {
                    self.fx.emit(Emit {
                        kind: Kind::Spark,
                        position: DVec3::new(7., 0.2, 5.),
                        velocity: Vec3::new(
                            (hash(n, 4 + k) - 0.5) * 6.,
                            2. + hash(n, 7 + k) * 4.,
                            (hash(n, 10 + k) - 0.5) * 6.,
                        ),
                        life: 0.6,
                        size: 0.012,
                        growth: 0.,
                        color: [14., 5.5, 1.2, 1.],
                    });
                }
                self.fx.emit(Emit {
                    kind: Kind::Flame,
                    position: DVec3::new(9., 0.5, 6.),
                    velocity: Vec3::new(0., 0.5, 2.),
                    life: 0.15,
                    size: 0.25,
                    growth: -0.7,
                    color: [3., 8., 20., 0.8],
                });
                self.fx.update(1. / 60.);
            }
        }

        let height = self.info.borrow().size[1];
        r.canvas.set_scale(height as f32 / 720.);
        r.clear_frame();
        for &(mesh, material, transform) in &self.fixed {
            r.draw(mesh, material, transform);
        }
        r.draw_instances(self.trees);
        let sway = (time * 1.7).sin() * 0.6;
        let joint = Vec3::Y * 1.5;
        let bend = Mat4::from_translation(joint)
            * Mat4::from_rotation_z(sway)
            * Mat4::from_translation(-joint);
        r.draw_skinned(
            DrawItem {
                mesh: self.column.0,
                material: self.column.1,
                instance: at(5.5, 0., -2.5).into(),
                views: !0,
            },
            &[Mat4::IDENTITY, bend],
        );
        if !self.options.plain {
            self.fx.draw(&mut r);
            self.fx.draw_line(&mut r, 70., 100. - 30., !0);
        }

        // Fixed viewpoint for captures, a slow orbit otherwise.
        let angle = if self.options.effects {
            0.25 + (time - 2.) * 0.9
        } else if self.options.capture.is_some() {
            0.25
        } else {
            0.25 + time * 0.15
        };
        let camera = Camera {
            position: DVec3::new(
                f64::from(angle.sin()) * 12.,
                4.2,
                f64::from(angle.cos()) * 12.,
            ),
            target: DVec3::new(0., 1., 0.),
            fov: 50.,
            ..Default::default()
        };
        r.split = self.options.split;
        r.views.clear();
        r.views.push(View {
            camera,
            dof: self.options.effects.then_some([0.012, 12.]),
            ..Default::default()
        });
        if self.options.split != Split::None {
            r.views.push(View {
                camera: Camera {
                    position: DVec3::new(14., 2., 14.),
                    target: DVec3::new(8., 0.5, 0.),
                    fov: 60.,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        if self.options.ui {
            self.hud(&mut r);
        }
    }

    fn draw(&self, _: &World, _: f32, canvas: &mut Canvas) {
        canvas.clear(0);
    }
}

pub fn run(options: DemoOptions) -> Result<(), String> {
    let demo = Demo::new(options.clone())?;
    let info = demo.info.clone();
    let renderer = demo.renderer.clone();
    let headless = options.capture.is_some();
    let (mut app, mut audio) = Runtime::new(
        demo,
        World::default(),
        Mixer::new(Profile::Basic),
        (!headless).then(|| Canvas::scaled(640, 360, 2).expect("overlay canvas")),
    );
    app.set_rendering(true);
    let mut host = Options {
        title: c"JJAB F1 render demo",
        max_frames: options.frames,
        ..Default::default()
    };
    if let Some((width, height, path)) = &options.capture {
        host = Options {
            width: *width,
            height: *height,
            offscreen: true,
            max_frames: if options.frames == 0 {
                120
            } else {
                options.frames
            },
            capture_path: Some(path.as_c_str()),
            ..host
        };
    }
    engine::host::run(&mut app, &mut audio, host).map_err(|e| format!("host error {e}"))?;
    let mut times = info.borrow().intervals.clone();
    // Skip the frames that bake the sky and compile pipelines.
    let skip = times.len().min(10);
    times.drain(..skip);
    if !times.is_empty() {
        times.sort_by(f32::total_cmp);
        let stats = renderer.borrow().stats();
        let pick = |q: f32| times[((times.len() - 1) as f32 * q) as usize] * 1000.;
        println!(
            "frames {}  median {:.2} ms  p95 {:.2} ms  internal {:?}  msaa {}  draws {}  triangles {}",
            times.len(),
            pick(0.5),
            pick(0.95),
            stats.internal_size,
            stats.msaa,
            stats.draw_calls,
            stats.triangles
        );
    }
    Ok(())
}

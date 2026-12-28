//! 게임 화면. 지금은 평지, 직선 도로, 상자 모양 자리표시 차량을 비추는 카메라와
//! 엔진 UI로 그린 제목만 있다. 엔진의 `examples/alpine`, `examples/ui-gallery`,
//! `examples/observatory`의 구성을 따른다.

#[cfg(any(windows, target_os = "macos"))]
pub mod demo;
#[cfg(any(windows, target_os = "macos"))]
mod gpu;

use engine::{
    audio::{AudioControl, AudioRenderer, Mixer, Profile},
    graphics::{rgb, Canvas},
    host::{Action, Flow, Picture, UiInput},
    runtime::{Game, Runtime, Tick},
    scene::{
        Camera, DirectionalLight, EngineScene, Mat4, Material, Mesh, MeshInstance, SceneBuilder,
        Vec3,
    },
    ui::{Style, Ui},
    world::World,
};

/// 축에 정렬된 상자. 면마다 정점을 따로 두어 법선이 면 단위가 되게 한다.
fn cuboid(center: [f32; 3], half: [f32; 3]) -> Mesh {
    // 바깥에서 볼 때 반시계 방향인 여섯 면.
    const FACES: [[[f32; 3]; 4]; 6] = [
        [[1., -1., 1.], [1., -1., -1.], [1., 1., -1.], [1., 1., 1.]],
        [
            [-1., -1., -1.],
            [-1., -1., 1.],
            [-1., 1., 1.],
            [-1., 1., -1.],
        ],
        [[-1., 1., 1.], [1., 1., 1.], [1., 1., -1.], [-1., 1., -1.]],
        [
            [-1., -1., -1.],
            [1., -1., -1.],
            [1., -1., 1.],
            [-1., -1., 1.],
        ],
        [[-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.]],
        [
            [1., -1., -1.],
            [-1., -1., -1.],
            [-1., 1., -1.],
            [1., 1., -1.],
        ],
    ];
    let mut positions = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for face in FACES {
        let base = positions.len() as u32;
        positions
            .extend(face.map(|corner| core::array::from_fn(|k| center[k] + corner[k] * half[k])));
        indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
    Mesh::from_indexed(&positions, None, None, &indices).expect("valid cuboid")
}

/// 자리표시 장면. 차량 좌표는 원본과 같이 -Z가 앞, y=0이 지면이다.
fn placeholder_parts() -> Vec<(Mesh, Material)> {
    let paint = |r, g, b, roughness| Material::new(Vec3(r, g, b), roughness, 0., 0.);
    let grass = paint(0.10, 0.17, 0.05, 0.95);
    let asphalt = paint(0.06, 0.06, 0.07, 0.85);
    let white = paint(0.75, 0.75, 0.72, 0.6);
    let red = paint(0.55, 0.03, 0.02, 0.35);
    let tyre = paint(0.015, 0.015, 0.015, 0.8);
    let mut parts = vec![
        (cuboid([0., -0.15, 0.], [30., 0.1, 30.]), grass),
        (cuboid([0., -0.04, 0.], [6., 0.04, 30.]), asphalt),
        (cuboid([-5.7, 0.005, 0.], [0.12, 0.005, 30.]), white),
        (cuboid([5.7, 0.005, 0.], [0.12, 0.005, 30.]), white),
        (cuboid([0., 0.38, 0.1], [0.42, 0.2, 1.6]), red),
        (cuboid([0., 0.32, -2.1], [0.16, 0.1, 0.65]), red),
        (cuboid([0., 0.2, -2.7], [0.95, 0.04, 0.22]), red),
        (cuboid([0., 0.85, 1.85], [0.6, 0.05, 0.2]), red),
        (cuboid([0., 0.62, 1.75], [0.05, 0.22, 0.1]), tyre),
    ];
    for x in [-0.82, 0.82] {
        for z in [-1.75, 1.45] {
            parts.push((cuboid([x, 0.34, z], [0.18, 0.34, 0.34]), tyre));
        }
    }
    parts
}

pub struct F1Game {
    parts: Vec<(Mesh, Material)>,
    scene: SceneBuilder,
    frame: EngineScene,
    ui: Ui,
    aspect: f32,
    pub ticks: u32,
}

impl F1Game {
    fn new() -> Self {
        let mut ui = Ui::new();
        let root = ui.root();
        ui.label(
            root,
            "JJAB F1 서킷 레이서",
            Style::default()
                .fixed(24, 20, 420, 34)
                .font(3)
                .color(rgb(0xfff5df)),
        );
        ui.label(
            root,
            "초기 뼈대  ·  Esc 종료",
            Style::default()
                .fixed(24, 58, 420, 20)
                .font(1)
                .color(rgb(0xffc57b)),
        );
        ui.layout(640, 360);
        Self {
            parts: placeholder_parts(),
            scene: SceneBuilder::default(),
            frame: EngineScene::default(),
            ui,
            aspect: 16. / 9.,
            ticks: 0,
        }
    }
}

impl Game for F1Game {
    fn tick(&mut self, _: &mut World, t: Tick<'_>, _: &mut AudioControl) -> Flow {
        if t.buttons.pressed(Action::Back) {
            return Flow::Stop;
        }
        for &input in t.ui {
            if let UiInput::Resize { width, height } = input {
                self.aspect = f32::from(width) / f32::from(height.max(1));
                self.ui.layout(width.into(), height.into());
            }
        }
        self.ticks = self.ticks.wrapping_add(1);
        Flow::Present
    }

    fn prepare_render(&mut self, _: &World, _: f32) {
        // 40초에 한 바퀴 도는 카메라.
        let angle = (self.ticks % 2400) as f32 / 2400. * core::f32::consts::TAU + 0.7;
        let camera = Camera {
            eye: Vec3(angle.sin() * 8., 3.2, angle.cos() * 8.),
            target: Vec3(0., 0.4, 0.),
            up: Vec3::Y,
            vertical_fov: 45f32.to_radians(),
            aspect: self.aspect,
            near: 0.12,
            far: 200.,
        };
        let light = DirectionalLight {
            to_light: Vec3(-0.45, 0.85, 0.3),
            color: Vec3(1., 0.95, 0.86),
            intensity: 3.6,
            shadow_center: Vec3::ZERO,
            shadow_radius: 8.,
            shadow_size: 1024,
        };
        self.scene.begin(camera, light, 0.4, Vec3(0.35, 0.52, 0.75));
        for (mesh, material) in &self.parts {
            self.scene
                .submit(MeshInstance::new(mesh, Mat4::IDENTITY, *material));
        }
        self.frame = self.scene.frame();
    }

    fn picture(&self) -> Picture<'_> {
        Picture {
            world: Some((&self.frame, self.scene.vertices())),
            surface: None,
            environment: None,
            overlay: None,
        }
    }

    fn draw(&self, _: &World, _: f32, canvas: &mut Canvas) {
        canvas.clear(0);
        canvas.paint(|d| self.ui.draw(d));
    }
}

pub fn create(headless: bool) -> (Runtime<F1Game>, AudioRenderer) {
    let (mut app, audio) = Runtime::new(
        F1Game::new(),
        World::default(),
        Mixer::new(Profile::Basic),
        (!headless).then(|| Canvas::scaled(640, 360, 2).expect("overlay canvas")),
    );
    app.enable_ui(2);
    (app, audio)
}

#[cfg(any(target_os = "macos", windows, target_family = "wasm"))]
pub fn run() -> Result<(), i32> {
    let (mut app, mut audio) = create(false);
    engine::host::run(
        &mut app,
        &mut audio,
        engine::host::Options {
            title: c"JJAB F1",
            ui: true,
            ..Default::default()
        },
    )?;
    Ok(())
}

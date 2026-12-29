//! Every mesh shader variant must compile on Direct3D 12 the way release
//! builds compile it: with FXC and optimization on. Debug builds make wgpu
//! skip optimization, which hides errors FXC only finds while optimizing.
//! The hooks of all crates are read from their shader directories.
#![cfg(windows)]

use f1_render::glam::DMat4;
use f1_render::{
    Blend, Camera, Color, DVec3, Extra, Material, MeshData, Quality, RenderTarget, Renderer,
    ShaderId, Skin, Vec2, Vertex,
};

const SIZE: u32 = 64;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn hooks() -> Vec<(String, String)> {
    let mut found = vec![("standard".to_string(), String::new())];
    for dir in ["../f1-gen/src/shaders", "../f1-scenery/src/shaders"] {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
        for entry in std::fs::read_dir(dir).expect("hook directory") {
            let path = entry.expect("hook").path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            found.push((name, std::fs::read_to_string(&path).expect("hook")));
        }
    }
    // and the weather variants, with their own shaders
    let weather: Vec<_> = found
        .iter()
        .filter_map(|(name, source)| {
            let variant = f1_view::weather::decorate(source)?;
            Some((format!("weather {name}"), variant))
        })
        .collect();
    found.extend(weather);
    for (name, source) in [
        (
            "precip",
            include_str!("../../f1-view/src/shaders/precip.wgsl"),
        ),
        ("beam", include_str!("../../f1-view/src/shaders/beam.wgsl")),
        (
            "spray",
            include_str!("../../f1-view/src/shaders/spray.wgsl"),
        ),
        ("glow", include_str!("../../f1-view/src/shaders/glow.wgsl")),
    ] {
        found.push((name.into(), source.into()));
    }
    found.push(("particles".into(), f1_render::fx::PARTICLE_HOOKS.into()));
    found.push(("lines".into(), f1_render::fx::LINE_HOOKS.into()));
    found
}

fn triangle(extra: bool, skin: bool) -> MeshData {
    let vertex = |x: f32, y: f32| Vertex {
        position: [x, y, 0.],
        normal: [0., 0., 1.],
        uv: [0.; 2],
        color: [1.; 4],
    };
    MeshData {
        vertices: vec![vertex(-1., 0.), vertex(1., 0.), vertex(0., 1.)],
        extra: vec![Extra::default(); if extra { 3 } else { 0 }],
        skin: vec![Skin::default(); if skin { 3 } else { 0 }],
        indices: vec![0, 1, 2],
    }
}

#[test]
fn every_pipeline_compiles_with_optimizing_fxc() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::DX12;
    // what a release build of the game has: no InstanceFlags::DEBUG
    descriptor.flags = wgpu::InstanceFlags::empty();
    descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    let instance = wgpu::Instance::new(descriptor);
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("no Direct3D 12 adapter: skipped");
        return;
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: f1_render::optional_features(&adapter),
        required_limits: f1_render::required_limits(&adapter, wgpu::Limits::default()),
        ..Default::default()
    }))
    .expect("device");
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: Default::default(),
    });
    let view = target.create_view(&Default::default());

    let mut failures = Vec::new();
    let mut r = Renderer::new(Quality::HIGH);
    let meshes: Vec<_> = [(false, false), (true, false), (false, true), (true, true)]
        .map(|(extra, skin)| r.add_mesh(triangle(extra, skin)))
        .into();
    // One shader a frame, so a failure names it. Opaque casts a shadow with no
    // fragment stage, masked materials with one.
    let mut frame = |r: &mut Renderer, name: &str| {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let mut encoder = device.create_command_encoder(&Default::default());
        r.render(
            RenderTarget {
                adapter: &adapter,
                device: &device,
                queue: &queue,
                encoder: &mut encoder,
                view: &view,
                format: FORMAT,
                size: [SIZE; 2],
            },
            1. / 60.,
        )
        .expect("render");
        let errors = [internal, scope].map(|s| pollster::block_on(s.pop()));
        match errors.into_iter().flatten().next() {
            Some(e) => failures.push(format!("{name}: {e}")),
            None => {
                queue.submit([encoder.finish()]);
            }
        }
    };
    let camera = Camera {
        position: DVec3::new(0., 1., 4.),
        ..Camera::default()
    };
    for (name, source) in hooks() {
        let shader = if source.is_empty() {
            ShaderId::STANDARD
        } else {
            r.add_shader(&source)
        };
        r.clear_frame();
        r.views[0].camera = camera;
        r.probe = Some(DVec3::ZERO);
        for blend in [Blend::Opaque, Blend::Mask, Blend::Alpha] {
            let material = r.add_material(Material {
                shader,
                blend,
                ..Default::default()
            });
            for &mesh in &meshes {
                r.draw(mesh, material, DMat4::IDENTITY);
            }
        }
        r.canvas
            .fill_rect(Vec2::ZERO, Vec2::splat(8.), Color::WHITE);
        frame(&mut r, &name);
    }
    // The post passes differ by preset.
    for (name, quality) in Quality::PRESETS {
        r.clear_frame();
        r.set_quality(quality);
        r.canvas
            .fill_rect(Vec2::ZERO, Vec2::splat(8.), Color::WHITE);
        frame(&mut r, name);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

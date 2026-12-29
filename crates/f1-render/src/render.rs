//! Frame submission: uploads, culling, batching and the passes.
use crate::atmosphere::{self, WeatherMap};
use crate::camera::{cascades, Cascade, Frustum, MAX_CASCADES};
use crate::canvas::CanvasGpu;
use crate::gpu::{ground_color, Globals, Gpu, DEPTH, HDR};
use crate::material::{mip_chain, Blend, Material, TextureData};
use crate::mesh::{Extra, MeshData, Skin, Vertex};
use crate::post::{Post, PostUniform, Targets};
use crate::probe::{face_camera, Probe, PROBE_VIEW};
use crate::scene::{world_bounds, Arena, InstanceRaw, MeshEntry, MeshGpu, TextureEntry};
use crate::sky::{self, Baked, Look};
use crate::{RenderTarget, Renderer, Split, Stats, View};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct PipelineKey {
    shader: u32,
    extra: bool,
    skin: bool,
    shadow: bool,
    blend: u8,
    double_sided: bool,
    depth_write: bool,
    depth_test: bool,
    depth_bias: i32,
    mask: bool,
}

const BLENDS: [Blend; 5] = [
    Blend::Opaque,
    Blend::Mask,
    Blend::Alpha,
    Blend::Additive,
    Blend::Premultiplied,
];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    color: [f32; 4],
    emissive_rough: [f32; 4],
    params: [f32; 4],
    uv: [f32; 4],
    flags: [u32; 4],
    user: [[f32; 4]; 8],
}

fn material_uniform(m: &Material) -> MaterialUniform {
    let flags = [
        m.textures[0].is_some(),
        m.textures[1].is_some(),
        m.unlit,
        m.fog,
        m.receive_shadow,
        m.blend == Blend::Mask,
        m.motion_mask,
        m.blend.transparent(),
        m.flat,
        m.emissive_map.is_some(),
    ]
    .iter()
    .enumerate()
    .fold(0, |bits, (i, &on)| bits | u32::from(on) << i);
    MaterialUniform {
        color: m.color,
        emissive_rough: [m.emissive[0], m.emissive[1], m.emissive[2], m.roughness],
        params: [
            m.metalness,
            m.clearcoat,
            m.clearcoat_roughness,
            m.alpha_cutoff,
        ],
        uv: [m.uv_scale[0], m.uv_scale[1], m.normal_scale, 0.],
        flags: [flags, u32::from(m.emissive_map.unwrap_or(0)), 0, 0],
        user: m.user,
    }
}

/// An instance waiting to be sorted into a batch.
struct Entry {
    order: i16,
    key: PipelineKey,
    material: u32,
    mesh: u32,
    distance: f32,
    raw: InstanceRaw,
}

#[derive(Clone, Copy)]
struct Batch {
    key: PipelineKey,
    material: u32,
    mesh: u32,
    first: u32,
    count: u32,
}

#[derive(Default)]
struct ViewList {
    opaque: Vec<Batch>,
    transparent: Vec<Batch>,
    shadows: Vec<Vec<Batch>>,
}

struct ShadowMap {
    size: u32,
    array: wgpu::TextureView,
    layers: Vec<wgpu::TextureView>,
}

struct SkyState {
    look: Look,
    size: [u32; 3],
    baked: Baked,
}

/// Uniforms of one view: the main pass and each shadow cascade.
struct ViewState {
    globals: [wgpu::Buffer; 1 + MAX_CASCADES],
    binds: Vec<wgpu::BindGroup>,
    post: wgpu::Buffer,
    /// View-projection and camera of the previous frame.
    previous: Option<(Mat4, DVec3)>,
}

struct Growable {
    buffer: wgpu::Buffer,
    size: u64,
}

const BLIT: &str = "@group(0) @binding(0) var t: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return textureLoad(t, vec2i(p.xy), 0);
}";

/// The picture in sRGB values, so the canvas blends like a browser's.
struct Layer {
    size: [u32; 2],
    linear: wgpu::TextureView,
    srgb: wgpu::TextureView,
    canvas: CanvasGpu,
    blit: wgpu::RenderPipeline,
}

impl Layer {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, size: [u32; 2]) -> Self {
        let linear = format.remove_srgb_suffix();
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas layer"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: linear,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[format],
            texture_binding_view_dimension: None,
        });
        let module = gpu.shader("blit", BLIT);
        Self {
            size,
            linear: texture.create_view(&Default::default()),
            srgb: texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(format),
                ..Default::default()
            }),
            canvas: CanvasGpu::new(&gpu.device, linear),
            blit: gpu.fullscreen_pipeline("blit", &module, None, "vs", "fs", format),
        }
    }

    fn blit(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &self.blit.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&self.srgb),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blit"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.blit);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

pub(crate) struct State {
    gpu: Gpu,
    layer: Option<Layer>,
    post: Option<Post>,
    sky: Option<SkyState>,
    shadow: Option<ShadowMap>,
    probe: Option<Probe>,
    weather_map: Option<WeatherMap>,
    lamps: Option<wgpu::TextureView>,
    /// Globals of the six cube faces, then of the views that sample the cube.
    probe_binds: Vec<wgpu::BindGroup>,
    targets: Option<Targets>,
    /// Composite target when the internal size is not the output's.
    scaled: Option<([u32; 2], wgpu::TextureFormat, wgpu::TextureView)>,
    views: Vec<ViewState>,
    pipelines: HashMap<PipelineKey, wgpu::RenderPipeline>,
    modules: HashMap<(u32, bool, bool), wgpu::ShaderModule>,
    mesh_layout: wgpu::PipelineLayout,
    dome_module: wgpu::ShaderModule,
    dome: Option<wgpu::RenderPipeline>,
    samplers: HashMap<(bool, u16), wgpu::Sampler>,
    aniso: u16,
    samples: u32,
    instances: Growable,
    bones: Growable,
    bones_bind: wgpu::BindGroup,
}

fn bones_bind(gpu: &Gpu, buffer: &wgpu::Buffer) -> wgpu::BindGroup {
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bones"),
        layout: &gpu.bones_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
}

impl Growable {
    fn new(gpu: &Gpu, size: u64, usage: wgpu::BufferUsages) -> Self {
        Self {
            buffer: gpu.empty_buffer(size, usage),
            size,
        }
    }

    /// Write `data`, reallocating when it does not fit. Returns true if so.
    fn write(&mut self, gpu: &Gpu, data: &[u8], usage: wgpu::BufferUsages) -> bool {
        let grow = data.len() as u64 > self.size;
        if grow {
            *self = Self::new(gpu, (data.len() as u64).next_power_of_two(), usage);
        }
        if !data.is_empty() {
            gpu.queue.write_buffer(&self.buffer, 0, data);
        }
        grow
    }
}

impl State {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let gpu = Gpu::new(device, queue);
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[
                Some(&gpu.globals_layout),
                Some(&gpu.material_layout),
                Some(&gpu.bones_layout),
            ],
            immediate_size: 0,
        });
        let dome_module = gpu.shader(
            "sky dome",
            [crate::shaders::GLOBALS, crate::shaders::DOME].concat(),
        );
        let instances = Growable::new(&gpu, 1 << 16, wgpu::BufferUsages::VERTEX);
        let bones = Growable::new(&gpu, 1 << 12, wgpu::BufferUsages::STORAGE);
        let bones_bind = bones_bind(&gpu, &bones.buffer);
        Self {
            gpu,
            layer: None,
            post: None,
            sky: None,
            shadow: None,
            probe: None,
            weather_map: None,
            lamps: None,
            probe_binds: Vec::new(),
            targets: None,
            scaled: None,
            views: Vec::new(),
            pipelines: HashMap::new(),
            modules: HashMap::new(),
            mesh_layout,
            dome_module,
            dome: None,
            samplers: HashMap::new(),
            aniso: 0,
            samples: 0,
            instances,
            bones,
            bones_bind,
        }
    }
}

fn upload_buffer(
    gpu: &Gpu,
    old: Option<wgpu::Buffer>,
    data: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    let buffer = old
        .filter(|b| b.size() >= data.len() as u64)
        .unwrap_or_else(|| gpu.empty_buffer(data.len() as u64, usage));
    // Every stream element is a multiple of four bytes.
    if !data.is_empty() {
        gpu.queue.write_buffer(&buffer, 0, data);
    }
    buffer
}

fn upload_mesh(gpu: &Gpu, data: &MeshData, old: Option<MeshGpu>) -> MeshGpu {
    use wgpu::BufferUsages as Usage;
    let (vertices, extra, skin, indices) = match old {
        Some(o) => (Some(o.vertices), o.extra, o.skin, Some(o.indices)),
        None => (None, None, None, None),
    };
    MeshGpu {
        vertices: upload_buffer(
            gpu,
            vertices,
            bytemuck::cast_slice::<Vertex, u8>(&data.vertices),
            Usage::VERTEX,
        ),
        extra: (!data.extra.is_empty()).then(|| {
            upload_buffer(
                gpu,
                extra,
                bytemuck::cast_slice::<Extra, u8>(&data.extra),
                Usage::VERTEX,
            )
        }),
        skin: (!data.skin.is_empty()).then(|| {
            upload_buffer(
                gpu,
                skin,
                bytemuck::cast_slice::<Skin, u8>(&data.skin),
                Usage::VERTEX,
            )
        }),
        indices: upload_buffer(
            gpu,
            indices,
            bytemuck::cast_slice(&data.indices),
            Usage::INDEX,
        ),
        count: data.indices.len() as u32,
    }
}

/// Upload into `old` when it has the right shape. Returns whether the texture
/// (and so its view) is new.
fn upload_texture(gpu: &Gpu, data: &TextureData, entry: &mut TextureEntry) -> bool {
    let chain = mip_chain(data);
    let format = if data.srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let size = wgpu::Extent3d {
        width: data.width,
        height: data.height,
        depth_or_array_layers: 1,
    };
    let old = entry.texture.take().filter(|t| {
        t.size() == size && t.format() == format && t.mip_level_count() == chain.len() as u32
    });
    let new = old.is_none();
    let texture = old.unwrap_or_else(|| {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("material texture"),
            size,
            mip_level_count: chain.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    });
    for (level, (width, height, rgba)) in chain.iter().enumerate() {
        let mut copy = texture.as_image_copy();
        copy.mip_level = level as u32;
        gpu.queue.write_texture(
            copy,
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: *width,
                height: *height,
                depth_or_array_layers: 1,
            },
        );
    }
    if new {
        entry.view = Some(texture.create_view(&Default::default()));
    }
    entry.texture = Some(texture);
    new
}

fn material_bind(
    gpu: &Gpu,
    samplers: &mut HashMap<(bool, u16), wgpu::Sampler>,
    aniso: u16,
    textures: &Arena<TextureEntry>,
    material: &Material,
) -> wgpu::BindGroup {
    let uniform = gpu.uniform(&material_uniform(material));
    let slots: [(&wgpu::TextureView, bool, u16); 4] = std::array::from_fn(|i| {
        material.textures[i]
            .and_then(|id| textures.get(id.0))
            .and_then(|t| {
                let aniso = match t.anisotropy {
                    0 => aniso,
                    a => a.min(aniso),
                };
                Some((t.view.as_ref()?, t.repeat, aniso))
            })
            .unwrap_or((&gpu.white, false, aniso))
    });
    for (_, repeat, aniso) in slots {
        samplers.entry((repeat, aniso)).or_insert_with(|| {
            let mode = if repeat {
                wgpu::AddressMode::Repeat
            } else {
                wgpu::AddressMode::ClampToEdge
            };
            gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: aniso.max(1),
                ..Default::default()
            })
        });
    }
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: uniform.as_entire_binding(),
    }];
    for (i, (view, repeat, aniso)) in slots.into_iter().enumerate() {
        entries.push(wgpu::BindGroupEntry {
            binding: 1 + i as u32,
            resource: wgpu::BindingResource::TextureView(view),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 5 + i as u32,
            resource: wgpu::BindingResource::Sampler(&samplers[&(repeat, aniso)]),
        });
    }
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("material"),
        layout: &gpu.material_layout,
        entries: &entries,
    })
}

fn create_pipeline(
    state: &State,
    key: PipelineKey,
    module: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    use wgpu::VertexFormat as F;
    let attribute = |format, offset, shader_location| wgpu::VertexAttribute {
        format,
        offset,
        shader_location,
    };
    let base = [
        attribute(F::Float32x3, 0, 0),
        attribute(F::Float32x3, 12, 1),
        attribute(F::Float32x2, 24, 2),
        attribute(F::Float32x4, 32, 3),
    ];
    let extra = [
        attribute(F::Float32x4, 0, 4),
        attribute(F::Float32x4, 16, 5),
        attribute(F::Float32x4, 32, 6),
    ];
    let skin = [attribute(F::Uint16x4, 0, 7), attribute(F::Float32x4, 8, 8)];
    let instance: [wgpu::VertexAttribute; 6] =
        std::array::from_fn(|i| attribute(F::Float32x4, i as u64 * 16, 9 + i as u32));
    let layout = |stride: usize, step_mode, attributes| {
        Some(wgpu::VertexBufferLayout {
            array_stride: stride as u64,
            step_mode,
            attributes,
        })
    };
    let buffers = [
        layout(size_of::<Vertex>(), wgpu::VertexStepMode::Vertex, &base),
        if key.extra {
            layout(size_of::<Extra>(), wgpu::VertexStepMode::Vertex, &extra)
        } else {
            None
        },
        if key.skin {
            layout(size_of::<Skin>(), wgpu::VertexStepMode::Vertex, &skin)
        } else {
            None
        },
        layout(
            size_of::<InstanceRaw>(),
            wgpu::VertexStepMode::Instance,
            &instance,
        ),
    ];
    let blend = BLENDS[key.blend as usize];
    let component = |src, dst| wgpu::BlendComponent {
        src_factor: src,
        dst_factor: dst,
        operation: wgpu::BlendOperation::Add,
    };
    use wgpu::BlendFactor as B;
    let over = component(B::One, B::OneMinusSrcAlpha);
    let blend_state = match blend {
        Blend::Opaque | Blend::Mask => None,
        Blend::Alpha => Some(wgpu::BlendState {
            color: component(B::SrcAlpha, B::OneMinusSrcAlpha),
            alpha: over,
        }),
        Blend::Additive => Some(wgpu::BlendState {
            color: component(B::SrcAlpha, B::One),
            alpha: component(B::Zero, B::One),
        }),
        Blend::Premultiplied => Some(wgpu::BlendState {
            color: over,
            alpha: component(B::Zero, B::One),
        }),
    };
    let targets = [Some(wgpu::ColorTargetState {
        format: HDR,
        blend: blend_state,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    let fragment = |entry, targets| {
        Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets,
        })
    };
    state
        .gpu
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh"),
            layout: Some(&state.mesh_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                // Shadow maps store back faces, as three.js does.
                cull_mode: if key.double_sided {
                    None
                } else if key.shadow {
                    Some(wgpu::Face::Front)
                } else {
                    Some(wgpu::Face::Back)
                },
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(key.depth_write),
                depth_compare: Some(if !key.depth_test {
                    wgpu::CompareFunction::Always
                } else if key.shadow {
                    wgpu::CompareFunction::LessEqual
                } else {
                    wgpu::CompareFunction::GreaterEqual
                }),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: key.depth_bias,
                    slope_scale: key.depth_bias as f32,
                    clamp: 0.,
                },
            }),
            multisample: wgpu::MultisampleState {
                count: if key.shadow { 1 } else { state.samples },
                ..Default::default()
            },
            fragment: if !key.shadow {
                fragment("fs_main", &targets)
            } else if key.mask {
                fragment("fs_shadow", &[])
            } else {
                None
            },
            multiview_mask: None,
            cache: None,
        })
}

/// Sort the entries and append them to the instance list as batches.
fn batch(entries: &mut [Entry], instances: &mut Vec<InstanceRaw>, sorted: bool) -> Vec<Batch> {
    if sorted {
        // Transparent: back to front.
        entries.sort_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then(b.distance.total_cmp(&a.distance))
        });
    } else {
        entries.sort_by_key(|e| (e.order, e.key, e.material, e.mesh));
    }
    let mut batches: Vec<Batch> = Vec::new();
    for e in entries.iter() {
        match batches.last_mut() {
            Some(b) if b.key == e.key && b.material == e.material && b.mesh == e.mesh => {
                b.count += 1;
            }
            _ => batches.push(Batch {
                key: e.key,
                material: e.material,
                mesh: e.mesh,
                first: instances.len() as u32,
                count: 1,
            }),
        }
        instances.push(e.raw);
    }
    batches
}

/// Cull one view's draw list and build the main and shadow batches.
fn collect(
    r: &Renderer,
    view_index: usize,
    view: &View,
    aspect: f32,
    cascade_list: &[Cascade],
    height: u32,
    instances: &mut Vec<InstanceRaw>,
) -> ViewList {
    let camera = &view.camera;
    // Pixels a metre covers at one metre.
    let pixels = camera.projection(aspect).y_axis.y * height as f32 * 0.5;
    let frustum = Frustum::new(camera.projection(aspect) * camera.view());
    let shadow_frusta: Vec<Frustum> = cascade_list
        .iter()
        .map(|c| Frustum::new(c.matrix))
        .collect();
    let bit = 1u8 << view_index;
    let mut opaque = Vec::new();
    let mut transparent = Vec::new();
    let mut shadows: Vec<Vec<Entry>> = cascade_list.iter().map(|_| Vec::new()).collect();

    let mut add = |mesh_id: u32,
                   mesh: &MeshEntry,
                   material_id: u32,
                   instance: &crate::Instance,
                   center: DVec3,
                   radius: f32,
                   cast_shadow: bool| {
        let Some(material) = r.materials.get(material_id).map(|m| &m.material) else {
            return;
        };
        let relative = (center - camera.position).as_vec3();
        let distance = relative.length();
        let blend = BLENDS
            .iter()
            .position(|b| *b == material.blend)
            .expect("blend") as u8;
        let key = PipelineKey {
            shader: material.shader.0,
            extra: mesh.extra,
            skin: mesh.skin,
            shadow: false,
            blend,
            double_sided: material.double_sided,
            depth_write: material
                .depth_write
                .unwrap_or(material.depth_test && !material.blend.transparent()),
            depth_test: material.depth_test,
            depth_bias: material.depth_bias,
            mask: material.blend == Blend::Mask,
        };
        let raw = InstanceRaw::new(instance, camera.position);
        let entry = |key| Entry {
            order: material.order,
            key,
            material: material_id,
            mesh: mesh_id,
            distance,
            raw,
        };
        if frustum.visible(relative, radius) {
            if material.blend.transparent() {
                transparent.push(entry(key));
            } else {
                opaque.push(entry(key));
            }
        }
        if cast_shadow && material.cast_shadow && !material.blend.transparent() {
            let key = PipelineKey {
                shadow: true,
                blend: 0,
                depth_write: true,
                depth_bias: 0,
                ..key
            };
            for (f, list) in shadow_frusta.iter().zip(&mut shadows) {
                if f.visible(relative, radius) {
                    list.push(entry(key));
                }
            }
        }
    };

    let skinned = r.skinned.iter().map(|d| (d, 1.5));
    for (item, slack) in r.draws.iter().map(|d| (d, 1.)).chain(skinned) {
        if item.views & bit == 0 {
            continue;
        }
        let Some(mesh) = r.meshes.get(item.mesh.0) else {
            continue;
        };
        let (center, radius) = world_bounds(&item.instance.transform, mesh.bounds);
        add(
            item.mesh.0,
            mesh,
            item.material.0,
            &item.instance,
            center,
            radius * slack,
            true,
        );
    }
    for &(set, views) in &r.set_draws {
        let Some(set) = r.sets.get(set.0).filter(|_| views & bit != 0) else {
            continue;
        };
        let meshes: Vec<_> = set.lods.iter().map(|l| r.meshes.get(l.mesh.0)).collect();
        for placed in &set.instances {
            let centre = placed.center.distance(camera.position) as f32;
            let distance = centre - placed.radius;
            let Some(level) = set.lods.iter().position(|l| distance < l.distance) else {
                continue;
            };
            let stand_in = (level == 0)
                .then(|| {
                    let size = pixels / distance.max(0.1);
                    set.coarser.iter().take_while(|c| size < c.1).last()
                })
                .flatten()
                .and_then(|c| Some((c.0, r.meshes.get(c.0 .0)?)));
            let chosen = stand_in.or_else(|| Some((set.lods[level].mesh, meshes[level]?)));
            if let Some((id, mesh)) = chosen {
                add(
                    id.0,
                    mesh,
                    set.lods[level].material.0,
                    &placed.instance,
                    placed.center,
                    placed.radius,
                    set.cast_shadow,
                );
            }
        }
    }
    ViewList {
        opaque: batch(&mut opaque, instances, false),
        transparent: batch(&mut transparent, instances, true),
        shadows: shadows
            .iter_mut()
            .map(|list| batch(list, instances, false))
            .collect(),
    }
}

fn draw_batches(
    pass: &mut wgpu::RenderPass<'_>,
    r: &Renderer,
    state: &State,
    batches: &[Batch],
    stats: &mut Stats,
) {
    for b in batches {
        let (Some(mesh), Some(material)) = (
            r.meshes.get(b.mesh).and_then(|m| m.gpu.as_ref()),
            r.materials.get(b.material).and_then(|m| m.bind.as_ref()),
        ) else {
            continue;
        };
        if mesh.count == 0 {
            continue;
        }
        pass.set_pipeline(&state.pipelines[&b.key]);
        pass.set_bind_group(1, material, &[]);
        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
        if let (true, Some(extra)) = (b.key.extra, &mesh.extra) {
            pass.set_vertex_buffer(1, extra.slice(..));
        }
        if let (true, Some(skin)) = (b.key.skin, &mesh.skin) {
            pass.set_vertex_buffer(2, skin.slice(..));
        }
        pass.set_vertex_buffer(3, state.instances.buffer.slice(..));
        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.count, 0, b.first..b.first + b.count);
        stats.draw_calls += 1;
        stats.instances += b.count;
        stats.triangles += u64::from(mesh.count / 3) * u64::from(b.count);
    }
}

/// `gfx.js` setLook: sky panorama size by preset.
fn sky_size(cascades: u32, shadow_size: u32) -> [u32; 3] {
    if cascades < 2 {
        [1024, 256, 26]
    } else if cascades < 3 {
        [2048, 512, 40]
    } else if shadow_size < 4096 {
        [3072, 768, 56]
    } else {
        [4096, 1024, 80]
    }
}

fn supported_samples(target: &RenderTarget<'_>, wanted: u32) -> u32 {
    if wanted <= 1 {
        return 1;
    }
    let adapter_specific = target
        .device
        .features()
        .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
    let supported = |n| {
        n == 4
            || adapter_specific
                && [HDR, DEPTH].iter().all(|&f| {
                    target
                        .adapter
                        .get_texture_format_features(f)
                        .flags
                        .sample_count_supported(n)
                })
    };
    if supported(wanted) {
        wanted
    } else {
        4
    }
}

/// Upload everything that changed and make sure per frame objects exist.
fn prepare(r: &mut Renderer, state: &mut State, target: &RenderTarget<'_>) {
    let q = r.quality;
    let gpu = &state.gpu;
    if state
        .post
        .as_ref()
        .is_none_or(|p| p.out_format != target.format)
    {
        state.post = Some(Post::new(gpu, target.format));
    }
    let samples = supported_samples(target, q.msaa);
    if state.samples != samples {
        state.samples = samples;
        state.pipelines.clear();
        state.dome = None;
        state.targets = None;
    }
    let size = sky_size(q.cascades, q.shadow_size);
    if state
        .sky
        .as_ref()
        .is_none_or(|s| s.look != r.look || s.size != size)
    {
        state.sky = Some(SkyState {
            look: r.look,
            size,
            baked: sky::bake(gpu, &r.look, size),
        });
        state.views.clear();
    }
    let layers = q.cascades.clamp(1, MAX_CASCADES as u32);
    if state
        .shadow
        .as_ref()
        .is_none_or(|s| s.size != q.shadow_size || s.layers.len() != layers as usize)
    {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow cascades"),
            size: wgpu::Extent3d {
                width: q.shadow_size,
                height: q.shadow_size,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        state.shadow = Some(ShadowMap {
            size: q.shadow_size,
            array: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            layers: (0..layers)
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect(),
        });
        state.views.clear();
    }
    if std::mem::take(&mut r.redecorate) {
        state.pipelines.clear();
        state.modules.clear();
    }
    if atmosphere::upload(gpu, r.atmosphere.as_ref(), &mut state.weather_map) {
        state.views.clear();
    }
    // the state may be new while the map is not
    if std::mem::take(&mut r.lamps_new) || state.lamps.is_none() && r.lamps.is_some() {
        state.lamps = r.lamps.as_ref().map(|m| crate::night::upload(gpu, m));
        state.views.clear();
    }
    let lamps = state.lamps.as_ref().unwrap_or(&gpu.black);
    let weather = state.weather_map.as_ref().map_or(&gpu.black, |m| &m.view);
    let level = Probe::level(q.reflections);
    if level == 0 || r.probe.is_none() {
        if state.probe.take().is_some() {
            state.views.clear();
        }
    } else if state
        .probe
        .as_ref()
        .is_none_or(|p| p.level != level || p.samples != samples)
    {
        state.probe = Some(Probe::new(gpu, level, samples));
        state.views.clear();
    }
    if state.aniso != q.aniso {
        state.aniso = q.aniso;
        state.samplers.clear();
        r.materials.values_mut().for_each(|m| m.bind = None);
    }

    let shadow = &state.shadow.as_ref().expect("shadow map").array;
    let sky = &state.sky.as_ref().expect("sky").baked;
    while state.views.len() < r.views.len() {
        let globals: [wgpu::Buffer; 1 + MAX_CASCADES] = std::array::from_fn(|_| {
            gpu.empty_buffer(size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM)
        });
        // The shadow passes must not bind the map they render into.
        let binds = globals
            .iter()
            .enumerate()
            .map(|(i, buffer)| {
                let map = if i == 0 { shadow } else { &gpu.no_shadow };
                let cube = state.probe.as_ref().filter(|_| i == 0);
                let cube = cube.map_or(&gpu.no_probe, |p| &p.cube);
                gpu.globals_bind(buffer, map, &sky.env, &sky.panorama, cube, weather, lamps)
            })
            .collect();
        state.views.push(ViewState {
            globals,
            binds,
            post: gpu.empty_buffer(size_of::<PostUniform>() as u64, wgpu::BufferUsages::UNIFORM),
            previous: None,
        });
    }

    if state.views.len() == r.views.len() {
        // The faces see the first view's shadows but not the cube itself.
        state.probe_binds = state.probe.as_ref().map_or(Vec::new(), |p| {
            p.globals
                .iter()
                .map(|buffer| {
                    let (env, sky) = (&sky.env, &sky.panorama);
                    gpu.globals_bind(buffer, shadow, env, sky, &gpu.no_probe, weather, lamps)
                })
                .collect()
        });
    }

    let textures_changed = upload_pending(r, state);
    let gpu = &state.gpu;
    for material in r.materials.values_mut() {
        if material.bind.is_none() || textures_changed {
            material.bind = Some(material_bind(
                gpu,
                &mut state.samplers,
                state.aniso,
                &r.textures,
                &material.material,
            ));
        }
    }
}

/// Returns whether any texture view is new.
pub(crate) fn upload_pending(r: &mut Renderer, state: &mut State) -> bool {
    let gpu = &state.gpu;
    for mesh in r.meshes.values_mut() {
        if let Some(data) = mesh.pending.take() {
            mesh.gpu = Some(upload_mesh(gpu, &data, mesh.gpu.take()));
        }
    }
    let mut textures_changed = false;
    for texture in r.textures.values_mut() {
        if let Some(data) = texture.pending.take() {
            textures_changed |= upload_texture(gpu, &data, texture);
        }
    }
    textures_changed
}

fn globals(
    r: &Renderer,
    state: &State,
    view: &View,
    aspect: f32,
    cascade_list: &[Cascade],
) -> Globals {
    let camera = &view.camera;
    let horizon = state.sky.as_ref().expect("sky").baked.horizon;
    let view_matrix = camera.view();
    let view_proj = camera.projection(aspect) * view_matrix;
    let sun = r.look.sun_direction();
    let warm = 1. - sun.y;
    let intensity = 6.2;
    let position = camera.position.as_vec3();
    let density = 0.00019 * r.look.fog.unwrap_or(r.look.haze);
    let mut g = Globals {
        view_proj: view_proj.to_cols_array_2d(),
        view: view_matrix.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera: [position.x, position.y, position.z, r.time],
        sun: [sun.x, sun.y, sun.z, 0.],
        sun_color: [
            intensity,
            (0.955 - warm * 0.1) * intensity,
            (0.87 - warm * 0.22) * intensity,
            // Environment intensity.
            0.8,
        ],
        fog_color: [horizon.away[0], horizon.away[1], horizon.away[2], density],
        fog_sun: [horizon.toward[0], horizon.toward[1], horizon.toward[2], 0.],
        ground: ground_color(&r.look),
        shadow: [
            cascade_list.len() as f32,
            camera.near,
            camera.far.min(r.quality.shadow_far),
            r.quality.shadow_size as f32,
        ],
        ..Zeroable::zeroed()
    };
    for (i, c) in cascade_list.iter().enumerate() {
        g.cascade[i] = [c.breaks[0], c.breaks[1], c.normal_bias, 0.];
        g.shadow_matrix[i] = c.matrix.to_cols_array_2d();
    }
    let lamps = r.lamps.as_ref();
    crate::night::apply(&r.look, lamps, &r.beams, camera.position, &mut g);
    atmosphere::apply(r.atmosphere.as_ref(), &mut g);
    g
}

fn scene_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    targets: &Targets,
) -> wgpu::RenderPass<'a> {
    let (view, resolve) = match &targets.multisampled {
        Some(ms) => (ms, Some(&targets.color)),
        None => (&targets.color, None),
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("scene"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: resolve,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: if resolve.is_some() {
                    wgpu::StoreOp::Discard
                } else {
                    wgpu::StoreOp::Store
                },
            },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &targets.depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(0.),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// Redraw this frame's faces of the reflection cube.
fn probe_passes(
    encoder: &mut wgpu::CommandEncoder,
    r: &Renderer,
    state: &State,
    faces: &[(usize, ViewList)],
    stats: &mut Stats,
) {
    let Some(probe) = &state.probe else {
        return;
    };
    for (face, list) in faces {
        let (view, resolve) = match &probe.multisampled {
            Some(ms) => (ms, Some(&probe.faces[*face])),
            None => (&probe.faces[*face], None),
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("probe"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: resolve,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: if resolve.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &probe.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &state.probe_binds[*face], &[]);
        pass.set_bind_group(2, &state.bones_bind, &[]);
        draw_batches(&mut pass, r, state, &list.opaque, stats);
        pass.set_pipeline(state.dome.as_ref().expect("dome"));
        pass.draw(0..3, 0..1);
        draw_batches(&mut pass, r, state, &list.transparent, stats);
    }
}

fn clear(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
}

pub(crate) fn render(r: &mut Renderer, target: RenderTarget<'_>, dt: f32) -> Result<(), String> {
    let mut state = r
        .state
        .take()
        .unwrap_or_else(|| State::new(target.device, target.queue));
    let result = frame(r, &mut state, target, dt);
    r.state = Some(state);
    result
}

fn frame(
    r: &mut Renderer,
    state: &mut State,
    target: RenderTarget<'_>,
    dt: f32,
) -> Result<(), String> {
    let count = match r.split {
        Split::None => 1,
        _ => 2,
    };
    if r.scene && r.views.len() < count {
        return Err("split screen needs two views".into());
    }
    let mut stats = Stats::default();
    // With 2D content the scene goes to the canvas layer first.
    let layered = !r.canvas.is_empty();
    if layered
        && state.layer.as_ref().is_none_or(|l| {
            l.size != target.size || l.canvas.format != target.format.remove_srgb_suffix()
        })
    {
        state.layer = Some(Layer::new(&state.gpu, target.format, target.size));
    }
    let output = match &state.layer {
        Some(l) if layered => l.srgb.clone(),
        _ => target.view.clone(),
    };
    if !r.scene {
        clear(target.encoder, &output);
    } else {
        prepare(r, state, &target);
        let q = r.quality;
        let [tw, th] = target.size;
        let out = match r.split {
            Split::None => [tw, th],
            Split::LeftRight => [tw / 2, th],
            Split::TopBottom => [tw, th / 2],
        };
        let limit = state.gpu.device.limits().max_texture_dimension_2d;
        let size = match r.resolution {
            0 => out.map(|v| v.clamp(2, limit)),
            lines => {
                let full = crate::internal_size(target.size, lines, limit);
                match r.split {
                    Split::None => full,
                    Split::LeftRight => [(full[0] / 2).max(2), full[1]],
                    Split::TopBottom => [full[0], (full[1] / 2).max(2)],
                }
            }
        };
        stats.max_texture = limit;
        // Off the target's own size, the composite is made at the internal size
        // and then filtered to the target.
        if size == out {
            state.scaled = None;
        } else if state
            .scaled
            .as_ref()
            .is_none_or(|s| s.0 != size || s.1 != target.format)
        {
            let format = state.post.as_ref().expect("post").out_format;
            state.scaled = Some((
                size,
                target.format,
                crate::post::scaled(&state.gpu, size, format),
            ));
        }
        if state
            .targets
            .as_ref()
            .is_none_or(|t| t.size != size || t.samples != state.samples)
        {
            state.targets = Some(Targets::new(&state.gpu, size, state.samples, &q));
            state.views.iter_mut().for_each(|v| v.previous = None);
        }
        // Quality can change pass sizes without changing the main size.
        let targets = state.targets.as_ref().expect("targets");
        let ao_expected = match q.ao {
            0 => [1, 1],
            1 => [(size[0] / 2).max(1), (size[1] / 2).max(1)],
            _ => size,
        };
        if targets.ao_size() != ao_expected || targets.has_rays() != q.rays {
            state.targets = Some(Targets::new(&state.gpu, size, state.samples, &q));
        }
        stats.internal_size = size;
        stats.msaa = state.samples;

        let aspect = out[0] as f32 / out[1].max(1) as f32;
        let sun = r.look.sun_direction();
        let mut instances = Vec::new();
        let mut lists = Vec::new();
        for (i, view) in r.views.iter().take(count).enumerate() {
            let cascade_list = cascades(
                &view.camera,
                aspect,
                sun,
                q.cascades,
                q.shadow_far,
                q.shadow_size,
            );
            let mut base = globals(r, state, view, aspect, &cascade_list);
            base.fog_sun[3] = f32::from(u8::from(state.probe.is_some()));
            let vs = &state.views[i];
            state
                .gpu
                .queue
                .write_buffer(&vs.globals[0], 0, bytemuck::bytes_of(&base));
            for (c, cascade) in cascade_list.iter().enumerate() {
                let mut g = base;
                g.view_proj = cascade.matrix.to_cols_array_2d();
                state
                    .gpu
                    .queue
                    .write_buffer(&vs.globals[1 + c], 0, bytemuck::bytes_of(&g));
            }
            lists.push(collect(
                r,
                i,
                view,
                aspect,
                &cascade_list,
                size[1],
                &mut instances,
            ));
        }
        let mut faces = Vec::new();
        let due = state.probe.as_mut().map_or(Vec::new(), Probe::advance);
        if let (Some(position), false) = (r.probe, due.is_empty()) {
            let main = r.views[0].camera;
            let cascade_list =
                cascades(&main, aspect, sun, q.cascades, q.shadow_far, q.shadow_size);
            for face in due {
                let view = View {
                    camera: face_camera(position, face),
                    ..View::default()
                };
                let mut g = globals(r, state, &view, 1., &[]);
                // The shadow matrices expect positions relative to the main camera.
                let shift = Mat4::from_translation((position - main.position).as_vec3());
                g.shadow = [
                    cascade_list.len() as f32,
                    view.camera.near,
                    main.far.min(q.shadow_far),
                    q.shadow_size as f32,
                ];
                for (i, c) in cascade_list.iter().enumerate() {
                    g.cascade[i] = [c.breaks[0], c.breaks[1], c.normal_bias, 0.];
                    g.shadow_matrix[i] = (c.matrix * shift).to_cols_array_2d();
                }
                let probe = state.probe.as_ref().expect("probe");
                state
                    .gpu
                    .queue
                    .write_buffer(&probe.globals[face], 0, bytemuck::bytes_of(&g));
                let bit = PROBE_VIEW.trailing_zeros() as usize;
                let size = crate::probe::face_size(q.reflections);
                let list = collect(r, bit, &view, 1., &[], size, &mut instances);
                faces.push((face, list));
            }
        }
        state.instances.write(
            &state.gpu,
            bytemuck::cast_slice(&instances),
            wgpu::BufferUsages::VERTEX,
        );
        if state.bones.write(
            &state.gpu,
            bytemuck::cast_slice(&r.bones),
            wgpu::BufferUsages::STORAGE,
        ) {
            state.bones_bind = bones_bind(&state.gpu, &state.bones.buffer);
        }

        // Pipelines used this frame.
        let keys: Vec<PipelineKey> = lists
            .iter()
            .chain(faces.iter().map(|(_, l)| l))
            .flat_map(|l| {
                l.opaque
                    .iter()
                    .chain(&l.transparent)
                    .chain(l.shadows.iter().flatten())
            })
            .map(|b| b.key)
            .collect();
        for key in keys {
            if state.pipelines.contains_key(&key) {
                continue;
            }
            let module_key = (key.shader, key.extra, key.skin);
            if !state.modules.contains_key(&module_key) {
                let hooks = r
                    .shaders
                    .get(key.shader as usize)
                    .map_or("", String::as_str);
                let decorated = r.decorator.and_then(|decorate| decorate(hooks));
                let hooks = decorated.as_deref().unwrap_or(hooks);
                let source = crate::shaders::mesh_module(hooks, key.extra, key.skin);
                let module = state.gpu.shader("mesh", source);
                state.modules.insert(module_key, module);
            }
            let pipeline = create_pipeline(state, key, &state.modules[&module_key]);
            state.pipelines.insert(key, pipeline);
        }
        if state.dome.is_none() {
            let device = &state.gpu.device;
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sky dome"),
                bind_group_layouts: &[Some(&state.gpu.globals_layout)],
                immediate_size: 0,
            });
            state.dome = Some(
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("sky dome"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &state.dome_module,
                        entry_point: Some("vs_dome"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: state.samples,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &state.dome_module,
                        entry_point: Some("fs_dome"),
                        compilation_options: Default::default(),
                        targets: &[Some(HDR.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                }),
            );
        }

        for (i, list) in lists.iter().enumerate() {
            let view = r.views[i];
            let vs_binds = &state.views[i].binds;
            let shadow = state.shadow.as_ref().expect("shadow map");
            for (c, batches) in list.shadows.iter().enumerate() {
                let mut pass = target
                    .encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("shadow"),
                        color_attachments: &[],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &shadow.layers[c],
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                pass.set_bind_group(0, &vs_binds[1 + c], &[]);
                pass.set_bind_group(2, &state.bones_bind, &[]);
                draw_batches(&mut pass, r, state, batches, &mut stats);
                drop(pass);
                let names = ["shadow 0", "shadow 1", "shadow 2", "shadow 3"];
                if let Some(m) = &mut r.marks {
                    m.mark(target.encoder, names[c.min(3)]);
                }
            }
            if i == 0 {
                probe_passes(target.encoder, r, state, &faces, &mut stats);
                if let Some(m) = &mut r.marks {
                    m.mark(target.encoder, "reflection cube");
                }
            }
            let targets = state.targets.as_ref().expect("targets");
            {
                let mut pass = scene_pass(target.encoder, targets);
                pass.set_bind_group(0, &vs_binds[0], &[]);
                pass.set_bind_group(2, &state.bones_bind, &[]);
                draw_batches(&mut pass, r, state, &list.opaque, &mut stats);
                pass.set_pipeline(state.dome.as_ref().expect("dome"));
                pass.draw(0..3, 0..1);
                draw_batches(&mut pass, r, state, &list.transparent, &mut stats);
            }
            if let Some(m) = &mut r.marks {
                m.mark(target.encoder, "scene");
            }

            let camera = &view.camera;
            let view_proj = camera.projection(aspect) * camera.view();
            let previous = state.views[i].previous.filter(|_| !view.cut);
            let previous = previous.map_or(view_proj, |(vp, at)| {
                vp * Mat4::from_translation((camera.position - at).as_vec3())
            });
            state.views[i].previous = Some((view_proj, camera.position));

            // God rays need the sun near the screen.
            let clip = view_proj * (sun * 4000.).extend(1.);
            let ndc = (clip.x / clip.w, clip.y / clip.w);
            let ray = camera.forward().dot(sun).max(0.)
                * f32::from(u8::from(ndc.0.abs() < 1.5 && ndc.1.abs() < 1.5));
            let rays = targets.has_rays() && ray > 0.;
            let ao_size = targets.ao_size();
            let samples = [0, 10, 14, 26][q.ao.min(3) as usize];
            let lens = q.detail > 0;
            let dof = view.dof.filter(|_| lens).unwrap_or([0., 5.]);
            let uniform = PostUniform {
                inv_vp: view_proj.inverse().to_cols_array_2d(),
                prev_vp: previous.to_cols_array_2d(),
                res: [
                    size[0] as f32,
                    size[1] as f32,
                    ao_size[0] as f32,
                    ao_size[1] as f32,
                ],
                a: [
                    q.blur * (0.0166 / dt.max(0.004)).min(1.6),
                    r.time,
                    view.fade,
                    view.flash,
                ],
                b: [
                    f32::from(u8::from(q.ao > 0)),
                    f32::from(u8::from(rays)),
                    1.26,
                    view.warp,
                ],
                c: [
                    f32::from(u8::from(state.samples == 1)),
                    view.damage,
                    f32::from(u8::from(lens)),
                    1.56,
                ],
                d: [dof[0], dof[1], camera.near, camera.far],
                e: [
                    ndc.0 * 0.5 + 0.5,
                    0.5 - ndc.1 * 0.5,
                    ray,
                    (camera.fov.to_radians() * 0.5).tan(),
                ],
                f: [
                    aspect,
                    samples as f32,
                    r.atmosphere.as_ref().map_or(0., |a| a.overcast),
                    r.atmosphere.as_ref().map_or(0., |a| a.lens),
                ],
            };
            let vs = &state.views[i];
            state
                .gpu
                .queue
                .write_buffer(&vs.post, 0, bytemuck::bytes_of(&uniform));
            let origin = match r.split {
                Split::LeftRight => [i as u32 * out[0], 0],
                Split::TopBottom => [0, i as u32 * out[1]],
                Split::None => [0, 0],
            };
            state.post.as_ref().expect("post").run(
                &state.gpu,
                target.encoder,
                targets,
                &vs.post,
                &q,
                rays,
                &output,
                [origin[0], origin[1], out[0], out[1]],
                state.scaled.as_ref().map(|s| &s.2),
                &mut r.marks,
            );
        }
    }
    if let Some(layer) = state.layer.as_mut().filter(|_| layered) {
        layer.canvas.render(
            &mut r.canvas,
            &state.gpu.device,
            &state.gpu.queue,
            target.encoder,
            &layer.linear,
            target.size,
        );
        layer.blit(&state.gpu, target.encoder, target.view);
    }
    r.stats = stats;
    Ok(())
}

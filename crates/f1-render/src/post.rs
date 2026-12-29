//! `gfx.js` render targets and post passes: bloom, SSAO, god rays and the
//! composite (DOF, motion blur, FXAA, AgX).
use crate::gpu::{Gpu, DEPTH, HDR};
use crate::quality::Quality;
use bytemuck::{Pod, Zeroable};

const AO: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct PostUniform {
    pub inv_vp: [[f32; 4]; 4],
    pub prev_vp: [[f32; 4]; 4],
    pub res: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
    pub e: [f32; 4],
    pub f: [f32; 4],
}

fn texture(
    gpu: &Gpu,
    label: &str,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::TextureView {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    if samples == 1 || format == DEPTH {
        usage |= wgpu::TextureUsages::TEXTURE_BINDING;
    }
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default())
}

/// Where the composite goes before [`Post`] filters it to another size.
pub(crate) fn scaled(gpu: &Gpu, size: [u32; 2], format: wgpu::TextureFormat) -> wgpu::TextureView {
    texture(gpu, "scaled", size, format, 1)
}

/// Targets of one view. Split screen views share them.
pub(crate) struct Targets {
    pub size: [u32; 2],
    pub samples: u32,
    pub multisampled: Option<wgpu::TextureView>,
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    resolved_depth: wgpu::TextureView,
    ao: Option<(wgpu::TextureView, [u32; 2])>,
    ray: Option<wgpu::TextureView>,
    down: Vec<(wgpu::TextureView, [u32; 2])>,
    up: Vec<wgpu::TextureView>,
    /// Bloom pass constants: `down` levels first, then `up`.
    pass_uniforms: Vec<wgpu::Buffer>,
}

impl Targets {
    pub fn new(gpu: &Gpu, size: [u32; 2], samples: u32, q: &Quality) -> Self {
        let [w, h] = size;
        let ao = (q.ao > 0).then(|| {
            let d = if q.ao >= 2 { 1 } else { 2 };
            let size = [(w / d).max(1), (h / d).max(1)];
            (texture(gpu, "ao", size, AO, 1), size)
        });
        let ray = q
            .rays
            .then(|| texture(gpu, "rays", [(w >> 2).max(1), (h >> 2).max(1)], HDR, 1));
        let mut down = Vec::new();
        let (mut a, mut b) = (w >> 1, h >> 1);
        while down.len() < 6 && a > 4 && b > 4 {
            down.push((texture(gpu, "bloom down", [a, b], HDR, 1), [a, b]));
            a >>= 1;
            b >>= 1;
        }
        let up: Vec<_> = down
            .iter()
            .take(down.len().saturating_sub(1))
            .map(|(_, size)| texture(gpu, "bloom up", *size, HDR, 1))
            .collect();
        let mut pass_uniforms = Vec::new();
        for (i, (_, s)) in down.iter().enumerate() {
            let first = if i == 0 { 1f32 } else { 0. };
            pass_uniforms.push(gpu.uniform(&[
                1. / (s[0] * 2) as f32,
                1. / (s[1] * 2) as f32,
                first,
                0.,
            ]));
        }
        for i in 0..up.len() {
            let s = down[i + 1].1;
            pass_uniforms.push(gpu.uniform(&[1. / s[0] as f32, 1. / s[1] as f32, 0., 0.]));
        }
        Self {
            size,
            samples,
            multisampled: (samples > 1).then(|| texture(gpu, "hdr msaa", size, HDR, samples)),
            color: texture(gpu, "hdr", size, HDR, 1),
            depth: texture(gpu, "depth", size, DEPTH, samples),
            resolved_depth: texture(gpu, "depth copy", size, wgpu::TextureFormat::R32Float, 1),
            ao,
            ray,
            down,
            up,
            pass_uniforms,
        }
    }

    pub fn ao_size(&self) -> [u32; 2] {
        self.ao.as_ref().map_or([1, 1], |a| a.1)
    }

    pub fn has_rays(&self) -> bool {
        self.ray.is_some()
    }
}

pub(crate) struct Post {
    layout: wgpu::BindGroupLayout,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    ao: wgpu::RenderPipeline,
    ray: wgpu::RenderPipeline,
    out: wgpu::RenderPipeline,
    pub out_format: wgpu::TextureFormat,
    resample: wgpu::RenderPipeline,
    resolve_single: wgpu::RenderPipeline,
    resolve_multi: wgpu::RenderPipeline,
}

impl Post {
    pub fn new(gpu: &Gpu, out_format: wgpu::TextureFormat) -> Self {
        let fragment = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let tex = |filterable| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler;
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("post"),
                entries: &[
                    fragment(0, uniform),
                    fragment(1, uniform),
                    fragment(2, tex(true)),
                    fragment(3, tex(true)),
                    fragment(4, tex(false)),
                    fragment(5, tex(true)),
                    fragment(6, tex(true)),
                    fragment(7, sampler(wgpu::SamplerBindingType::Filtering)),
                    fragment(8, sampler(wgpu::SamplerBindingType::NonFiltering)),
                ],
            });
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("post"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let module = gpu.shader("post", crate::shaders::POST);
        let make = |entry: &str, format| {
            gpu.fullscreen_pipeline(entry, &module, Some(&pipeline_layout), "vs", entry, format)
        };
        let resolve = gpu.shader("resolve depth", crate::shaders::RESOLVE_DEPTH);
        let resolve_to = |entry: &str| {
            gpu.fullscreen_pipeline(
                entry,
                &resolve,
                None,
                "vs",
                entry,
                wgpu::TextureFormat::R32Float,
            )
        };
        let resample = gpu.shader("resample", crate::shaders::RESAMPLE);
        let resample = gpu.fullscreen_pipeline("resample", &resample, None, "vs", "fs", out_format);
        Self {
            resample,
            down: make("fs_down", HDR),
            up: make("fs_up", HDR),
            ao: make("fs_ao", AO),
            ray: make("fs_ray", HDR),
            out: make("fs_out", out_format),
            out_format,
            resolve_single: resolve_to("fs_single"),
            resolve_multi: resolve_to("fs_multi"),
            layout,
        }
    }

    fn bind(
        &self,
        gpu: &Gpu,
        uniform: &wgpu::Buffer,
        pass: &wgpu::Buffer,
        textures: [&wgpu::TextureView; 5],
    ) -> wgpu::BindGroup {
        use wgpu::BindingResource as R;
        let resources = [
            uniform.as_entire_binding(),
            pass.as_entire_binding(),
            R::TextureView(textures[0]),
            R::TextureView(textures[1]),
            R::TextureView(textures[2]),
            R::TextureView(textures[3]),
            R::TextureView(textures[4]),
            R::Sampler(&gpu.linear_clamp),
            R::Sampler(&gpu.nearest),
        ];
        let entries: Vec<_> = resources
            .into_iter()
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource,
            })
            .collect();
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout: &self.layout,
            entries: &entries,
        })
    }

    fn resolve_depth(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, t: &Targets) {
        let (pipeline, binding) = if t.samples > 1 {
            (&self.resolve_multi, 1)
        } else {
            (&self.resolve_single, 0)
        };
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(&t.depth),
            }],
        });
        fullscreen(encoder, &t.resolved_depth, pipeline, &bind, None);
    }

    /// Run all passes and composite into `output` within `viewport`, through
    /// `scaled` when the internal size differs from it.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        t: &Targets,
        uniform: &wgpu::Buffer,
        q: &Quality,
        rays: bool,
        output: &wgpu::TextureView,
        viewport: [u32; 4],
        scaled: Option<&wgpu::TextureView>,
        marks: &mut Option<crate::Marks>,
    ) {
        let white = &gpu.white;
        let depth = &t.resolved_depth;
        let none = gpu.uniform(&[0f32; 4]);
        let mut mark = |encoder: &mut wgpu::CommandEncoder, label| {
            if let Some(m) = marks {
                m.mark(encoder, label);
            }
        };
        self.resolve_depth(gpu, encoder, t);
        mark(encoder, "depth resolve");
        let run = |encoder: &mut wgpu::CommandEncoder,
                   target: &wgpu::TextureView,
                   pipeline: &wgpu::RenderPipeline,
                   pass: &wgpu::Buffer,
                   textures: [&wgpu::TextureView; 5]| {
            let bind = self.bind(gpu, uniform, pass, textures);
            fullscreen(encoder, target, pipeline, &bind, None);
        };
        if let Some((ao, _)) = &t.ao {
            run(
                encoder,
                ao,
                &self.ao,
                &none,
                [white, white, depth, white, white],
            );
            mark(encoder, "ssao");
        }
        let mut bloom = None;
        if q.bloom && !t.down.is_empty() {
            let mut source = &t.color;
            for (i, (view, _)) in t.down.iter().enumerate() {
                run(
                    encoder,
                    view,
                    &self.down,
                    &t.pass_uniforms[i],
                    [source, white, depth, white, white],
                );
                source = view;
            }
            let mut source = &t.down[t.down.len() - 1].0;
            for i in (0..t.up.len()).rev() {
                run(
                    encoder,
                    &t.up[i],
                    &self.up,
                    &t.pass_uniforms[t.down.len() + i],
                    [source, &t.down[i].0, depth, white, white],
                );
                source = &t.up[i];
            }
            bloom = Some(source);
            mark(encoder, "bloom");
        }
        if rays {
            if let Some(ray) = &t.ray {
                run(
                    encoder,
                    ray,
                    &self.ray,
                    &none,
                    [&t.color, white, depth, white, white],
                );
                mark(encoder, "god rays");
            }
        }
        let ao = t.ao.as_ref().map_or(white, |a| &a.0);
        let ray = t.ray.as_ref().unwrap_or(white);
        let bloom = bloom.unwrap_or(&gpu.black);
        let bind = self.bind(gpu, uniform, &none, [&t.color, bloom, depth, ao, ray]);
        let Some(scaled) = scaled else {
            fullscreen(encoder, output, &self.out, &bind, Some(viewport));
            mark(encoder, "composite");
            return;
        };
        fullscreen(encoder, scaled, &self.out, &bind, None);
        mark(encoder, "composite");
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resample"),
            layout: &self.resample.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scaled),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&gpu.linear_clamp),
                },
            ],
        });
        fullscreen(encoder, output, &self.resample, &bind, Some(viewport));
        mark(encoder, "resample");
    }
}

fn fullscreen(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bind: &wgpu::BindGroup,
    viewport: Option<[u32; 4]>,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("post"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                // The output keeps the other split screen view.
                load: if viewport.is_some() {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                },
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, &[]);
    if let Some(v) = viewport {
        let [x, y, w, h] = v.map(|v| v as f32);
        pass.set_viewport(x, y, w, h, 0., 1.);
        pass.set_scissor_rect(v[0], v[1], v[2], v[3]);
    }
    pass.draw(0..3, 0..1);
}

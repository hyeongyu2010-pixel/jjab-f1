//! Device-wide objects shared by all passes.
use crate::sky::Look;
use bytemuck::{Pod, Zeroable};
use std::borrow::Cow;

pub(crate) const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub(crate) const ENV_WIDTH: u32 = 768;
pub(crate) const ENV_HEIGHT: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Globals {
    pub view_proj: [[f32; 4]; 4],
    pub view: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera: [f32; 4],
    pub sun: [f32; 4],
    pub sun_color: [f32; 4],
    pub fog_color: [f32; 4],
    pub fog_sun: [f32; 4],
    pub ground: [f32; 4],
    pub shadow: [f32; 4],
    pub cascade: [[f32; 4]; 4],
    pub shadow_matrix: [[[f32; 4]; 4]; 4],
    /// snow, wet, overcast, ground map rows
    pub weather: [f32; 4],
    /// wind x, z, visibility
    pub wind: [f32; 4],
    /// `Look::night`, count of `beams`, heights of the lamp map
    pub night: [f32; 4],
    pub lamp_rect: [f32; 4],
    /// Head lamps: position relative to the camera, direction.
    pub beams: [[f32; 4]; 2 * crate::night::MAX_BEAMS],
}

/// Sky dome ground: the grass color mixed toward grey, as `setLook`.
pub(crate) fn ground_color(look: &Look) -> [f32; 4] {
    let day = 1. - 0.985 * crate::night::dark(look);
    let g = look.grass;
    let grey = [0.17, 0.165, 0.15];
    std::array::from_fn(|i| {
        if i < 3 {
            (g[i] + (grey[i] - g[i]) * 0.6) * day
        } else {
            1.
        }
    })
}

pub(crate) struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub globals_layout: wgpu::BindGroupLayout,
    pub material_layout: wgpu::BindGroupLayout,
    pub bones_layout: wgpu::BindGroupLayout,
    pub linear_clamp: wgpu::Sampler,
    pub nearest: wgpu::Sampler,
    pub compare: wgpu::Sampler,
    pub sky_sampler: wgpu::Sampler,
    /// 1x1 white, for unused texture slots.
    pub white: wgpu::TextureView,
    /// 1x1 transparent black, for disabled post inputs.
    pub black: wgpu::TextureView,
    /// 1x1 depth array, bound while the shadow map is being rendered.
    pub no_shadow: wgpu::TextureView,
    pub no_probe: wgpu::TextureView,
}

const fn entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

const UNIFORM: wgpu::BindingType = wgpu::BindingType::Buffer {
    ty: wgpu::BufferBindingType::Uniform,
    has_dynamic_offset: false,
    min_binding_size: None,
};

const fn texture(
    sample_type: wgpu::TextureSampleType,
    view_dimension: wgpu::TextureViewDimension,
) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type,
        view_dimension,
        multisampled: false,
    }
}

const FLOAT: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: true };
const FILTERING: wgpu::BindingType =
    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);

impl Gpu {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        use wgpu::ShaderStages as Stage;
        use wgpu::TextureViewDimension as Dim;
        let both = Stage::VERTEX_FRAGMENT;
        let fragment = Stage::FRAGMENT;
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                entry(0, both, UNIFORM),
                entry(
                    1,
                    fragment,
                    texture(wgpu::TextureSampleType::Depth, Dim::D2Array),
                ),
                entry(
                    2,
                    fragment,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                ),
                entry(3, fragment, texture(FLOAT, Dim::D2)),
                entry(4, fragment, FILTERING),
                entry(5, fragment, texture(FLOAT, Dim::D2)),
                entry(6, fragment, FILTERING),
                entry(7, fragment, texture(FLOAT, Dim::Cube)),
                entry(8, fragment, texture(FLOAT, Dim::D2)),
                entry(9, fragment, texture(FLOAT, Dim::D2)),
            ],
        });
        let mut material = vec![entry(0, both, UNIFORM)];
        for i in 0..4 {
            material.push(entry(1 + i, both, texture(FLOAT, Dim::D2)));
            material.push(entry(5 + i, both, FILTERING));
        }
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &material,
        });
        let bones_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bones"),
            entries: &[entry(
                0,
                Stage::VERTEX,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            )],
        });
        let clamp = |filter| wgpu::SamplerDescriptor {
            mag_filter: filter,
            min_filter: filter,
            ..Default::default()
        };
        let linear_clamp = device.create_sampler(&clamp(wgpu::FilterMode::Linear));
        let nearest = device.create_sampler(&clamp(wgpu::FilterMode::Nearest));
        let compare = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..clamp(wgpu::FilterMode::Linear)
        });
        let sky_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            ..clamp(wgpu::FilterMode::Linear)
        });
        let pixel = |format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let white = pixel(
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        queue.write_texture(
            white.as_image_copy(),
            &[255; 4],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: None,
                rows_per_image: None,
            },
            white.size(),
        );
        // wgpu zero-initializes textures.
        let black = pixel(
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let no_shadow = pixel(
            DEPTH,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(Dim::D2Array),
            ..Default::default()
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            globals_layout,
            material_layout,
            bones_layout,
            linear_clamp,
            nearest,
            compare,
            sky_sampler,
            white: white.create_view(&Default::default()),
            black: black.create_view(&Default::default()),
            no_shadow,
            no_probe: device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("no probe"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 6,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: HDR,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(Dim::Cube),
                    ..Default::default()
                }),
        }
    }

    pub fn uniform<T: Pod>(&self, value: &T) -> wgpu::Buffer {
        let buffer = self.empty_buffer(size_of::<T>() as u64, wgpu::BufferUsages::UNIFORM);
        self.queue
            .write_buffer(&buffer, 0, bytemuck::bytes_of(value));
        buffer
    }

    pub fn empty_buffer(&self, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size.max(16).next_multiple_of(16),
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn globals_bind(
        &self,
        buffer: &wgpu::Buffer,
        shadow: &wgpu::TextureView,
        env: &wgpu::TextureView,
        sky: &wgpu::TextureView,
        probe: &wgpu::TextureView,
        weather: &wgpu::TextureView,
        lamps: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        use wgpu::BindingResource as R;
        let resources = [
            buffer.as_entire_binding(),
            R::TextureView(shadow),
            R::Sampler(&self.compare),
            R::TextureView(env),
            R::Sampler(&self.linear_clamp),
            R::TextureView(sky),
            R::Sampler(&self.sky_sampler),
            R::TextureView(probe),
            R::TextureView(weather),
            R::TextureView(lamps),
        ];
        let entries: Vec<_> = resources
            .into_iter()
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource,
            })
            .collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &self.globals_layout,
            entries: &entries,
        })
    }

    /// Globals for prefiltering the sky into the environment atlas.
    pub fn bake_globals(&self, look: &Look, sky: &wgpu::TextureView) -> wgpu::BindGroup {
        let sun = look.sun_direction();
        let buffer = self.uniform(&Globals {
            sun: [sun.x, sun.y, sun.z, 0.],
            ground: ground_color(look),
            ..Zeroable::zeroed()
        });
        self.globals_bind(
            &buffer,
            &self.no_shadow,
            &self.white,
            sky,
            &self.no_probe,
            &self.black,
            &self.black,
        )
    }

    pub fn shader(&self, label: &str, source: impl Into<Cow<'static, str>>) -> wgpu::ShaderModule {
        self.device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
    }

    pub fn fullscreen_pipeline(
        &self,
        label: &str,
        module: &wgpu::ShaderModule,
        layout: Option<&wgpu::PipelineLayout>,
        vertex: &str,
        fragment: &str,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout,
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

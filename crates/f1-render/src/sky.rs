//! `sky.js`: the sky is baked once per track into a panorama, then prefiltered
//! into the three.js PMREM cube-UV atlas used for image based lighting.
use crate::gpu::{Gpu, ENV_HEIGHT, ENV_WIDTH, HDR};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/// The track look: `[elevation, azimuth]` of the sun in degrees, clouds, haze.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub sun: [f32; 2],
    /// `sky: 'broken'` in the original.
    pub broken: bool,
    pub haze: f32,
    /// Fog haze if it differs from the sky haze.
    pub fog: Option<f32>,
    /// Linear ground color of the surrounding grass.
    pub grass: [f32; 3],
    /// March the cumulus layer of `sky.js` into the sky, and so into the
    /// image based light. Off in clear weather: on Direct3D 11 (Chrome, Edge
    /// and Firefox on Windows) the original's texture reads inside that loop
    /// return nothing, so its players see thin cirrus only and a darker
    /// ambient light. Cloudy weathers turn it on for their cloud shapes.
    pub cumulus: bool,
    /// 0 by day, below 0.5 at dusk, 1 at night: lamps come on, then the sky
    /// goes dark and the sun becomes the moon.
    pub night: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            sun: [38., 135.],
            broken: false,
            haze: 1.,
            fog: None,
            grass: [0.07, 0.13, 0.04],
            cumulus: false,
            night: 0.,
        }
    }
}

impl Look {
    pub fn sun_direction(&self) -> Vec3 {
        let (e, a) = (self.sun[0].to_radians(), self.sun[1].to_radians());
        Vec3::new(e.cos() * a.sin(), e.sin(), -e.cos() * a.cos())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Horizon {
    pub away: [f32; 3],
    pub toward: [f32; 3],
}

impl Default for Horizon {
    fn default() -> Self {
        Self {
            away: [0.5, 0.6, 0.72],
            toward: [0.9, 0.85, 0.75],
        }
    }
}

const NOISE: usize = 64;

/// 64^3 repeating noise, R: shapes, G: detail. Same generator as the original.
fn noise3() -> Vec<u8> {
    let mut seed = 12345u32;
    let mut random = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed) / 4_294_967_296.
    };
    let mut table = |n: usize| (0..n).map(|_| random() as f32).collect::<Vec<f32>>();
    let values: [(usize, Vec<f32>); 3] = [4, 8, 16].map(|p| (p, table(p * p * p)));
    let cells: [(usize, Vec<f32>); 3] = [4, 8, 16].map(|p| (p, table(p * p * p * 3)));

    let value = |(p, g): &(usize, Vec<f32>), x: f64, y: f64, z: f64| {
        let p = *p;
        let (i, j, k) = (x.floor(), y.floor(), z.floor());
        let smooth = |t: f64| t * t * (3. - 2. * t);
        let (u, v, w) = (smooth(x - i), smooth(y - j), smooth(z - k));
        let (i, j, k) = (i as usize, j as usize, k as usize);
        let (a, b) = (i % p, (i + 1) % p);
        let (c, d) = ((j % p) * p, ((j + 1) % p) * p);
        let (e, q) = ((k % p) * p * p, ((k + 1) % p) * p * p);
        let l = |m: f64, n: f64, t: f64| m + (n - m) * t;
        let at = |i: usize| f64::from(g[i]);
        l(
            l(
                l(at(a + c + e), at(b + c + e), u),
                l(at(a + d + e), at(b + d + e), u),
                v,
            ),
            l(
                l(at(a + c + q), at(b + c + q), u),
                l(at(a + d + q), at(b + d + q), u),
                v,
            ),
            w,
        )
    };
    let worley = |(p, g): &(usize, Vec<f32>), x: f64, y: f64, z: f64| {
        let p = *p as isize;
        let (i, j, k) = (x.floor(), y.floor(), z.floor());
        let mut m = 9f64;
        for c in -1..2isize {
            for b in -1..2isize {
                for a in -1..2isize {
                    let q = ((((k as isize + c + p) % p) * p + (j as isize + b + p) % p) * p
                        + (i as isize + a + p) % p) as usize
                        * 3;
                    let dx = i + a as f64 + f64::from(g[q]) - x;
                    let dy = j + b as f64 + f64::from(g[q + 1]) - y;
                    let dz = k + c as f64 + f64::from(g[q + 2]) - z;
                    m = m.min(dx * dx + dy * dy + dz * dz);
                }
            }
        }
        1. - m.sqrt().min(1.)
    };

    let mut data = Vec::with_capacity(NOISE * NOISE * NOISE * 2);
    for z in 0..NOISE {
        for y in 0..NOISE {
            for x in 0..NOISE {
                let [x, y, z] = [x, y, z].map(|v| v as f64 / NOISE as f64);
                let a = worley(&cells[0], x * 4., y * 4., z * 4.);
                let b = worley(&cells[1], x * 8., y * 8., z * 8.);
                let c = worley(&cells[2], x * 16., y * 16., z * 16.);
                let p = value(&values[0], x * 4., y * 4., z * 4.) * 0.55
                    + value(&values[1], x * 8., y * 8., z * 8.) * 0.3
                    + value(&values[2], x * 16., y * 16., z * 16.) * 0.15;
                data.push((255. * (p * 0.5 + (a * 0.62 + b * 0.38) * 0.62).clamp(0., 1.)) as u8);
                data.push((255. * (b * 0.6 + c * 0.4)) as u8);
            }
        }
    }
    data
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SkyUniform {
    sun: [f32; 4],
    params: [f32; 4],
    size: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Region {
    origin: [f32; 4],
    blur: [f32; 4],
    pole: [f32; 4],
    weights: [[f32; 4]; 5],
}

pub(crate) struct Baked {
    pub panorama: wgpu::TextureView,
    pub env: wgpu::TextureView,
    pub horizon: Horizon,
}

fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1. } else { 1. };
    let exponent = i32::from((h >> 10) & 31);
    let mantissa = f32::from(h & 1023) / 1024.;
    match exponent {
        0 => sign * mantissa * 2f32.powi(-14),
        31 => 0.,
        _ => sign * (1. + mantissa) * 2f32.powi(exponent - 15),
    }
}

fn target(gpu: &Gpu, label: &str, width: u32, height: u32) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn draw(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    groups: &[&wgpu::BindGroup],
    viewport: [u32; 4],
    scissor: [u32; 4],
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("sky bake"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    for (i, g) in groups.iter().enumerate() {
        pass.set_bind_group(i as u32, *g, &[]);
    }
    let [x, y, w, h] = viewport.map(|v| v as f32);
    pass.set_viewport(x, y, w, h, 0., 1.);
    let [x, y, w, h] = scissor;
    pass.set_scissor_rect(x, y, w, h);
    pass.draw(0..3, 0..1);
}

fn bake_panorama(gpu: &Gpu, look: &Look, size: [u32; 3]) -> (wgpu::Texture, Horizon) {
    let [width, height, steps] = size;
    let device = &gpu.device;
    let noise = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sky noise"),
        size: wgpu::Extent3d {
            width: NOISE as u32,
            height: NOISE as u32,
            depth_or_array_layers: NOISE as u32,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rg8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    gpu.queue.write_texture(
        noise.as_image_copy(),
        &noise3(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(NOISE as u32 * 2),
            rows_per_image: Some(NOISE as u32),
        },
        noise.size(),
    );
    let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let sun = look.sun_direction();
    let uniform = gpu.uniform(&SkyUniform {
        sun: [sun.x, sun.y, sun.z, crate::night::dark(look)],
        params: [
            if look.broken { 0.478 } else { 0.438 },
            look.haze,
            (look.sun[0] * 7.3 + look.sun[1] * 1.7) % 11.,
            steps as f32,
        ],
        size: [
            width as f32,
            height as f32,
            f32::from(u8::from(look.cumulus)),
            0.,
        ],
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("sky bake"),
        source: wgpu::ShaderSource::Wgsl(crate::shaders::SKY_BAKE.into()),
    });
    let pipeline = gpu.fullscreen_pipeline("sky bake", &module, None, "vs", "fs", HDR);
    let noise_view = noise.create_view(&Default::default());
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&noise_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&repeat),
            },
        ],
    });
    let panorama = target(gpu, "sky panorama", width, height);
    let view = panorama.create_view(&Default::default());
    // Tiles keep each submission short enough for the OS GPU watchdog.
    const TILES: u32 = 24;
    for i in 0..TILES {
        let (a, b) = (width * i / TILES, width * (i + 1) / TILES);
        let mut encoder = device.create_command_encoder(&Default::default());
        draw(
            &mut encoder,
            &view,
            &pipeline,
            &[&bind],
            [0, 0, width, height],
            [a, 0, b - a, height],
        );
        gpu.queue.submit([encoder.finish()]);
    }
    let horizon = read_horizon(gpu, &panorama, sun).unwrap_or_default();
    (panorama, horizon)
}

/// Average radiance just above the horizon, toward and away from the sun.
fn read_horizon(gpu: &Gpu, panorama: &wgpu::Texture, sun: Vec3) -> Option<Horizon> {
    let width = panorama.width();
    let row = (panorama.height() as f32 * 0.16) as u32;
    let bytes = (width * 8).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("horizon readback"),
        size: u64::from(bytes),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let mut source = panorama.as_image_copy();
    source.origin.y = row;
    encoder.copy_texture_to_buffer(
        source,
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    let data = slice.get_mapped_range().ok()?;
    let sun_azimuth = sun.z.atan2(sun.x);
    let mut sums = [[0f32; 3]; 2];
    let mut counts = [0u32; 2];
    for i in (0..width as usize).step_by(4) {
        let azimuth = ((i as f32 + 0.5) / width as f32 - 0.5) * std::f32::consts::TAU;
        let k = (azimuth - sun_azimuth).cos();
        let side = if k > 0.9 {
            1
        } else if k < 0.5 {
            0
        } else {
            continue;
        };
        counts[side] += 1;
        for (j, sum) in sums[side].iter_mut().enumerate() {
            let at = i * 8 + j * 2;
            *sum += half_to_f32(u16::from_le_bytes([data[at], data[at + 1]]));
        }
    }
    let default = Horizon::default();
    let average = |side: usize, fallback: [f32; 3]| {
        if counts[side] > 0 && sums[side][0] > 0. {
            sums[side].map(|v| v / counts[side] as f32)
        } else {
            fallback
        }
    };
    Some(Horizon {
        away: average(0, default.away),
        toward: average(1, default.toward),
    })
}

const LOD_MAX: u32 = 8;
const LODS: usize = 11;
const EXTRA_SIGMA: [f32; 6] = [0.125, 0.215, 0.35, 0.446, 0.526, 0.582];

fn lod_sizes() -> ([u32; LODS], [f32; LODS]) {
    let sizes: [u32; LODS] = std::array::from_fn(|i| 1 << LOD_MAX.saturating_sub(i as u32).max(4));
    let sigmas = std::array::from_fn(|i| match i {
        0 => 0.,
        1..=4 => 1. / sizes[i] as f32,
        _ => EXTRA_SIGMA[i - 5],
    });
    (sizes, sigmas)
}

fn region(lod: usize, size: u32) -> [u32; 4] {
    let column = lod.saturating_sub((LOD_MAX - 4) as usize) as u32;
    [3 * size * column, 4 * (256 - size), 3 * size, 2 * size]
}

/// `PMREMGenerator.fromScene` of the sky dome without the sun disc.
/// `globals` is bind group 0 with the panorama bound.
fn prefilter(gpu: &Gpu, globals: &wgpu::BindGroup) -> wgpu::Texture {
    let device = &gpu.device;
    let source = format!(
        "{}{}{}{}",
        crate::shaders::GLOBALS,
        crate::shaders::CUBE_UV,
        crate::shaders::DOME,
        crate::shaders::PMREM
    );
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("pmrem"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let fragment_entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let uniform_type = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let texture_type = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let sky_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[fragment_entry(0, uniform_type)],
    });
    let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            fragment_entry(0, uniform_type),
            fragment_entry(1, texture_type),
            fragment_entry(
                2,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
        ],
    });
    let make = |entry: &str, layout: &wgpu::BindGroupLayout| {
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&gpu.globals_layout), Some(layout)],
            immediate_size: 0,
        });
        gpu.fullscreen_pipeline(
            "pmrem",
            &module,
            Some(&pipeline_layout),
            "vs_region",
            entry,
            HDR,
        )
    };
    let sky_pipeline = make("fs_sky", &sky_layout);
    let blur_pipeline = make("fs_blur", &blur_layout);

    let atlas = target(gpu, "environment", ENV_WIDTH, ENV_HEIGHT);
    let pingpong = target(gpu, "environment pingpong", ENV_WIDTH, ENV_HEIGHT);
    let atlas_view = atlas.create_view(&Default::default());
    let pingpong_view = pingpong.create_view(&Default::default());
    let (sizes, sigmas) = lod_sizes();

    let base = region(0, sizes[0]);
    let origin = gpu.uniform(&Region {
        origin: [base[0] as f32, base[1] as f32, sizes[0] as f32, 0.],
        ..Zeroable::zeroed()
    });
    let sky_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &sky_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: origin.as_entire_binding(),
        }],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    draw(
        &mut encoder,
        &atlas_view,
        &sky_pipeline,
        &[globals, &sky_bind],
        base,
        base,
    );

    let phi = (1. + 5f32.sqrt()) / 2.;
    let inv = 1. / phi;
    let poles = [
        [-phi, inv, 0.],
        [phi, inv, 0.],
        [-inv, 0., phi],
        [inv, 0., phi],
        [0., phi, -inv],
        [0., phi, inv],
        [-1., 1., -1.],
        [1., 1., -1.],
        [-1., 1., 1.],
        [1., 1., 1.],
    ];
    for i in 1..LODS {
        let sigma = (sigmas[i] * sigmas[i] - sigmas[i - 1] * sigmas[i - 1]).sqrt();
        let pole: [f32; 3] = poles[(LODS - i - 1) % poles.len()];
        let out = region(i, sizes[i]);
        for latitudinal in [true, false] {
            let lod_in = if latitudinal { i - 1 } else { i };
            let pixels = sizes[lod_in] - 1;
            let radians_per_pixel = std::f32::consts::PI / (2. * pixels as f32);
            let sigma_pixels = sigma / radians_per_pixel;
            let samples = (1 + (3. * sigma_pixels) as u32).min(20);
            let mut weights = [0f32; 20];
            let mut sum = 0.;
            for (n, w) in weights.iter_mut().enumerate() {
                let x = n as f32 / sigma_pixels;
                *w = (-x * x / 2.).exp();
                if n == 0 {
                    sum += *w;
                } else if (n as u32) < samples {
                    sum += 2. * *w;
                }
            }
            let weights =
                std::array::from_fn(|r| std::array::from_fn(|c| weights[r * 4 + c] / sum));
            let uniform = gpu.uniform(&Region {
                origin: [
                    out[0] as f32,
                    out[1] as f32,
                    sizes[i] as f32,
                    (LOD_MAX - lod_in.min(LOD_MAX as usize) as u32) as f32,
                ],
                blur: [
                    radians_per_pixel,
                    samples as f32,
                    f32::from(u8::from(latitudinal)),
                    0.,
                ],
                pole: [pole[0], pole[1], pole[2], 0.],
                weights,
            });
            let (from, to) = if latitudinal {
                (&atlas_view, &pingpong_view)
            } else {
                (&pingpong_view, &atlas_view)
            };
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &blur_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(from),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&gpu.linear_clamp),
                    },
                ],
            });
            draw(
                &mut encoder,
                to,
                &blur_pipeline,
                &[globals, &bind],
                out,
                out,
            );
        }
    }
    gpu.queue.submit([encoder.finish()]);
    atlas
}

/// Bake the panorama and the prefiltered environment for a look.
pub(crate) fn bake(gpu: &Gpu, look: &Look, size: [u32; 3]) -> Baked {
    let (panorama, horizon) = bake_panorama(gpu, look, size);
    let panorama = panorama.create_view(&Default::default());
    let globals = gpu.bake_globals(look, &panorama);
    let env = prefilter(gpu, &globals).create_view(&Default::default());
    Baked {
        panorama,
        env,
        horizon,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lods_match_the_three_js_layout() {
        let (sizes, _) = lod_sizes();
        assert_eq!(sizes, [256, 128, 64, 32, 16, 16, 16, 16, 16, 16, 16]);
        assert_eq!(region(0, 256), [0, 0, 768, 512]);
        assert_eq!(region(10, 16), [288, 960, 48, 32]);
    }
}

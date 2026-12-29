//! Weather: what the frame globals and shader hooks see of it, and the ground
//! condition map. Everything here is zero or off without `Renderer::atmosphere`,
//! so clear weather renders as it always has.
use crate::gpu::{Globals, Gpu};

/// Cells across the ground map (`f1_core::weather::BINS`).
pub const MAP_WIDTH: u32 = 16;

#[derive(Clone, Debug, Default)]
pub struct Atmosphere {
    /// Snow depth and wetness off the track, 0..1.
    pub snow: f32,
    pub wet: f32,
    /// Cloud cover: dims the sun, greys the sky and fog, grades the picture.
    pub overcast: f32,
    /// Metres of sight; thickens the fog.
    pub visibility: f32,
    /// On the lens: water drops above 0, snow flecks below.
    pub lens: f32,
    /// `[x, z]` m/s.
    pub wind: [f32; 2],
    /// `[snow, wet, pack, ice]` cells, `MAP_WIDTH` to a row of the track:
    /// `weather_map` in shader hooks.
    pub map: Vec<[u8; 4]>,
}

pub(crate) struct WeatherMap {
    texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    rows: u32,
}

/// Upload the map. True when the view is new and bind groups must be rebuilt.
pub(crate) fn upload(gpu: &Gpu, a: Option<&Atmosphere>, map: &mut Option<WeatherMap>) -> bool {
    let Some(a) = a else {
        return map.take().is_some();
    };
    let rows = (a.map.len() as u32 / MAP_WIDTH).min(gpu.device.limits().max_texture_dimension_2d);
    if rows == 0 {
        return map.take().is_some();
    }
    let new = map.as_ref().is_none_or(|m| m.rows != rows);
    let size = wgpu::Extent3d {
        width: MAP_WIDTH,
        height: rows,
        depth_or_array_layers: 1,
    };
    if new {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("weather map"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        *map = Some(WeatherMap {
            view: texture.create_view(&Default::default()),
            texture,
            rows,
        });
    }
    let texture = &map.as_ref().expect("weather map").texture;
    gpu.queue.write_texture(
        texture.as_image_copy(),
        bytemuck::cast_slice(&a.map[..(rows * MAP_WIDTH) as usize]),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(MAP_WIDTH * 4),
            rows_per_image: None,
        },
        size,
    );
    new
}

/// Dim and grey the light and fog of one view.
pub(crate) fn apply(a: Option<&Atmosphere>, g: &mut Globals) {
    let Some(a) = a else {
        return;
    };
    let cover = a.overcast.clamp(0., 1.);
    let rows = (a.map.len() as u32 / MAP_WIDTH) as f32;
    g.weather = [a.snow, a.wet, cover, rows];
    g.wind = [a.wind[0], a.wind[1], a.visibility, 0.];
    let grey = |c: [f32; 4], level: f32, amount: f32| {
        let l = (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) * level;
        [0, 1, 2, 3].map(|i| {
            if i < 3 {
                c[i] + (l - c[i]) * amount
            } else {
                c[i]
            }
        })
    };
    let cold = |c: [f32; 4]| {
        [
            c[0] * (1. - 0.07 * cover),
            c[1],
            c[2] * (1. + 0.08 * cover),
            c[3],
        ]
    };
    let sun = grey(g.sun_color, 1., 0.8 * cover);
    let dim = 1. - 0.72 * cover;
    g.sun_color = [sun[0] * dim, sun[1] * dim, sun[2] * dim, sun[3]];
    let haze = 1. - 0.3 * cover;
    g.fog_color = cold(grey(g.fog_color, haze, cover));
    g.fog_sun = [
        cold(grey(g.fog_sun, haze, cover))[0],
        cold(grey(g.fog_sun, haze, cover))[1],
        cold(grey(g.fog_sun, haze, cover))[2],
        g.fog_sun[3],
    ];
    // A blizzard's air is white, not grey.
    let storm = ((a.wind[0].hypot(a.wind[1]) - 7.0) / 7.0).clamp(0., 1.) * a.snow.min(1.);
    let white = 1. + 0.35 * storm;
    for c in [&mut g.fog_color, &mut g.fog_sun] {
        for v in &mut c[..3] {
            *v *= white;
        }
    }
    // Exponential fog that hides about 95% at the sight distance.
    g.fog_color[3] = g.fog_color[3].max(3. / a.visibility.max(30.));
}

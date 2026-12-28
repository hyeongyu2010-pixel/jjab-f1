//! Cameras, frustum culling and the cascade layout of three.js `CSM`.
use glam::{DVec3, Mat4, Vec3, Vec4};

/// Positions are `f64`; the GPU only sees coordinates relative to the camera,
/// so geometry stays stable arbitrarily far from the world origin.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: DVec3,
    pub target: DVec3,
    pub up: Vec3,
    /// Vertical field of view in degrees.
    pub fov: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: DVec3::new(0., 2., 8.),
            target: DVec3::ZERO,
            up: Vec3::Y,
            fov: 60.,
            near: 0.12,
            far: 9000.,
        }
    }
}

impl Camera {
    /// Rotation only: applies to camera-relative positions.
    pub fn view(&self) -> Mat4 {
        Mat4::look_to_rh(Vec3::ZERO, self.forward(), self.up)
    }

    /// Reversed depth: the near plane maps to 1, the far plane to 0.
    pub fn projection(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(self.fov.to_radians(), aspect, self.far, self.near)
    }

    pub fn forward(&self) -> Vec3 {
        (self.target - self.position)
            .as_vec3()
            .normalize_or(Vec3::NEG_Z)
    }
}

/// Planes pointing inward, from a view-projection matrix with 0..1 depth.
#[derive(Clone, Copy)]
pub(crate) struct Frustum([Vec4; 6]);

impl Frustum {
    pub fn new(m: Mat4) -> Self {
        let [x, y, z, w] = [m.row(0), m.row(1), m.row(2), m.row(3)];
        Self([w + x, w - x, w + y, w - y, z, w - z].map(|p| {
            let len = p.truncate().length();
            if len > 0. {
                p / len
            } else {
                Vec4::W
            }
        }))
    }

    pub fn visible(&self, center: Vec3, radius: f32) -> bool {
        self.0
            .iter()
            .all(|p| p.truncate().dot(center) + p.w >= -radius)
    }
}

pub(crate) const MAX_CASCADES: usize = 4;
const LIGHT_NEAR: f32 = 1.;
const LIGHT_FAR: f32 = 900.;
const LIGHT_MARGIN: f32 = 260.;

/// `customSplitsCallback` in `gfx.js`.
pub(crate) fn splits(cascades: u32) -> &'static [f32] {
    match cascades {
        1 => &[1.],
        2 => &[0.2, 1.],
        3 => &[0.09, 0.32, 1.],
        _ => &[0.045, 0.15, 0.42, 1.],
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Cascade {
    pub matrix: Mat4,
    /// Start and end as fractions of `shadow_far - near`.
    pub breaks: [f32; 2],
    pub normal_bias: f32,
}

/// `CSM.updateFrustums` followed by `CSM.update`.
pub(crate) fn cascades(
    camera: &Camera,
    aspect: f32,
    sun: Vec3,
    count: u32,
    shadow_far: f32,
    map_size: u32,
) -> Vec<Cascade> {
    let max_far = camera.far.min(shadow_far);
    let tan = (camera.fov.to_radians() * 0.5).tan();
    // View-space frustum corners at depth d, in three.js winding order.
    let corners = |d: f32| {
        let (x, y) = (tan * aspect * d, tan * d);
        [
            Vec3::new(x, y, -d),
            Vec3::new(x, -y, -d),
            Vec3::new(-x, -y, -d),
            Vec3::new(-x, y, -d),
        ]
    };
    let near = corners(camera.near);
    let far = corners(max_far);
    let dir = -sun.normalize();
    // Light space: looking along `dir`, as Matrix4.lookAt(0, dir, up).
    let z = -dir;
    let x = Vec3::Y.cross(z).normalize_or(Vec3::X);
    let y = z.cross(x);
    let light_to_world = Mat4::from_cols(x.extend(0.), y.extend(0.), z.extend(0.), Vec4::W);
    let world_to_light = light_to_world.transpose();
    let camera_to_light = world_to_light * camera.view().inverse();
    // The camera in light space, kept in f64 so snapping stays exact far away.
    let origin = world_to_light.as_dmat4().transform_point3(camera.position);

    let breaks = splits(count);
    let mut out = Vec::with_capacity(breaks.len());
    for (i, &end) in breaks.iter().enumerate() {
        let start = if i == 0 { 0. } else { breaks[i - 1] };
        let cn: [Vec3; 4] = std::array::from_fn(|j| {
            if i == 0 {
                near[j]
            } else {
                near[j].lerp(far[j], start)
            }
        });
        let cf: [Vec3; 4] = std::array::from_fn(|j| {
            if i + 1 == breaks.len() {
                far[j]
            } else {
                near[j].lerp(far[j], end)
            }
        });
        // Square side from the longest diagonal, widened for cascade fading.
        let mut size = cf[0].distance(cf[2]).max(cf[0].distance(cn[2]));
        let range = camera.far.max(max_far) - camera.near;
        let depth = cf[0].z / range;
        size += 0.25 * depth * depth * range;

        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for p in cn.iter().chain(&cf) {
            let p = camera_to_light.transform_point3(*p);
            min = min.min(p);
            max = max.max(p);
        }
        let texel = f64::from(size / map_size as f32);
        let mut center = (min + max) * 0.5;
        center.z = max.z + LIGHT_MARGIN;
        let snap = |rel: f32, origin: f64| {
            ((((origin + f64::from(rel)) / texel).floor()) * texel - origin) as f32
        };
        center.x = snap(center.x, origin.x);
        center.y = snap(center.y, origin.y);
        let eye = light_to_world.transform_point3(center);
        let view = Mat4::look_to_rh(eye, dir, Vec3::Y);
        let h = size * 0.5;
        let projection = Mat4::orthographic_rh(-h, h, -h, h, LIGHT_NEAR, LIGHT_FAR);
        out.push(Cascade {
            matrix: projection * view,
            breaks: [start, end],
            normal_bias: 0.03 + 0.035 * i as f32,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frustum_keeps_what_the_camera_sees() {
        let camera = Camera::default();
        let f = Frustum::new(camera.projection(16. / 9.) * camera.view());
        let rel = |p: DVec3| (p - camera.position).as_vec3();
        assert!(f.visible(rel(DVec3::ZERO), 1.));
        assert!(!f.visible(rel(DVec3::new(0., 2., 20.)), 1.));
        assert!(!f.visible(rel(DVec3::new(100., 0., 0.)), 1.));
    }

    #[test]
    fn cascades_cover_the_split_frustum() {
        let camera = Camera::default();
        let sun = Vec3::new(0.3, 0.8, 0.2).normalize();
        let list = cascades(&camera, 16. / 9., sun, 3, 260., 2048);
        assert_eq!(list.len(), 3);
        for c in &list {
            // A point on the view axis in the middle of the slice is inside its map.
            let d = (c.breaks[0] + c.breaks[1]) * 0.5 * 260.;
            let p = camera.forward() * d;
            let clip = c.matrix * p.extend(1.);
            assert!(clip.x.abs() <= 1. && clip.y.abs() <= 1.);
            assert!((0. ..=1.).contains(&clip.z), "{clip:?}");
        }
    }
}

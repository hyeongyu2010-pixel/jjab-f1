//! 해온시 (`f1_core::city`)의 장면. 타일마다 메시 하나로 묶는다.
//!
//! 시가지 서킷은 도시 위에 도로 리본, 방호벽, 피트, 관중석을 얹는다.

mod bank;
mod facade;
mod ground;
mod landmarks;
mod plots;
mod props;
mod shopfront;
mod signs;
mod sky;
mod street;
mod strips;
mod tower;
mod venues;

use std::collections::BTreeMap;
use std::sync::Arc;

use f1_core::city::{unwarp, City};
use f1_core::terrain::Terrain;
use f1_core::track::Track;

use crate::builder::{f3, Builder};
use crate::types::*;

/// 타일 크기 (m).
const TILE: f64 = 256.0;

/// 타일별로 나눠 모으는 메시.
#[derive(Default)]
pub(crate) struct Layer {
    tiles: BTreeMap<(i32, i32), Mesh>,
    /// 타일이 보통의 몇 배로 큰지에서 1을 뺀 값.
    wide: u8,
}

impl Layer {
    fn wide(times: u8) -> Layer {
        Layer {
            wide: times - 1,
            ..Layer::default()
        }
    }

    fn at(&mut self, x: f64, z: f64) -> &mut Mesh {
        let size = TILE * f64::from(self.wide + 1);
        let key = |v: f64| (v / size).floor() as i32;
        self.tiles.entry((key(z), key(x))).or_default()
    }

    fn flush(
        self,
        b: &mut Builder,
        label: &'static str,
        material: MaterialId,
        shadow: (bool, bool),
    ) {
        for mesh in self.tiles.into_values() {
            b.add_mesh(label, mesh, material, glam::DMat4::IDENTITY, shadow);
        }
    }

    /// 이 거리 안에서만 보이는 작은 것들.
    fn flush_near(
        self,
        b: &mut Builder,
        label: &'static str,
        material: MaterialId,
        shadow: (bool, bool),
        distance: f32,
    ) {
        let from = b.chunks.len();
        self.flush(b, label, material, shadow);
        for c in &mut b.chunks[from..] {
            c.anim = Anim::Near(distance);
        }
    }
}

/// 꼭짓점 하나.
#[derive(Clone, Copy)]
struct P {
    p: [f64; 3],
    n: [f64; 3],
    uv: [f64; 2],
    c: [f32; 3],
    x: Extra,
}

impl Default for P {
    fn default() -> Self {
        P {
            p: [0.0; 3],
            n: [0.0, 1.0, 0.0],
            uv: [0.0; 2],
            c: [1.0; 3],
            x: Extra::default(),
        }
    }
}

impl Mesh {
    fn point(&mut self, v: P) -> u32 {
        self.vertices.push(Vertex {
            position: f3(v.p),
            normal: f3(v.n),
            uv: v.uv.map(|v| v as f32),
            color: [v.c[0], v.c[1], v.c[2], 1.0],
        });
        self.extra.push(v.x);
        self.vertices.len() as u32 - 1
    }

    /// 앞에서 보아 반시계 방향인 사각형.
    fn quad(&mut self, v: [P; 4]) {
        let [a, b, c, d] = v.map(|v| self.point(v));
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// 법선을 면에서 구하는 사각형.
    fn face(&mut self, p: [[f64; 3]; 4], c: [f32; 3]) {
        let e = |i: usize| -> [f64; 3] { std::array::from_fn(|k| p[i][k] - p[0][k]) };
        let (a, b) = (e(1), e(2));
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let l = f1_core::jsmath::hypot3(n[0], n[1], n[2]).max(1e-9);
        let n = n.map(|v| v / l);
        self.quad(p.map(|p| P {
            p,
            n,
            c,
            ..P::default()
        }));
    }
}

/// [`Shader::Glow`]의 값: 밤에 빛이 몇 배 더해지고, 바탕색이 얼마나 빛나는지.
fn glow(times: f32, colour: f32) -> [[f32; 4]; 8] {
    let mut user = [[0.0; 4]; 8];
    user[0] = [times, colour, 0.0, 0.0];
    user
}

/// 도시를 그리는 데 필요한 것.
pub(crate) struct Site<'a> {
    city: &'a City,
    /// 시가지 서킷이면 그 트랙과 지형.
    race: Option<(&'a Track, &'a Terrain)>,
}

impl Site<'_> {
    /// 서킷 리본이 덮도록 도로면을 낮춘 만큼.
    fn drop(&self) -> f64 {
        if self.race.is_some() {
            0.05
        } else {
            0.0
        }
    }

    /// 서킷의 방호벽 안쪽으로 들어온 거리. 멀면 음수.
    fn inside_track(&self, x: f64, z: f64) -> f64 {
        let Some((t, _)) = self.race else {
            return -1e3;
        };
        let i = t.nearest_index(x, z);
        let (dx, dz) = (x - f64::from(t.px[i]), z - f64::from(t.pz[i]));
        let d = dx * f64::from(t.tz[i]) - dz * f64::from(t.tx[i]);
        let along = dx * f64::from(t.tx[i]) + dz * f64::from(t.tz[i]);
        let edge = f64::from(if d > 0.0 { t.bl[i] } else { t.br[i] });
        edge - d.abs() - (along.abs() - t.ds).max(0.0)
    }

    /// 소품을 놓아도 되는 자리인지.
    fn free(&self, x: f64, z: f64, pad: f64) -> bool {
        let built = self.city.venues.iter().any(|v| {
            let q = v.local(x, z);
            q[0].abs() < v.half[0] + pad + 1.0
                && q[1] > -v.half[1] - pad
                && q[1] < v.half[1] + 9.0 + pad
        });
        if built {
            return false;
        }
        let Some((t, g)) = self.race else {
            return true;
        };
        if self.inside_track(x, z) > -pad || g.near_stand(t, x, z) {
            return false;
        }
        let pit = &g.pit_b;
        let i = t.nearest_index(x, z);
        let s = t.s_signed(i);
        let d = (x - f64::from(t.px[i])) * f64::from(t.tz[i])
            - (z - f64::from(t.pz[i])) * f64::from(t.tx[i]);
        !(s > pit.s0 - 12.0 && s < pit.s1 + 12.0 && d * pit.side > 0.0 && d.abs() < 46.0)
    }

    fn street_y(&self, x: f64, z: f64) -> [f64; 3] {
        f1_core::city::land(x, z, unwarp(x, z)[1])
    }
}

/// 도시 전체. `race`면 서킷과 겹치는 소품을 뺀다.
fn town(b: &mut Builder, city: &City, race: Option<(&Track, &Terrain)>) {
    let site = Site { city, race };
    ground::ground(b, &site);
    strips::strips(b, &site);
    facade::buildings(b, &site);
    signs::signs(b, &site);
    props::props(b, &site);
    street::street(b, &site);
    landmarks::landmarks(b, &site);
    plots::plots(b, &site);
    venues::venues(b, &site);
    tower::tower(b, &site);
    sky::surroundings(b, &site);
}

/// 자유 주행의 도시.
pub(crate) fn roam(b: &mut Builder, city: &Arc<City>) {
    town(b, city, None);
}

/// 시가지 서킷의 장면에서 땅, 나무, 원경을 대신한다.
pub(crate) fn race(b: &mut Builder, city: &Arc<City>) {
    let (t, g) = (b.t, b.g);
    town(b, city, Some((t, g)));
}

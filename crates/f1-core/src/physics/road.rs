//! 차와 보행자가 지면, 노면, 벽을 묻는 질의. 로프와 견인차도 함께 쓴다.
//!
//! `track.js`의 `Track` 중 여기서 쓰는 부분만 trait로 둔다. 지금의 구현은 [`Track`]
//! 하나다. 보행자가 더 묻는 지형 질의는 [`crate::ped::PedGround`]에 있다.

use crate::city::City;
use crate::track::Track;
pub use crate::track::{Loc, Pit};

/// 트랙 질의. 인덱스로 읽는 값은 원본에서 `Float32Array`다.
///
/// 모두 정적 디스패치한다. `locate`의 `y`는 고가도로나 지하차도처럼 높이가 겹친
/// 길을 고를 때 쓰라고 있는 값이다. 지금의 서킷은 `y`를 보지 않는다.
#[allow(clippy::len_without_is_empty)]
pub trait TrackQuery {
    fn n(&self) -> usize;
    fn len(&self) -> f64;
    fn ds(&self) -> f64;
    /// `meta.dirt || 0`
    fn dirt(&self) -> f64;
    fn s(&self, i: usize) -> f64;
    fn wl(&self, i: usize) -> f64;
    fn wr(&self, i: usize) -> f64;
    fn line(&self, i: usize) -> f64;
    fn bl(&self, i: usize) -> f64;
    fn br(&self, i: usize) -> f64;
    fn pit(&self) -> Pit;
    /// `locate(x, z, hint, o)`: `i, f, d, ax, az`만 바꾼다. `y`는 묻는 점의 높이.
    fn locate(&self, x: f64, z: f64, y: f64, hint: usize, o: &mut Loc);
    /// `surface(o)`: `h, surf, e, sl, sd, nx, ny, nz`를 채운다.
    fn surface(&self, o: &mut Loc);
    /// `at(fi, d, o)`
    fn at(&self, fi: f64, d: f64) -> Loc;
    fn nearest_index(&self, x: f64, z: f64) -> usize;
    /// 도시 자유 주행이면 그 도시. 방호벽 대신 도시의 벽에 부딪힌다.
    fn open_city(&self) -> Option<&City> {
        None
    }

    /// `idx(i)`
    fn idx(&self, i: i64) -> usize {
        i.rem_euclid(self.n() as i64) as usize
    }

    /// `lerp(bl|br, i, f)`
    fn lerp_barrier(&self, left: bool, i: usize, f: f64) -> f64 {
        let j = if i + 1 == self.n() { 0 } else { i + 1 };
        let get = |k| if left { self.bl(k) } else { self.br(k) };
        get(i) + (get(j) - get(i)) * f
    }
}

impl TrackQuery for Track {
    fn n(&self) -> usize {
        self.n
    }
    fn len(&self) -> f64 {
        self.len
    }
    fn ds(&self) -> f64 {
        self.ds
    }
    fn dirt(&self) -> f64 {
        self.dirt
    }
    fn s(&self, i: usize) -> f64 {
        f64::from(self.s[i])
    }
    fn wl(&self, i: usize) -> f64 {
        f64::from(self.wl[i])
    }
    fn wr(&self, i: usize) -> f64 {
        f64::from(self.wr[i])
    }
    fn line(&self, i: usize) -> f64 {
        f64::from(self.line[i])
    }
    fn bl(&self, i: usize) -> f64 {
        f64::from(self.bl[i])
    }
    fn br(&self, i: usize) -> f64 {
        f64::from(self.br[i])
    }
    fn pit(&self) -> Pit {
        self.pit
    }
    #[inline]
    fn locate(&self, x: f64, z: f64, y: f64, hint: usize, o: &mut Loc) {
        Track::locate(self, x, z, hint, o);
        if self.roam {
            (o.x, o.y, o.z) = (x, y, z);
        }
    }
    #[inline]
    fn surface(&self, o: &mut Loc) {
        match self.open_city() {
            Some(c) => {
                c.fill(o.x, o.z, o.y, o);
            }
            None => Track::surface(self, o),
        }
    }
    fn at(&self, fi: f64, d: f64) -> Loc {
        let mut o = Track::at(self, fi, d);
        if let Some(c) = self.open_city() {
            o.y = c.fill(o.x, o.z, o.y, &mut o).h;
        }
        o
    }
    fn nearest_index(&self, x: f64, z: f64) -> usize {
        Track::nearest_index(self, x, z)
    }
    #[inline]
    fn open_city(&self) -> Option<&City> {
        self.city.as_deref().filter(|_| self.roam)
    }
}

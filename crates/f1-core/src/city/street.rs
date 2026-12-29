//! 시가지 서킷: 도시 도로 위의 닫힌 [`Track`].

use std::sync::{Arc, OnceLock};

use super::{city, plan, unwarp, warp, City, Spot};
use crate::circuits::{BankZone, Circuit, Look, Sky, Trap, Trees};
use crate::jsmath::smooth;
use crate::rawgen::{build_raw, RawOpts};
use crate::terrain::{PitBuilding, Stand, Terrain};
use crate::track::{gauss, surf, Track};
use crate::track_data::RawTrack;

pub const ID: &str = "haeon";
/// 자유 주행. 같은 서킷이 도시 안에 열려 있다.
pub const ROAM: &str = "haeon_city";

const LOOK: Look = Look {
    sun: [47.0, 232.0],
    sky: Sky::Clear,
    grass: [0.11, 0.165, 0.06],
    trees: Trees::Broad,
    dens: 0.4,
    hills: 0.0,
    haze: 0.85,
    fog: None,
    rocks: [0.5, 0.47, 0.43],
    mark: None,
    dirt_c: None,
    dust: None,
};

const CIRCUIT: Circuit = Circuit {
    id: ID,
    off_road: false,
    name: "해온 시가지",
    en: "Haeon Marina Street Circuit",
    where_: "가상 해안 도시 해온",
    turns: 15,
    base: 2.2,
    wide: 3.0,
    trap: Trap::Asphalt,
    pit: 1.0,
    dirt: 0.0,
    wall: None,
    names: &[
        ("1", "등대"),
        ("2", "어시장"),
        ("4", "시청 지하차도"),
        ("5", "중앙대로"),
        ("7", "빌딩숲 시케인"),
        ("10", "고가 입구"),
        ("12", "하늘길"),
        ("13", "바다굽이"),
        ("15", "해안로"),
    ],
    bank: &[BankZone {
        a: -10.0,
        b: 1e6,
        r: 1.0,
        v: 0.0,
    }],
    look: LOOK,
};

static RACE: Circuit = CIRCUIT;
static CITY: Circuit = Circuit {
    id: ROAM,
    name: "해온시 자유 주행",
    en: "Haeon City",
    where_: "도심, 항구, 해안 고가도로",
    names: &[],
    ..CIRCUIT
};

pub fn circuit(id: &str) -> Option<&'static Circuit> {
    match id {
        ID => Some(&RACE),
        ROAM => Some(&CITY),
        _ => None,
    }
}

/// 자유 주행의 데이터. 시가지 서킷의 길을 그대로 쓴다.
pub fn roam_raw() -> RawTrack {
    RawTrack {
        id: ROAM.into(),
        ..raw()
    }
}

/// 도시 도로를 따라 높이를 이어 가며 읽은 중심선.
fn centreline(c: &City) -> Vec<[f64; 4]> {
    let path = plan::round_path(&plan::STREET, true, 4.0);
    let w = warp(path[0][0], path[0][1]);
    let mut y = c.street_level(w[0], w[1]).h;
    path.iter()
        .map(|p| {
            let [x, z] = warp(p[0], p[1]);
            y = c.ground(x, z, y).h;
            [x, -z, y, p[2]]
        })
        .collect()
}

pub fn raw() -> RawTrack {
    static RAW: OnceLock<RawTrack> = OnceLock::new();
    RAW.get_or_init(|| {
        let p = centreline(&city());
        build_raw(
            &p,
            RawOpts {
                id: ID,
                w: 7.0,
                sm: 2,
                sz: 6,
                corner: Some(1.0 / 210.0),
                start: Some([p[0][0], p[0][1]]),
            },
        )
    })
    .clone()
}

/// 차도 끝까지의 거리. 층 도로 위에서는 그 폭이다.
fn reach(c: &City, t: &Track, i: usize, sg: f64, max: f64) -> f64 {
    let y = f64::from(t.py[i]);
    let at = |d: f64| {
        (
            f64::from(t.px[i]) + f64::from(t.tz[i]) * d * sg,
            f64::from(t.pz[i]) - f64::from(t.tx[i]) * d * sg,
        )
    };
    let (x, z) = at(0.0);
    let on_strip = matches!(c.ground(x, z, y).spot, Spot::Strip(_));
    let mut d = 0.0;
    while d < max {
        let (x, z) = at(d + 0.1);
        let g = c.ground(x, z, y);
        let ok = match g.spot {
            Spot::Strip(_) => true,
            // 층 도로에서 땅으로 이어지는 곳은 높이가 같아야 한다
            Spot::Road => !on_strip || (g.h - y).abs() < 0.5,
            _ => false,
        };
        if !ok {
            break;
        }
        d += 0.1;
    }
    d
}

/// `Track::new` 뒤에 방호벽, 횡경사를 도시에 맞춘다.
pub(crate) fn fit(t: &mut Track) {
    let c = if t.id == ROAM { super::open() } else { city() };
    let n = t.n;
    // 땅 위에서는 땅의 기울기, 층 도로에서는 평평
    let bank: Vec<f64> = (0..n)
        .map(|i| {
            let (x, z) = (f64::from(t.px[i]), f64::from(t.pz[i]));
            let g = c.ground(x, z, f64::from(t.py[i]));
            match g.spot {
                Spot::Strip(_) => 0.0,
                _ => g.dx * f64::from(t.tz[i]) - g.dz * f64::from(t.tx[i]),
            }
        })
        .collect();
    t.bank = gauss(&bank, 4.0).iter().map(|&v| v as f32).collect();
    for sg in [1.0, -1.0] {
        let w = if sg > 0.0 { &t.wl } else { &t.wr };
        let raw: Vec<f64> = (0..n)
            .map(|i| {
                let w = f64::from(w[i]);
                let s0 = t.s_signed(i);
                let pit = if sg == t.pit.side {
                    smooth(t.pit.a - 70.0, t.pit.a - 25.0, s0)
                        * (1.0 - smooth(t.pit.b + 25.0, t.pit.b + 70.0, s0))
                } else {
                    0.0
                };
                let edge = reach(&c, t, i, sg, 14.0) - 0.35;
                let street = edge.min(w + 2.6).max(w + 0.5);
                street + (w + t.pit.off1 - street) * pit
            })
            .collect();
        let low: Vec<f64> = (0..n)
            .map(|i| (0..7).fold(f64::MAX, |m, k| m.min(raw[(i + n + k - 3) % n])))
            .collect();
        let b: Vec<f32> = gauss(&low, 1.6).iter().map(|&v| v as f32).collect();
        let run = vec![surf::RUNOFF; n];
        if sg > 0.0 {
            (t.bl, t.tl) = (b, run);
        } else {
            (t.br, t.tr) = (b, run);
        }
    }
    // 도시가 높이 겹침을 직접 그린다
    t.cross.clear();
    t.city = Some(c);
    if t.id == ROAM {
        // 방호벽 대신 도시의 벽을 쓴다
        t.roam = true;
        t.bl = vec![1e4; n];
        t.br = vec![1e4; n];
    }
}

/// 관중석: `[u, v]` 근처에서 시작해 `len` m, `side`는 +1 왼쪽.
const STANDS: [(f64, f64, f64, f64, f64, f64, bool); 7] = [
    (120.0, 360.0, 76.0, -1.0, 17.0, 10.5, true),
    (38.0, 360.0, 76.0, -1.0, 17.0, 10.5, true),
    (-110.0, 360.0, 76.0, -1.0, 17.0, 10.5, true),
    (-192.0, 360.0, 76.0, -1.0, 17.0, 10.5, true),
    (-620.0, 360.0, 30.0, 1.0, 13.0, 8.0, false),
    (-480.0, 212.0, 46.0, -1.0, 11.0, 6.4, true),
    (-330.0, 360.0, 60.0, -1.0, 15.0, 8.6, true),
];

/// 도시 땅으로 만든 [`Terrain`].
pub fn terrain(t: &Track) -> Terrain {
    let c = if t.roam { super::open() } else { city() };
    let near = |u: f64, v: f64| {
        let w = warp(u, v);
        t.nearest_index(w[0], w[1])
    };
    let stands = STANDS
        .iter()
        .map(|&(u, v, len, sg, dep, hh, roof)| Stand {
            i0: near(u, v),
            m: (len / t.ds).round() as usize,
            sg,
            dep,
            hh,
            roof,
            off: 1.2,
        })
        .collect();
    let pit = PitBuilding {
        s0: t.pit.a + 25.0,
        s1: t.pit.b - 15.0,
        off: 0.4,
        dep: 15.0,
        h: 9.5,
        side: t.pit.side,
    };
    let (stands, pit, margin) = if t.roam {
        (
            Vec::new(),
            PitBuilding {
                s0: 1e9,
                s1: 1e9,
                ..pit
            },
            1300.0,
        )
    } else {
        (stands, pit, 420.0)
    };
    Terrain::street(t, stands, pit, margin, |x, z| {
        let [_, v] = unwarp(x, z);
        super::land(x, z, v)[0]
    })
    .with_city(c)
}

/// 시뮬레이션에 필요한 것을 한 번에.
pub fn build(id: &str) -> Option<(Arc<Track>, Arc<Terrain>)> {
    let raw = if id == ROAM { roam_raw() } else { raw() };
    let t = Arc::new(Track::new(&raw, circuit(id)?));
    let g = Arc::new(terrain(&t));
    Some((t, g))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_city() {
        let (t, _) = build(ID).expect("street");
        assert!((4000.0..6000.0).contains(&t.len), "{}", t.len);
        let c = city();
        let mut spots = [0; 3];
        for i in 0..t.n {
            let (x, z, y) = (f64::from(t.px[i]), f64::from(t.pz[i]), f64::from(t.py[i]));
            let g = c.ground(x, z, y);
            assert!((g.h - y).abs() < 0.3, "{i}: {} {y} {:?}", g.h, g.spot);
            match g.spot {
                Spot::Road => spots[0] += 1,
                Spot::Strip(k) => spots[k + 1] += 1,
                s => panic!("{i} {s:?}"),
            }
            for (sg, b) in [(1.0, &t.bl), (-1.0, &t.br)] {
                let w = f64::from(if sg > 0.0 { t.wl[i] } else { t.wr[i] });
                assert!(f64::from(b[i]) >= w + 0.3, "{i} {sg} {} {w}", b[i]);
            }
        }
        println!("len {} spots {spots:?} corners {}", t.len, t.corners.len());
        for q in &t.corners {
            let p = unwarp(f64::from(t.px[q.i]), f64::from(t.pz[q.i]));
            println!("{} s {:.0} uv {:.0} {:.0}", q.num, t.s[q.i], p[0], p[1]);
        }
        assert!(spots.iter().all(|&k| k > 100));
    }
}

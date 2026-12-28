//! `Scenery.strip`: a cross-section swept along the track.

use f1_core::jsmath::{self, hypot};
use f1_gen::geom::Geo;

use crate::builder::Builder;
use crate::canvas::NB;
use crate::types::MaterialId;

/// Texture row `j` of the ad sheet.
pub fn row_v(j: usize, v: f64) -> f64 {
    1.0 - (j as f64 + 1.0 - v) / NB as f64
}

/// `rowV` replaces the profile length as `v` for advertising strips.
#[derive(Clone, Copy)]
pub struct Sweep<'a> {
    /// Samples between cross-sections.
    pub step: usize,
    /// `u` per metre.
    pub us: f64,
    /// Ad row; mirrors `u` on the right-hand side.
    pub row: Option<usize>,
    pub flat: bool,
    /// Lateral offset of the profile origin; the barrier line if `None`.
    pub off: Option<&'a dyn Fn(usize) -> f64>,
}

impl Default for Sweep<'_> {
    fn default() -> Self {
        Self {
            step: 1,
            us: 0.1,
            row: None,
            flat: false,
            off: None,
        }
    }
}

pub fn sweep(b: &Builder, i0: usize, m: usize, sg: f64, prof: &[[f64; 2]], o: Sweep<'_>) -> Geo {
    let t = b.t;
    let n = t.n;
    let pn = prof.len();
    let mut len = vec![0.0; pn];
    for k in 1..pn {
        len[k] = len[k - 1] + hypot(prof[k][0] - prof[k - 1][0], prof[k][1] - prof[k - 1][1]);
    }
    let (mut pos, mut uv, mut index) = (Vec::new(), Vec::new(), Vec::new());
    let (mut q, mut r) = (0usize, 0usize);
    loop {
        let i = (i0 + q) % n;
        let edge = f64::from(if sg > 0.0 { t.bl[i] } else { t.br[i] });
        let off = o.off.map_or(edge, |f| f(i));
        let hb = t.at(i as f64, sg * jsmath::min(off, edge)).y;
        let s = f64::from(t.s[i0]) + q as f64 * t.ds;
        let (px, pz) = (f64::from(t.px[i]), f64::from(t.pz[i]));
        let (tx, tz) = (f64::from(t.tx[i]), f64::from(t.tz[i]));
        for k in 0..pn {
            let d = sg * (off + prof[k][0]);
            pos.extend([
                (px + tz * d) as f32,
                (hb + prof[k][1]) as f32,
                (pz - tx * d) as f32,
            ]);
            let mirror = if o.row.is_some() && sg < 0.0 {
                -1.0
            } else {
                1.0
            };
            let v = o
                .row
                .map_or(len[k], |row| row_v(row, k as f64 / (pn - 1) as f64));
            uv.extend([(s * o.us * mirror) as f32, v as f32]);
            if r > 0 && k > 0 {
                let a = ((r - 1) * pn + k - 1) as u32;
                let c = (r * pn + k - 1) as u32;
                if sg > 0.0 {
                    index.extend([a, a + 1, c, a + 1, c + 1, c]);
                } else {
                    index.extend([a, c, a + 1, a + 1, c, c + 1]);
                }
            }
        }
        r += 1;
        if q >= m {
            break;
        }
        q = m.min(q + o.step);
    }
    let mut g = Geo::from_positions(pos);
    g.set("uv", 2, uv);
    g.index = Some(index);
    if o.flat {
        g = g.to_non_indexed();
    }
    g.compute_vertex_normals();
    g
}

impl Builder<'_> {
    /// `strip` added to the scene; shadows are always received.
    #[allow(clippy::too_many_arguments)]
    pub fn strip(
        &mut self,
        label: &'static str,
        (i0, m, sg): (usize, usize, f64),
        prof: &[[f64; 2]],
        material: MaterialId,
        cast: bool,
        o: Sweep<'_>,
    ) {
        let g = sweep(self, i0, m, sg, prof, o);
        self.add(label, &g, material, (cast, true));
    }
}

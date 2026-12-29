//! 고른 칸으로 나눈 공간 색인.

/// 칸마다 항목 번호를 모아 둔 표.
#[derive(Debug, Clone, Default)]
pub struct Grid {
    x0: f64,
    z0: f64,
    cell: f64,
    w: usize,
    h: usize,
    start: Vec<u32>,
    items: Vec<u32>,
}

/// `[x0, z0, x1, z1]`
pub type Rect = [f64; 4];

impl Grid {
    /// 항목 `i`가 차지하는 사각형 목록에서 만든다.
    pub fn new(cell: f64, boxes: &[Rect]) -> Grid {
        if boxes.is_empty() {
            return Grid::default();
        }
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for r in boxes {
            b = [
                b[0].min(r[0]),
                b[1].min(r[1]),
                b[2].max(r[2]),
                b[3].max(r[3]),
            ];
        }
        let w = ((b[2] - b[0]) / cell) as usize + 1;
        let h = ((b[3] - b[1]) / cell) as usize + 1;
        let mut g = Grid {
            x0: b[0],
            z0: b[1],
            cell,
            w,
            h,
            start: vec![0; w * h + 1],
            items: Vec::new(),
        };
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); w * h];
        for (i, r) in boxes.iter().enumerate() {
            let [a0, b0, a1, b1] = [
                (r[0] - g.x0) / cell,
                (r[1] - g.z0) / cell,
                (r[2] - g.x0) / cell,
                (r[3] - g.z0) / cell,
            ]
            .map(|v| v as usize);
            for z in b0..=b1.min(h - 1) {
                for x in a0..=a1.min(w - 1) {
                    lists[z * w + x].push(i as u32);
                }
            }
        }
        for (k, l) in lists.iter().enumerate() {
            g.items.extend(l);
            g.start[k + 1] = g.items.len() as u32;
        }
        g
    }

    /// 점이 든 칸의 항목.
    #[inline]
    pub fn at(&self, x: f64, z: f64) -> &[u32] {
        let (a, b) = ((x - self.x0) / self.cell, (z - self.z0) / self.cell);
        if !(a >= 0.0 && b >= 0.0) || a as usize >= self.w || b as usize >= self.h {
            return &[];
        }
        let k = b as usize * self.w + a as usize;
        &self.items[self.start[k] as usize..self.start[k + 1] as usize]
    }
}

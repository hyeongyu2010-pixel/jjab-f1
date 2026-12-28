//! 월드가 `Math.random` 대신 쓰는 시드 난수 (mulberry32).
//!
//! 원본 기준값 생성기와 같은 수열이라, 같은 시드면 같은 경기를 재현한다.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rng {
    state: u32,
    /// 지금까지 뽑은 횟수.
    pub calls: u64,
}

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng {
            state: seed,
            calls: 0,
        }
    }

    /// `[0, 1)`
    pub fn next_f64(&mut self) -> f64 {
        self.calls += 1;
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

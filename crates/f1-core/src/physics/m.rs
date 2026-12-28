//! 원본 JS와 같은 숫자 연산. [`crate::jsmath`]에 차량 코드가 쓰는 몇 가지를 더한다.

pub(crate) use crate::jsmath::{
    asin, atan, atan2, clamp, cos, exp, hypot as hypot2, hypot3, max, min, or, pow, sign, sin,
    smooth, tan,
};

#[inline]
pub(crate) fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

#[inline]
pub(crate) fn abs(x: f64) -> f64 {
    x.abs()
}

/// JS의 참/거짓 (숫자): 0과 NaN이 아니면 참.
#[inline]
pub(crate) fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

/// `Math.max(a, b, ...)`
#[inline]
pub(crate) fn max_of<const N: usize>(v: [f64; N]) -> f64 {
    v.into_iter().fold(f64::NEG_INFINITY, max)
}

/// `Math.hypot(a, b, c, d)`
#[inline]
pub(crate) fn hypot4(a: f64, b: f64, c: f64, d: f64) -> f64 {
    crate::jsmath::hypot_n(&[a, b, c, d])
}

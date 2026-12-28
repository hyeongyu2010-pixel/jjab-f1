//! 원본 JS와 같은 숫자 결과를 내기 위한 도우미.
//!
//! 초월 함수는 Node 24 (V8 13.6, x64)와 비트 단위로 맞췄다. `sin`, `cos`, `log`,
//! `tanh`는 V8과 같은 fdlibm 원본([`fdlibm`]), `tan`, `atan`, `atan2`, `asin`,
//! `acos`, `exp`는 `libm` 크레이트다. `pow`만 V8 구현과 같은 것이 없어 올바르게
//! 반올림하는 `pxfm`을 쓴다 (약 0.04% 입력에서 1 ulp 차이). `std`의 함수는 플랫폼
//! CRT를 호출하므로 시뮬레이션 코드에서는 쓰지 않는다. `sqrt`, `abs`, `floor`,
//! `ceil`, `%`는 `std`와 JS가 같다.

mod fdlibm;

/// `Math.sin`.
#[inline]
pub fn sin(x: f64) -> f64 {
    fdlibm::sin(x)
}
/// `Math.cos`.
#[inline]
pub fn cos(x: f64) -> f64 {
    fdlibm::cos(x)
}
/// `Math.tan`.
#[inline]
pub fn tan(x: f64) -> f64 {
    libm::tan(x)
}
/// `Math.asin`.
#[inline]
pub fn asin(x: f64) -> f64 {
    libm::asin(x)
}
/// `Math.acos`.
#[inline]
pub fn acos(x: f64) -> f64 {
    libm::acos(x)
}
/// `Math.atan`.
#[inline]
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}
/// `Math.atan2`.
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
/// `Math.exp`.
#[inline]
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}
/// `Math.log`.
#[inline]
pub fn log(x: f64) -> f64 {
    fdlibm::log(x)
}
/// `Math.tanh`.
#[inline]
pub fn tanh(x: f64) -> f64 {
    fdlibm::tanh(x)
}

/// `Math.pow`와 `**`. C의 `pow`와 달리 지수가 NaN이거나, 밑의 절댓값이 1이고
/// 지수가 무한대이면 NaN이다.
#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    if y.is_nan() || (y.is_infinite() && x.abs() == 1.0) {
        return f64::NAN;
    }
    pxfm::f_pow(x, y)
}

/// `Math.round`: .5는 +무한대 쪽으로 올린다.
#[inline]
pub fn round(x: f64) -> f64 {
    let f = x.floor();
    let r = if x - f >= 0.5 { f + 1.0 } else { f };
    // [-0.5, -0]은 -0이다.
    if r == 0.0 && x.is_sign_negative() {
        -0.0
    } else {
        r
    }
}

/// `Math.max(a, b)`: NaN을 전파하고 +0을 -0보다 크게 본다.
#[inline]
pub fn max(a: f64, b: f64) -> f64 {
    if a > b {
        a
    } else if b > a {
        b
    } else if a == b {
        if a.is_sign_negative() {
            b
        } else {
            a
        }
    } else {
        f64::NAN
    }
}

/// `Math.min(a, b)`: NaN을 전파하고 -0을 +0보다 작게 본다.
#[inline]
pub fn min(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else if b < a {
        b
    } else if a == b {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else {
        f64::NAN
    }
}

/// `Math.sign`: ±0과 NaN은 그대로 돌려준다.
#[inline]
pub fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// JS의 `a || b` (숫자): 0과 NaN이면 `b`.
#[inline]
pub fn or(a: f64, b: f64) -> f64 {
    if a == 0.0 || a.is_nan() {
        b
    } else {
        a
    }
}

/// `track.js`의 `clamp`. NaN은 그대로 통과한다.
#[inline]
pub fn clamp(v: f64, a: f64, b: f64) -> f64 {
    if v < a {
        a
    } else if v > b {
        b
    } else {
        v
    }
}

/// `track.js`의 `smooth` (smoothstep). `a > b`도 쓴다.
#[inline]
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let x = clamp((x - a) / (b - a), 0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// `a + (b - a) * t`.
#[inline]
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// V8의 `Math.hypot`: 최댓값으로 나눈 뒤 Kahan 합을 쓴다. C의 `hypot`과 마지막
/// 비트가 다를 수 있다.
pub fn hypot_n(v: &[f64]) -> f64 {
    let mut max = 0.0_f64;
    let mut nan = false;
    for &x in v {
        let a = x.abs();
        if a.is_nan() {
            nan = true;
        } else if a > max {
            max = a;
        }
    }
    if max == f64::INFINITY {
        return f64::INFINITY;
    }
    if nan {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut comp) = (0.0_f64, 0.0_f64);
    for &x in v {
        let n = x.abs() / max;
        let summand = n * n - comp;
        let prelim = sum + summand;
        comp = (prelim - sum) - summand;
        sum = prelim;
    }
    sum.sqrt() * max
}

/// `Math.hypot(x, y)`.
#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    hypot_n(&[x, y])
}

/// `Math.hypot(x, y, z)`.
#[inline]
pub fn hypot3(x: f64, y: f64, z: f64) -> f64 {
    hypot_n(&[x, y, z])
}

/// ECMAScript `ToUint32` (`x >>> 0`).
#[inline]
pub fn to_uint32(x: f64) -> u32 {
    if !x.is_finite() {
        return 0;
    }
    x.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// ECMAScript `ToInt32` (`x | 0`).
#[inline]
pub fn to_int32(x: f64) -> i32 {
    to_uint32(x) as i32
}

/// `Math.imul`.
#[inline]
pub fn imul(a: f64, b: f64) -> i32 {
    to_int32(a).wrapping_mul(to_int32(b))
}

/// 원본의 시드 난수 `s = (s * 1664525 + 1013904223) >>> 0` (지형, 풍경, 하늘, 텍스처).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lcg(pub u32);

impl Lcg {
    /// 상태를 한 번 넘기고 `[0, 1)` 값을 돌려준다.
    pub fn next_f64(&mut self) -> f64 {
        // 곱은 2^53보다 작아 JS의 f64 계산과 같다.
        self.0 = (u64::from(self.0) * 1_664_525 + 1_013_904_223) as u32;
        f64::from(self.0) / 4_294_967_296.0
    }
}

/// `Number.prototype.toFixed(d)`. 정확히 절반이면 큰 쪽으로 올린다 (Rust의
/// `{:.*}`는 짝수 쪽). `|x| < 1e21`만 지원한다.
pub fn to_fixed(x: f64, d: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    // f64의 정확한 십진 전개는 소수점 아래 1074자리 안에 끝난다.
    let exact = format!("{:.1100}", x.abs());
    let dot = exact.find('.').unwrap_or(exact.len());
    let mut out: Vec<u8> = exact.as_bytes()[..dot + 1 + d].to_vec();
    if exact.as_bytes()[dot + 1 + d] >= b'5' {
        let mut i = out.len();
        loop {
            if i == 0 {
                out.insert(0, b'1');
                break;
            }
            i -= 1;
            match out[i] {
                b'.' => {}
                b'9' => out[i] = b'0',
                _ => {
                    out[i] += 1;
                    break;
                }
            }
        }
    }
    if d == 0 {
        out.pop();
    }
    let body: String = out.into_iter().map(char::from).collect();
    if x < 0.0 {
        format!("-{body}")
    } else {
        body
    }
}

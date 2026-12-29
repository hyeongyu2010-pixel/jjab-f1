//! 절차적 메시와 텍스처 생성. GPU에 의존하지 않는 CPU 데이터만 만든다.
//!
//! - [`geom`]: 원본이 쓰던 three.js 지오메트리 생성기 (정점 순서, UV, 법선 동일)
//! - [`paint`]: 텍스처 아틀라스를 그리는 2D 캔버스

// The original's literal constants (6.28318, 6.283, 3.14) are kept so that the
// generated vertices match it; the other two are style only.
#![allow(
    clippy::approx_constant,
    clippy::chunks_exact_to_as_chunks,
    clippy::type_complexity
)]

pub mod carmodel;
pub mod carview;
pub mod citizen;
mod designs;
pub mod geom;
pub mod human;
pub mod offcars;
pub mod paint;
pub mod roadcars;
pub mod shaders;

//! 창, 렌더러, 오디오 없이 돌아가는 순수 시뮬레이션 코어.
//!
//! 엔진에 의존하지 않는다. 원본 JS의 트랙, 물리, AI, 월드 규칙을 이곳으로
//! 옮긴다. 계산은 `f64`로 하고, 원본이 `Float32Array`에 저장하던 값만 `f32`로
//! 저장한다. 이식 순서는 `docs/PORTING.md`를 따른다.
//!
//! 트랙과 데이터([`track`], [`circuits`], [`track_data`]), 지형([`terrain`]),
//! 기록판([`board`])이 구현되어 있다. 원본과 같은 숫자 연산은 [`jsmath`]에 있다.

pub mod ai;
pub mod board;
pub mod circuits;
pub mod city;
pub mod jsmath;
pub mod offtracks;
pub mod paint;
pub mod ped;
pub mod people;
pub mod physics;
pub mod rawgen;
pub mod rope;
pub mod snapshot;
pub mod terrain;
pub mod tow;
pub mod track;
pub mod track_data;
pub mod tyre;
pub mod vehicles;
pub mod weather;
pub mod world;

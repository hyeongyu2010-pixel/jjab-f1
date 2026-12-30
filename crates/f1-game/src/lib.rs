//! JJAB F1: the application loop, adapters to the other crates and the render
//! demo.

#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
pub mod app;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
mod auto;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
pub mod camera;
#[cfg(any(windows, target_os = "macos"))]
pub mod demo;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
mod effects;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
mod gpu;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
mod rumble;
pub mod run;
mod script;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
mod setup;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
mod sound;
#[cfg(any(windows, target_os = "macos", target_family = "wasm"))]
mod store;
#[cfg(target_family = "wasm")]
mod web;

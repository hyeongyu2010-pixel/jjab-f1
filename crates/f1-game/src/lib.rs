//! JJAB F1: the application loop, adapters to the other crates and the render
//! demo.

#[cfg(any(windows, target_os = "macos"))]
pub mod app;
#[cfg(any(windows, target_os = "macos"))]
mod auto;
#[cfg(any(windows, target_os = "macos"))]
pub mod camera;
#[cfg(any(windows, target_os = "macos"))]
pub mod demo;
#[cfg(any(windows, target_os = "macos"))]
mod effects;
#[cfg(any(windows, target_os = "macos"))]
mod gpu;
#[cfg(any(windows, target_os = "macos"))]
mod rumble;
pub mod run;
mod script;
#[cfg(any(windows, target_os = "macos"))]
mod setup;
#[cfg(any(windows, target_os = "macos"))]
mod sound;
#[cfg(any(windows, target_os = "macos"))]
mod store;

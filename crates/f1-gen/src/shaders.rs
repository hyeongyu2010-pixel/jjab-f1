//! Surface hooks for f1-render's mesh shader (`Renderer::add_shader`). Each
//! file lists the uniforms, textures and vertex attributes it reads.

/// Car paint: zones, liveries, decal and atlas, glass, lights, damage, dash.
pub const CAR: &str = include_str!("shaders/car.wgsl");
/// The driver's racing suit.
pub const SUIT: &str = include_str!("shaders/suit.wgsl");
/// Face, eyes and lids.
pub const SKIN: &str = include_str!("shaders/skin.wgsl");
/// Hair.
pub const HAIR: &str = include_str!("shaders/hair.wgsl");
/// People of the city, dressed and walked by the shader.
pub const CITIZEN: &str = include_str!("shaders/citizen.wgsl");

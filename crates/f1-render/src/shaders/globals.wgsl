// All positions on the GPU are relative to the camera. `camera.xyz` is the
// camera's world position for hooks that need absolute coordinates
// (world = relative + g.camera.xyz).
struct Globals {
    view_proj: mat4x4f,
    view: mat4x4f,
    inv_view_proj: mat4x4f,
    camera: vec4f,      // xyz world position, w time in seconds
    sun: vec4f,         // xyz direction to the sun
    sun_color: vec4f,   // rgb directional radiance, w environment intensity
    fog_color: vec4f,   // rgb, w density
    fog_sun: vec4f,     // rgb scatter color toward the sun
    ground: vec4f,      // sky dome color below the horizon
    shadow: vec4f,      // cascade count, camera near, shadow far, map size
    cascade: array<vec4f, 4>,       // start, end, normal bias
    shadow_matrix: array<mat4x4f, 4>,
    weather: vec4f,     // snow, wet, overcast, ground map rows
    wind: vec4f,        // wind x, z, visibility
    night: vec4f,       // Look::night, head lamp count, lamp map heights
    lamp_rect: vec4f,   // lamp map x0, z0, x1, z1
    beams: array<vec4f, 12>,        // head lamps: position, direction
}
@group(0) @binding(0) var<uniform> g: Globals;

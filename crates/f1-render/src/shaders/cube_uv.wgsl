// three.js r180 cube_uv_reflection_fragment for a 256 cube (768x1024 atlas).
// Texture row r holds v = (r + 0.5) / height, matching the GL layout.
const CUBEUV_TEXEL_WIDTH: f32 = 1.0 / 768.0;
const CUBEUV_TEXEL_HEIGHT: f32 = 1.0 / 1024.0;
const CUBEUV_MAX_MIP: f32 = 8.0;

fn get_face(d: vec3f) -> f32 {
    let a = abs(d);
    if a.x > a.z {
        if a.x > a.y { return select(3.0, 0.0, d.x > 0.0); }
        return select(4.0, 1.0, d.y > 0.0);
    }
    if a.z > a.y { return select(5.0, 2.0, d.z > 0.0); }
    return select(4.0, 1.0, d.y > 0.0);
}

fn get_uv(d: vec3f, face: f32) -> vec2f {
    var uv: vec2f;
    if face == 0.0 {
        uv = vec2f(d.z, d.y) / abs(d.x);
    } else if face == 1.0 {
        uv = vec2f(-d.x, -d.z) / abs(d.y);
    } else if face == 2.0 {
        uv = vec2f(-d.x, d.y) / abs(d.z);
    } else if face == 3.0 {
        uv = vec2f(-d.z, d.y) / abs(d.x);
    } else if face == 4.0 {
        uv = vec2f(-d.x, d.z) / abs(d.y);
    } else {
        uv = vec2f(d.x, d.y) / abs(d.z);
    }
    return 0.5 * (uv + 1.0);
}

fn bilinear_cube_uv(map: texture_2d<f32>, samp: sampler, direction: vec3f, mip_int_in: f32) -> vec3f {
    var face = get_face(direction);
    let filter_int = max(4.0 - mip_int_in, 0.0);
    let mip_int = max(mip_int_in, 4.0);
    let face_size = exp2(mip_int);
    var uv = get_uv(direction, face) * (face_size - 2.0) + 1.0;
    if face > 2.0 {
        uv.y += face_size;
        face -= 3.0;
    }
    uv.x += face * face_size;
    uv.x += filter_int * 3.0 * 16.0;
    uv.y += 4.0 * (exp2(CUBEUV_MAX_MIP) - face_size);
    uv.x *= CUBEUV_TEXEL_WIDTH;
    uv.y *= CUBEUV_TEXEL_HEIGHT;
    return textureSampleLevel(map, samp, uv, 0.0).rgb;
}

fn roughness_to_mip(r: f32) -> f32 {
    if r >= 0.8 { return (1.0 - r) * (-1.0 + 2.0) / (1.0 - 0.8) - 2.0; }
    if r >= 0.4 { return (0.8 - r) * (2.0 + 1.0) / (0.8 - 0.4) - 1.0; }
    if r >= 0.305 { return (0.4 - r) * (3.0 - 2.0) / (0.4 - 0.305) + 2.0; }
    if r >= 0.21 { return (0.305 - r) * (4.0 - 3.0) / (0.305 - 0.21) + 3.0; }
    return -2.0 * log2(1.16 * r);
}

fn texture_cube_uv(map: texture_2d<f32>, samp: sampler, dir: vec3f, roughness: f32) -> vec3f {
    let mip = clamp(roughness_to_mip(roughness), -2.0, CUBEUV_MAX_MIP);
    let f = fract(mip);
    let i = floor(mip);
    let c0 = bilinear_cube_uv(map, samp, dir, i);
    if f == 0.0 { return c0; }
    let c1 = bilinear_cube_uv(map, samp, dir, i + 1.0);
    return mix(c0, c1, f);
}

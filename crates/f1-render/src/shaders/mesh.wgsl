// three.js r180 MeshStandardMaterial / MeshPhysicalMaterial (clearcoat) with
// the CSM addon's cascade fade, PCFSoftShadowMap and the game's height fog.
// VertexInput, load_vertex and skin_vertex are generated per mesh layout.

@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var env_map: texture_2d<f32>;
@group(0) @binding(4) var env_sampler: sampler;
// The reflection cube of `Renderer::probe`, valid when g.fog_sun.w is 1.
@group(0) @binding(7) var probe_map: texture_cube<f32>;
// The ground condition cells of `Renderer::atmosphere`.
@group(0) @binding(8) var weather_map: texture_2d<f32>;
// Street lamps from above: root of the light, height of the lit ground.
@group(0) @binding(9) var lamp_map: texture_2d<f32>;

struct MaterialU {
    color: vec4f,
    emissive_rough: vec4f,
    params: vec4f,   // metalness, clearcoat, clearcoat roughness, alpha cutoff
    uv: vec4f,       // uv scale xy, normal scale
    flags: vec4u,    // x: bit set, see FLAG_*
    user: array<vec4f, 8>,
}
@group(1) @binding(0) var<uniform> m: MaterialU;
@group(1) @binding(1) var t0: texture_2d<f32>;
@group(1) @binding(2) var t1: texture_2d<f32>;
@group(1) @binding(3) var t2: texture_2d<f32>;
@group(1) @binding(4) var t3: texture_2d<f32>;
@group(1) @binding(5) var s0: sampler;
@group(1) @binding(6) var s1: sampler;
@group(1) @binding(7) var s2: sampler;
@group(1) @binding(8) var s3: sampler;

const FLAG_MAP: u32 = 1u;
const FLAG_NORMAL_MAP: u32 = 2u;
const FLAG_UNLIT: u32 = 4u;
const FLAG_FOG: u32 = 8u;
const FLAG_RECEIVE: u32 = 16u;
const FLAG_MASK: u32 = 32u;
const FLAG_MOTION_MASK: u32 = 64u;
const FLAG_BLEND: u32 = 128u;
const FLAG_FLAT: u32 = 256u;
const FLAG_EMISSIVE_MAP: u32 = 512u;
const PI: f32 = 3.141592653589793;
const RECIPROCAL_PI: f32 = 0.3183098861837907;

struct VertexData {
    position: vec3f,
    normal: vec3f,
    uv: vec2f,
    color: vec4f,
    a: vec4f,
    b: vec4f,
    c: vec4f,
}

struct InstanceData {
    model: mat4x4f,   // camera relative
    color: vec4f,
    param: vec4f,
}

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,   // camera relative
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) a: vec4f,
    @location(5) b: vec4f,
    @location(6) c: vec4f,
    @location(7) local: vec3f,
    @location(8) local_normal: vec3f,
    @location(9) @interpolate(flat) param: vec4f,
}

struct Surface {
    base: vec4f,          // linear color, alpha
    normal: vec3f,        // world space, unit
    roughness: f32,
    metalness: f32,
    emissive: vec3f,
    ao: f32,
    clearcoat: f32,
    clearcoat_roughness: f32,
    unlit: bool,          // output base.rgb + emissive
    fog: bool,
    clearcoat_normal: vec3f,   // starts as the unmapped normal
    diffuse_scale: vec3f,      // scales the environment's diffuse light
    specular_scale: f32,       // and its reflection
    clearcoat_scale: f32,      // and its clearcoat reflection
    specular_override: vec4f,  // rgb replaces the reflection by a
    clearcoat_override: vec4f,
}

@vertex
fn vs_main(input: VertexInput) -> VsOut {
    var v = load_vertex(input);
    let inst = InstanceData(
        mat4x4f(input.model0, input.model1, input.model2, input.model3),
        input.instance_color,
        input.param,
    );
    let local = v.position;
    let local_normal = v.normal;
    vertex_hook(&v, inst);
    skin_vertex(&v, input, inst);
    let world = (inst.model * vec4f(v.position, 1.0)).xyz;
    // Cofactor matrix: correct normals under non-uniform scale.
    let c0 = inst.model[0].xyz;
    let c1 = inst.model[1].xyz;
    let c2 = inst.model[2].xyz;
    let normal = mat3x3f(cross(c1, c2), cross(c2, c0), cross(c0, c1)) * v.normal;
    var out: VsOut;
    out.clip = g.view_proj * vec4f(world, 1.0);
    out.world = world;
    out.normal = normal;
    out.uv = v.uv;
    out.color = v.color * inst.color;
    out.a = v.a;
    out.b = v.b;
    out.c = v.c;
    out.local = local;
    out.local_normal = local_normal;
    out.param = inst.param;
    return out;
}

// Alpha-tested casters run the surface hook too.
@fragment
fn fs_shadow(i: VsOut, @builtin(front_facing) front: bool) {
    let s = make_surface(i, front);
    if s.base.a < m.params.w { discard; }
}

fn flag(bit: u32) -> bool {
    return (m.flags.x & bit) != 0u;
}

fn make_surface(i: VsOut, front: bool) -> Surface {
    let face = select(-1.0, 1.0, front);
    let uv = i.uv * m.uv.xy;
    var s: Surface;
    s.base = m.color * i.color;
    let texel = textureSample(t0, s0, uv);
    if flag(FLAG_MAP) { s.base *= texel; }
    var n = normalize(i.normal) * face;
    let face_cross = cross(dpdy(i.world), dpdx(i.world));
    if flag(FLAG_FLAT) {
        n = normalize(face_cross);
        if dot(n, i.world) > 0.0 { n = -n; }
    }
    let sampled = textureSample(t1, s1, uv).xyz;
    // Screen derivatives of position and uv give the tangent frame. GL's
    // window y points up, so the y derivatives are negated.
    let q0 = dpdx(i.world);
    let q1 = -dpdy(i.world);
    let st0 = dpdx(uv);
    let st1 = -dpdy(uv);
    if flag(FLAG_NORMAL_MAP) {
        var map_n = sampled * 2.0 - 1.0;
        map_n = vec3f(map_n.xy * m.uv.z, map_n.z);
        let q1perp = cross(q1, n);
        let q0perp = cross(n, q0);
        let tangent = q1perp * st0.x + q0perp * st1.x;
        let bitangent = q1perp * st0.y + q0perp * st1.y;
        let det = max(dot(tangent, tangent), dot(bitangent, bitangent));
        var scale = 0.0;
        if det > 0.0 { scale = face * inverseSqrt(det); }
        n = normalize(tangent * (map_n.x * scale) + bitangent * (map_n.y * scale) + n * map_n.z);
    }
    s.normal = n;
    s.clearcoat_normal = normalize(i.normal) * face;
    if flag(FLAG_FLAT) {
        s.clearcoat_normal = normalize(face_cross);
        if dot(s.clearcoat_normal, i.world) > 0.0 { s.clearcoat_normal = -s.clearcoat_normal; }
    }
    s.diffuse_scale = vec3f(1.0);
    s.specular_scale = 1.0;
    s.clearcoat_scale = 1.0;
    s.roughness = m.emissive_rough.w;
    s.metalness = m.params.x;
    s.emissive = m.emissive_rough.rgb;
    var glow = vec4f(1.0);
    let glow0 = textureSample(t0, s0, uv);
    let glow1 = textureSample(t1, s1, uv);
    let glow2 = textureSample(t2, s2, uv);
    let glow3 = textureSample(t3, s3, uv);
    if flag(FLAG_EMISSIVE_MAP) {
        switch m.flags.y {
            case 0u: { glow = glow0; }
            case 1u: { glow = glow1; }
            case 2u: { glow = glow2; }
            default: { glow = glow3; }
        }
    }
    s.emissive *= glow.rgb;
    s.ao = 1.0;
    s.clearcoat = m.params.y;
    s.clearcoat_roughness = m.params.z;
    s.unlit = flag(FLAG_UNLIT);
    s.fog = flag(FLAG_FOG);
    surface_hook(&s, i);
    return s;
}

fn f_schlick(f0: vec3f, f90: f32, dot_vh: f32) -> vec3f {
    let fresnel = exp2((-5.55473 * dot_vh - 6.98316) * dot_vh);
    return f0 * (1.0 - fresnel) + (f90 * fresnel);
}

fn brdf_ggx(l: vec3f, v: vec3f, n: vec3f, f0: vec3f, f90: f32, roughness: f32) -> vec3f {
    let alpha = roughness * roughness;
    let h = normalize(l + v);
    let nl = saturate(dot(n, l));
    let nv = saturate(dot(n, v));
    let nh = saturate(dot(n, h));
    let vh = saturate(dot(v, h));
    let a2 = alpha * alpha;
    let gv = nl * sqrt(a2 + (1.0 - a2) * nv * nv);
    let gl = nv * sqrt(a2 + (1.0 - a2) * nl * nl);
    let vis = 0.5 / max(gv + gl, 1e-6);
    let denom = nh * nh * (a2 - 1.0) + 1.0;
    let d = RECIPROCAL_PI * a2 / (denom * denom);
    return f_schlick(f0, f90, vh) * (vis * d);
}

fn dfg_approx(n: vec3f, v: vec3f, roughness: f32) -> vec2f {
    let nv = saturate(dot(n, v));
    let r = roughness * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.04, -0.04);
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    return vec2f(-1.04, 1.04) * a004 + r.zw;
}

fn compare_depth(uv: vec2f, layer: i32, z: f32) -> f32 {
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, layer, z);
}

// three.js getShadow, SHADOWMAP_TYPE_PCF_SOFT.
fn pcf_soft(layer: i32, world: vec3f, normal: vec3f) -> f32 {
    let p = g.shadow_matrix[layer] * vec4f(world + normal * g.cascade[layer].z, 1.0);
    let ndc = p.xyz / p.w;
    var uv = ndc.xy * vec2f(0.5, -0.5) + 0.5;
    let z = ndc.z - 0.00012;
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || z > 1.0 { return 1.0; }
    let size = g.shadow.w;
    let d = 1.0 / size;
    let f = fract(uv * size + 0.5);
    uv -= f * d;
    var sum = compare_depth(uv, layer, z) + compare_depth(uv + vec2f(d, 0.0), layer, z)
        + compare_depth(uv + vec2f(0.0, d), layer, z) + compare_depth(uv + vec2f(d, d), layer, z);
    sum += mix(compare_depth(uv + vec2f(-d, 0.0), layer, z), compare_depth(uv + vec2f(2.0 * d, 0.0), layer, z), f.x);
    sum += mix(compare_depth(uv + vec2f(-d, d), layer, z), compare_depth(uv + vec2f(2.0 * d, d), layer, z), f.x);
    sum += mix(compare_depth(uv + vec2f(0.0, -d), layer, z), compare_depth(uv + vec2f(0.0, 2.0 * d), layer, z), f.y);
    sum += mix(compare_depth(uv + vec2f(d, -d), layer, z), compare_depth(uv + vec2f(d, 2.0 * d), layer, z), f.y);
    sum += mix(
        mix(compare_depth(uv + vec2f(-d, -d), layer, z), compare_depth(uv + vec2f(2.0 * d, -d), layer, z), f.x),
        mix(compare_depth(uv + vec2f(-d, 2.0 * d), layer, z), compare_depth(uv + vec2f(2.0 * d, 2.0 * d), layer, z), f.x),
        f.y);
    return sum / 9.0;
}

// The blend CSM does over its per-cascade lights, as one visibility factor.
fn sun_visibility(world: vec3f, normal: vec3f, view_z: f32, receive: bool) -> f32 {
    let count = i32(g.shadow.x);
    if count == 0 { return 1.0; }
    let depth = view_z / (g.shadow.z - g.shadow.y);
    var visibility = 0.0;
    for (var i = 0; i < count; i++) {
        let c = g.cascade[i];
        let center = (c.x + c.y) / 2.0;
        let edge = select(c.y, c.x, depth < center);
        let margin = 0.25 * edge * edge;
        let lo = c.x - margin / 2.0;
        let hi = c.y + margin / 2.0;
        let last = i == count - 1;
        if depth >= lo && (depth < hi || last) {
            var ratio = 1.0;
            if margin > 0.0 { ratio = clamp(min(depth - lo, hi - depth) / margin, 0.0, 1.0); }
            var s = 1.0;
            if receive { s = pcf_soft(i, world, normal); }
            if last && depth > center { s = mix(1.0, s, ratio); }
            let blend = select(1.0, ratio, !last || depth < center);
            visibility = mix(visibility, visibility + s, blend);
        }
    }
    return visibility;
}

// `ray` is the camera-relative position.
fn apply_fog(color: vec3f, ray: vec3f) -> vec3f {
    let dist = length(ray);
    let dir = ray / max(dist, 0.01);
    let height = exp(-max(ray.y, 0.0) * 0.0022);
    let amount = 1.0 - exp(-dist * g.fog_color.w * height);
    let scatter = pow(max(dot(dir, g.sun.xyz), 0.0), 6.0);
    return mix(color, mix(g.fog_color.rgb, g.fog_sun.rgb, scatter * 0.55), clamp(amount, 0.0, 1.0));
}

// Light of the street lamps and the head lamps on a surface.
fn lamp_light(p: vec3f, n: vec3f) -> vec3f {
    var e = vec3f(0.0);
    let size = g.lamp_rect.zw - g.lamp_rect.xy;
    if size.x > 0.0 {
        let uv = (p.xz + g.camera.xz - g.lamp_rect.xy) / size;
        if all(uv > vec2f(0.0)) && all(uv < vec2f(1.0)) {
            let t = textureSampleLevel(lamp_map, env_sampler, uv, 0.0);
            let h = p.y + g.camera.y - mix(g.night.z, g.night.w, t.a);
            let k = smoothstep(-5.0, -2.0, h) * (1.0 - 0.9 * smoothstep(6.0, 19.0, h));
            e += t.rgb * t.rgb * (8.5 * k * max(0.45 + 0.55 * n.y, 0.12));
        }
    }
    for (var i = 0; i < i32(g.night.y); i++) {
        let v = p - g.beams[2 * i].xyz;
        let dir = g.beams[2 * i + 1].xyz;
        let ahead = dot(v, dir);
        if ahead > 0.0 && ahead < 90.0 {
            let side = length(cross(dir, v).xz);
            let d2 = dot(v, v);
            let spread = exp(-pow(side / (1.1 + 0.30 * ahead), 2.0) * 1.4);
            let high = smoothstep(0.10, -0.01, (v.y - 0.2) / (ahead + 4.0));
            let facing = 0.3 + 0.7 * saturate(dot(n, -v / sqrt(d2)));
            e += vec3f(1.0, 0.95, 0.86) * (1000.0 / (d2 + 170.0) * spread * (0.12 + 0.88 * high) * facing
                * smoothstep(0.3, 2.0, ahead) * smoothstep(90.0, 55.0, ahead));
        }
    }
    return e * min(g.night.x * 1.4, 1.0);
}

@fragment
fn fs_main(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let s = make_surface(i, front);
    // Geometric roughness from the interpolated (not normal-mapped) normal.
    var geometry = normalize(i.normal) * select(-1.0, 1.0, front);
    if flag(FLAG_FLAT) { geometry = s.normal; }
    let view_normal = (g.view * vec4f(geometry, 0.0)).xyz;
    let dxy = max(abs(dpdx(view_normal)), abs(dpdy(view_normal)));
    let geometry_roughness = max(max(dxy.x, dxy.y), dxy.z);
    if flag(FLAG_MASK) && s.base.a < m.params.w { discard; }

    var color = s.base.rgb + s.emissive;
    if !s.unlit {
        let n = s.normal;
        let v = normalize(-i.world);
        let l = g.sun.xyz;
        let roughness = min(max(s.roughness, 0.0525) + geometry_roughness, 1.0);
        let diffuse = s.base.rgb * (1.0 - s.metalness);
        let f0 = mix(vec3f(0.04), s.base.rgb, s.metalness);
        let view_z = -(g.view * vec4f(i.world, 1.0)).z;
        let visibility = sun_visibility(i.world, geometry, view_z, flag(FLAG_RECEIVE));
        let sun = g.sun_color.rgb * visibility;

        let irradiance = saturate(dot(n, l)) * sun;
        let direct = irradiance * (brdf_ggx(l, v, n, f0, 1.0, roughness) + diffuse * RECIPROCAL_PI);

        let env = g.sun_color.w;
        var reflected = reflect(-v, n);
        reflected = normalize(mix(reflected, n, roughness * roughness));
        let radiance = texture_cube_uv(env_map, env_sampler, reflected, roughness) * env;
        // getIBLIrradiance / PI
        let cosine_irradiance = texture_cube_uv(env_map, env_sampler, n, 1.0) * env;
        let fab = dfg_approx(n, v, roughness);
        let fss_ess = f0 * fab.x + fab.y;
        let ess = fab.x + fab.y;
        let ems = 1.0 - ess;
        let f_avg = f0 + (1.0 - f0) * 0.047619;
        let fms = fss_ess * f_avg / (1.0 - ems * f_avg);
        let multi = fms * ems;
        let total = fss_ess + multi;
        var indirect_specular = radiance * fss_ess + multi * cosine_irradiance;
        var indirect_diffuse = diffuse * (1.0 - max(max(total.r, total.g), total.b)) * cosine_irradiance;
        if s.ao < 1.0 {
            indirect_diffuse *= s.ao;
            let nv = saturate(dot(n, v));
            indirect_specular *= saturate(pow(nv + s.ao, exp2(-16.0 * roughness - 1.0)) - 1.0 + s.ao);
        }
        indirect_diffuse *= s.diffuse_scale;
        indirect_specular = mix(indirect_specular * s.specular_scale, s.specular_override.rgb, s.specular_override.a);
        color = direct + indirect_diffuse + indirect_specular + s.emissive;
        if g.night.x > 0.0 {
            let lamps = lamp_light(i.world, n);
            // without a real highlight, smooth surfaces only pick up the glow
            let sheen = fss_ess * (0.10 + 0.25 * s.clearcoat);
            color += lamps * (diffuse * RECIPROCAL_PI * mix(0.6, 1.0, s.ao) + sheen * RECIPROCAL_PI);
        }

        if s.clearcoat > 0.0 {
            let cr = min(max(s.clearcoat_roughness, 0.0525) + geometry_roughness, 1.0);
            let f0cc = vec3f(0.04);
            let cn = s.clearcoat_normal;
            let cc_direct = saturate(dot(cn, l)) * sun * brdf_ggx(l, v, cn, f0cc, 1.0, cr);
            var rv = reflect(-v, cn);
            rv = normalize(mix(rv, cn, cr * cr));
            let cc_fab = dfg_approx(cn, v, cr);
            var cc_indirect = texture_cube_uv(env_map, env_sampler, rv, cr) * env * (f0cc * cc_fab.x + cc_fab.y);
            cc_indirect = mix(cc_indirect * s.clearcoat_scale, s.clearcoat_override.rgb, s.clearcoat_override.a);
            let fcc = f_schlick(f0cc, 1.0, saturate(dot(cn, v)));
            color = color * (1.0 - s.clearcoat * fcc) + (cc_direct + cc_indirect) * s.clearcoat;
        }
    }
    if s.fog { color = apply_fog(color, i.world); }
    var alpha = 1.0;
    if flag(FLAG_BLEND) { alpha = s.base.a; }
    if flag(FLAG_MOTION_MASK) { alpha = 0.0; }
    return vec4f(color, alpha);
}

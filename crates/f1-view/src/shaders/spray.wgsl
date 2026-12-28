// Rooster tails: snow or mud thrown back by the rear wheels. The mesh is N
// quads with position = three seeds 0..1, uv = the corner; an instance sits on
// the ground between the rear wheels, scaled by the car's speed.
// user[0]: colour rgb

fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let seed = (*v).position;
    let corner = (*v).uv;
    let t = fract(seed.x + g.camera.w * (1.6 + seed.z));
    let wheel = select(-0.8, 0.8, seed.y > 0.5);
    let spread = fract(seed.y * 7.31) - 0.5;
    let local = vec3f(
        wheel + spread * t * 3.0,
        0.1 + (0.3 + 1.6 * seed.z * seed.z) * sin(t * 2.6),
        0.1 + t * (1.5 + 2.5 * fract(seed.z * 5.17)));
    let size = 0.08 + t * (0.2 + 0.3 * fract(seed.x * 3.7));
    // face the camera, in the instance's own space
    let x = inst.model[0].xyz;
    let y = inst.model[1].xyz;
    let z = inst.model[2].xyz;
    let centre = (inst.model * vec4f(local, 1.0)).xyz;
    let side = normalize(cross(centre, vec3f(0.0, 1.0, 0.0)) + vec3f(1e-4, 0.0, 0.0));
    let up = normalize(cross(side, centre));
    let off = (side * corner.x + up * corner.y) * size;
    (*v).position = local + vec3f(dot(x, off), dot(y, off), dot(z, off)) / max(dot(x, x), 1e-3);
    // nothing right against the lens
    let fade = smoothstep(0.0, 0.08, t) * (1.0 - t * t) * smoothstep(1.2, 3.5, length(centre));
    (*v).a = vec4f(corner, fade, fract(seed.z * 9.7));
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let u = i.a.xy;
    // ragged clumps rather than discs
    let r = length(u) + 0.35 * sin(u.x * 7.0 + i.a.w * 40.0) * sin(u.y * 6.0 + i.a.w * 23.0);
    let alpha = (1.0 - smoothstep(0.1, 1.0, r)) * i.a.z * 0.38;
    let light = dot(g.fog_color.rgb, vec3f(0.2126, 0.7152, 0.0722)) + 0.45;
    (*s).base = vec4f(m.user[0].rgb * light * alpha, alpha);
    (*s).emissive = vec3f(0.0);
}

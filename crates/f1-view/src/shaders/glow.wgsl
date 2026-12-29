// The halo of a lamp seen through snow or fog: a soft disc facing the camera
// (additive, unlit). The mesh is one quad with uv = the corner; an instance
// sits on the lamp. user[0]: colour rgb, w: -1 faces the car's nose, 1 its tail.

fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let x = inst.model[0].xyz;
    let y = inst.model[1].xyz;
    let z = inst.model[2].xyz;
    let centre = inst.model[3].xyz;
    let far = length(centre);
    let toward = -centre / max(far, 0.01);
    let seen = smoothstep(-0.15, 0.55, dot(z, toward) * m.user[0].w);
    let side = normalize(cross(toward, vec3f(0.0, 1.0, 0.0)) + vec3f(1e-4, 0.0, 0.0));
    let up = cross(toward, side);
    // a little nearer the eye so the body does not cut it in half
    let off = (side * (*v).uv.x + up * (*v).uv.y) * (0.3 + far * 0.006) + toward * 0.45;
    (*v).position = vec3f(dot(x, off), dot(y, off), dot(z, off));
    (*v).a = vec4f((*v).uv, seen, 0.0);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let r = length(i.a.xy);
    let a = i.a.z * pow(max(1.0 - r, 0.0), 2.0);
    (*s).base = vec4f(m.user[0].rgb * a, 1.0);
    (*s).emissive = vec3f(0.0);
}

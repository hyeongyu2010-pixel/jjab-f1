// Grass blades around the camera (scenery.js 'grass'), double sided.
// a.x: 0 root .. 1 tip; param: hash, instance world x, z; user[0].rgb: turf.

fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let t = g.camera.w;
    let ip = inst.param.yz;
    // inst.model is camera relative.
    let dist = length(inst.model[3].xyz);
    var p = (*v).position;
    p.y *= 1.0 - smoothstep(38.0, 62.0, dist);
    let wind = vec2f(sin(t * 2.2 + ip.x * 0.6 + ip.y * 0.4), cos(t * 1.7 + ip.y * 0.5)) * 0.022 * (*v).a.x;
    p.x += wind.x;
    p.z += wind.y;
    (*v).position = p;
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let h = i.param.x;
    let c = mix(m.user[0].rgb * (0.7 + 0.5 * h), vec3f(0.3, 0.26, 0.1), step(0.86, h) * 0.6)
        * (0.5 + 1.05 * i.a.x);
    (*s).base = vec4f(c, 1.0);
    // No flip on back faces.
    (*s).normal = normalize(i.normal);
}

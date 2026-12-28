// Spectators (scenery.js 'crowd'). a.x: body part (0 torso, 1 head, 2 cap,
// 3 legs, 4 upper arm, 5 skin of hands and forearms); instance color: shirt;
// param.x: per-person hash.

fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let h = inst.param.x;
    let t = g.camera.w;
    let y = (*v).position.y;
    var p = (*v).position;
    p.y += max(0.0, sin(t * (2.0 + h * 3.0) + h * 40.0)) * 0.07 * step(0.55, h);
    p.x += sin(t * 0.7 + h * 20.0) * 0.02 * y;
    // Raised, waving arms.
    if (*v).a.x > 3.5 && h > 0.84 {
        let wave = 0.8 + 0.25 * sin(t * (4.0 + h * 4.0) + h * 60.0);
        p.y = 0.5 + (0.5 - y) * 1.05 * wave;
        p.x *= 1.12;
        p.z *= 0.35;
    }
    (*v).position = p;
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let f = i.a.x;
    let h = i.param.x;
    var c = (*s).base.rgb;
    if f > 4.5 {
        c = mix(vec3f(0.55, 0.35, 0.26), vec3f(0.2, 0.11, 0.07), step(0.78, fract(h * 5.7)));
    } else if f > 3.5 {
    } else if f > 2.5 {
        c = mix(vec3f(0.03, 0.035, 0.06), vec3f(0.11, 0.1, 0.09), fract(h * 7.3));
    } else if f > 1.5 {
        if h < 0.3 {
            c = i.color.rgb * 0.8;
        } else {
            c = mix(vec3f(0.012), vec3f(0.13, 0.07, 0.03), step(0.75, fract(h * 9.1)));
        }
    } else if f > 0.5 {
        c = mix(vec3f(0.62, 0.4, 0.29), vec3f(0.2, 0.11, 0.07), step(0.78, fract(h * 5.7)));
    }
    (*s).base = vec4f(c, (*s).base.a);
}

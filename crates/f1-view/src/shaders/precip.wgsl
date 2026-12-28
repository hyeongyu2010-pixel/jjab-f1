// Rain and snow in a box that follows the camera. The mesh is N quads with
// position = a seed in the box, uv = the corner; it is drawn at the camera.
// user[0]: fall offset xyz (metres, wrapped), box size
// user[1]: velocity relative to the camera xyz, 1 for rain
// user[2]: the player's eye position, radius kept free of drops

fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let box_ = m.user[0].w;
    let rain = m.user[1].w;
    // world position, wrapped into the box around this view's camera
    let seed = (*v).position;
    let flutter = vec3f(
        sin(g.camera.w * 1.7 + seed.y * 3.1),
        0.0,
        cos(g.camera.w * 1.3 + seed.x * 2.7)) * (1.0 - rain) * 0.25;
    let p = seed + m.user[0].xyz + flutter - g.camera.xyz;
    let rel = p - box_ * floor(p / box_ + 0.5);
    let corner = (*v).uv;
    let dist = length(rel);
    // streaks along the motion: exposure of about 1/50 s
    let vel = m.user[1].xyz;
    let speed = length(vel);
    let along = vel / max(speed, 0.01);
    let side = normalize(cross(along, rel) + vec3f(1e-4, 0.0, 0.0));
    let width = mix(0.016, 0.006, rain);
    let stretch = max(width, speed * mix(0.012, 0.022, rain));
    var at = rel + along * corner.y * stretch + side * corner.x * width;
    // none inside a roofed cockpit
    let inside = distance(rel + g.camera.xyz, m.user[2].xyz) < m.user[2].w;
    let fade = smoothstep(0.25, 1.2, dist) * (1.0 - smoothstep(box_ * 0.38, box_ * 0.5, dist));
    if inside || fade <= 0.0 { at = vec3f(0.0, -10000.0, 0.0); }
    // the model matrix is a translation to (roughly) the camera
    (*v).position = at - inst.model[3].xyz;
    (*v).a = vec4f(corner, fade, width / stretch);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let u = i.a.xy;
    let rain = m.user[1].w;
    var edge = 1.0 - smoothstep(0.55, 1.0, abs(u.x));
    edge *= 1.0 - smoothstep(0.6, 1.0, abs(u.y));
    // longer streaks are fainter
    let alpha = edge * i.a.z * mix(0.85, 0.3, rain) * mix(0.45, 1.0, sqrt(i.a.w));
    let light = g.fog_color.rgb * 1.15 + vec3f(0.16, 0.18, 0.2);
    let c = mix(light * 1.35, light, rain);
    (*s).base = vec4f(c * alpha, alpha);
    (*s).emissive = vec3f(0.0);
}

// Rain and snow in a box that follows the camera. The mesh is N quads with
// position = a seed in the box, uv = the corner; it is drawn at the camera.
// user[0]: fall offset xyz (metres, wrapped), box size
// user[1]: velocity relative to the camera xyz, 1 for rain
// user[2]: the player's eye position, radius kept free of drops
// user[3]: storm 0..1, the ground's height under the first camera
// In a storm some quads run along the ground as drifting snow and a few are
// broad faint veils.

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
    var rel = p - box_ * floor(p / box_ + 0.5);
    let storm = m.user[3].x * (1.0 - rain);
    let pick = fract(seed.x * 13.7 + seed.z * 5.3);
    let drift = pick < 0.3 * storm;
    let veil = !drift && pick < 0.33 * storm;
    let low = fract(seed.y * 3.9);
    if drift { rel.y = m.user[3].y - g.camera.y + 0.04 + 0.5 * low * low; }
    if veil { rel.y = m.user[3].y - g.camera.y + 0.3 + 3.0 * low; }
    let corner = (*v).uv;
    let dist = length(rel);
    // streaks along the motion: exposure of about 1/50 s
    var vel = m.user[1].xyz;
    // drifting snow runs with the wind, not with the camera
    if drift { vel = vec3f(g.wind.x, 0.0, g.wind.y) * 1.4 + m.user[1].xyz * 0.4; }
    let speed = length(vel);
    let along = vel / max(speed, 0.01);
    let side = normalize(cross(along, rel) + vec3f(1e-4, 0.0, 0.0));
    var width = mix(0.016, 0.006, rain) * (1.0 + 0.7 * storm);
    var stretch = max(width, speed * mix(0.012, 0.022, rain) * (1.0 + 0.8 * storm));
    if drift { width = 0.05; stretch = 0.5 + 1.4 * low; }
    if veil { width = 1.1 + low; stretch = width * 1.6; }
    var at = rel + along * corner.y * stretch + side * corner.x * width;
    // none inside a roofed cockpit
    let inside = distance(rel + g.camera.xyz, m.user[2].xyz) < m.user[2].w;
    var fade = smoothstep(0.25, 1.2, dist) * (1.0 - smoothstep(box_ * 0.38, box_ * 0.5, dist));
    if veil { fade *= smoothstep(5.0, 11.0, dist); }
    if inside || fade <= 0.0 { at = vec3f(0.0, -10000.0, 0.0); }
    // the model matrix is a translation to (roughly) the camera
    (*v).position = at - inst.model[3].xyz;
    var kind = 0.0;
    if drift { kind = 1.0; }
    if veil { kind = 2.0; }
    (*v).a = vec4f(corner, fade, width / stretch);
    (*v).b = vec4f(kind, storm, 0.0, 0.0);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let u = i.a.xy;
    let rain = m.user[1].w;
    var edge = 1.0 - smoothstep(0.55, 1.0, abs(u.x));
    edge *= 1.0 - smoothstep(0.6, 1.0, abs(u.y));
    // longer streaks are fainter
    var alpha = edge * i.a.z * mix(0.85, 0.3, rain) * mix(0.45, 1.0, sqrt(i.a.w));
    alpha = min(alpha * (1.0 + 0.5 * i.b.y), 1.0);
    if i.b.x > 0.5 { alpha = edge * i.a.z * 0.4; }
    if i.b.x > 1.5 { alpha = max(1.0 - length(u), 0.0) * i.a.z * 0.11; }
    let light = g.fog_color.rgb * 1.15 + vec3f(0.16, 0.18, 0.2);
    let c = mix(light * 1.35, light, rain);
    (*s).base = vec4f(c * alpha, alpha);
    (*s).emissive = vec3f(0.0);
}

// Building walls: floors, windows and shop fronts drawn from the wall position.
// extra a: metres along the wall, height above the pavement, wall width, height
// extra b: style (city/facade.rs), seed 0..1, 1 faces a street
// color: wall colour. user[0].x: how much of the building lights are on, 0..1.
// textures: 0 noise

fn hash2(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.547);
}

// 1 inside a..b, antialiased by f.
fn inside(x: f32, a: f32, b: f32, f: f32) -> f32 {
    return clamp((min(x - a, b - x)) / max(f, 1e-4) + 0.5, 0.0, 1.0);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let u = i.a.x;
    let y = i.a.y;
    let width = i.a.z;
    let top = i.a.w;
    let style = i.b.x;
    let seed = i.b.y;
    let front = i.b.z;
    let night = max(m.user[0].x, g.night.x);
    let fu = fwidth(u);
    let fy = fwidth(y);
    let q = vec2f(u, y);
    let n1 = textureSample(t0, s0, q * 0.031 + seed * 7.0);
    let n2 = textureSample(t0, s0, q * vec2f(0.23, 0.05) + seed);

    // bay width, floor height, window size (fractions) and sill
    var bay = 3.0;
    var floor_h = 3.6;
    var win = vec2f(0.6, 0.55);
    var sill = 0.28;
    var ground_h = 4.4;
    var glass_c = vec3f(0.035, 0.05, 0.06);
    var wall = i.color.rgb;
    var wall_r = 0.82;
    if style < 0.5 {
        bay = 1.6; floor_h = 3.9; win = vec2f(0.93, 0.78); sill = 0.2;
        glass_c = i.color.rgb * 0.34;
        wall = i.color.rgb * 0.42;
        wall_r = 0.35;
    } else if style < 1.5 {
        bay = 2.7 + 0.9 * seed; floor_h = 3.8; win = vec2f(0.64, 0.6); sill = 0.24;
    } else if style < 2.5 {
        bay = 2.5 + 1.5 * fract(seed * 5.0); floor_h = 3.5; win = vec2f(0.72, 0.5); sill = 0.32;
    } else if style < 3.5 {
        bay = 4.2; floor_h = 2.9; win = vec2f(0.8, 0.56); sill = 0.36; ground_h = 0.0;
    } else if style < 4.5 {
        bay = 3.4; floor_h = 3.0; win = vec2f(0.44, 0.42); sill = 0.36; ground_h = 0.0;
    } else if style < 5.5 {
        bay = 6.0; floor_h = 20.0; win = vec2f(0.0); ground_h = 0.0;
    } else if style < 6.5 {
        bay = 4.0; floor_h = 4.4; win = vec2f(0.86, 0.66); sill = 0.18; ground_h = 5.4;
    } else {
        bay = 2.2; floor_h = 9.0; win = vec2f(0.8, 0.0); ground_h = 9.0;
    }
    // whole bays across the wall
    let n = max(1.0, floor(width / bay + 0.5));
    bay = width / n;
    if front < 0.5 && style < 7.5 { ground_h = 0.0; }

    let up = y - ground_h;
    let cell = vec2f(floor(u / bay), floor(up / floor_h));
    let f = vec2f(fract(u / bay), fract(up / floor_h));
    let ff = vec2f(fu / bay, fy / floor_h);
    let edge = (1.0 - win.x) * 0.5;
    var glass = inside(f.x, edge, 1.0 - edge, ff.x) * inside(f.y, sill, sill + win.y, ff.y);
    let flat_avg = win.x * win.y;
    glass = mix(glass, flat_avg, smoothstep(0.35, 1.1, max(ff.x, ff.y)));
    glass *= inside(y, max(ground_h, 0.1), top - 1.1, fy);

    let id = hash2(cell + floor(seed * 971.0));
    let id2 = hash2(cell.yx + floor(seed * 577.0) + 3.0);
    // mullions
    let split = 1.0 - inside(abs(f.x - 0.5) * bay, 0.0, 0.035, fu) * 0.75 * (1.0 - smoothstep(0.02, 0.2, ff.x));

    var c = wall * (0.80 + 0.26 * n1.r + 0.12 * (n2.g - 0.5));
    c *= 1.0 - 0.22 * smoothstep(0.55, 0.9, n2.a) * step(0.5, style);
    var R = wall_r;
    var metal = 0.0;
    // floor line
    if style > 0.5 && style < 3.5 && up > 0.0 {
        c *= 1.0 - 0.16 * inside(f.y, 0.0, 0.05, ff.y);
    }
    if style > 2.5 && style < 3.5 {
        // balcony fronts
        c = mix(c, c * 0.8, inside(f.y, 0.04, 0.34, ff.y) * inside(f.x, 0.06, 0.94, ff.x));
        c = mix(c, i.color.rgb * vec3f(0.55, 0.62, 0.68), step(top - 9.0, y) * 0.5);
    } else if style > 3.5 && style < 4.5 {
        let course = inside(fract(y / 0.09), 0.0, 0.12, fy / 0.09) * (1.0 - smoothstep(0.02, 0.07, fy));
        c *= 1.0 - 0.18 * course;
    } else if style > 4.5 && style < 5.5 {
        let rib = 0.5 + 0.5 * sin(u * 21.0);
        c *= 1.0 - 0.22 * rib * (1.0 - smoothstep(0.05, 0.2, fu));
        R = 0.5;
        // roller doors
        let door = inside(f.x, 0.12, 0.88, ff.x) * inside(y, -2.0, 4.6, fy) * front * step(0.4, hash2(vec2f(cell.x, seed)));
        let slat = 0.85 + 0.15 * step(0.5, fract(y * 3.0));
        c = mix(c, vec3f(0.42, 0.43, 0.43) * mix(slat, 0.92, smoothstep(0.05, 0.2, fy)), door);
        let strip = inside(y, top - 2.6, top - 1.4, fy) * inside(f.x, 0.05, 0.95, ff.x);
        glass = max(glass, strip * 0.9);
    }

    // far away the windows melt into a few lit patches
    let patch_id = hash2(floor(cell / vec2f(5.0, 4.0)) + floor(seed * 733.0));
    let blur = smoothstep(0.3, 0.9, max(ff.x, ff.y));
    var lit = mix(step(1.0 - night * 0.42, id), night * (0.03 + 0.5 * step(0.74, patch_id)), blur);
    var glow = mix(vec3f(1.0, 0.72, 0.42), vec3f(0.85, 0.92, 1.0), step(0.72, id2)) * (0.35 + 0.8 * id2);
    glow = mix(glow, vec3f(0.70, 0.58, 0.42), blur);
    // blinds
    let blind = step(0.55, id2) * step(1.0 - 0.7 * id, (f.y - sill) / max(win.y, 0.01));
    var pane = mix(glass_c * (0.75 + 0.5 * id), vec3f(0.30, 0.29, 0.27), blind * 0.55 * step(0.5, style));

    // street level: shop windows
    if front > 0.5 && ground_h > 3.0 {
        let shop_bay = width / max(1.0, floor(width / 4.6 + 0.5));
        let fx = fract(u / shop_bay);
        let sx = fu / shop_bay;
        let sid = hash2(vec2f(floor(u / shop_bay), seed * 61.0));
        let shutter = step(0.88, sid) * step(1.5, style) * step(style, 2.5);
        let open = inside(fx, 0.05, 0.95, sx) * inside(y, 0.35, 3.05, fy);
        let door = inside(fx, 0.40, 0.60, sx) * inside(y, -2.0, 2.5, fy);
        let level = inside(y, -2.0, ground_h - 0.3, fy);
        c = mix(c, i.color.rgb * mix(0.45, 0.8, sid), level * 0.85);
        let shown = max(open, door) * level;
        let frame = max(inside(abs(fx - 0.40) * shop_bay, 0.0, 0.04, fu), inside(abs(fx - 0.60) * shop_bay, 0.0, 0.04, fu));
        glass = max(glass * (1.0 - level), shown * (1.0 - frame) * (1.0 - shutter));
        if y < ground_h - 0.3 {
            let shelf = 0.5 + 0.5 * step(0.5, fract(y * 1.4 + sid)) * hash2(floor(vec2f(u * 2.3, y * 1.4 + sid)));
            pane = mix(vec3f(0.10, 0.09, 0.075), vec3f(0.36, 0.28, 0.2) * shelf, 0.55 * inside(y, 0.5, 2.6, fy + 0.1));
            lit = 0.25 + 0.75 * night;
            glow = mix(vec3f(1.0, 0.8, 0.55), vec3f(0.9, 0.96, 1.0), step(0.5, sid)) * (0.6 + 0.8 * shelf);
        }
        if shutter > 0.5 {
            c = mix(c, vec3f(0.40, 0.41, 0.42) * (0.8 + 0.2 * step(0.5, fract(y * 5.0))), open);
        }
    }

    pane *= split;
    c = mix(c, pane, glass);
    R = mix(R, 0.07 + 0.05 * id, glass);
    metal = mix(metal, select(0.0, 0.35, style < 0.5), glass);
    // panes are never quite parallel
    let tilt = (vec2f(id, id2) - 0.5) * 0.035 * glass * (1.0 - smoothstep(0.2, 0.8, max(ff.x, ff.y)));
    let n0 = normalize(i.normal);
    let along = vec3f(-n0.z, 0.0, n0.x);
    (*s).normal = normalize(n0 + along * tilt.x + vec3f(0.0, tilt.y, 0.0));
    (*s).base = vec4f(c, 1.0);
    (*s).roughness = R;
    (*s).metalness = metal;
    (*s).emissive += glow * lit * glass * split * (0.10 + 1.5 * night) * step(0.02, night + step(y, ground_h - 0.3) * front * 0.6);
    // darker toward the pavement
    (*s).ao = mix(0.62, 1.0, smoothstep(-0.5, 14.0, y));
}

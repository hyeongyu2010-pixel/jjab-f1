// The car paint of carmodel.js (`carMaterial`) as an f1-render surface hook.
//
// Base material: roughness 0.4, clearcoat 1, clearcoat roughness 0.05, no
// FLAG_MAP. Every colour below is linear.
//
// Vertex attributes
//   a.x  aZ  paint zone (carmodel::zone_id)
//   a.y  aO  ambient occlusion
//   a.z  aD  damage, 0..1
//
// Material uniforms (see f1_gen::material::CarPaint)
//   user[0]  C1.rgb, pattern 0..3
//   user[1]  C2.rgb, 1 if t2 holds the F1 decal
//   user[2]  C3.rgb, 1 for the gold car
//   user[3]  helmet/caliper.rgb, 1 if t2/t3 hold a drawing atlas
//   user[4]  tyre stripe.rgb, atlas kind (0, 1 = prototype, 2 = hk731)
//   user[5]  dash screen rectangle: centre x, centre y, width, height
//   user[6]  cabin discard: front z, rear z, half width, 1 when on
//   user[7]  wheel arches: front z, rear z, radius, 1 to reflect the probe
//   emissive_rough.rgb  helmet centre (not an emissive colour here)
//   color        own paint: rim.rgb, 1 to use it
//   uv.x         own paint: 16 + finish + 8 pattern + 64 glass tint; below 16 none
//   uv.y, uv.z   own paint: caliper colour packed or -1, two tone split height
//
// Instance color alpha below 0.75 marks a wheel.
//
// Textures: t0 dash screen, t2 atlas colour or decal, t3 atlas mask.
// Instance param: brake light 0/1, rain/harvest light, brake heat, head lamps.
//

fn car_ss(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn car_dh(q: vec3f) -> f32 {
    var p = fract(q * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}

fn car_dn(p: vec3f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(car_dh(i), car_dh(i + vec3f(1.0, 0.0, 0.0)), f.x),
            mix(car_dh(i + vec3f(0.0, 1.0, 0.0)), car_dh(i + vec3f(1.0, 1.0, 0.0)), f.x), f.y),
        mix(mix(car_dh(i + vec3f(0.0, 0.0, 1.0)), car_dh(i + vec3f(1.0, 0.0, 1.0)), f.x),
            mix(car_dh(i + vec3f(0.0, 1.0, 1.0)), car_dh(i + vec3f(1.0, 1.0, 1.0)), f.x), f.y),
        f.z);
}

// Texture coordinate of the F1 decal sheet, or a negative x outside every panel.
fn car_decal_uv(p: vec3f, ln: vec3f) -> vec2f {
    var q = vec2f(-1.0);
    let l = p.z + 1.85;
    let sg = sign(p.x);
    if abs(ln.x) > 0.42 && abs(p.x) > 0.36 && l > 1.42 && l < 2.72 && p.y > 0.2 {
        let t = (l - 1.42) / 1.3;
        q = vec2f(select(t, 1.0 - t, sg > 0.0), (p.y - 0.22) / 0.38);
        q = vec2f(q.x * 0.5, 0.5 + clamp(q.y, 0.0, 1.0) * 0.5);
    } else if abs(ln.x) > 0.3 && l > 2.22 && l < 3.12 && p.y > 0.5 && abs(p.x) < 0.36 {
        let t = (l - 2.22) / 0.9;
        q = vec2f(0.5 + select(t, 1.0 - t, sg > 0.0) * 0.5, 0.5 + clamp((p.y - 0.5) / 0.36, 0.0, 1.0) * 0.5);
    } else if ln.y > 0.45 && l > -0.55 && l < 0.35 && abs(p.x) < 0.17 {
        q = vec2f((0.5 - p.x / 0.17 * 0.5) * 0.25, (l + 0.55) / 0.9 * 0.5);
    } else if l > 3.9 && abs(ln.x) > 0.8 && abs(p.x) > 0.5 && p.y > 0.6 {
        let t = (l - 3.95) / 0.5;
        q = vec2f(0.25 + select(t, 1.0 - t, ln.x > 0.0) * 0.25, clamp((p.y - 0.6) / 0.34, 0.0, 1.0) * 0.5);
    }
    return q;
}

// Where the drawing atlas (side, front, rear, top views) covers a point.
fn car_atlas_uv(p: vec3f, ln: vec3f, kind: f32) -> vec2f {
    let K = 1.0 / 2048.0;
    if ln.z < -0.36 && ln.y < 0.8 {
        return vec2f((400.0 + p.x * 360.0) * K, 1.0 - (640.0 + 512.0 - p.y * 360.0) * K);
    }
    if ln.z > 0.36 && ln.y < 0.8 {
        return vec2f((1224.0 - p.x * 360.0) * K, 1.0 - (640.0 + 512.0 - p.y * 360.0) * K);
    }
    if ln.y > 0.6 {
        return vec2f((1024.0 + p.z * 400.0) * K, 1.0 - (1600.0 + p.x * 400.0) * K);
    }
    var zz = p.z;
    if kind > 1.5 && p.x > 0.0 {
        if zz > -0.72 && zz < 0.0 && p.y > 0.465 {
            zz = -0.72 - zz;
        } else if zz > 1.4 && zz < 2.04 && p.y > 0.54 && p.y < 0.7 {
            zz = 3.44 - zz;
        }
    } else if kind > 0.5 && p.x > 0.0 {
        if zz > -1.0 && zz < 0.16 {
            zz = -0.84 - zz;
        } else if zz > 0.9 && zz < 1.46 {
            zz = 2.36 - zz;
        }
    }
    return vec2f((1024.0 + zz * 400.0) * K, 1.0 - (630.0 - p.y * 400.0) * K);
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let C1 = m.user[0].rgb;
    let C2 = m.user[1].rgb;
    let C3 = m.user[2].rgb;
    let helmet = m.user[3].rgb;
    let tyre = m.user[4].rgb;
    let pattern = m.user[0].w;
    let has_decal = m.user[1].w;
    let gold = m.user[2].w;
    let has_atlas = m.user[3].w;
    let atlas_kind = m.user[4].w;
    let screen = m.user[5];
    let cab = m.user[6];
    let arch = m.user[7].xyz;
    let brake = i.param.x;
    let rain = i.param.y;
    let heat = i.param.z;
    let head = i.param.w;
    let time = g.camera.w;

    let custom = m.uv.x >= 16.0;
    var finish = 0;
    var style = 0;
    var tint = 0;
    if custom {
        let code = i32(m.uv.x - 16.0 + 0.5);
        finish = code % 8;
        style = (code / 8) % 8;
        tint = code / 64;
    }
    let wheel = i.color.a < 0.75;
    var flake = false;

    let z = i32(i.a.x + 0.5);
    let p = i.local;
    let ln = normalize(i.local_normal);
    let cO = clamp(i.a.y, 0.0, 1.0);
    let vD = i.a.z;
    let dist = length(i.world);
    var c = vec3f(0.02);
    var rough = 0.5;
    var metal = 0.0;
    var coat = 0.0;
    var glow = vec3f(0.0);

    // All texture reads happen up front, in uniform control flow. Canvas
    // textures are stored top row first, so v is flipped.
    let dq = car_decal_uv(p, ln);
    let aq = car_atlas_uv(p, ln, atlas_kind);
    var sq = vec2f(p.x / 0.11 + 0.5, (p.y - 0.002) / 0.066);
    if p.y >= 0.2 {
        sq = vec2f((p.x - screen.x) / screen.z + 0.5, (p.y - screen.y) / screen.w + 0.5);
    }
    var tq = aq;
    if has_atlas < 0.5 { tq = dq; }
    let sheet = textureSample(t2, s2, vec2f(tq.x, 1.0 - tq.y));
    let mask = textureSample(t3, s3, vec2f(aq.x, 1.0 - aq.y)).rgb;
    let dash = textureSample(t0, s0, vec2f(sq.x, 1.0 - sq.y)).rgb;

    // Cut-outs: discarded at the end, FXC fails on an early discard here.
    var cut = cab.w > 0.5 && z == 1 && p.z > cab.x && p.z < cab.y && abs(p.x) < cab.z && p.y > 0.3;
    if arch.z > 0.0 && (z == 1 || z == 2) && abs(p.x) > 0.55 {
        let wy = arch.z - 0.046;
        cut = cut || length(vec2f(p.z - arch.x, p.y - wy)) < arch.z || length(vec2f(p.z - arch.y, p.y - wy)) < arch.z;
    }

    if z == 0 {
        let w = sin(p.x * 900.0) * sin(p.z * 900.0 + p.y * 900.0);
        c = vec3f(0.017) + 0.006 * w * (1.0 - car_ss(1.0, 5.0, dist));
        rough = 0.38;
        coat = 0.55;
    } else if z >= 1 && z <= 3 {
        var a = C3;
        if z == 1 { a = C1; }
        if z == 2 { a = C2; }
        if z < 3 && style >= 2 {
            if style == 2 {
                if z == 1 {
                    let d = abs(p.x);
                    a = mix(C1, C2, car_ss(0.006, 0.0, abs(d - 0.13) - 0.07));
                    a = mix(a, C3, car_ss(0.004, 0.0, abs(d - 0.235) - 0.012));
                }
            } else if style == 3 {
                a = mix(C1, C2, car_ss(-0.005, 0.005, p.y - m.uv.z));
                a = mix(a, C3, car_ss(0.004, 0.0, abs(p.y - m.uv.z) - 0.012));
            } else {
                a = mix(C1, C2, car_ss(-1.5, 1.7, p.z));
            }
        } else if z < 3 && has_atlas < 0.5 && style == 0 {
            let l = p.z + 1.85;
            var f = 0.0;
            if pattern < 0.5 {
                f = car_ss(0.0, 0.012, p.y - 0.33 - 0.16 * sin(l * 0.9));
            } else if pattern < 1.5 {
                f = 1.0 - car_ss(0.0, 0.012, abs(p.x) - 0.075 - 0.02 * l);
            } else if pattern < 2.5 {
                f = step(0.5, fract((p.y * 1.3 + l * 0.55) * 1.0)) * step(1.6, l);
            } else {
                f = car_ss(0.0, 0.012, l - 2.35 - p.y * 1.1);
            }
            if pattern < 0.5 {
                if z == 1 { a = mix(C2, C1, f); } else { a = mix(C1, C2, 1.0 - f); }
            } else if pattern < 1.5 {
                if z == 1 { a = mix(C1, C2, f * step(0.35, p.y)); } else { a = C2; }
            } else if pattern < 2.5 {
                var other = C1;
                if z == 1 { other = C2; }
                a = mix(a, other, f * 0.999);
            } else {
                a = mix(C1, C2, f);
            }
            let li = car_ss(0.006, 0.0, abs(p.y - 0.33 - 0.16 * sin(l * 0.9) + 0.012) - 0.007) * step(pattern, 0.5);
            a = mix(a, C3, li);
        }
        if has_decal > 0.5 && has_atlas < 0.5 && z < 3 && dq.x >= 0.0 {
            a = mix(a, sheet.rgb, sheet.a);
        }
        var gl = 0.0;
        var lw = 0.0;
        var lr = 0.0;
        if has_atlas > 0.5 && z == 1 {
            a = mix(a, sheet.rgb, sheet.a);
            gl = mask.r;
            lw = mask.g;
            lr = mask.b;
        }
        c = a;
        rough = 0.34;
        coat = 1.0;
        if finish == 1 {
            rough = 0.7;
            coat = 0.0;
        } else if finish == 2 {
            flake = true;
            metal = 0.72;
            rough = 0.38;
            c *= 1.0 + 0.7 * (car_dn(p * 300.0) - 0.5) * (1.0 - car_ss(2.0, 9.0, dist));
        } else if finish == 3 {
            flake = true;
            metal = 0.3;
            rough = 0.26;
            let edge = pow(1.0 - clamp(dot(normalize(-i.world), (*s).normal), 0.0, 1.0), 1.5);
            c = mix(c, mix(c.brg, vec3f(1.0), 0.45), clamp(edge * 1.2, 0.0, 0.85)) + vec3f(0.025);
        } else if finish == 4 {
            metal = 1.0;
            rough = 0.04;
            coat = 0.0;
            c = c * 0.75 + vec3f(0.22);
        }
        if gl > 0.02 {
            rough = mix(rough, 0.05, gl);
            metal = 0.0;
            coat = mix(coat, 1.0, gl);
            if vD > 0.12 && gl > 0.8 {
                // cracked glass: Voronoi cell edges
                let gp = p * 15.0;
                var m1 = 9.0;
                var m2 = 9.0;
                let gi = floor(gp);
                for (var x = -1; x <= 1; x++) {
                    for (var y = -1; y <= 1; y++) {
                        for (var w = -1; w <= 1; w++) {
                            let cc = gi + vec3f(f32(x), f32(y), f32(w));
                            let rr = cc + vec3f(car_dh(cc), car_dh(cc + 7.0), car_dh(cc + 13.0));
                            let dd = length(rr - gp);
                            if dd < m1 {
                                m2 = m1;
                                m1 = dd;
                            } else {
                                m2 = min(m2, dd);
                            }
                        }
                    }
                }
                let ck = 1.0 - car_ss(0.0, 0.05, m2 - m1);
                c = mix(c, vec3f(0.55, 0.6, 0.62), ck * car_ss(0.12, 0.4, vD));
                rough = mix(rough, 0.45, car_ss(0.3, 0.8, vD));
            }
        }
        if lw > 0.02 { glow += vec3f(1.0, 0.97, 0.92) * lw * (1.1 + head * 7.0); }
        if lr > 0.02 { glow += vec3f(1.0, 0.03, 0.015) * lr * (0.55 + head * 1.2 + brake * 7.0); }
        if gold > 0.5 {
            metal = 1.0;
            rough = 0.14;
            c = mix(vec3f(1.0, 0.72, 0.22), vec3f(0.95, 0.93, 0.9), car_ss(-0.2, 0.2, sin(p.z * 3.0 + p.y * 7.0 + time * 1.5)));
        }
    } else if z == 4 {
        c = vec3f(0.021, 0.021, 0.022);
        rough = 0.82;
        let r = length(p.yz);
        c *= 0.8 + 0.5 * step(0.34, r) * fract(sin(floor(p.x * 160.0)) * 43.0);
    } else if z == 5 {
        c = vec3f(0.09, 0.09, 0.1);
        rough = 0.32;
        metal = 0.85;
    } else if z == 6 {
        c = vec3f(0.25, 0.01, 0.01);
        rough = 0.2;
        glow = vec3f(1.0, 0.02, 0.01) * (brake * 7.0 + rain * (step(0.5, fract(time * 2.0)) * 9.0) + 0.12);
    } else if z == 7 {
        c = vec3f(0.012);
        rough = 0.75;
    } else if z == 8 {
        c = vec3f(0.012, 0.016, 0.018);
        rough = 0.04;
        coat = 1.0;
    } else if z == 9 {
        c = tyre;
        rough = 0.6;
        if head > 0.5 && has_decal < 0.5 && p.y > 0.8 {
            glow = vec3f(1.0, 0.42, 0.02) * step(0.5, fract(time * 2.2 + step(0.0, p.x) * 0.5)) * 6.0;
        }
    } else if z == 10 {
        let hp = p - m.emissive_rough.rgb;
        let hh = hp.y + 0.35 * hp.z;
        c = mix(helmet, C1, car_ss(0.035, 0.037, hh));
        c = mix(c, C2, car_ss(0.0, 0.002, 0.012 - abs(hh - 0.02)));
        c = mix(c, vec3f(0.02), car_ss(-0.095, -0.1, hp.y));
        rough = 0.2;
        coat = 1.0;
    } else if z == 11 {
        c = C1;
        let l = abs(p.x);
        c = mix(c, C2, car_ss(0.12, 0.125, l) * step(0.5, p.y) * (1.0 - car_ss(0.2, 0.205, l)));
        rough = 0.85;
    } else if z == 13 {
        c = vec3f(0.05);
        rough = 0.6;
        glow = vec3f(1.0, 0.22, 0.03) * heat * heat * 5.0;
    } else if z == 14 {
        c = vec3f(0.85);
        rough = 0.03;
        metal = 1.0;
    } else if z == 15 {
        c = vec3f(0.01);
        rough = 0.15;
        if sq.x > -0.01 && sq.x < 1.01 && sq.y > -0.01 && sq.y < 1.01 {
            glow = dash * 1.5;
        } else {
            glow = vec3f(0.02, 0.045, 0.06) + vec3f(0.05, 0.12, 0.16) * step(0.92, fract(p.x * 38.0)) * step(0.5, fract(p.y * 60.0));
        }
    } else if z == 16 {
        c = vec3f(0.8);
    } else if z == 17 {
        c = vec3f(0.7);
        rough = 0.1;
        glow = vec3f(1.0, 0.96, 0.88) * (0.3 + head * 6.0);
    }

    if tint > 0 {
        var glass = f32(z == 8);
        if has_atlas > 0.5 && z == 1 { glass = mask.r; }
        if glass > 0.02 {
            var t = vec3f(0.001);
            if tint == 2 { t = vec3f(0.01, 0.07, 0.24); }
            if tint == 3 { t = vec3f(0.3, 0.18, 0.03); }
            c = mix(c, t, glass * 0.85);
            if tint > 1 { metal = mix(metal, 0.45, glass); }
        }
    }
    if custom && wheel && m.color.a > 0.5 && z != 4 && z != 7 && z != 9 && z != 13 {
        c = m.color.rgb;
        metal = 0.6;
        rough = 0.3;
        coat = 0.0;
    }
    // brake calipers are part of a road car's body
    if custom && !wheel && m.uv.y >= 0.0 && z == 10 && has_atlas > 0.5 && p.y < 0.75 && abs(p.x) > 0.5 {
        let n = u32(m.uv.y + 0.5);
        c = pow(vec3f(f32(n >> 16u), f32((n >> 8u) & 255u), f32(n & 255u)) / 255.0, vec3f(2.2));
        rough = 0.3;
        coat = 1.0;
    }

    if vD > 0.01 && z != 4 {
        // scratches and chipped paint
        let k = clamp(vD, 0.0, 1.0);
        let a1 = car_dn(vec3f(p.x * 3.0, p.y * 190.0 + p.x * 22.0, p.z * 5.0));
        let a2 = car_dn(vec3f(p.x * 5.0, p.y * 420.0 - p.z * 30.0, p.z * 9.0));
        let b1 = car_dn(p * 17.0) * 0.6 + car_dn(p * 53.0) * 0.4;
        let lines = car_ss(0.80 - 0.16 * k, 0.90 - 0.12 * k, a1) + 0.7 * car_ss(0.84 - 0.14 * k, 0.94, a2);
        let ch = car_ss(1.06 - k * 0.52, 1.12 - k * 0.46, b1 + k * 0.18);
        let sc = clamp(lines * car_ss(0.04, 0.3, k), 0.0, 1.0);
        c = mix(c, vec3f(0.34, 0.345, 0.35), sc * 0.75);
        c = mix(c, vec3f(0.42, 0.43, 0.44) * (0.7 + 0.5 * car_dn(p * 90.0)), ch);
        coat *= 1.0 - 0.75 * max(sc, ch);
        rough = mix(rough, 0.42, max(sc, ch));
        metal = mix(metal, 0.7, ch * 0.8);
        glow *= 1.0 - step(0.5, vD);
        c *= 1.0 - 0.3 * k * car_dn(p * 9.0);
    }

    if vD > 0.03 {
        // crumpled sheet metal
        let q = p * vec3f(9.0, 13.0, 8.0);
        let a = abs(car_dn(q) - 0.5) * 2.0;
        let b = abs(car_dn(q * 2.3 + 17.0) - 0.5) * 2.0;
        let e1 = 0.02;
        let grad = vec3f(
            abs(car_dn(q + vec3f(e1 * 9.0, 0.0, 0.0)) - 0.5) * 2.0 - a,
            abs(car_dn(q + vec3f(0.0, e1 * 9.0, 0.0)) - 0.5) * 2.0 - a,
            abs(car_dn(q + vec3f(0.0, 0.0, e1 * 9.0)) - 0.5) * 2.0 - a)
            * 4.0
            + vec3f(b - 0.5, car_dn(q * 2.3 + 41.0) - 0.5, car_dn(q * 2.3 + 73.0) - 0.5) * 0.5;
        let kd = car_ss(0.03, 0.55, vD) * 0.62;
        (*s).normal = normalize((*s).normal + grad * kd);
        (*s).clearcoat_normal = (*s).normal;
    } else if dist < 9.0 {
        // orange peel, added in view space
        let q = p * 70.0;
        let peel = (vec3f(car_dn(q), car_dn(q + 19.0), car_dn(q + 43.0)) - 0.5) * 0.018 * (1.0 - dist / 9.0);
        (*s).clearcoat_normal = normalize((*s).clearcoat_normal + (vec4f(peel, 0.0) * g.view).xyz);
    }

    (*s).base = vec4f(c * mix(0.35, 1.0, cO), 1.0);
    (*s).roughness = rough;
    (*s).metalness = metal;
    (*s).emissive = glow;
    (*s).clearcoat = coat;
    (*s).diffuse_scale = vec3f(cO);
    (*s).specular_scale = mix(0.25, 1.0, cO);
    (*s).clearcoat_scale = mix(0.15, 1.0, cO);

    if g.fog_sun.w > 0.5 && m.user[7].w > 0.5 && (coat > 0.5 || metal > 0.5) {
        // the player's car mirrors its surroundings
        let v = normalize(-i.world);
        let n = (*s).normal;
        let r = reflect(-v, n);
        let seen = textureSampleLevel(probe_map, env_sampler, vec3f(-r.x, r.y, r.z), 0.0).rgb;
        if metal > 0.5 && !flake {
            (*s).specular_override = vec4f(seen * (*s).base.rgb * mix(0.3, 1.0, cO), 1.0);
        } else {
            let fr = min(0.62, 0.04 + 0.96 * pow(1.0 - max(dot(v, n), 0.0), 5.0));
            (*s).specular_scale *= 0.4;
            (*s).clearcoat_override = vec4f(seen * fr * coat * mix(0.2, 1.0, cO), 1.0);
        }
    }
    if cut { discard; }
}

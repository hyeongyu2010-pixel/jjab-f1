// People of the city. a.x: limb (0 body, 1 leg, 2 arm, 3 head), a.y: zone,
// a.z: side. Instance color: top. param: gait phase, stride angle, pose
// (0 upright, 1 phone, 2 running, 3 startled, 4 lying), seed.

fn ct_hash(s: f32, k: f32) -> f32 {
    return fract(sin(s * 91.7 + k * 37.3) * 43758.55);
}

// Turns (y, z) about a pivot: positive swings the lower end forward (-z).
fn ct_swing(v: ptr<function, VertexData>, py: f32, pz: f32, a: f32) {
    let c = cos(a);
    let s = sin(a);
    let y = (*v).position.y - py;
    let z = (*v).position.z - pz;
    (*v).position.y = py + y * c - z * s;
    (*v).position.z = pz + y * s + z * c;
    let n = (*v).normal;
    (*v).normal.y = n.y * c - n.z * s;
    (*v).normal.z = n.y * s + n.z * c;
}

fn ct_roll(v: ptr<function, VertexData>, px: f32, py: f32, a: f32) {
    let c = cos(a);
    let s = sin(a);
    let x = (*v).position.x - px;
    let y = (*v).position.y - py;
    (*v).position.x = px + x * c - y * s;
    (*v).position.y = py + x * s + y * c;
    let n = (*v).normal;
    (*v).normal.x = n.x * c - n.y * s;
    (*v).normal.y = n.x * s + n.y * c;
}

fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let limb = (*v).a.x;
    let zone = (*v).a.y;
    let side = (*v).a.z;
    let phase = inst.param.x;
    let stride = inst.param.y;
    let pose = inst.param.z;
    let seed = inst.param.w;
    let run = f32(pose > 1.5 && pose < 2.5);

    // clothes this person does not wear fold away inside the body
    let woman = ct_hash(seed, 1.0) < 0.5;
    let long_hair = woman && ct_hash(seed, 2.0) < 0.7;
    let skirt = woman && ct_hash(seed, 3.0) < 0.34;
    let bag = ct_hash(seed, 4.0) < 0.3;
    if (zone == 5.0 && !long_hair) || (zone == 6.0 && !skirt) || (zone == 7.0 && !bag)
        || (zone == 8.0 && !(pose > 0.5 && pose < 1.5)) {
        (*v).position = vec3f(0.0, 1.1, 0.0);
        return;
    }
    if woman && limb == 0.0 && zone == 0.0 {
        (*v).position.x *= mix(1.0, 0.9, smoothstep(1.0, 1.4, (*v).position.y));
    }

    let t = g.camera.w + seed * 40.0;
    let swing = sin(phase) * stride;
    if limb == 1.0 {
        let own = swing * side;
        let lift = max(0.0, cos(phase) * side);
        let knee = -lift * stride * (1.5 + run * 0.9) - 0.05;
        // the shin follows the knee, softly around the joint
        ct_swing(v, 0.5, 0.0, knee * smoothstep(0.58, 0.42, (*v).position.y));
        ct_swing(v, 0.92, 0.0, own * smoothstep(1.0, 0.8, (*v).position.y));
    } else if limb == 2.0 {
        let px = side * 0.19;
        var shoulder = -swing * side * 0.85;
        var elbow = 0.18 + stride * 0.4;
        if run > 0.5 { elbow = 1.5; }
        if pose > 0.5 && pose < 1.5 && side > 0.0 {
            shoulder = 0.42;
            elbow = 1.75;
        }
        if pose > 2.5 && pose < 3.5 {
            shoulder = 1.2;
            elbow = 1.5;
        }
        ct_swing(v, 1.15, 0.01, elbow * smoothstep(1.22, 1.08, (*v).position.y));
        ct_swing(v, 1.41, 0.005, shoulder);
        ct_roll(v, px, 1.41, side * (0.05 + 0.9 * f32(pose > 3.5)));
    } else if zone == 6.0 {
        // the hem opens with the stride
        (*v).position.z *= 1.0 + abs(swing) * 1.1 * smoothstep(1.0, 0.5, (*v).position.y);
    }
    if limb == 3.0 && pose > 0.5 && pose < 1.5 {
        ct_swing(v, 1.5, 0.01, -0.42);
    }
    // the body sinks as the legs open, and breathes when still
    (*v).position.y -= 0.88 * (1.0 - cos(swing));
    if limb != 1.0 {
        (*v).position.z -= run * 0.12 * max(0.0, (*v).position.y - 0.9);
        (*v).position.y += sin(t * 1.7) * 0.003;
    }
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let zone = round(i.a.y);
    let seed = i.param.w;
    var c = (*s).base.rgb;
    let tone = ct_hash(seed, 5.0);
    let skin = mix(vec3f(0.62, 0.39, 0.27), vec3f(0.42, 0.24, 0.15), smoothstep(0.55, 1.0, tone))
        * mix(1.0, 0.4, step(0.94, tone));
    let h = ct_hash(seed, 6.0);
    let hair = mix(vec3f(0.013, 0.011, 0.01), vec3f(0.09, 0.045, 0.02), step(0.72, h) * h);
    let grey = step(0.93, ct_hash(seed, 7.0));
    var rough = 0.85;
    if zone == 1.0 || zone == 6.0 {
        let k = ct_hash(seed, 8.0);
        c = mix(vec3f(0.02, 0.024, 0.035), vec3f(0.05, 0.08, 0.15), step(0.35, k));
        c = mix(c, vec3f(0.28, 0.24, 0.18), step(0.72, k));
        c = mix(c, vec3f(0.12, 0.12, 0.125), step(0.86, k));
        // bare legs under a skirt
        if zone == 1.0 && ct_hash(seed, 1.0) < 0.5 && ct_hash(seed, 3.0) < 0.34 {
            c = skin;
        }
    } else if zone == 2.0 {
        c = skin;
        // eyes and mouth, enough to tell where the face is
        let p = i.local;
        if p.z < -0.06 && i.a.x == 3.0 {
            let eye = max(abs(abs(p.x) - 0.03) / 0.013, abs(p.y - 1.675) / 0.006);
            c = mix(c, vec3f(0.02), 1.0 - smoothstep(0.7, 1.1, eye));
            let lip = max(abs(p.x) / 0.022, abs(p.y - 1.605) / 0.005);
            c = mix(c, c * vec3f(0.75, 0.45, 0.42), 1.0 - smoothstep(0.7, 1.1, lip));
        }
        rough = 0.6;
    } else if zone == 3.0 || zone == 5.0 {
        c = mix(hair, vec3f(0.3), grey);
        rough = 0.6;
    } else if zone == 4.0 {
        c = mix(vec3f(0.02), vec3f(0.6), step(0.6, ct_hash(seed, 9.0)));
    } else if zone == 7.0 {
        c = mix(vec3f(0.03, 0.035, 0.05), vec3f(0.25, 0.12, 0.05), step(0.6, ct_hash(seed, 10.0)));
    } else if zone == 8.0 {
        c = vec3f(0.01);
        rough = 0.2;
    } else {
        // an open jacket over a light shirt for some
        let p = i.local;
        if ct_hash(seed, 11.0) < 0.35 && p.z < -0.02 && abs(p.x) < 0.035 + (p.y - 1.0) * 0.07 && i.a.x == 0.0 {
            c = vec3f(0.55, 0.56, 0.57);
        }
    }
    (*s).base = vec4f(c, 1.0);
    (*s).roughness = rough;
}

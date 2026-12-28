// Racing line (fx.js), unlit and alpha blended. uv: distance along, side -1..1;
// a.x: target speed there; user[0]: car speed, car distance, track length.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let uV = m.user[0].x;
    let uS = m.user[0].y;
    let uL = m.user[0].z;
    let x = i.uv.x - uS + uL;
    let a = x - uL * floor(x / uL);
    if a < 4.0 || a > 210.0 {
        discard;
    }
    let v = i.a.x;
    let need = (uV * uV - v * v) / (2.0 * max(a, 6.0));
    var c = mix(vec3f(0.05, 0.7, 0.22), vec3f(1.0, 0.72, 0.05), smoothstep(3.0, 20.0, need));
    c = mix(c, vec3f(1.0, 0.08, 0.03), smoothstep(24.0, 40.0, need));
    let chevron = step(0.32, fract(i.uv.x / 5.0));
    let alpha = chevron * 0.62 * smoothstep(4.0, 16.0, a) * (1.0 - smoothstep(120.0, 210.0, a))
        * (1.0 - smoothstep(0.75, 1.0, abs(i.uv.y)));
    (*s).base = vec4f(c * 1.6, alpha);
    (*s).emissive = vec3f(0.0);
    (*s).unlit = true;
    (*s).fog = false;
}

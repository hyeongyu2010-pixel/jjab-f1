// A head lamp's cone of light in fog or snow (additive, unlit).
// uv.y runs from the lamp (0) to the far end. user[0].x: strength.

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let v = normalize(-i.world);
    // soft silhouette: fade where the cone is seen edge on
    let facing = mix(0.25, 1.0, abs(dot(normalize(i.normal), v)));
    let t = i.uv.y;
    let a = m.user[0].x * pow(1.0 - t, 2.6) * smoothstep(0.0, 0.06, t) * facing * facing;
    (*s).base = vec4f(vec3f(1.0, 0.94, 0.82) * a, 1.0);
    (*s).emissive = vec3f(0.0);
}

// Trees (scenery.js 'leaf'), alpha tested, double sided. a.x: 0 bark, else
// leaf-card brightness .56..1; param: hash, instance world x, z.
// textures: 0 leaf card.

fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let t = g.camera.w;
    let p = (*v).position;
    let ip = inst.param.yz;
    let sway = sin(t * 1.3 + ip.x * 0.13 + p.y * 0.3) * 0.012 * p.y;
    var q = p + vec3f(sway, 0.0, sway * 0.7);
    if (*v).a.x > 0.5 {
        q += (*v).normal * sin(t * 3.1 + p.x * 4.0 + ip.y) * 0.018;
    }
    (*v).position = q;
}

fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let f = i.a.x;
    // No flip on back faces.
    (*s).normal = normalize(i.normal);
    if f > 0.5 {
        let h = i.param.x;
        let tint = vec3f(0.78 + 0.42 * h, 0.82 + 0.26 * fract(h * 7.0), 0.72 + 0.42 * fract(h * 13.0))
            * (0.82 + 0.36 * fract(h * 29.0));
        let c = (*s).base.rgb * tint * (0.22 + 0.98 * smoothstep(0.56, 1.0, f));
        (*s).base = vec4f(c, (*s).base.a);
        // Light shining through the canopy.
        let back = pow(max(dot(normalize(i.world), g.sun.xyz), 0.0), 3.0);
        (*s).emissive += c * back * 1.2 * vec3f(1.0, 0.93, 0.55);
    } else {
        (*s).base = vec4f(0.085, 0.066, 0.048, 1.0);
    }
}

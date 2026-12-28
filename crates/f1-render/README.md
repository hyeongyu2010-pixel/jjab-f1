# f1-render

The game's wgpu renderer. Engine independent; `f1-game/src/gpu.rs` plugs it
into the engine's GPU hook. See `f1-game/src/demo.rs` for working calls.

## Frame

    r.clear_frame();                       // draw list and canvas
    r.draw(mesh, material, transform);     // DMat4, world space in f64
    r.views = vec![View { camera, ..Default::default() }];
    // the hook then calls r.render(target, dt)

## 3D

- `add_mesh(MeshData)` / `update_mesh` / `remove_mesh`: `Vertex` (linear color),
  optional `Extra` and `Skin` streams, CCW front faces. Keep vertices local and
  put the position in the transform.
- `add_texture(TextureData)`, `add_material(Material)`, `material_mut`.
  `Material::standard(linear_rgb, roughness, metalness)`; `material::hex_linear`.
- `draw_item(DrawItem)` (color, param, view mask), `draw_skinned(item, bones)`,
  `add_instances(&[Lod], &[Instance])` + `draw_instances(set)`.
- `add_shader(wgsl)`: `vertex_hook` / `surface_hook`, types in
  `src/shaders/mesh.wgsl`. Shader positions are camera relative.
- `look` (sun, clouds, haze) rebakes the sky when changed. `split` + two views
  for split screen. `scene = false` for pure 2D screens. `set_quality`.
- `fx::Fx`: particles, skid marks, racing line.

## 2D (`r.canvas`)

Logical units, origin top left; `set_scale(pixels_per_unit)` before
`clear_frame`. Colors are sRGB and blend like a browser canvas.

- `fill_rect`, `round_rect`, `stroke_rect`, `circle`, `fill_path`,
  `stroke_path` with `Paint::{Solid, Linear, Radial}` (`Color` converts).
- `add_font(ttf_bytes) -> FontId`, `text(font, em_size, baseline, str, paint)`,
  `measure`. `add_image(w, h, rgba) -> ImageId`, `image`, `image_part`.
- `save`/`restore`, `translate`, `rotate`, `scale`, `global_alpha`,
  `clip_rect(pos, size, radius)`.

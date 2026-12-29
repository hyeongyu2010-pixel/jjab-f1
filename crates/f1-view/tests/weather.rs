//! The weather shader variants are valid WGSL (no GPU needed).

use f1_scenery::Shader;
use f1_view::weather::decorate;

fn valid(name: &str, hooks: &str) {
    for extra in [false, true] {
        let source = f1_render::shaders::mesh_module(hooks, extra, false);
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
    }
}

#[test]
fn weather_variants_are_valid() {
    let scenery = |s| f1_scenery::shaders::source(s).expect("hook");
    let bases = [
        ("standard", ""),
        ("road", scenery(Shader::Road)),
        ("terrain", scenery(Shader::Terrain)),
        ("leaf", scenery(Shader::Leaf)),
        ("rock", scenery(Shader::Rock)),
        ("cactus", scenery(Shader::Cactus)),
        ("grass", scenery(Shader::Grass)),
        ("mountains", scenery(Shader::Mountains)),
        ("car", f1_gen::shaders::CAR),
    ];
    for (name, base) in bases {
        valid(name, &decorate(base).expect("weather variant"));
    }
    valid("precip", include_str!("../src/shaders/precip.wgsl"));
    valid("beam", include_str!("../src/shaders/beam.wgsl"));
    valid("spray", include_str!("../src/shaders/spray.wgsl"));
    valid("glow", include_str!("../src/shaders/glow.wgsl"));
}

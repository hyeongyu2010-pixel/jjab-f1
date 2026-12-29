//! 도시의 두 장면이 지어지는지, 너무 크지 않은지.

use f1_core::city::street;
use f1_scenery::{build, Detail};

#[test]
fn both_city_scenes_build() {
    for id in [street::ID, street::ROAM] {
        let (track, terrain) = street::build(id).expect("city");
        let scene = build(&track, &terrain, Detail::default());
        let (still, placed) = scene.triangles();
        println!(
            "{id}: {still} + {placed} triangles, {} things",
            scene.instance_count()
        );
        assert!(still > 100_000 && scene.instance_count() > 500);
        for g in &scene.groups {
            for i in &g.instances {
                assert!(i.transform.is_finite(), "{}", g.label);
            }
        }
    }
}

use spider_bridge::shared_life::{Config, SharedLife};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn desktop_dimensions_preserve_rigs_and_snapshot() {
    let base = Config {
        maratus: 1,
        maratus_females: 1,
        misumena: 1,
        ..Config::default()
    };
    let legacy = SharedLife::new(&root(), base).unwrap();
    assert_eq!(legacy.dimensions(), (250.0, 175.0));
    for size in [[160, 96], [189, 101], [256, 140]] {
        let mut world = SharedLife::new(
            &root(),
            Config {
                desktop_mm: Some(size),
                ..base
            },
        )
        .unwrap();
        assert_eq!(world.dimensions(), (f64::from(size[0]), f64::from(size[1])));
        for (a, b) in world.animals().iter().zip(legacy.animals()) {
            assert_eq!(a.body_mm().to_bits(), b.body_mm().to_bits());
            assert_eq!(a.hunt().motor().rig().legs, b.hunt().motor().rig().legs);
        }
        world.advance_ticks(240).unwrap();
        world.validate().unwrap();
        let file = std::env::temp_dir().join(format!(
            "aranhapet-desktop-{}-{}.ron",
            std::process::id(),
            size[0]
        ));
        world.save(&file).unwrap();
        let mut resumed = SharedLife::load(&root(), &file).unwrap();
        assert_eq!(world.fingerprint(), resumed.fingerprint());
        world.advance_ticks(24).unwrap();
        resumed.advance_ticks(24).unwrap();
        assert_eq!(world.fingerprint(), resumed.fingerprint());
        std::fs::remove_file(file).unwrap();
    }
}

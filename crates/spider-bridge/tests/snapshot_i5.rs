// I5: direct checkpoint continuation and explicit ecological interventions.
use spider_bridge::{
    procedural_hunt::HuntPhase,
    shared_life::{Config, Encounter, SharedLife},
};
use spider_core::Vec2;
use spider_eco::ground::Kind;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static SEQ: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "aranhapet-i5-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn file(&self) -> PathBuf {
        self.0.join("world.ron")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn roundtrip(world: &mut SharedLife, ticks: u64) {
    let tmp = Temp::new();
    world.save(&tmp.file()).unwrap();
    let content = fs::read_to_string(tmp.file()).unwrap();
    assert!(content.contains("version:4") && content.contains("payload:"));
    let mut restored = SharedLife::load(&root(), &tmp.file()).unwrap();
    assert_eq!(world.fingerprint(), restored.fingerprint());
    for _ in 0..ticks {
        world.step().unwrap();
        restored.step().unwrap();
        assert_eq!(world.fingerprint(), restored.fingerprint());
    }
}

#[test]
fn direct_snapshot_keeps_group_memory_and_hidden_motor_state() {
    let mut world = SharedLife::new(
        &root(),
        Config {
            seed: 913,
            phidippus: 2,
            trochosa: 2,
            ..Config::default()
        },
    )
    .unwrap();
    world.advance_ticks(240 * 35 + 3).unwrap();
    roundtrip(&mut world, 96);
}

#[test]
fn direct_snapshot_during_active_capture_skill() {
    let mut world = SharedLife::new(&root(), Config::default()).unwrap();
    for _ in 0..(120 * 240) {
        world.step().unwrap();
        if world.animals().iter().any(|a| {
            matches!(
                a.hunt().phase(),
                HuntPhase::Flight | HuntPhase::Lunge | HuntPhase::Feed
            )
        }) {
            roundtrip(&mut world, 96);
            return;
        }
    }
    panic!("no active hunt skill reached in reference world");
}

#[test]
fn direct_snapshot_during_social_encounter() {
    let mut world = SharedLife::new(
        &root(),
        Config {
            prey: false,
            water: false,
            encounter: Encounter::Face,
            ..Config::default()
        },
    )
    .unwrap();
    world.advance_ticks(53).unwrap();
    roundtrip(&mut world, 120);
}

#[test]
fn introduced_prey_and_invalid_commands_are_persistent() {
    let mut world = SharedLife::new(
        &root(),
        Config {
            prey: false,
            ..Config::default()
        },
    )
    .unwrap();
    world.advance_ticks(23).unwrap();
    let before = world.fingerprint();
    assert!(world
        .introduce_insect(Kind::Ant, Vec2::new(1000.0, 0.0), 0.0)
        .is_err());
    assert_eq!(before, world.fingerprint());
    let id = world
        .introduce_insect(Kind::Ant, Vec2::new(0.0, -20.0), 1.0)
        .unwrap();
    assert_eq!(world.insects()[0].id, id);
    assert_eq!(world.totals().spawned, 1);
    roundtrip(&mut world, 120);
}

#[test]
fn damaged_snapshot_is_rejected_without_replay() {
    let world = SharedLife::new(&root(), Config::default()).unwrap();
    let tmp = Temp::new();
    world.save(&tmp.file()).unwrap();
    let raw = fs::read_to_string(tmp.file()).unwrap();
    let damaged = raw.replacen("version:4", "version:99", 1);
    assert_ne!(raw, damaged);
    fs::write(tmp.file(), damaged).unwrap();
    assert!(SharedLife::load(&root(), &tmp.file()).is_err());
    let start = raw.find("checksum:").unwrap() + "checksum:".len();
    let end = start + raw[start..].find(',').unwrap();
    let mut damaged = raw;
    damaged.replace_range(start..end, "0");
    fs::write(tmp.file(), damaged).unwrap();
    assert!(SharedLife::load(&root(), &tmp.file()).is_err());
}

#[test]
fn terminal_state_stays_terminal_after_snapshot() {
    let mut world = SharedLife::new(
        &root(),
        Config {
            prey: false,
            water: false,
            phidippus: 1,
            trochosa: 0,
            ..Config::default()
        },
    )
    .unwrap();
    world.advance_ticks(240 * 900).unwrap();
    assert!(world.animals()[0].vitality().death.is_some());
    roundtrip(&mut world, 24);
}

#[test]
fn migrate_real_i4_checkpoint_then_restore_directly() {
    let tmp = Temp::new();
    fs::write(tmp.file(), r#"(version:3,config:(seed:913,prey:true,water:true,prey_spacing:1,encounter:Normal,phidippus:2,trochosa:2),tick:28800,fingerprint:6427357360588807806)"#).unwrap();
    let mut world = SharedLife::load(&root(), &tmp.file()).unwrap();
    assert_eq!(world.tick(), 28_800);
    assert_eq!(world.animals().len(), 4);
    roundtrip(&mut world, 24);
}

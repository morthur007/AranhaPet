use spider_bridge::{
    functional_profile::{
        Availability, FunctionalProfile, HuntingStyle, Priority, Skill, TargetPace,
    },
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const NAMES: [&str; 3] = [
    "phidippus_regius",
    "trochosa_ruricola",
    "latrodectus_occidentalis",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn source(name: &str) -> String {
    fs::read_to_string(root().join(format!("species/functional/{name}.ron"))).unwrap()
}

fn profile(name: &str) -> FunctionalProfile {
    FunctionalProfile::load(&root().join(format!("species/functional/{name}.ron"))).unwrap()
}

fn rig(name: &str, length: f64) -> (Morphology, ResearchRig) {
    let r = root();
    let m = Morphology::load(&r.join(format!("species/morphology/{name}.ron"))).unwrap();
    let model = RigModel::load(&r.join(format!("species/rigs/{name}.ron"))).unwrap();
    let limits = AuditLimits::load(&r.join("species/biomechanics/generic.ron")).unwrap();
    let rig = ResearchRig::build(&m, &model, length, limits).unwrap();
    (m, rig)
}

fn near(a: f64, b: f64) {
    assert!(
        (a - b).abs() < 1e-8 * a.abs().max(b.abs()).max(1.0),
        "{a} != {b}"
    );
}

fn rejects(name: &str, from: &str, to: &str) {
    let text = source(name);
    assert!(text.contains(from), "missing test replacement: {from}");
    let bad = text.replacen(from, to, 1);
    assert!(
        FunctionalProfile::parse(&bad).is_err(),
        "accepted invalid profile: {from} -> {to}"
    );
    assert!(ron::from_str::<FunctionalProfile>(&bad).is_err());
}

#[test]
fn all_profiles_match_real_rigs_and_have_explicit_skill_scope() {
    for name in NAMES {
        let p = profile(name);
        let (m, rig) = rig(name, REFERENCE_L);
        let units = p.units_for(&m, &rig, 0.4).unwrap();
        let walk = p
            .ground()
            .canonical(TargetPace::Walk, units)
            .unwrap()
            .values();
        near(walk.speed, p.ground().walk_bl_s * REFERENCE_L);
        assert_eq!(p.scientific_name(), m.scientific_name);
        assert_eq!(p.family(), m.family);
        assert_eq!(Skill::ALL.len(), 26);
        for &s in Skill::ALL {
            let expected = match p.priority(s) {
                Priority::Disabled => Availability::Disabled,
                Priority::Deferred => Availability::Deferred,
                _ => Availability::AwaitingCertification,
            };
            assert_eq!(p.availability(s), expected);
        }
        println!(
            "{} style={:?} L={} R_max={} ground={:?} jump={:?} silk={:?}",
            p.scientific_name(),
            p.style(),
            rig.body_length_u,
            rig.r_max,
            p.ground(),
            p.jump(),
            p.silk()
        );
        for &s in Skill::ALL {
            println!("{s:?}: {:?} / {:?}", p.priority(s), p.availability(s));
        }
    }
}

#[test]
fn specializations_and_h5_requirements_remain_distinct() {
    let salt = profile(NAMES[0]);
    let wolf = profile(NAMES[1]);
    let widow = profile(NAMES[2]);
    assert_eq!(salt.style(), HuntingStyle::VisualPounce);
    assert_eq!(wolf.style(), HuntingStyle::GroundPursuit);
    assert_eq!(widow.style(), HuntingStyle::WebAmbush);
    for s in [Skill::JumpTo, Skill::Pounce, Skill::EscapeJump] {
        assert_eq!(salt.priority(s), Priority::Primary);
        assert_eq!(wolf.availability(s), Availability::Disabled);
        assert_eq!(widow.availability(s), Availability::Disabled);
    }
    for s in [Skill::BuildWeb, Skill::TraverseWeb, Skill::RepairWeb] {
        assert_eq!(widow.priority(s), Priority::Primary);
        assert_eq!(salt.priority(s), Priority::Disabled);
        assert_eq!(wolf.priority(s), Priority::Disabled);
    }
    assert_eq!(salt.availability(Skill::SafetySilk), Availability::Deferred);
    assert_eq!(wolf.priority(Skill::GroundPounce), Priority::Primary);
    assert_eq!(widow.priority(Skill::RunTo), Priority::Limited);
    assert!(wolf.ground().run_bl_s > salt.ground().run_bl_s);
    assert!(salt.ground().run_bl_s > widow.ground().run_bl_s);
    let j = salt.jump().unwrap();
    near(j.hunt_min_bl, 2.0);
    near(j.hunt_desired_bl, 3.0);
    near(j.experimental_bl, 5.0);
    near(j.effective_walk_ratio_min, 5.0);
    near(j.effective_walk_ratio_desired[0], 10.0);
    near(j.effective_walk_ratio_desired[1], 15.0);
    assert!(j.require_faster_than_run && j.require_real_capture);
    assert!(wolf.jump().is_none() && widow.jump().is_none());
    assert!(salt.silk().is_none() && wolf.silk().is_none());
    assert!(widow.silk().is_some());
}

#[test]
fn linear_targets_scale_with_body_length_not_reach_or_pixels() {
    for name in NAMES {
        let p = profile(name);
        let (m, a) = rig(name, REFERENCE_L);
        let (_, b) = rig(name, 2.0 * REFERENCE_L);
        let u = p.units_for(&m, &a, 0.4).unwrap();
        let v = p.units_for(&m, &b, 0.2).unwrap();
        for pace in [TargetPace::Creep, TargetPace::Walk, TargetPace::Run] {
            let ca = p.ground().canonical(pace, u).unwrap();
            let cb = p.ground().canonical(pace, v).unwrap();
            near(cb.values().speed, 2.0 * ca.values().speed);
            near(cb.values().acceleration, 2.0 * ca.values().acceleration);
            near(cb.values().braking, 2.0 * ca.values().braking);
            near(
                u.canonical_to_pixels(ca).unwrap().values().speed,
                v.canonical_to_pixels(cb).unwrap().values().speed,
            );
        }
        assert!(p.units_for(&m, &a, f64::NAN).is_err());
    }
}

#[test]
fn identity_and_personality_are_separate() {
    let p = profile(NAMES[0]);
    let (m, a) = rig(NAMES[0], REFERENCE_L);
    let (other, b) = rig(NAMES[1], REFERENCE_L);
    assert!(p.units_for(&other, &b, 0.4).is_err());
    assert!(p.units_for(&m, &b, 0.4).is_err());
    let wrong_family = source(NAMES[0]).replace("Salticidae", "Lycosidae");
    assert!(FunctionalProfile::parse(&wrong_family).is_err());
    for name in ["generic", "bold", "shy"] {
        let text =
            fs::read_to_string(root().join(format!("species/temperament/{name}.ron"))).unwrap();
        let _temperament = spider_brain::Temperament::load(&text).unwrap();
        // Profile construction and conversion never receive the temperament.
        assert_eq!(profile(NAMES[0]), p);
        assert!(p.units_for(&m, &a, 0.4).is_ok());
    }
    rejects(
        NAMES[0],
        "style: VisualPounce,",
        "style: VisualPounce, temperament: Bold,",
    );
    rejects(
        NAMES[0],
        "style: VisualPounce,",
        "style: VisualPounce, certified: true,",
    );
}

#[test]
fn malformed_scope_and_numeric_targets_fail_closed() {
    rejects(NAMES[0], "(skill: Rest, priority: Primary),", "");
    rejects(
        NAMES[0],
        "(skill: Rest, priority: Primary),",
        "(skill: Rest, priority: Primary), (skill: Rest, priority: Primary),",
    );
    rejects(
        NAMES[0],
        "(skill: WalkTo, priority: Primary)",
        "(skill: WalkTo, priority: Disabled)",
    );
    rejects(
        NAMES[1],
        "(skill: JumpTo, priority: Disabled)",
        "(skill: JumpTo, priority: Primary)",
    );
    rejects(
        NAMES[2],
        "(skill: RunTo, priority: Limited)",
        "(skill: RunTo, priority: Primary)",
    );
    rejects(NAMES[0], "creep_bl_s: 0.09", "creep_bl_s: -0.09");
    rejects(NAMES[0], "walk_bl_s: 0.27", "walk_bl_s: 1.5");
    rejects(NAMES[0], "braking_bl_s2: 0.9", "braking_bl_s2: 0.0");
    rejects(NAMES[0], "run_bout_s: 8.0", "run_bout_s: NaN");
    rejects(NAMES[0], "moving_yaw_rad_s: 0.12", "moving_yaw_rad_s: 0.5");
    rejects(NAMES[2], "reserve_bl: 40.0", "reserve_bl: 10.0");
    rejects(
        NAMES[2],
        "regeneration_bl_s: 0.01",
        "regeneration_bl_s: 0.2",
    );
    rejects(
        NAMES[0],
        "origin: EngineeringHypothesis",
        "origin: ProjectRequirement",
    );
}

#[test]
fn jump_gate_cannot_be_weakened_by_profile_data() {
    rejects(NAMES[0], "hunt_min_bl: 2.0", "hunt_min_bl: 1.99");
    rejects(NAMES[0], "hunt_desired_bl: 3.0", "hunt_desired_bl: 2.9");
    rejects(NAMES[0], "experimental_bl: 5.0", "experimental_bl: 4.9");
    rejects(
        NAMES[0],
        "effective_walk_ratio_min: 5.0",
        "effective_walk_ratio_min: 4.9",
    );
    rejects(NAMES[0], "(10.0, 15.0)", "(10.0, 14.9)");
    rejects(
        NAMES[0],
        "require_faster_than_run: true",
        "require_faster_than_run: false",
    );
    rejects(
        NAMES[0],
        "require_real_capture: true",
        "require_real_capture: false",
    );
}

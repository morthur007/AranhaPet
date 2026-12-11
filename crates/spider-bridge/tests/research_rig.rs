use spider_bridge::{
    morphology::{Length, Morphology},
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::vec3::Vec3;
use std::path::{Path, PathBuf};

const NAMES: [&str; 3] = [
    "phidippus_regius",
    "trochosa_ruricola",
    "latrodectus_occidentalis",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> (Morphology, RigModel, AuditLimits) {
    let root = root();
    let morphology =
        Morphology::load(&root.join(format!("species/morphology/{name}.ron"))).unwrap();
    let model = RigModel::load(&root.join(format!("species/rigs/{name}.ron"))).unwrap();
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).unwrap();
    (morphology, model, limits)
}

fn close(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0),
        "{a} != {b}"
    );
}

#[test]
fn all_three_neutral_rigs_preserve_lengths_and_pass_spatial_gates() {
    let mut reaches = Vec::new();
    for name in NAMES {
        let (m, model, limits) = fixture(name);
        let original = m.clone();
        let rig = ResearchRig::build(&m, &model, REFERENCE_L, limits)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(m, original);
        assert_eq!(rig.legs.len(), 8);
        assert_eq!(rig.frame.legs.len(), 8);
        assert!(rig.frame.issues.is_empty());
        assert!(rig.evidence.min_capsule_gap >= 6.0);
        assert!(rig.evidence.min_reach >= 8.0);
        assert!(rig.evidence.min_body_gap > 0.0);
        assert!(rig.evidence.min_body_floor > 0.0);
        assert!(rig.evidence.min_four_support_gap > 0.0);
        for (leg, spatial) in rig.legs.iter().zip(&rig.frame.legs) {
            let g = spatial.geometry.as_ref().unwrap();
            assert!(spatial.stance);
            assert!(spatial.target.z.abs() < 1e-9);
            assert!(g.joints[7].dist(spatial.target) < 1e-7);
            for (i, seg) in g.joints.windows(2).enumerate() {
                close(seg[0].dist(seg[1]), leg.anatomy.lengths[i]);
                let source = m.legs[leg.pair].segments[i];
                if source != Length::Missing {
                    assert_eq!(source, leg.segments_mm[i]);
                } else {
                    assert!(matches!(leg.segments_mm[i], Length::Hypothesis(_)));
                }
            }
        }
        println!(
            "{name}: L={} r_max={} height={} body_extent={} evidence={:?}",
            rig.body_length_u, rig.r_max, rig.height, rig.body_extent, rig.evidence
        );
        reaches.push(rig.r_max);
    }
    assert!(reaches[0] < reaches[1] && reaches[1] < reaches[2]);
}

#[test]
fn static_planar_constructor_and_margin_guard_accept_every_rig() {
    let generic = CanonicalSpecies::load(&root().join("species/generic.ron")).unwrap();
    let original = generic.loaded().gait.clone();
    for name in NAMES {
        let (m, model, limits) = fixture(name);
        let rig = ResearchRig::build(&m, &model, REFERENCE_L, limits).unwrap();
        let frame = rig
            .planar_probe(&generic)
            .unwrap_or_else(|e| panic!("{name} planar: {e}"));
        assert!(frame.violations.is_empty());
        assert_eq!(frame.legs.len(), 8);
        assert_eq!(frame.tick, 0);
        for leg in &frame.legs {
            let expected = rig.legs.iter().find(|l| l.name == leg.name).unwrap();
            assert!(leg.stance);
            assert!(leg.foot_world.dist(expected.home) < 1e-7);
            assert!(leg.ik_foot_world.dist(expected.home) < 1e-7);
        }
    }
    assert_eq!(generic.loaded().gait, original);
}

#[test]
fn scale_and_bilateral_symmetry_are_explicit() {
    for name in NAMES {
        let (m, model, limits) = fixture(name);
        let a = ResearchRig::build(&m, &model, REFERENCE_L, limits).unwrap();
        let b = ResearchRig::build(&m, &model, 2.0 * REFERENCE_L, limits).unwrap();
        close(b.r_max, 2.0 * a.r_max);
        close(b.height, 2.0 * a.height);
        close(b.evidence.min_reach, 2.0 * a.evidence.min_reach);
        close(b.evidence.min_capsule_gap, 2.0 * a.evidence.min_capsule_gap);
        for (left, right) in a.frame.legs[..4].iter().zip(&a.frame.legs[4..]) {
            let l = left.geometry.as_ref().unwrap();
            let r = right.geometry.as_ref().unwrap();
            for (p, q) in l.joints.iter().zip(r.joints) {
                assert!(Vec3::new(p.x, -p.y, p.z).dist(q) < 1e-7);
            }
        }
    }
}

#[test]
fn malformed_and_redundant_hypotheses_are_rejected() {
    let (m, model, limits) = fixture(NAMES[0]);
    let mut bad = model.clone();
    bad.prosoma_missing_mm[0] = Some(4.1);
    assert!(ResearchRig::build(&m, &bad, REFERENCE_L, limits).is_err());
    bad = model.clone();
    bad.abdomen_missing_mm[1] = None;
    assert!(ResearchRig::build(&m, &bad, REFERENCE_L, limits).is_err());
    bad = model.clone();
    bad.radii_mm[0] = 100.0;
    assert!(ResearchRig::build(&m, &bad, REFERENCE_L, limits).is_err());
    bad = model.clone();
    bad.pairs[0].extension = f64::NAN;
    assert!(ResearchRig::build(&m, &bad, REFERENCE_L, limits).is_err());
    let weak = AuditLimits {
        min_gap: 5.0,
        ..limits
    };
    assert!(ResearchRig::build(&m, &model, REFERENCE_L, weak).is_err());
    let (other, _, _) = fixture(NAMES[1]);
    assert!(ResearchRig::build(&other, &model, REFERENCE_L, limits).is_err());
}

#[test]
fn deliberately_crossed_feet_fail_whole_rig_screening() {
    let (m, mut model, limits) = fixture(NAMES[0]);
    model.pairs[0].azimuth_deg = 140.0;
    model.pairs[3].azimuth_deg = 43.0;
    assert!(ResearchRig::build(&m, &model, REFERENCE_L, limits).is_err());
}

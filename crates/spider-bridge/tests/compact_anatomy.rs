use spider_bridge::{
    compact::{load_candidate, CANDIDATES},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{biomechanics::compact_generic, Body, BodyLimits, Simulation, Vec2};
use std::{io, path::PathBuf};

#[test]
fn compact_roots_keep_original_contacts_and_body() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
    let loaded = species.loaded();
    let mut sim = Simulation::new(
        Body::new(Vec2::ZERO, 0.0),
        BodyLimits {
            max_accel: loaded.nav.max_accel,
            max_decel: loaded.nav.max_decel,
            max_omega: loaded.nav.max_omega,
        },
        loaded.gait.clone(),
        1.0 / 60.0,
    )
    .expect("simulation");
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits");
    let frame = sim.initial_frame().expect("initial");
    let hash = sim.trajectory_hash();
    for candidate in CANDIDATES {
        let mut observer = load_candidate(
            &species,
            &root.join("species/anatomy/generic.ron"),
            limits,
            Some(candidate),
        )
        .expect("candidate");
        let pose = observer.observe(&frame, sim.dt, Vec2::ZERO).expect("pose");
        let roots = compact_generic(candidate.outer, candidate.inner);
        let mut audit = Audit::default();
        audit
            .observe(&pose, limits, sim.dt, &mut io::sink())
            .expect("audit");
        assert!(audit.passed(), "{}: {:?}", candidate.id, pose.issues);
        for leg in &pose.legs {
            let planar = frame
                .legs
                .iter()
                .find(|l| l.name == leg.name)
                .expect("planar leg");
            let attach = roots
                .iter()
                .find(|r| r.name == leg.name)
                .expect("attachment");
            let g = leg.geometry.expect("valid pose");
            assert!(g.joints[0].dist(pose.body.transform(attach.local)) < 1e-8);
            assert!((leg.target.xy() - planar.foot_world).len() < 1e-8);
            assert!(g.joints[7].dist(leg.target) < 1e-8);
            assert!(
                (leg.anatomy.lengths.iter().sum::<f64>() - 170.0 * attach.length_factor).abs()
                    < 1e-7
            );
        }
    }
    assert_eq!(hash, sim.trajectory_hash());
}

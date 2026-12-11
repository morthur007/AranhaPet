use spider_bridge::morphology::{Coverage, LegHypotheses, Length, Morphology, SEGMENTS};
use std::path::Path;

fn profile(name: &str) -> Morphology {
    Morphology::load(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../species/morphology")
            .join(format!("{name}.ron")),
    )
    .expect("research profile")
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn three_profiles_preserve_distinct_published_proportions() {
    let salt = profile("phidippus_regius");
    let wolf = profile("trochosa_ruricola");
    let widow = profile("latrodectus_occidentalis");
    for (p, totals) in [
        (&salt, [10.4, 8.4, 8.4, 10.5]),
        (&wolf, [13.2, 12.2, 12.1, 16.8]),
        (&widow, [28.8, 18.32, 13.23, 24.18]),
    ] {
        for (leg, total) in p.legs.iter().zip(totals) {
            close(leg.published_total_mm, total);
        }
        assert_eq!(p.ground_clearance, Length::Missing);
        assert_ne!(p.family, "");
    }
    assert_eq!(salt.legs[0].coverage, Coverage::AllSeven);
    assert_eq!(wolf.legs[0].coverage, Coverage::FemurToTarsus);
    assert_eq!(widow.legs[0].coverage, Coverage::FemurToTarsus);
    assert_eq!(SEGMENTS[0], "coxa");
    assert_eq!(SEGMENTS[6], "tarsus");
    assert_eq!(salt.body_reference, Length::Derived(11.7));
    assert_eq!(wolf.body_reference, Length::Measured(11.6));
    assert_eq!(widow.body_reference, Length::Measured(10.7));
}

#[test]
fn ct_lengths_convert_without_changing_their_proportions() {
    let p = profile("phidippus_regius");
    let scale = p.scale(200.0).unwrap();
    let enlarged = p.scale(400.0).unwrap();
    for leg in &p.legs {
        let segments = leg.complete(LegHypotheses::default()).unwrap();
        let normal = scale.leg_to_u(segments).unwrap();
        let double = enlarged.leg_to_u(segments).unwrap();
        close(
            normal.iter().sum::<f64>(),
            leg.published_total_mm * 200.0 / 11.7,
        );
        for (a, b) in normal.iter().zip(double) {
            close(*a * 2.0, b);
        }
    }
    close(scale.mm_to_u(11.7).unwrap(), 200.0);
    close(scale.bl_to_u(2.5).unwrap(), 500.0);
    close(scale.u_to_bl(500.0).unwrap(), 2.5);
    close(enlarged.u_to_bl(1000.0).unwrap(), 2.5);
}

#[test]
fn missing_lengths_require_explicit_hypotheses_without_replacing_evidence() {
    let p = profile("trochosa_ruricola");
    let before = p.legs[0];
    assert!(before.complete(LegHypotheses::default()).is_err());
    // Arbitrary diagnostic inputs only, NOT calibrated species constants.
    let inputs = LegHypotheses {
        coxa_mm: Some(0.6),
        trochanter_mm: Some(0.3),
        patella_share: Some(0.35),
    };
    let completed = before.complete(inputs).unwrap();
    assert_eq!(completed[0], Length::Hypothesis(0.6));
    assert_eq!(completed[1], Length::Hypothesis(0.3));
    assert_eq!(completed[2], before.segments[2]);
    assert!(matches!(completed[3], Length::Hypothesis(_)));
    assert!(matches!(completed[4], Length::Hypothesis(_)));
    close(completed[3].mm().unwrap() + completed[4].mm().unwrap(), 5.0);
    close(completed.iter().map(|v| v.mm().unwrap()).sum(), 14.1);
    assert_eq!(p.legs[0], before);

    let widow = profile("latrodectus_occidentalis");
    let leg = widow.legs[0];
    assert!(leg.complete(inputs).is_err()); // Patella/tibia already measured.
    let resolved = leg
        .complete(LegHypotheses {
            patella_share: None,
            ..inputs
        })
        .unwrap();
    assert_eq!(&resolved[2..], &leg.segments[2..]);
    let salt = profile("phidippus_regius");
    assert!(salt.legs[0].complete(inputs).is_err());
}

#[test]
fn invalid_data_and_degenerate_scales_fail_closed() {
    let mut p = profile("trochosa_ruricola");
    let before = p.clone();
    p.legs[0].published_total_mm += 1.0;
    assert!(p.validate().is_err());
    p = before.clone();
    p.legs[0].segments[2] = Length::Measured(f64::NAN);
    assert!(p.validate().is_err());
    p = before;
    p.legs[0].segments[3] = Length::Measured(1.0);
    assert!(p.validate().is_err());
    let p = profile("phidippus_regius");
    for length in [0.0, -1.0, f64::INFINITY, f64::NAN] {
        assert!(p.scale(length).is_err());
    }
    assert!(p
        .scale(200.0)
        .unwrap()
        .leg_to_u([Length::Missing; 7])
        .is_err());
    assert!(p.scale(200.0).unwrap().mm_to_u(f64::MAX).is_err());
}

#[test]
fn every_source_profile_loads_but_none_claims_mechanical_admission() {
    for name in [
        "phidippus_regius",
        "trochosa_ruricola",
        "latrodectus_occidentalis",
    ] {
        let p = profile(name);
        assert!(!p.source.is_empty());
        assert!(!p.specimen.is_empty());
        // Floor clearance and body height are unmeasured for all three.
        assert_eq!(p.prosoma[2], Length::Missing);
        assert_eq!(p.abdomen[2], Length::Missing);
        assert_eq!(p.ground_clearance, Length::Missing);
        println!("{}: {:?}", p.scientific_name, p.legs);
    }
}

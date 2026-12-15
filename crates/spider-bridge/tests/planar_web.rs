use spider_bridge::{planar_web::PlanarWebSession, procedural_gait::DT};
use spider_eco::ground::Kind;
use std::path::Path;

#[test]
fn construction_and_preys_are_reproducible_but_seeded() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut a = PlanarWebSession::load(&root, 45).unwrap();
    let mut b = PlanarWebSession::load(&root, 45).unwrap();
    let mut c = PlanarWebSession::load(&root, 913).unwrap();
    for session in [&mut a, &mut b, &mut c] {
        session.admit(Kind::Ant);
        session.admit(Kind::Fly);
    }
    assert_eq!(a.population()[0].prey, b.population()[0].prey);
    assert_ne!(
        a.population()[0].prey.position,
        c.population()[0].prey.position
    );
    for _ in 0..(20. / DT) as usize {
        a.step().unwrap();
        b.step().unwrap();
        assert_eq!(a.frame(), b.frame());
        assert_eq!(a.phase(), b.phase());
        for p in a.population() {
            assert!(p.prey.position.z >= 0.);
            assert!(p.prey.position.is_finite());
        }
    }
    assert!(
        a.stats().support >= 1,
        "no physical strand deposited: {:?}",
        a.stats()
    );
    assert!(a.stats().silk_paid > 0.);
    assert_eq!(a.stats().captures, b.stats().captures);
}

#[test]
fn no_prey_cannot_create_food_or_capture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut session = PlanarWebSession::load(&root, 45).unwrap();
    for _ in 0..(30. / DT) as usize {
        session.step().unwrap();
    }
    assert_eq!(session.stats().spawned, 0);
    assert_eq!(session.stats().captures, 0);
    assert_eq!(session.feeds(), 0);
    assert!(session.stats().support >= 1);
}

//! The crossing fixture's oracle is the discrete Body update, not a fitted threshold.
use spider_core::{Body, BodyLimits, Vec2};
use spider_runtime::scenario::{load_scenario, load_species, run_scenario};
use std::path::Path;

#[test]
fn switch_carried_matches_discrete_transport_at_the_shared_node() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scenario =
        load_scenario(&root.join("scenarios/world/switch_carried.ron")).expect("scenario");
    let species = load_species(&root.join("species/generic.ron")).expect("species");
    let mut body = Body::new(scenario.start.clone().into(), scenario.heading);
    let boundary = scenario
        .world
        .windows
        .iter()
        .find(|w| w.id == "fixed")
        .expect("fixed window")
        .rect
        .min
        .y;
    let limits = BodyLimits {
        max_accel: species.nav.max_accel,
        max_decel: species.nav.max_decel,
        max_omega: species.nav.max_omega,
    };
    let dt = 1.0 / 60.0;
    let mut distance = 0.0;
    let mut count = 0;
    // World delta precedes navigation; stop the oracle before the own step
    // on the first tick where the body has crossed the shared node.
    for action in &scenario.actions {
        let delta = Vec2::new(action.dx, action.dy);
        body.pos = body.pos + delta;
        distance += delta.len();
        count += 1;
        if body.pos.y >= boundary {
            break;
        }
        body.update(species.nav.v_cruise, 0.0, dt, limits)
            .expect("oracle body update");
    }
    assert_eq!(count, 44);
    assert!((body.pos.y - 800.333333333).abs() < 1e-8);
    let metrics = run_scenario(&scenario, species).expect("run").metrics;
    assert_eq!(metrics.frame_delta_ticks, count);
    assert!((metrics.frame_delta_distance - distance).abs() < 1e-8);
    assert_eq!(metrics.surface_switches, 1);
    assert_eq!(metrics.release_events, 0);
    assert!(metrics
        .turn_events
        .iter()
        .all(|event| event.angle_rad.abs() > 0.0));
}

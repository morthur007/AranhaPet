use spider_core::{geometry::segment_distance, FrameReport, Simulation};

pub fn minimum_clearance(sim: &Simulation, frame: &FrameReport) -> f64 {
    let mut clearance = f64::INFINITY;
    for (a, b) in &sim.neighbor_pairs {
        let a = frame
            .legs
            .iter()
            .find(|leg| &leg.name == a)
            .expect("configured neighbor");
        let b = frame
            .legs
            .iter()
            .find(|leg| &leg.name == b)
            .expect("configured neighbor");
        for (p, q) in [
            (a.hip_world, a.joint_world),
            (a.joint_world, a.ik_foot_world),
        ] {
            for (r, s) in [
                (b.hip_world, b.joint_world),
                (b.joint_world, b.ik_foot_world),
            ] {
                clearance = clearance.min(segment_distance(p, q, r, s));
            }
        }
    }
    clearance
}

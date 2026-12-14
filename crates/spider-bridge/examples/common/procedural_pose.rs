use spider_bridge::procedural_gait::{ProceduralGait, Species, DT};
use spider_core::{biomechanics::Frame3D, vec3::Vec3};
use std::io::{self, Write};

pub fn point(p: Vec3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

pub fn write_pose<W: Write>(
    mut out: W,
    f: &Frame3D,
    motor: &ProceduralGait,
    species: Species,
    sample_stride: u32,
    extra: impl FnOnce(&mut W) -> io::Result<()>,
) -> io::Result<()> {
    let rig = motor.rig();
    let tick_seconds = motor.lab_tick_seconds();
    let scale = DT / tick_seconds;
    write!(
        out,
        "{{\"tick\":{},\"body\":{:?},\"angles\":{:?},\"issues\":{},\"limited\":{},\"speed\":{},\"yawRate\":{},\"tickRate\":{},",
        f.tick,
        point(f.body.origin),
        [f.body.yaw, f.body.pitch, f.body.roll, f.body.abdomen_pitch, f.body.abdomen_yaw],
        f.issues.len(),
        motor.limited(),
        motor.actual().velocity.len() * scale,
        motor.actual().yaw_rate * scale,
        tick_seconds.recip() / f64::from(sample_stride),
    )?;
    write!(
        out,
        "\"rig\":{{\"id\":\"{}\",\"extent\":{},\"prosoma\":[{:?},{:?}],\"abdomen\":[{:?},{:?}]}},\"legs\":[",
        species.id(), rig.r_max,
        point(rig.prosoma.center), point(rig.prosoma.radii),
        point(rig.abdomen.center), point(rig.abdomen.radii),
    )?;
    for (i, leg) in f.legs.iter().enumerate() {
        if i != 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "{{\"stance\":{},\"target\":{:?},\"radii\":{:?},\"joints\":",
            leg.stance,
            point(leg.target),
            leg.anatomy.radii
        )?;
        match &leg.geometry {
            Ok(g) => write!(out, "{:?}", g.joints.map(point))?,
            Err(_) => write!(out, "null")?,
        }
        write!(out, "}}")?;
    }
    write!(out, "]")?;
    extra(&mut out)?;
    writeln!(out, "}}")
}

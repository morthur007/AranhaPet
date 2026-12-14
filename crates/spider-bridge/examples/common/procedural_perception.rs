use std::io::{self, Write};

pub fn write_senses(
    mut out: impl Write,
    perception: &spider_brain::senses::Perception,
    target: Option<u64>,
    web: Option<spider_brain::senses::WebCue>,
) -> io::Result<()> {
    use spider_brain::senses::LandmarkKind;

    write!(out, ",\"senses\":{{\"focus\":")?;
    if let Some(cue) = web {
        write!(
            out,
            "{{\"position\":{:?},\"uncertainty\":{},\"channel\":\"silk\",\"current\":{},\"confidence\":{}}}",
            [cue.position.x, cue.position.y], cue.uncertainty,
            perception.elapsed() - cue.heard_at <= 0.20, cue.confidence,
        )?;
    } else if let Some((id, evidence)) = target.and_then(|id| perception.track(id).map(|e| (id, e)))
    {
        write!(
            out,
            "{{\"position\":{:?},\"uncertainty\":{},\"channel\":\"{}\",\"current\":{},\"confidence\":{}}}",
            [evidence.position.x, evidence.position.y], evidence.uncertainty,
            evidence.channel.name(), perception.live(id).is_some(), evidence.confidence,
        )?;
    } else {
        write!(out, "null")?;
    }
    write!(out, ",\"places\":[")?;
    for (i, place) in perception.places().enumerate() {
        if i > 0 {
            write!(out, ",")?;
        }
        let kind = match place.kind {
            LandmarkKind::Interest => "interest",
            LandmarkKind::SilkAnchor => "anchor",
        };
        write!(
            out,
            "{{\"position\":{:?},\"kind\":\"{kind}\"}}",
            [place.position.x, place.position.y]
        )?;
    }
    write!(out, "]}}")
}

pub fn write_needs(mut out: impl Write, needs: spider_brain::physiology::Needs) -> io::Result<()> {
    write!(
        out,
        ",\"needs\":{{\"hunger\":{},\"energy\":{},\"fatigue\":{},\"hydration\":{},\"curiosity\":{},\"fear\":{},\"silk\":",
        needs.hunger, needs.energy, needs.fatigue, needs.hydration, needs.curiosity, needs.fear,
    )?;
    if let Some(silk) = needs.silk {
        write!(out, "{silk}")?;
    } else {
        write!(out, "null")?;
    }
    write!(out, "}}")
}

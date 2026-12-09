use spider_world::render::render_contact_sheet;

#[test]
fn contact_sheet_keeps_support_transfer_distinct_from_violation() {
    let svg = render_contact_sheet(&[], 1600.0);
    let start = svg.find(r#"<g aria-label="Legenda">"#).expect("legenda");
    let end = start + svg[start..].find("</g>").expect("fim da legenda") + 4;
    assert_eq!(
        &svg[start..end],
        include_str!("fixtures/contact_legend.svg").trim_end()
    );
}

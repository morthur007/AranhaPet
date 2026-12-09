//! Testes do renderizador: cenários, invariantes, determinismo e snapshots golden.
use spider_core::ik::two_bone::{two_bone_ik, Bend};
use spider_core::invariants::{check_bone_lengths, Locus};
use spider_core::Vec2;
use spider_render::scene::{build_scene, Chain, Ring, Scenario};
use spider_render::svg::{C_BONE, C_VIOLATION};
use spider_render::{
    load_scenarios, load_walk_run, render_frame_strip, render_gait_timeline, render_scene,
    render_sheet, render_trail, Scene,
};
use std::path::PathBuf;

fn dir(kind: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../scenarios")
        .join(kind)
}

fn files(kind: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir(kind))
        .expect("pasta de cenários")
        .map(|e| e.expect("entrada").path())
        .filter(|p| p.extension().is_some_and(|e| e == "ron"))
        .collect();
    v.sort();
    v
}

fn scenarios(kind: &str) -> Vec<Scenario> {
    files(kind)
        .iter()
        .flat_map(|f| load_scenarios(f).expect("cenário válido"))
        .collect()
}

fn scenes(kind: &str) -> Vec<Scene> {
    scenarios(kind)
        .iter()
        .map(|s| build_scene(s).expect("cena"))
        .collect()
}

/// Snapshot golden na pasta `snapshots/` da raiz do repositório.
macro_rules! golden {
    ($name:expr, $svg:expr) => {
        insta::with_settings!({
            snapshot_path => "../../../snapshots",
            prepend_module_to_snapshot => false,
            omit_expression => true,
        }, {
            insta::assert_snapshot!($name, $svg);
        });
    };
}

// ---------------- cenários ----------------

#[test]
fn walk_scenarios_keep_stance_factor_and_support_invariants() {
    let walk_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/walk");
    let mut files: Vec<PathBuf> = std::fs::read_dir(walk_dir)
        .expect("pasta de marcha")
        .map(|entry| entry.expect("entrada").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 5);
    for path in files {
        let run = load_walk_run(&path).expect("execução de marcha");
        assert!(
            run.violations().is_empty(),
            "{}: {:?}",
            path.display(),
            run.violations()
        );
        for leg in &run.frames[0].legs {
            let stance = run
                .frames
                .iter()
                .filter(|frame| {
                    frame
                        .legs
                        .iter()
                        .any(|pose| pose.name == leg.name && pose.stance)
                })
                .count();
            assert!(
                stance as f64 / run.frames.len() as f64 >= 0.5,
                "{}: stance insuficiente para {}",
                path.display(),
                leg.name
            );
        }
        for frame in &run.frames {
            assert!(frame.legs.iter().filter(|pose| pose.stance).count() >= 4);
            assert!(spider_core::geometry::point_in_convex_polygon(
                frame.body.pos,
                &frame.support_hull,
                1e-9,
            ));
        }
        let timeline = render_gait_timeline(&run);
        let trail = render_trail(&run);
        let strip = render_frame_strip(&run);
        assert!(timeline.contains("diagrama de marcha"));
        assert!(trail.contains("rastro e pegadas"));
        assert!(strip.contains("tira de posturas"));
    }
}

#[test]
fn generic_species_uses_the_required_tetrapod_groups_and_opposite_bends() {
    let run = load_walk_run(&dir("walk").join("straight.ron")).expect("marcha");
    let initial = &run.frames[0];
    let mut group_a: Vec<String> = initial
        .legs
        .iter()
        .filter(|leg| leg.group == "A")
        .map(|leg| leg.name.clone())
        .collect();
    let mut group_b: Vec<String> = initial
        .legs
        .iter()
        .filter(|leg| leg.group == "B")
        .map(|leg| leg.name.clone())
        .collect();
    group_a.sort();
    group_b.sort();
    assert_eq!(
        group_a,
        vec![
            "L1".to_string(),
            "L3".to_string(),
            "R2".to_string(),
            "R4".to_string()
        ]
    );
    assert_eq!(
        group_b,
        vec![
            "L2".to_string(),
            "L4".to_string(),
            "R1".to_string(),
            "R3".to_string()
        ]
    );

    for (left, right) in [("L1", "R1"), ("L2", "R2"), ("L3", "R3"), ("L4", "R4")] {
        let l = initial
            .legs
            .iter()
            .find(|leg| leg.name == left)
            .expect("perna esquerda");
        let r = initial
            .legs
            .iter()
            .find(|leg| leg.name == right)
            .expect("perna direita");
        assert_ne!(
            l.bend, r.bend,
            "{left}/{right} devem dobrar em sentidos opostos"
        );
    }
}

#[test]
fn required_ik_scenarios_exist() {
    let names: Vec<String> = files("ik")
        .iter()
        .map(|p| p.file_stem().expect("nome").to_string_lossy().into_owned())
        .collect();
    for need in [
        "near",
        "max_reach",
        "beyond",
        "inside_min",
        "on_root",
        "unequal",
        "bend_left",
        "bend_right",
        "orbit_left",
        "orbit_right",
    ] {
        assert!(names.iter().any(|n| n == need), "falta cenário {need}");
    }
}

#[test]
fn no_scenario_violates_invariants() {
    for kind in ["ik", "fabrik"] {
        for s in scenes(kind) {
            for c in &s.chains {
                assert!(c.violations.is_empty(), "{}: {:?}", s.name, c.violations);
            }
        }
    }
}

#[test]
fn orbit_expands_into_16_targets_on_a_circle() {
    for f in ["orbit_left", "orbit_right"] {
        let sc = load_scenarios(&dir("ik").join(format!("{f}.ron"))).expect("cenário");
        assert_eq!(sc.len(), 16);
        let root = Vec2::new(sc[0].root.0, sc[0].root.1);
        for (k, s) in sc.iter().enumerate() {
            let t = Vec2::new(s.target.0, s.target.1);
            assert!((t.sub(root).len() - 150.0).abs() < 1e-9, "{}: raio", s.name);
            let want = k as f64 * core::f64::consts::TAU / 16.0;
            let got = t.sub(root).angle();
            let diff = spider_core::angle::normalize(got - want);
            assert!(diff.abs() < 1e-9, "{}: ângulo", s.name);
        }
    }
}

#[test]
fn reached_flags_match_geometry() {
    let want = [
        ("near", true),
        ("max_reach", false), // exatamente em l1+l2: clamp com eps (DECISIONS #3)
        ("beyond", false),
        ("inside_min", false),
        ("on_root", false),
        ("unequal", true),
        ("bend_left", true),
        ("bend_right", true),
    ];
    let all = scenes("ik");
    for (name, reached) in want {
        let s = all.iter().find(|s| s.name == name).expect("cena");
        let tag = format!("reached={reached}");
        assert!(s.caption[2].contains(&tag), "{name}: {}", s.caption[2]);
    }
}

#[test]
fn fabrik_two_bone_scenario_agrees_with_two_bone_ik() {
    let sc = scenarios("fabrik")
        .into_iter()
        .find(|s| s.name == "two_bone")
        .expect("cenário");
    let scene = build_scene(&sc).expect("cena");
    let foot = scene.chains[0].points[2];
    let root = Vec2::new(sc.root.0, sc.root.1);
    let t = Vec2::new(sc.target.0, sc.target.1);
    let b = two_bone_ik(root, 100.0, 100.0, t, Bend::Left).expect("válido");
    assert!(foot.dist(b.foot) < 1e-3);
}

// ---------------- renderização ----------------

fn broken_scene() -> Scene {
    // Osso 1 com 150 de comprimento em vez de 100: tem de aparecer em vermelho, com texto.
    let pts = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(100.0, 0.0),
        Vec2::new(250.0, 0.0),
    ];
    let v = check_bone_lengths(&pts, &[100.0, 100.0], 1e-9).expect_err("deve violar");
    assert_eq!(v.locus, Locus::Bone(1));
    Scene {
        name: "violation".into(),
        caption: vec!["violation".into(), "osso 1 com 150 em vez de 100".into()],
        surfaces: vec![],
        rings: vec![Ring {
            center: Vec2::ZERO,
            r_min: 0.0,
            r_max: 200.0,
        }],
        ghost: None,
        chains: vec![Chain {
            points: pts,
            violations: vec![v],
        }],
        targets: vec![Vec2::new(250.0, 0.0)],
    }
}

#[test]
fn render_is_deterministic() {
    let a = scenes("ik");
    let b = scenes("ik");
    assert_eq!(render_sheet(&a, 7), render_sheet(&b, 7));
    assert_eq!(render_scene(&a[0]), render_scene(&b[0]));
}

#[test]
fn violation_is_drawn_red_with_text() {
    let svg = render_scene(&broken_scene());
    // Osso 1 (100,0 -> 250,0) vermelho; osso 0 (0,0 -> 100,0) com a cor normal.
    assert!(svg.contains(&format!(
        "<line x1=\"100\" y1=\"0\" x2=\"250\" y2=\"0\" stroke=\"{C_VIOLATION}\""
    )));
    assert!(svg.contains(&format!(
        "<line x1=\"0\" y1=\"0\" x2=\"100\" y2=\"0\" stroke=\"{C_BONE}\""
    )));
    assert!(svg.contains("bone_length: osso 1: 150.0000 != 100.0000"));
}

#[test]
fn clean_scene_has_no_red() {
    for s in scenes("ik").iter().chain(scenes("fabrik").iter()) {
        assert!(!render_scene(s).contains(C_VIOLATION), "{}", s.name);
    }
}

#[test]
fn layers_are_in_fixed_order() {
    let svg = render_scene(&scenes("ik")[0]);
    let ids = [
        "layer-grid",
        "layer-surfaces",
        "layer-rings",
        "layer-ghost",
        "layer-bones",
        "layer-joints",
        "layer-targets",
        "layer-violations",
    ];
    let pos: Vec<usize> = ids.iter().map(|i| svg.find(i).expect("camada")).collect();
    assert!(pos.windows(2).all(|w| w[0] < w[1]));
}

#[cfg(feature = "png")]
#[test]
fn png_is_produced() {
    let svg = render_sheet(&scenes("fabrik"), 4);
    let png = spider_render::png::svg_to_png(&svg, 1.0).expect("png");
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert!(spider_render::png::svg_to_png("<nope", 1.0).is_err());
}

// ---------------- snapshots golden ----------------

#[test]
fn golden_ik_scenes() {
    for scene in scenes("ik") {
        if scene.name.starts_with("orbit_") {
            continue; // cobertas pela sheet
        }
        golden!(format!("ik_{}", scene.name), render_scene(&scene));
    }
}

#[test]
fn golden_fabrik_scenes() {
    for scene in scenes("fabrik") {
        golden!(format!("fabrik_{}", scene.name), render_scene(&scene));
    }
}

#[test]
fn golden_sheets() {
    golden!("sheet_ik", render_sheet(&scenes("ik"), 7));
    golden!("sheet_fabrik", render_sheet(&scenes("fabrik"), 4));
}

#[test]
fn golden_violation() {
    golden!("violation", render_scene(&broken_scene()));
}

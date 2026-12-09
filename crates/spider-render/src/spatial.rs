//! Headless spatial previews: an oblique diagnostic SVG and actual 3D OBJ mesh.
//! Neither backend changes contacts. OBJ coordinates are X/right,Y/up,Z/back.
use spider_core::{biomechanics::Frame3D, vec3::Vec3};
use std::fmt::Write;

/// Project onto the desktop with a z shear; z=0 is exactly the planar point.
pub fn render_spatial_svg(frame: &Frame3D) -> String {
    let origin = frame.body.origin;
    let project = |p: Vec3| (p.x - origin.x + 0.30 * p.z, p.y - origin.y - 0.55 * p.z);
    let mut extent = 120.0_f64;
    for l in &frame.legs {
        let (x, y) = project(l.target);
        extent = extent.max(x.abs()).max(y.abs());
        if let Ok(g) = l.geometry {
            for p in g.joints {
                let (x, y) = project(p);
                extent = extent.max(x.abs()).max(y.abs());
            }
        }
    }
    extent += 30.0;
    let mut svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#f1f5f9\"/>",-extent,-extent,2.0*extent,2.0*extent,-extent,-extent,2.0*extent,2.0*extent);
    let _=write!(svg,"<ellipse cx=\"0\" cy=\"0\" rx=\"92\" ry=\"42\" fill=\"#0f172a\" opacity=\".12\" transform=\"rotate({})\"/>",frame.body.yaw.to_degrees());
    let mut links = Vec::new();
    for l in &frame.legs {
        let (x, y) = project(l.target);
        let color = if l.geometry.is_err() {
            "#dc2626"
        } else if l.stance {
            "#0d9488"
        } else {
            "#d97706"
        };
        let _ = write!(
            svg,
            "<circle cx=\"{x:.4}\" cy=\"{y:.4}\" r=\"2.5\" fill=\"{color}\"/>"
        );
        if let Ok(g) = l.geometry {
            for (i, s) in g.joints.windows(2).enumerate() {
                links.push(((s[0].z + s[1].z) * 0.5, s[0], s[1], l.anatomy.radii[i]));
            }
        }
    }
    links.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, a, b, r) in links {
        let (x1, y1) = project(a);
        let (x2, y2) = project(b);
        let _=write!(svg,"<line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\" stroke=\"#634d3d\" stroke-width=\"{}\" stroke-linecap=\"round\"/><line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\" stroke=\"#a88a69\" stroke-width=\"{}\" stroke-linecap=\"round\"/>",2.0*r,r);
    }
    let (x, y) = project(origin);
    let a = frame
        .body
        .transform(spider_core::biomechanics::ABDOMEN_CENTER);
    let (xa, ya) = project(a);
    let angle = frame.body.yaw.to_degrees();
    let abdomen_angle = (frame.body.yaw + frame.body.abdomen_yaw).to_degrees();
    let _=write!(svg,"<ellipse cx=\"{xa:.4}\" cy=\"{ya:.4}\" rx=\"53\" ry=\"34\" fill=\"#554638\" transform=\"rotate({abdomen_angle} {xa} {ya})\"/><ellipse cx=\"{x:.4}\" cy=\"{y:.4}\" rx=\"45\" ry=\"38\" fill=\"#82674d\" transform=\"rotate({angle} {x} {y})\"/>");
    let _=write!(svg,"<text x=\"{}\" y=\"{}\" font-size=\"10\" fill=\"#334155\">tick {} | issues {} | oblique diagnostic</text></svg>",-extent+8.0,-extent+15.0,frame.tick,frame.issues.len());
    svg
}

struct Obj {
    text: String,
    vertices: usize,
}
impl Obj {
    fn vertex(&mut self, p: Vec3) {
        let _ = writeln!(self.text, "v {:.8} {:.8} {:.8}", p.x, p.z, -p.y);
        self.vertices += 1;
    }
    fn face(&mut self, a: usize, b: usize, c: usize) {
        let _ = writeln!(self.text, "f {a} {b} {c}");
    }
    fn tube(&mut self, a: Vec3, b: Vec3, r: f64) {
        let Some(u) = (b - a).unit() else { return };
        let axis = if u.dot(Vec3::UP).abs() > 0.95 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            Vec3::UP
        };
        let Some(v) = u.cross(axis).unit() else {
            return;
        };
        let w = u.cross(v);
        let n = 12;
        let base = self.vertices + 1;
        for p in [a, b] {
            for i in 0..n {
                let t = std::f64::consts::TAU * i as f64 / n as f64;
                self.vertex(p + v * (r * t.cos()) + w * (r * t.sin()));
            }
        }
        for i in 0..n {
            let j = (i + 1) % n;
            self.face(base + i, base + j, base + n + j);
            self.face(base + i, base + n + j, base + n + i);
        }
        for i in 1..n - 1 {
            self.face(base, base + i + 1, base + i);
            self.face(base + n, base + n + i, base + n + i + 1);
        }
    }
    fn ellipsoid(&mut self, transform: impl Fn(Vec3) -> Vec3, r: Vec3) {
        let n = 24;
        let m = 12;
        let base = self.vertices + 1;
        self.vertex(transform(Vec3::new(0.0, 0.0, r.z)));
        for j in 1..m {
            let p = std::f64::consts::PI * j as f64 / m as f64;
            for i in 0..n {
                let t = std::f64::consts::TAU * i as f64 / n as f64;
                self.vertex(transform(Vec3::new(
                    r.x * p.sin() * t.cos(),
                    r.y * p.sin() * t.sin(),
                    r.z * p.cos(),
                )));
            }
        }
        self.vertex(transform(Vec3::new(0.0, 0.0, -r.z)));
        let bottom = self.vertices;
        for i in 0..n {
            let k = (i + 1) % n;
            self.face(base, base + 1 + i, base + 1 + k);
            for j in 0..m - 2 {
                let a = base + 1 + j * n;
                self.face(a + i, a + n + i, a + n + k);
                self.face(a + i, a + n + k, a + k);
            }
            let a = base + 1 + (m - 2) * n;
            self.face(a + i, bottom, a + k);
        }
    }
}
/// Real indexed geometry, untextured, for inspecting a single pose in Blender.
/// Body dimensions are experimental visualization placeholders, not collision shapes.
pub fn render_spatial_obj(frame: &Frame3D) -> String {
    let mut obj = Obj {
        text: String::from("# AranhaPet experimental spatial snapshot, units u\n"),
        vertices: 0,
    };
    for (i, l) in frame.legs.iter().enumerate() {
        if let Ok(g) = l.geometry {
            for (j, s) in g.joints.windows(2).enumerate() {
                let _ = writeln!(obj.text, "o leg_{i}_segment_{j}");
                obj.tube(s[0], s[1], l.anatomy.radii[j]);
            }
        }
    }
    obj.text.push_str("o prosoma\n");
    obj.ellipsoid(|p| frame.body.transform(p), Vec3::new(45.0, 38.0, 23.0));
    obj.text.push_str("o abdomen\n");
    obj.ellipsoid(
        |p| {
            frame.body.transform(
                spider_core::biomechanics::ABDOMEN_CENTER
                    + p.rotate(0.0, frame.body.abdomen_pitch, frame.body.abdomen_yaw),
            )
        },
        spider_core::biomechanics::ABDOMEN_RADII,
    );
    obj.text
}

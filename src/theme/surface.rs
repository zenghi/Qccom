//! Small, theme-aware surface meshes. No framebuffer capture or blur passes.
//! Text and data always have an opaque backing, including on low-end GPUs.
use super::*;
use egui::{epaint::Mesh, pos2, Painter, Rect, Shape, StrokeKind};

#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Material {
    Flat,
    #[default]
    Satin,
    Glass,
}

static MATERIAL: AtomicUsize = AtomicUsize::new(Material::Satin as usize);

pub fn set_material(value: Material) {
    MATERIAL.store(value as usize, Ordering::Relaxed);
}

pub fn glass_enabled() -> bool {
    MATERIAL.load(Ordering::Relaxed) != Material::Flat as usize
}

fn strength() -> f32 {
    match MATERIAL.load(Ordering::Relaxed) {
        0 => 0.,
        1 => 0.53,
        _ => 1.,
    }
}

// Keep the variation modest so ANSI / source colors need no per-pixel correction.
fn corners(p: &Palette, base: Color32, active: bool, k: f32) -> [Color32; 4] {
    let t = if p.light { 0.62 } else { 1. } * k;
    let glass = if active { 0.19 } else { 0.053 } * t;
    let shine = if p.light { 0.63 } else { 0.064 } * k;
    let top = base.lerp_to_gamma(Color32::WHITE, shine);
    [
        top.lerp_to_gamma(p.accent, glass),
        top.lerp_to_gamma(p.violet, glass * 0.75),
        base.lerp_to_gamma(p.violet, glass * 0.68),
        base.lerp_to_gamma(p.accent, glass * 0.35),
    ]
}

// Fan around the rounded outline. The border anti-aliases the mesh edges.
fn gradient(r: Rect, radius: f32, c: [Color32; 4]) -> Mesh {
    let mut mesh = Mesh::default();
    let radius = radius.clamp(0., r.width().min(r.height()) * 0.5);
    if radius < 1. {
        for (p, color) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip(c) {
            mesh.colored_vertex(p, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 3, 0);
        return mesh;
    }
    mesh.reserve_vertices(21);
    mesh.reserve_triangles(20);
    mesh.colored_vertex(r.center(), c[0].lerp_to_gamma(c[2], 0.5));
    let inset = r.shrink(radius);
    // A quarter circle sampled at 22.5 degrees, avoiding per-widget trigonometry.
    let mut arc = [(1., 0.), (0.92388, 0.382683), (0.707107, 0.707107), (0.382683, 0.92388), (0., 1.)];
    for (i, center) in [inset.right_bottom(), inset.left_bottom(), inset.left_top(), inset.right_top()].into_iter().enumerate() {
        for point in &mut arc {
            let (x, y) = *point;
            mesh.colored_vertex(center + egui::vec2(x, y) * radius, c[(i + 2) % 4]);
            *point = (-y, x);
        }
    }
    for i in 1..=20 {
        mesh.add_triangle(0, i, i % 20 + 1);
    }
    mesh
}

fn surface_shape(r: Rect, radius: f32, base: Color32, active: bool) -> Shape {
    if !r.is_positive() || !r.is_finite() {
        return Shape::Noop;
    }
    let k = strength();
    let p = pal();
    let border = if active {
        p.line_hi.lerp_to_gamma(p.accent, 0.45)
    } else {
        p.line.lerp_to_gamma(p.line_hi, k * 0.38)
    };
    if k == 0. {
        return egui::epaint::RectShape::new(r, radius, base, st(1., border), StrokeKind::Inside).into();
    }
    let mut shapes = vec![
        Shape::mesh(gradient(r, radius, corners(p, base, active, k))),
        Shape::rect_stroke(r, radius, st(1., border), StrokeKind::Inside),
    ];
    let highlight = Color32::from_white_alpha(((if p.light { 200. } else { 46. }) * k) as u8);
    if r.width() > radius * 2. + 4. && r.height() > 6. {
        shapes.push(Shape::line_segment(
            [pos2(r.left() + radius, r.top() + 1.5), pos2(r.right() - radius, r.top() + 1.5)],
            st(1., highlight),
        ));
    }
    Shape::Vec(shapes)
}

pub fn glass_surface(painter: &Painter, rect: Rect, radius: f32, base: Color32, active: bool) {
    if painter.clip_rect().intersects(rect) {
        painter.add(surface_shape(rect, radius, base, active));
    }
}

/// Apply after normal frame metrics so the three styles have identical hit targets.
pub trait SurfaceFrame {
    fn surface<R>(self, ui: &mut egui::Ui, active: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R>;
}

impl SurfaceFrame for egui::Frame {
    fn surface<R>(self, ui: &mut egui::Ui, active: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
        if !glass_enabled() {
            return self.show(ui, add);
        }
        let mut prepared = self.begin(ui);
        let index = ui.painter().add(Shape::Noop);
        let inner = add(&mut prepared.content_ui);
        let r = self.widget_rect(prepared.content_ui.min_rect());
        if ui.is_rect_visible(r) {
            ui.painter().set(index, surface_shape(r, self.corner_radius.nw as f32, self.fill, active));
        }
        egui::InnerResponse { inner, response: prepared.end(ui) }
    }
}

/// A single quad for the navigation rail, never underneath the text viewport.
pub fn rail_wash(ui: &egui::Ui) {
    let k = strength();
    if k == 0. {
        return;
    }
    let r = ui.max_rect().expand2(egui::vec2(0., 8.));
    if r.is_positive() && r.is_finite() {
        let a = if is_light() { 0.105 } else { 0.145 } * k;
        let base = BG0();
        ui.painter().add(Shape::mesh(gradient(
            r,
            0.,
            [
                base.lerp_to_gamma(ACCENT(), a),
                base.lerp_to_gamma(ACCENT(), a * 0.4),
                base.lerp_to_gamma(VIOLET(), a * 0.38),
                base.lerp_to_gamma(VIOLET(), a * 0.72),
            ],
        )));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_mesh_is_bounded_even_on_tiny_controls() {
        for (w, h) in [(1., 1.), (16., 31.), (720., 180.)] {
            let r = Rect::from_min_size(pos2(1., 4.), egui::vec2(w, h));
            for radius in [0., 5., 11.] {
                let mesh = gradient(r, radius, [Color32::WHITE; 4]);
                assert!(mesh.is_valid());
                assert!(mesh.vertices.iter().all(|v| r.expand(0.001).contains(v.pos)));
            }
        }
    }
    #[test]
    fn surface_text_stays_readable_in_all_themes() {
        for (name, p, _) in THEMES {
            for active in [true, false] {
                for bg in corners(p, p.bg2, active, 1.) {
                    assert!(contrast(luminance(p.text), luminance(bg)) >= 4.5, "{name}");
                }
            }
        }
    }
}

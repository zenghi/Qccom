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
    Brushed,
    Porcelain,
    Aurora,
    Ink,
}

static MATERIAL: AtomicUsize = AtomicUsize::new(Material::Satin as usize);

pub fn set_material(value: Material) {
    MATERIAL.store(value as usize, Ordering::Relaxed);
}

pub fn glass_enabled() -> bool {
    MATERIAL.load(Ordering::Relaxed) != Material::Flat as usize
}

impl Material {
    pub(crate) const ALL: [Self; 7] = [Self::Flat, Self::Satin, Self::Glass, Self::Brushed, Self::Porcelain, Self::Aurora, Self::Ink];

    fn current() -> Self {
        Self::ALL.get(MATERIAL.load(Ordering::Relaxed)).copied().unwrap_or_default()
    }

    pub(crate) fn label(self) -> &'static str {
        use crate::i18n::t;
        match self {
            Self::Flat => t("平面"),
            Self::Satin => t("柔光"),
            Self::Glass => t("玻璃"),
            Self::Brushed => t("拉丝金属"),
            Self::Porcelain => t("瓷釉"),
            Self::Aurora => t("极光"),
            Self::Ink => t("墨线"),
        }
    }

    // Previews pass their own material without changing the active one, even temporarily.
    pub(crate) fn paint(self, painter: &Painter, r: Rect, radius: f32, base: Color32, active: bool) {
        if painter.clip_rect().intersects(r) {
            painter.add(self.shape(pal(), snap_rect(painter, r), radius, base, active, pixel_width(painter, 1.)));
        }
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

// A directionally lit metal finish. The narrow light/dark bands stay at the
// edges of the control. The broad, quieter centre is reserved for its label.
// The number of vertices does not depend on the control size or display DPI.
fn brushed(r: Rect, radius: f32, p: &Palette, base: Color32, active: bool) -> Mesh {
    let radius = radius.min(r.height() * 0.5).min(r.width() * 0.5);
    let base = base.lerp_to_gamma(p.line_hi, 0.09).lerp_to_gamma(p.accent, if active { 0.052 } else { 0. });
    let bright = base.lerp_to_gamma(Color32::WHITE, if p.light { 1. } else { 0.18 });
    let dark = if p.light { base.lerp_to_gamma(p.text2, 0.22) } else { base.lerp_to_gamma(Color32::BLACK, 0.33) };
    // Sample each rounded end at a fixed number of steps. Cap the end cap
    // so the specular band is still present on shallow tabs and square rails.
    let cap = radius.max(1.).min(r.height() * 0.34);
    let stops = [
        (0., 0.40),
        (cap * 0.06, 0.94),
        (cap * 0.22, 0.70),
        (cap * 0.50, 0.77),
        (cap, 0.52),
        (r.height() * 0.42, 0.35),
        (r.height() * 0.58, 0.20),
        (r.height() - cap, 0.35),
        (r.height() - cap * 0.5, 0.58),
        (r.height() - cap * 0.22, 0.34),
        (r.height() - cap * 0.06, 0.38),
        (r.height(), 0.06),
    ];
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(stops.len() * 2);
    mesh.reserve_triangles((stops.len() - 1) * 2);
    for (i, (offset, light)) in stops.into_iter().enumerate() {
        let dy = (radius - offset.min(r.height() - offset)).clamp(0., radius);
        let dx = radius - (radius * radius - dy * dy).max(0.).sqrt();
        let color = dark.lerp_to_gamma(bright, light);
        mesh.colored_vertex(pos2(r.left() + dx, r.top() + offset), color);
        mesh.colored_vertex(pos2(r.right() - dx, r.top() + offset), color);
        if i > 0 {
            let index = i as u32 * 2;
            mesh.add_triangle(index - 2, index - 1, index);
            mesh.add_triangle(index - 1, index + 1, index);
        }
    }
    mesh
}

impl Material {
    fn shape(self, p: &Palette, r: Rect, radius: f32, base: Color32, active: bool, edge_width: f32) -> Shape {
        if !r.is_positive() || !r.is_finite() {
            return Shape::Noop;
        }
        let radius = radius.clamp(0., r.width().min(r.height()) * 0.5);
        let base = if base.a() == 255 { base } else { p.bg2 };
        let line = if active { p.line_hi.lerp_to_gamma(p.accent, 0.45) } else { p.line };
        let border = |color| Shape::rect_stroke(r, radius, st(edge_width, color), StrokeKind::Inside);
        let edge = r.width() > radius * 2. + 4. && r.height() > 6.;
        let mut shapes = Vec::with_capacity(3);
        match self {
            Self::Flat => return egui::epaint::RectShape::new(r, radius, base, st(edge_width, line), StrokeKind::Inside).into(),
            Self::Satin | Self::Glass => {
                let k = if self == Self::Satin { 0.53 } else { 1. };
                let stroke = if active { line } else { p.line.lerp_to_gamma(p.line_hi, k * 0.38) };
                shapes.push(Shape::mesh(gradient(r, radius, corners(p, base, active, k))));
                shapes.push(border(stroke));
                if edge {
                    let highlight = Color32::from_white_alpha(((if p.light { 200. } else { 46. }) * k) as u8);
                    shapes.push(Shape::line_segment(
                        [pos2(r.left() + radius, r.top() + edge_width * 1.5), pos2(r.right() - radius, r.top() + edge_width * 1.5)],
                        st(edge_width, highlight),
                    ));
                }
            }
            Self::Brushed => {
                shapes.push(Shape::mesh(brushed(r, radius, p, base, active)));
                shapes.push(border(if active { line } else { p.line_hi }));
            }
            Self::Porcelain => {
                let glaze = base.lerp_to_gamma(Color32::WHITE, if p.light { 0.83 } else { 0.115 });
                let shade = base.lerp_to_gamma(p.line_hi, if p.light { 0.45 } else { 0.08 });
                let tint = if active { 0.10 } else { 0.035 };
                shapes.push(Shape::mesh(gradient(
                    r,
                    radius,
                    [glaze, glaze.lerp_to_gamma(p.accent, tint * 0.42), shade.lerp_to_gamma(p.accent, tint), base],
                )));
                if r.height().min(r.width()) > 7. {
                    let rim = Color32::from_white_alpha(if p.light { 240 } else { 38 });
                    shapes.push(Shape::rect_stroke(r.shrink(edge_width), (radius - edge_width).max(0.), st(edge_width, rim), StrokeKind::Inside));
                }
                shapes.push(border(line));
            }
            Self::Aurora => {
                let tint = if active { 0.24 } else { 0.11 } * if p.light { 0.73 } else { 1. };
                let a = base.lerp_to_gamma(p.accent, tint);
                let b = base.lerp_to_gamma(p.violet, tint);
                shapes.push(Shape::mesh(gradient(
                    r,
                    radius,
                    [a, b, base.lerp_to_gamma(p.violet, tint * 0.38), base.lerp_to_gamma(p.ok, tint * 0.53)],
                )));
                shapes.push(border(if active { line } else { p.line.lerp_to_gamma(p.violet, 0.22) }));
                if edge {
                    let y = r.top() + edge_width;
                    let strip = Rect::from_min_max(pos2(r.left() + radius, y), pos2(r.right() - radius, y + edge_width));
                    let glint = if active { 0.82 } else { 0.44 };
                    shapes.push(Shape::mesh(gradient(strip, 0., [a.lerp_to_gamma(p.accent, glint), b.lerp_to_gamma(p.violet, glint), b, a])));
                }
            }
            Self::Ink => {
                // Crisp thin rule and tight corners, without changing hit testing.
                let stroke = if active { p.accent } else { p.line_hi.lerp_to_gamma(p.text2, 0.25) };
                let fill = base.lerp_to_gamma(p.bg0, if active { 0.30 } else { 0.15 });
                return egui::epaint::RectShape::new(r, radius.min(2.), fill, st(if active { 1.35 } else { 1. }, stroke), StrokeKind::Inside).into();
            }
        }
        Shape::Vec(shapes)
    }
}

pub fn glass_surface(painter: &Painter, rect: Rect, radius: f32, base: Color32, active: bool) {
    Material::current().paint(painter, rect, radius, base, active);
}

/// Apply after normal frame metrics so all materials have identical hit targets.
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
            ui.painter().set(
                index,
                Material::current().shape(pal(), snap_rect(ui.painter(), r), self.corner_radius.nw as f32, self.fill, active, pixel_width(ui.painter(), 1.)),
            );
        }
        egui::InnerResponse { inner, response: prepared.end(ui) }
    }
}

/// The rail is drawn once per viewport and never underneath the text viewport.
pub fn rail_wash(ui: &egui::Ui) {
    let material = Material::current();
    if material == Material::Flat {
        return;
    }
    let r = snap_rect(ui.painter(), ui.max_rect().expand2(egui::vec2(0., 8.)));
    if !r.is_positive() || !r.is_finite() {
        return;
    }
    let p = pal();
    let base = p.bg0;
    let colors = match material {
        Material::Satin | Material::Glass => {
            let a = if p.light { 0.105 } else { 0.145 } * if material == Material::Satin { 0.53 } else { 1. };
            [
                base.lerp_to_gamma(p.accent, a),
                base.lerp_to_gamma(p.accent, a * 0.4),
                base.lerp_to_gamma(p.violet, a * 0.38),
                base.lerp_to_gamma(p.violet, a * 0.72),
            ]
        }
        Material::Brushed => {
            let edge = base.lerp_to_gamma(p.line_hi, 0.37);
            [edge, p.bg1, base, edge]
        }
        Material::Porcelain => [p.bg2, p.bg2, p.bg1, base],
        Material::Aurora => {
            let tint = if p.light { 0.13 } else { 0.18 };
            [base.lerp_to_gamma(p.accent, tint), base.lerp_to_gamma(p.ok, tint * 0.45), base.lerp_to_gamma(p.violet, tint), base]
        }
        Material::Ink => {
            let w = pixel_width(ui.painter(), 1.);
            ui.painter().vline(r.right() - w / 2., r.y_range(), st(w, p.line_hi));
            return;
        }
        Material::Flat => return,
    };
    ui.painter().add(Shape::mesh(gradient(r, 0., colors)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_mesh_is_bounded_even_on_tiny_controls() {
        for (w, h) in [(1., 1.), (16., 31.), (720., 180.)] {
            let r = Rect::from_min_size(pos2(1., 4.), egui::vec2(w, h));
            for radius in [0., 5., 11.] {
                for mesh in [gradient(r, radius, [Color32::WHITE; 4]), brushed(r, radius, &DARK, DARK.bg2, true)] {
                    assert!(mesh.is_valid());
                    assert!(mesh.vertices.len() <= 24);
                    assert!(mesh.vertices.iter().all(|v| r.expand(0.001).contains(v.pos)));
                }
            }
        }
    }

    #[test]
    fn satin_default_and_original_settings_are_stable() {
        assert_eq!(Material::default(), Material::Satin);
        for (name, expected) in [("Flat", Material::Flat), ("Satin", Material::Satin), ("Glass", Material::Glass)] {
            assert_eq!(serde_json::from_str::<Material>(&format!("\"{name}\"")).unwrap(), expected);
        }
        for (i, material) in Material::ALL.into_iter().enumerate() {
            assert_eq!(i, material as usize);
            let value = serde_json::to_string(&material).unwrap();
            assert_eq!(serde_json::from_str::<Material>(&value).unwrap(), material);
        }
    }

    #[test]
    fn every_material_has_a_distinct_opaque_readable_surface() {
        let r = Rect::from_min_size(pos2(0., 0.), egui::vec2(90., 38.));
        for (name, p, _) in THEMES {
            for active in [false, true] {
                for base in [p.bg0, p.bg1, p.bg2, p.bg3] {
                    let mut finishes = Vec::new();
                    for mode in Material::ALL {
                        let shape = mode.shape(p, r, 7., base, active, 1.);
                        let check = |color: Color32| {
                            assert_eq!(color.a(), 255);
                            assert!(contrast(luminance(p.text), luminance(color)) >= 4.5, "{name} {mode:?} {color:?}");
                        };
                        // Only the backing can intersect text, not the edge glints.
                        match &shape {
                            Shape::Rect(rect) => check(rect.fill),
                            Shape::Vec(parts) => {
                                let Shape::Mesh(mesh) = &parts[0] else { panic!("missing backing mesh") };
                                for vertex in &mesh.vertices {
                                    check(vertex.color);
                                }
                            }
                            _ => panic!("missing backing"),
                        }
                        assert!(!finishes.contains(&shape), "{name} {mode:?}");
                        finishes.push(shape);
                    }
                }
            }
        }
    }
}

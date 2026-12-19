//! A small, theme-aware landscape for the guide. Drawn only while the modal
//! is open. No texture uploads or timers are needed for the illustration.
use super::*;

fn ridge(p: &egui::Painter, r: Rect, layer: usize, high: Color32, low: Color32) {
    let mut mesh = egui::Mesh::default();
    let mut profile = Vec::with_capacity(113);
    let l = layer as f32;
    for i in 0..=112 {
        let t = i as f32 / 112.;
        let x = r.left() + t * r.width();
        let rolling = (t * 11. + l * 1.65).cos() * 0.106 + (t * 25. - l * 3.).cos() * 0.052;
        let crags = (t * 61. + 2.1 * l).sin() * 0.019 + (t * 119.).sin() * 0.009;
        let slope = (0.36 - t).max(0.) * 1.55;
        let y = r.top() + (0.50 + l * 0.121 + slope + rolling + crags).min(1.) * r.height();
        let point = pos2(x, y);
        profile.push(point);
        let opacity = (t * 4.).min(1.);
        mesh.colored_vertex(point, high.gamma_multiply(opacity));
        mesh.colored_vertex(pos2(x, r.bottom()), low.gamma_multiply(opacity));
        if i != 0 {
            let j = i * 2;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(profile, st(0.85, high.gamma_multiply(0.65))));
}

pub(super) fn header(ui: &mut egui::Ui, compact: bool) -> bool {
    let h = if compact { 46. } else { 82. };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter_at(r);
    let sky = BG2().lerp_to_gamma(ACCENT(), if is_light() { 0.08 } else { 0.12 });
    p.rect_filled(r, 12., sky);
    if r.width() > 435. {
        let w = (r.width() * 0.69).min(r.width() - 224.);
        let art = Rect::from_min_max(pos2(r.right() - w, r.top() + 2.), r.right_bottom() - vec2(10., 0.));
        let point = |u: f32, v: f32| pos2(art.left() + u * art.width(), art.top() + v * art.height());
        let moon = point(0.625, 0.40);
        let sun = if is_light() { Color32::from_rgb(245, 158, 82) } else { Color32::from_rgb(255, 215, 150) };
        for i in 1..=6 {
            p.circle_filled(moon, h * (0.221 + i as f32 * 0.026), sun.gamma_multiply(0.031));
        }
        p.circle_filled(moon, h * 0.213, sun);
        for (x, y) in [(0.22, 0.52), (0.30, 0.27), (0.42, 0.39), (0.51, 0.16), (0.70, 0.23), (0.79, 0.36), (0.86, 0.16)] {
            let c = point(x, y);
            let twinkle = st(1., ink(ACCENT()).gamma_multiply(0.68));
            p.hline(c.x - 2.2..=c.x + 2.2, c.y, twinkle);
            p.vline(c.x, c.y - 2.5..=c.y + 2.5, twinkle);
        }
        let iris = sky.lerp_to_gamma(VIOLET(), 0.43);
        let sea = BG2().lerp_to_gamma(ACCENT(), 0.70);
        ridge(&p, art, 0, iris, sky);
        ridge(&p, art, 1, sea, sky);
        ridge(&p, art, 2, BG1().lerp_to_gamma(ACCENT(), 0.39), BG2());
        ridge(&p, art, 3, BG0().lerp_to_gamma(ACCENT(), 0.21), BG1());
        // The signal emerges from the horizon and trails into the foothills.
        let path = [(0.10, 0.81), (0.20, 0.81), (0.218, 0.70), (0.235, 0.90), (0.256, 0.47), (0.275, 0.81), (0.36, 0.81)];
        p.add(Shape::line(path.map(|(x, y)| point(x, y)).to_vec(), st(1.25, ink(ACCENT()))));
        p.circle_filled(point(0.36, 0.81), 2.5, ink(ACCENT()));
    }
    let x = r.left() + 17.;
    if !compact {
        let brand = concat!("Q C C O M    /    ", env!("CARGO_PKG_VERSION"));
        p.text(pos2(x, r.top() + 20.), Align2::LEFT_CENTER, brand, FontId::new(10.5, mono_bold()), ink(ACCENT()));
    }
    let y = r.center().y + if compact { 0. } else { 10. };
    let title = FontId::new(if compact { 18. } else { 23. }, bold());
    let galley = crate::termview::session_label(ui, t("功能导览").into(), title, TEXT(), (r.width() - 72.).min(221.));
    p.galley(pos2(x, y - galley.size().y / 2.), galley, TEXT());
    let close = Rect::from_center_size(pos2(r.right() - 24., r.top() + 23.), vec2(29., 29.));
    let resp = ui.interact(close, ui.id().with("dismiss-guide"), Sense::click());
    p.circle_filled(close.center(), 14., if resp.hovered() { BG3() } else { BG1().gamma_multiply(0.83) });
    draw_icon(&p, close.shrink(7.), Icon::Close, TEXT());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("关闭  Esc")).clicked()
}

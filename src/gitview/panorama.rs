//! Horizontally scrollable Git timeline. Coordinates are topological indices,
//! never timestamps: a skewed clock must not reverse ancestry. The viewport
//! draws only intersecting columns and a small sampled overview.
use super::*;
use std::collections::{HashMap, HashSet};

const LEFT: f32 = 46.;
const TOP: f32 = 35.;
const MAX_COLUMNS: usize = 256;

#[derive(Default)]
pub(super) struct State {
    offset: f32,
    rise: f32,
    zoom: f32,
    full: bool,
    patch: Option<Patch>,
}

struct Patch {
    hash: String,
    path: String,
    since: Instant,
    sent: bool,
    body: Option<Result<String, String>>,
}

impl State {
    pub fn reset(&mut self) {
        self.offset = 0.;
        self.rise = 0.;
    }
    pub fn refresh(&mut self, old: &[Commit], new: &[Commit], index: &HashMap<String, usize>) {
        if self.offset > 0. {
            if let Some(i) = old.get(self.offset as usize).and_then(|c| index.get(&c.hash)) {
                self.offset = *i as f32 + self.offset.fract();
            } else {
                self.offset = self.offset.min(new.len().saturating_sub(1) as f32);
            }
        }
    }
    pub fn snippet(&self, hash: &str) -> Option<&str> {
        self.patch.as_ref().filter(|p| p.hash == hash)?.body.as_ref()?.as_ref().ok().map(String::as_str)
    }
    pub fn receive(&mut self, hash: String, path: String, value: Result<String, String>) {
        if let Some(p) = self.patch.as_mut().filter(|p| p.hash == hash && p.path == path) {
            p.body = Some(value);
        }
    }
    fn zoom(&self) -> f32 {
        if self.zoom == 0. {
            1.
        } else {
            self.zoom
        }
    }
}

#[derive(Clone, Copy)]
struct Canvas {
    rect: Rect,
    pitch: f32,
    spacing: f32,
    line: f32,
    first: f32,
    start: f32,
    count: usize,
}

fn lane(l: usize) -> f32 {
    if l % 2 == 1 {
        -((l / 2 + 1) as f32)
    } else {
        (l / 2) as f32
    }
}

impl Canvas {
    fn new(rect: Rect, count: usize, lanes: usize, state: &mut State) -> Self {
        let span = (rect.width() - 2. * LEFT).max(40.);
        let n = count.saturating_sub(1).max(1) as f32;
        let pitch = ((span / n).clamp(62., 116.) * state.zoom()).clamp(20., 192.);
        let extent = (rect.height() - TOP - 80.).max(30.);
        let spacing = (extent / (lanes.saturating_sub(1).max(1) as f32)).clamp(47., 102.);
        let y = rect.center().y + TOP * 0.5;
        let max_above = (lanes / 2) as f32 * spacing;
        let max_below = (lanes.saturating_sub(1) / 2) as f32 * spacing;
        let extra = ((max_above + max_below - extent) * 0.5).max(0.);
        state.rise = state.rise.clamp(-extra, extra);
        let line = y + (max_above - max_below) * 0.5 + state.rise;
        state.offset = state.offset.clamp(0., (n - span / pitch).max(0.));
        let start = if count <= 1 { rect.center().x } else { rect.right() - LEFT - (span - pitch * n).max(0.) * 0.5 };
        Self {
            rect,
            pitch,
            spacing,
            line,
            first: state.offset,
            start,
            count,
        }
    }
    fn x(self, i: usize) -> f32 {
        self.start - (i as f32 - self.first) * self.pitch
    }
    fn y(self, l: usize) -> f32 {
        self.line + lane(l) * self.spacing
    }
    fn point(self, i: usize, l: usize) -> egui::Pos2 {
        pos2(self.x(i), self.y(l))
    }
    fn index(self, x: f32) -> f32 {
        (self.start - x) / self.pitch + self.first
    }
    fn visible(self) -> std::ops::Range<usize> {
        let start = (self.index(self.rect.right()).floor() as usize).saturating_sub(1).min(self.count);
        let end = (self.index(self.rect.left()).ceil() as usize + 2).clamp(start, self.count);
        start..end
    }
    fn focus(self, state: &mut State, i: usize, l: usize) {
        state.offset = i as f32 - (self.start - self.rect.center().x) / self.pitch;
        state.rise += self.rect.center().y + TOP * 0.5 - self.y(l);
    }
    fn zoom_at(self, state: &mut State, x: f32, factor: f32) {
        let before = self.index(x);
        state.zoom = (state.zoom() * factor).clamp(0.2, 3.);
        let span = (self.rect.width() - 2. * LEFT).max(40.);
        let pitch = ((span / self.count.saturating_sub(1).max(1) as f32).clamp(62., 116.) * state.zoom).clamp(20., 192.);
        state.offset = before - (self.rect.right() - LEFT - x) / pitch;
    }
    fn hit(self, pos: egui::Pos2, rows: &[GraphRow]) -> Option<usize> {
        if !self.rect.contains(pos) || pos.y < self.rect.top() + TOP {
            return None;
        }
        let idx = self.index(pos.x).round() as usize;
        let p = self.point(idx, rows.get(idx)?.lane);
        (p.distance(pos) <= self.pitch.min(32.) * 0.5).then_some(idx)
    }
}

fn lineage(rows: &[GraphRow], i: usize, end: usize) -> HashSet<usize> {
    let mut result = HashSet::new();
    let mut stack = vec![i];
    while let Some(row) = stack.pop() {
        if result.insert(row) && row < end {
            if let Some(r) = rows.get(row) {
                stack.extend(&r.parents);
            }
        }
    }
    result
}

fn segment(p: &egui::Painter, a: egui::Pos2, b: egui::Pos2, color: Color32, w: f32) {
    let clip = p.clip_rect();
    if a.y.max(b.y) < clip.top() - 4. || a.y.min(b.y) > clip.bottom() + 4. {
        return;
    }
    if (a.y - b.y).abs() < 0.1 {
        p.line_segment([a, b], st(w, color));
    } else {
        let dx = (b.x - a.x) * 0.58;
        let pts = [a, a + vec2(dx, 0.), b - vec2(dx, 0.), b];
        for stroke in [st(w + 3., BG0()), st(w, color)] {
            p.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, stroke));
        }
    }
}

fn edges(p: &egui::Painter, canvas: Canvas, rows: &[GraphRow], indices: std::ops::Range<usize>, colors: &[Color32; 8], highlight: &HashSet<usize>, main_only: bool) {
    let step = canvas.pitch;
    let fade = |color: Color32, ok: bool| if ok { color } else { color.gamma_multiply(0.21) };
    let mut live = HashSet::new();
    for i in indices {
        let r = &rows[i];
        let center = canvas.point(i, r.lane);
        // The branch gets the longer part of the inter-column interval. A
        // small incoming bend still handles merges into reserved main lanes.
        let from = center.x + step * 0.21;
        let to = center.x - step * 0.79;
        for &l in &r.pass {
            let hi = if highlight.is_empty() { !main_only || l == 0 } else { live.contains(&l) };
            let tone = fade(colors[l % 8], hi);
            let y = canvas.y(l);
            segment(p, pos2(from, y), pos2(to, y), tone, if l == 0 { 3. } else { 2.3 });
        }
        for &l in &r.into {
            let hi = if highlight.is_empty() { !main_only || r.first_parent && l == 0 } else { live.remove(&l) };
            let tone = fade(colors[l % 8], hi);
            segment(p, pos2(from, canvas.y(l)), center, tone, if l == 0 { 3. } else { 2.3 });
        }
        for (k, &l) in r.out.iter().enumerate() {
            if highlight.contains(&i) {
                live.insert(l);
            }
            let hi = if highlight.is_empty() { !main_only || r.first_parent && l == 0 } else { highlight.contains(&i) };
            let tone = fade(colors[if l == 0 { r.lane % 8 } else { l % 8 }], hi);
            let width = if r.first_parent && k == 0 { 3. } else { 2.3 };
            segment(p, center, pos2(to, canvas.y(l)), tone, width);
        }
        if r.missing > 0 {
            let end = center - vec2((step * 0.5).min(23.), if r.out.is_empty() { 0. } else { 14. });
            p.extend(egui::Shape::dashed_line(&[center, end], st(1.6, TEXT3()), 3., 3.));
        }
    }
}

fn scale(p: &egui::Painter, c: Canvas, commits: &[Commit]) {
    let clip = c.rect;
    let mut x = clip.left() + c.x(0).rem_euclid(21.);
    while x < clip.right() {
        let mut y = clip.top() + TOP + 10.;
        while y < clip.bottom() {
            p.circle_filled(pos2(x, y), 0.8, TEXT3().gamma_multiply(0.21));
            y += 21.;
        }
        x += 21.;
    }
    p.hline(clip.x_range(), clip.top() + TOP - 4., st(1., LINE()));
    let mut right = f32::MAX;
    let mut date = String::new();
    for i in c.visible() {
        let x = c.x(i);
        p.vline(x, clip.top() + TOP - 10. ..=clip.top() + TOP - 4., st(1., LINE_HI()));
        if x > right - 87. || x > clip.right() - 29. || x < clip.left() + 29. {
            continue;
        }
        let stamp = absolute(commits[i].time);
        let day = stamp.get(..10).unwrap_or(&stamp);
        if day == date {
            continue;
        }
        date = day.to_owned();
        right = x;
        p.text(pos2(x, clip.top() + 13.), Align2::CENTER_CENTER, &date, FontId::monospace(10.5), TEXT3());
        p.vline(x, clip.top() + TOP..=clip.bottom(), st(1., LINE().gamma_multiply(0.45)));
    }
}

impl GitView {
    pub(super) fn panorama_ui(&mut self, ui: &mut Ui) {
        self.panorama_tools(ui);
        if self.commits.is_empty() {
            ui.centered_and_justified(|ui| ui.weak(if self.loading_log { t("正在读取提交…") } else { t("没有匹配的提交") }));
            return;
        }
        let n = self.commits.len();
        let (left, right) = ui.input(|i| (i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
        if (left || right) && ui.memory(|m| m.focused().is_none()) && self.confirm.is_none() && !self.inspecting() {
            let idx = self.selected_hash().and_then(|s| self.atlas.index.get(s)).copied().unwrap_or(0);
            let next = if left { (idx + 1).min(n - 1) } else { idx.saturating_sub(1) };
            self.select_commit(&self.commits[next].hash.clone());
            self.scroll_to_sel = true;
        }
        let h = ui.available_height().max(1.);
        let detail_height = if h < 274. || self.panorama.full { 0. } else { (h * 0.30).clamp(107., 225.) };
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (h - detail_height - 57.).max(76.)), Sense::click_and_drag());
        let p = ui.painter_at(r);
        let current = Canvas::new(r, n, self.graph_w, &mut self.panorama);
        let selected = self.selected_hash().and_then(|s| self.atlas.index.get(s)).copied();
        if std::mem::take(&mut self.scroll_to_sel) {
            if let Some(idx) = selected.filter(|&i| i < n) {
                current.focus(&mut self.panorama, idx, self.rows[idx].lane);
            }
        }
        if resp.hovered() {
            let (wheel, shift) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers.shift));
            let pointer = resp.hover_pos().unwrap_or(r.center());
            if shift || wheel.x.abs() > wheel.y.abs() {
                self.panorama.offset += (wheel.x + wheel.y) / current.pitch;
            } else if wheel.y.abs() > 0.01 {
                current.zoom_at(&mut self.panorama, pointer.x, (wheel.y * 0.004).exp());
            }
        }
        if resp.dragged() {
            self.panorama.offset += resp.drag_delta().x / current.pitch;
            self.panorama.rise += resp.drag_delta().y;
        }
        let canvas = Canvas::new(r, n, self.graph_w, &mut self.panorama);
        scale(&p, canvas, &self.commits);
        let content = Rect::from_min_max(r.min + vec2(0., TOP), r.max);
        let p = p.with_clip_rect(content);
        let hit = resp.hover_pos().and_then(|pos| canvas.hit(pos, &self.rows));
        let visible = canvas.visible();
        let colors = lane_colors();
        let tracked = hit.map(|i| lineage(&self.rows, i, visible.end)).unwrap_or_default();
        edges(&p, canvas, &self.rows, visible.clone(), &colors, &tracked, self.track_main());
        let mut taken = Vec::new();
        let mut labels = Vec::new();
        for i in visible.clone() {
            let row = &self.rows[i];
            let pos = canvas.point(i, row.lane);
            if !content.expand(14.).contains(pos) {
                continue;
            }
            let active = selected == Some(i) || hit == Some(i);
            let base = self.compare_anchor.as_deref() == Some(&self.commits[i].hash);
            let head = self.history_refs.head == Some(i);
            let mut color = if base { VIOLET() } else { colors[row.lane % 8] };
            if !active && (!self.evidence_matches(&self.commits[i].hash) || !tracked.is_empty() && !tracked.contains(&i) || self.track_main() && tracked.is_empty() && !row.first_parent) {
                color = color.gamma_multiply(0.28);
            }
            paint_commit(&p, pos, color, row.tag, self.commits[i].parents.len() > 1, head, active || base);
            self.evidence_icon(&p, pos + vec2(7., -9.), &self.commits[i].hash);
            taken.push(Rect::from_center_size(pos, vec2(26., 27.)));
            if active || head || row.tag || base || !self.commits[i].refs.is_empty() || canvas.pitch >= 77. {
                let priority = if active {
                    0
                } else if head || base {
                    1
                } else if row.tag {
                    2
                } else if self.commits[i].refs.is_empty() {
                    4
                } else {
                    3
                };
                labels.push((priority, i, pos, color));
            }
        }
        labels.sort_by_key(|x| x.0);
        let mut label_hit = None;
        for (priority, i, pos, tone) in labels {
            let c = &self.commits[i];
            let base = self.compare_anchor.as_deref() == Some(&c.hash);
            let head = self.history_refs.head == Some(i);
            let tag = c.refs.iter().find_map(|s| s.strip_prefix("tag: "));
            let simple = c.refs.first().map(String::as_str);
            let text = if base {
                format!("A · {}", &c.hash[..c.hash.len().min(8)])
            } else if head {
                format!("{}  HEAD", self.head_name())
            } else if let Some(tag) = tag {
                tag.to_owned()
            } else if let Some(name) = simple {
                name.to_owned()
            } else if priority == 0 {
                c.subject.clone()
            } else if canvas.pitch > 80. {
                c.hash[..c.hash.len().min(7)].to_string()
            } else {
                continue;
            };
            let color = if tag.is_some() && !head && !base {
                WARN()
            } else if priority == 4 {
                TEXT3()
            } else {
                tone
            };
            let font = if priority == 4 { FontId::monospace(10.5) } else { FontId::new(11.5, mono_bold()) };
            let w = (p.layout_no_wrap(text.clone(), font.clone(), color).size().x + 18.).min(154.).min(content.width());
            let half = ((content.width() - w) * 0.5).max(0.);
            let x = content.center().x + (pos.x - content.center().x).clamp(-half, half);
            for dy in [-28., 28.] {
                let rect = Rect::from_center_size(pos2(x, pos.y + dy), vec2(w, 22.));
                if !content.contains_rect(rect) || taken.iter().any(|r| r.intersects(rect)) {
                    continue;
                }
                if priority < 4 {
                    p.rect(rect, 6., BG1().lerp_to_gamma(color, 0.08), st(1., color.gamma_multiply(0.44)), egui::StrokeKind::Inside);
                }
                draw_ref_name(&p, rect.shrink2(vec2(8., 0.)), &text, font, color);
                taken.push(rect.expand(2.));
                if resp.hover_pos().is_some_and(|point| rect.contains(point)) {
                    label_hit = Some(i);
                }
                break;
            }
        }
        let item = hit.or(label_hit);
        if resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if let Some(i) = item {
            let c = &self.commits[i];
            let response = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
                ui.set_max_width(365.);
                ui.strong(&c.subject);
                self.evidence_hover(ui, &c.hash);
                ui.monospace(c.hash.as_str());
                ui.weak(format!("{} · {}", c.author, absolute(c.time)));
                self.history_refs.detail_labels(ui, &c.refs);
                if self.rows[i].missing > 0 {
                    ui.colored_label(WARN(), t("父提交不在当前列表里（可能被筛选掉了）"));
                }
            });
            if response.clicked() {
                let hash = c.hash.clone();
                if let Some(action) = history_compare::row_action(&hash, self.compare_anchor.as_deref(), ui.input(|i| i.modifiers.command)) {
                    self.compare_action(hash, action);
                } else if response.double_clicked() {
                    self.classic_detail(&hash);
                } else {
                    self.select_commit(&hash);
                }
            }
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        self.panorama_footer(ui, canvas);
        if detail_height > 0. {
            self.panorama_details(ui);
        }
    }
}

impl GitView {
    fn panorama_tools(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.add_space(6.);
            if self.compare_anchor.is_some() {
                self.comparison_banner(ui);
                return;
            }
            if let Some(branch) = self.scope.as_ref() {
                let width = (ui.available_width() * 0.22).min(165.);
                ui.add_sized(vec2(width, 25.), egui::Label::new(RichText::new(&branch.name).color(VIOLET())).truncate())
                    .on_hover_text(&branch.name);
                if ui.small_button("×").on_hover_text(t("显示全部分支")).clicked() {
                    self.scope = None;
                    self.reset_log();
                }
            }
            if ui.available_width() > 490. {
                ui.weak(tf("{} 个提交", &[&self.commits.len()]));
            }
            let width = (ui.available_width() - 164.).clamp(70., 308.);
            self.history_search(ui, width);
            self.comparison_button(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, if self.panorama.full { Icon::Restore } else { Icon::Maximize }, &t("全屏图谱"), self.panorama.full).clicked() {
                    self.panorama.full = !self.panorama.full;
                }
                if ui.available_width() > 90. {
                    self.head_controls(ui, 0.);
                }
            });
        });
    }

    fn panorama_footer(&mut self, ui: &mut Ui, canvas: Canvas) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding = vec2(6., 4.);
            ui.add_space(6.);
            let center = canvas.rect.center().x;
            if ui.button("−").clicked() {
                canvas.zoom_at(&mut self.panorama, center, 0.8);
            }
            if ui.button(format!("{:.0}%", self.panorama.zoom() * 100.)).on_hover_text(t("恢复缩放")).clicked() {
                self.panorama.zoom = 1.;
                self.panorama.reset();
                self.scroll_to_sel = true;
            }
            if ui.button("+").clicked() {
                canvas.zoom_at(&mut self.panorama, center, 1.25);
            }
            if ui.available_width() > 330. && self.atlas.has_more && self.commits.len() >= self.limit {
                if ui.add_enabled(!self.loading_log, egui::Button::new(t("加载更多"))).clicked() {
                    self.limit += PAGE;
                    self.load_log();
                }
            } else if self.loading_log {
                ui.spinner();
            }
            if ui.available_width() > 590. {
                ui.weak(t("滚轮缩放 · 拖动平移 · 双击查看详情"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(7.);
                let (mini, response) = ui.allocate_exact_size(vec2(ui.available_width().min(205.), 34.), Sense::click_and_drag());
                let p = ui.painter_at(mini);
                p.rect(mini, 6., BG1(), st(1., LINE_HI()), egui::StrokeKind::Inside);
                let rect = mini.shrink(5.);
                if rect.width() < 5. {
                    return;
                }
                let n = self.rows.len();
                let x = |i: usize| rect.right() - rect.width() * i as f32 / n.saturating_sub(1).max(1) as f32;
                let y = |l| rect.center().y + rect.height() * lane(l) / self.graph_w.max(2) as f32;
                let tones = lane_colors();
                let step = n.div_ceil(MAX_COLUMNS).max(1);
                for i in (0..n).step_by(step) {
                    let row = &self.rows[i];
                    let a = pos2(x(i), y(row.lane));
                    if step == 1 {
                        for &j in &row.parents {
                            p.line_segment([a, pos2(x(j), y(self.rows[j].lane))], st(1., tones[row.lane % 8].gamma_multiply(0.74)));
                        }
                    } else {
                        p.circle_filled(a, 0.9, tones[row.lane % 8]);
                    }
                }
                let visible = canvas.visible();
                let min = x(visible.end.saturating_sub(1));
                let max = x(visible.start);
                let view = Rect::from_min_max(pos2(min - 3., mini.top() + 1.), pos2(max + 3., mini.bottom() - 1.));
                p.rect(view, 4., ACCENT().gamma_multiply(0.11), st(1., ACCENT().gamma_multiply(0.66)), egui::StrokeKind::Inside);
                if let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged()) {
                    let i = (((rect.right() - pos.x) / rect.width() * n.saturating_sub(1) as f32).round() as usize).min(n - 1);
                    canvas.focus(&mut self.panorama, i, self.rows[i].lane);
                }
                response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("拖动缩略图定位提交"));
            });
        });
    }

    fn panorama_details(&mut self, ui: &mut Ui) {
        let Some(hash) = self.selected_hash().map(str::to_owned) else { return };
        let Some(c) = self.visible_commit(&hash).cloned() else { return };
        let r = ui.available_rect_before_wrap();
        ui.painter().rect_filled(r, 0., BG1());
        ui.painter().hline(r.x_range(), r.top(), st(1., LINE_HI()));
        let mut file = self
            .panorama
            .patch
            .as_ref()
            .filter(|p| p.hash == hash)
            .map(|p| p.path.clone())
            .or_else(|| self.info.as_ref()?.info.files.first().map(|f| f.path.clone()));
        let w = r.width();
        let mut open = false;
        ui.horizontal_top(|ui| {
            let meta = if w > 1024. {
                (w * 0.27).clamp(273., 438.)
            } else if w > 565. {
                (w * 0.41).min(340.)
            } else {
                w
            };
            ui.allocate_ui_with_layout(vec2(meta, r.height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("panorama-commit").show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(13, 9)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (avatar_rect, _) = ui.allocate_exact_size(vec2(23., 23.), Sense::hover());
                            avatar(ui.painter(), avatar_rect.center(), &c.author, 11.);
                            if hash_chip(ui, &hash[..hash.len().min(8)], ACCENT()).on_hover_text(t("点击复制完整哈希")).clicked() {
                                ui.ctx().copy_text(hash.clone());
                            }
                            ui.add(egui::Label::new(RichText::new(&c.author).color(TEXT2())).truncate());
                        });
                        ui.add(egui::Label::new(RichText::new(&c.subject).font(FontId::new(15., bold()))).truncate()).on_hover_text(&c.subject);
                        ui.weak(absolute(c.time));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(t("提交详情")).clicked() {
                                self.classic_detail(&hash);
                            }
                            self.evidence_button(ui, &hash);
                            if ui.button(t("合并预览")).clicked() {
                                self.start_merge_preview(hash.clone());
                            }
                            if ui.button(RichText::new(t("AI 评审")).color(VIOLET())).clicked() {
                                self.review_selected();
                            }
                        });
                        if w <= 565. && file.is_some() {
                            open = ui.button(t("文件差异")).clicked();
                        }
                    });
                });
            });
            if w <= 565. {
                return;
            }
            if w > 1024. {
                ui.separator();
                ui.allocate_ui_with_layout(vec2((w * 0.27).min(420.), r.height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                    if let Some(detail) = &self.info {
                        detail.file_summary(ui);
                        ui.spacing_mut().item_spacing.y = 0.;
                        egui::ScrollArea::vertical()
                            .id_salt(("panorama-files", &hash))
                            .show_rows(ui, history_ui::FILE_HEIGHT, detail.info.files.len(), |ui, range| {
                                for f in &detail.info.files[range] {
                                    let response = file_row(ui, f.status, &f.path, f.adds, f.dels, file.as_ref() == Some(&f.path));
                                    if response.clicked() {
                                        file = Some(f.path.clone());
                                    }
                                }
                            });
                    } else {
                        ui.spinner();
                    }
                });
            }
            ui.separator();
            ui.vertical(|ui| {
                if let Some(path) = file.clone() {
                    ui.horizontal(|ui| {
                        if icon_button(ui, Icon::Maximize, &t("文件差异"), false).clicked() {
                            open = true;
                        }
                        let width = ui.available_width().max(40.);
                        let response = ui.add_sized(vec2(width - 8., 26.), egui::Button::new(RichText::new(&path).monospace().color(TEXT2())).truncate());
                        egui::popup_below_widget(ui, response.id.with("paths"), &response, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                            ui.set_width(width.min(350.));
                            if let Some(d) = &self.info {
                                egui::ScrollArea::vertical().max_height(180.).show_rows(ui, 24., d.info.files.len(), |ui, range| {
                                    for f in &d.info.files[range] {
                                        if ui.add(egui::Button::new(&f.path).selected(path == f.path).truncate()).clicked() {
                                            file = Some(f.path.clone());
                                            ui.close_menu();
                                        }
                                    }
                                });
                            }
                        });
                        if response.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(response.id.with("paths")));
                        }
                    });
                    self.render_snippet(ui, &hash, &path, ui.available_height());
                } else {
                    ui.weak(t("没有改动的文件"));
                }
            });
        });
        if let Some(path) = file {
            if open {
                self.open_diff(c.subject, path.clone(), None, move |root| git::commit_diff(&root, &hash, &path).map(|text| (text, 0)));
            } else {
                self.ensure_snippet(hash, path);
            }
        }
    }

    pub(super) fn render_snippet(&self, ui: &mut Ui, hash: &str, path: &str, height: f32) {
        if let Some(render) = self.panorama.patch.as_ref().filter(|p| p.hash == hash && p.path == path).and_then(|p| p.body.as_ref()) {
            match render {
                Err(e) => {
                    ui.colored_label(WARN(), e);
                }
                Ok(text) if text.is_empty() => {
                    ui.weak(t("没有文本差异（可能是二进制文件或只改了权限）"));
                }
                Ok(text) => {
                    egui::ScrollArea::both().id_salt(("preview", hash, path)).max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        for line in text.lines().take(80) {
                            let tone = match line.as_bytes().first() {
                                Some(b'+') => OK(),
                                Some(b'-') => ERR(),
                                Some(b'@') => VIOLET(),
                                _ => TEXT2(),
                            };
                            let label = RichText::new(line).monospace().size(12.).color(tone);
                            ui.add(egui::Label::new(label).extend());
                        }
                    });
                }
            }
        } else {
            ui.spinner();
        }
    }
    pub(super) fn ensure_snippet(&mut self, hash: String, path: String) {
        if self.panorama.patch.as_ref().is_none_or(|p| p.hash != hash || p.path != path) {
            self.panorama.patch = Some(Patch {
                hash: hash.clone(),
                path: path.clone(),
                since: Instant::now(),
                sent: false,
                body: None,
            });
        }
        let patch = self.panorama.patch.as_mut().unwrap();
        if patch.sent {
            return;
        }
        let delay = Duration::from_millis(150).saturating_sub(patch.since.elapsed());
        if !delay.is_zero() {
            self.ctx.request_repaint_after(delay);
            return;
        }
        patch.sent = true;
        self.spawn(move |root| {
            let raw = archive::read_git(
                &root,
                &[
                    "show",
                    "--format=",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "--first-parent",
                    "-m",
                    &hash,
                    "--",
                    &format!(":(literal){path}"),
                ],
                48 * 1024,
            );
            let text = raw.map(|(bytes, limited)| {
                let body = String::from_utf8_lossy(&bytes);
                let snippet = body.find("\n@@").map(|pos| &body[pos + 1..]).unwrap_or(&body);
                let mut patch = snippet.lines().take(75).collect::<Vec<_>>().join("\n");
                if limited || snippet.lines().nth(75).is_some() {
                    patch.push_str("\n…");
                }
                patch
            });
            Msg::Atlas(atlas::Reply::Patch(hash, path, text))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))
    }

    #[test]
    fn hundred_thousand_rows_only_visit_intersecting_columns() {
        let commits: Vec<Commit> = (0..100_000)
            .map(|i| Commit {
                hash: format!("{i:040x}"),
                parents: if i < 99_999 { vec![format!("{:040x}", i + 1)] } else { vec![] },
                refs: if i == 0 { vec!["HEAD -> main".into()] } else { vec![] },
                ..Default::default()
            })
            .collect();
        let data = atlas::Prepared::from(commits);
        assert_eq!(data.width, 1);
        assert_eq!(data.rows.len(), 100_000);
        assert_eq!(data.index.get(&data.commits[99_999].hash), Some(&99_999));
        let mut state = State {
            offset: 87_000.,
            ..Default::default()
        };
        for zoom in [0.2, 1., 3.] {
            state.zoom = zoom;
            for w in [480., 960., 1920., 3840.] {
                let cv = Canvas::new(screen(w, 680.), data.rows.len(), data.width, &mut state);
                assert!(cv.visible().len() <= 200);
                assert!(cv.visible().contains(&87_000));
                let idx = 87_001;
                assert_eq!(cv.hit(cv.point(idx, 0), &data.rows), Some(idx));
                let track = lineage(&data.rows, idx, cv.visible().end);
                assert!(track.len() <= 201);
            }
        }
    }

    #[test]
    fn zoom_pivots_on_pointer_and_reflow_preserves_commit() {
        let rect = screen(800., 480.);
        let mut st = State { offset: 60., ..Default::default() };
        let before = Canvas::new(rect, 1000, 4, &mut st);
        let pivot = before.index(251.);
        before.zoom_at(&mut st, 251., 1.4);
        let after = Canvas::new(rect, 1000, 4, &mut st);
        assert!((after.index(251.) - pivot).abs() < 0.001);
        let old = vec![
            Commit {
                hash: "one".into(),
                ..Default::default()
            },
            Commit {
                hash: "two".into(),
                ..Default::default()
            },
        ];
        let mut new = old.clone();
        new.insert(
            0,
            Commit {
                hash: "three".into(),
                ..Default::default()
            },
        );
        st.offset = 1.2;
        st.refresh(&old, &new, &HashMap::from([("two".into(), 2)]));
        assert!((st.offset - 2.2).abs() < 0.001);
    }

    #[test]
    fn all_64_lanes_can_be_panned_into_view_and_picked() {
        let mut state = State::default();
        for l in 0..64 {
            let cv = Canvas::new(screen(640., 390.), 1, 64, &mut state);
            cv.focus(&mut state, 0, l);
            let centered = Canvas::new(cv.rect, 1, 64, &mut state);
            let p = centered.point(0, l);
            assert_eq!(centered.hit(p, &[GraphRow { lane: l, ..Default::default() }]), Some(0));
        }
    }

    #[test]
    fn panorama_never_checkouts_on_navigation_and_renders_at_half_width() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut view = GitView::new(GitSettings::default(), ctx.clone());
        let mut commits: Vec<_> = (0..22)
            .map(|i| Commit {
                hash: format!("{i:040x}"),
                subject: format!("UART repair {i}"),
                parents: vec![format!("{:040x}", i + 1)],
                refs: if i % 3 == 0 { vec![format!("feature/branch-{i}")] } else { vec![] },
                ..Default::default()
            })
            .collect();
        commits[0].refs = vec!["HEAD -> main".into()];
        let parent = commits[8].hash.clone();
        commits[1].parents.push(parent);
        let data = atlas::Prepared::from(commits);
        view.commits = data.commits;
        view.rows = data.rows;
        view.graph_w = data.width;
        view.atlas.install(data.index, data.width);
        view.history_refs.locate_head(&[], &view.commits);
        view.sel = Sel::Commit(view.commits[0].hash.clone());
        view.s.layout = atlas::Layout::Panorama;
        view.info = Some(history_ui::Details::new(CommitInfo {
            files: vec![git::FileChange {
                path: "an-extremely-long-name-in-a-sub-directory-应该裁剪并可切换/board.c".into(),
                ..Default::default()
            }],
            ..Default::default()
        }));
        for width in [360., 480., 640., 800., 960., 1500.] {
            let mut outer = 0.;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen(width, 710.)),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        view.atlas_toolbar(ui, false);
                        view.panorama_ui(ui);
                        outer = ui.min_rect().width();
                    });
                },
            );
            assert!(outer <= width + 2., "{width} expanded to {outer}");
            assert!(output.shapes.len() > 30);
            assert!(view.confirm.is_none() && view.history_click.is_none() && view.busy.is_none());
        }
    }
}

#[cfg(test)]
mod measurements {
    use super::*;
    use std::time::Duration;

    fn dataset() -> atlas::Prepared {
        atlas::Prepared::from(
            (0..100_000)
                .map(|i| Commit {
                    hash: format!("{i:040x}"),
                    subject: format!("UART / 重连策略 {i}"),
                    refs: if i % 200 == 0 { vec![format!("release/board-{i}")] } else { vec![] },
                    parents: if i == 99_999 {
                        vec![]
                    } else if i % 256 == 0 && i + 28 < 100_000 {
                        vec![format!("{:040x}", i + 1), format!("{:040x}", i + 28)]
                    } else {
                        vec![format!("{:040x}", i + 1)]
                    },
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    #[ignore = "Manual 3 × 60 s headless egui panorama workload"]
    fn profile_100k_frames() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut view = GitView::new(GitSettings::default(), ctx.clone());
        let data = dataset();
        view.commits = data.commits;
        view.rows = data.rows;
        view.graph_w = data.width;
        view.atlas.install(data.index, data.width);
        view.history_refs.locate_head(&[], &view.commits);
        view.sel = Sel::Commit(view.commits[0].hash.clone());
        view.s.layout = atlas::Layout::Panorama;
        for mode in ["scroll", "zoom-and-expand", "background-refresh"] {
            let mut times = vec![];
            let start = Instant::now();
            let mut next = start;
            let mut worker: Option<std::thread::JoinHandle<atlas::Prepared>> = None;
            let mut refresh = 0;
            let mut frames = 0usize;
            while start.elapsed() < Duration::from_secs(60) {
                if mode == "background-refresh" && start.elapsed().as_secs() >= refresh * 5 && worker.is_none() {
                    worker = Some(std::thread::spawn(dataset));
                    refresh += 1;
                }
                let before = Instant::now();
                if worker.as_ref().is_some_and(|w| w.is_finished()) {
                    let fresh = worker.take().unwrap().join().unwrap();
                    view.install_history(fresh);
                }
                view.panorama.offset = (frames * 23 % 99_900) as f32;
                view.panorama.full = mode == "zoom-and-expand" && frames % 120 < 60;
                view.panorama.zoom = if mode == "zoom-and-expand" { 0.3 + ((frames % 140) as f32 - 70.).abs() * 0.03 } else { 1. };
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 820.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                            view.atlas_toolbar(ui, false);
                            view.panorama_ui(ui);
                        });
                    },
                );
                assert!(!out.shapes.is_empty());
                times.push(before.elapsed().as_micros());
                frames += 1;
                next += Duration::from_micros(16_667);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            if let Some(w) = worker {
                w.join().unwrap();
            }
            times.sort_unstable();
            let rank = |n: usize| times[(frames * n).div_ceil(100) - 1] as f64 / 1000.;
            println!("{mode} frames={frames} p95={:.3}ms p99={:.3}ms max={:.3}ms n_refresh={refresh}", rank(95), rank(99), rank(100));
        }
    }
}

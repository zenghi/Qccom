//! The graph, subject and metadata share a single virtualized row. On narrow
//! panes metadata moves below the subject, leaving the graph continuous.
use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct RefIndex {
    remote: HashSet<String>,
    pub head: Option<usize>,
}

fn is_head(reference: &str) -> bool {
    reference == "HEAD" || reference.starts_with("HEAD -> ")
}

impl RefIndex {
    pub fn refresh_branches(&mut self, branches: &[Branch], commits: &[Commit]) {
        self.remote = branches.iter().filter(|b| b.kind == RefKind::Remote).map(|b| b.name.clone()).collect();
        self.locate_head(branches, commits);
    }

    pub fn locate_head(&mut self, branches: &[Branch], commits: &[Commit]) {
        // The hash also works with log decorations turned off. A detached
        // HEAD has no matching local branch and needs its own decoration.
        self.head = if let Some(b) = branches.iter().find(|b| b.head && !b.hash.is_empty()) {
            commits.iter().position(|c| c.hash == b.hash)
        } else {
            commits.iter().position(|c| c.refs.iter().any(|r| is_head(r)))
        };
    }

    fn ref_color(&self, name: &str) -> Color32 {
        if is_head(name) {
            ACCENT()
        } else if name.starts_with("tag: ") {
            WARN()
        } else if self.remote.contains(name) || name.ends_with("/HEAD") {
            VIOLET()
        } else {
            // Local names like feature/uart often have slashes too.
            OK()
        }
    }

    pub fn detail_labels(&self, ui: &mut Ui, refs: &[String]) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5., 4.);
            for name in refs {
                let chip = RefChip::new(ui.painter(), name, self.ref_color(name));
                let width = chip.width.min(ui.max_rect().width().max(1.));
                let (rect, response) = ui.allocate_exact_size(vec2(width, 21.), Sense::hover());
                chip.paint(ui.painter(), rect);
                response.on_hover_text(name);
            }
        });
    }
}

struct RefChip<'a> {
    name: &'a str,
    head: bool,
    tag: bool,
    color: Color32,
    width: f32,
}

impl<'a> RefChip<'a> {
    fn new(p: &egui::Painter, label: &'a str, color: Color32) -> Self {
        let head = is_head(label);
        let tag = label.starts_with("tag: ");
        let name = if label == "HEAD" {
            ""
        } else {
            label.strip_prefix("HEAD -> ").or_else(|| label.strip_prefix("tag: ")).unwrap_or(label)
        };
        let text = if name.is_empty() {
            0.
        } else {
            p.layout_no_wrap(name.into(), FontId::monospace(11.), color).size().x + 13.
        };
        let width = text
            + if head {
                42.
            } else if tag {
                9.
            } else {
                0.
            };
        Self { name, head, tag, color, width }
    }

    fn paint(&self, p: &egui::Painter, rect: Rect) {
        let p = p.with_clip_rect(rect);
        let col = self.color;
        let rect = rect.shrink2(vec2(0., 1.));
        p.rect(rect, 4., col.gamma_multiply(0.11), st(1., col.gamma_multiply(0.30)), egui::StrokeKind::Inside);
        let mut text = rect.shrink2(vec2(6., 0.));
        if self.head {
            let block = Rect::from_min_size(rect.min, vec2(42., rect.height()));
            p.rect_filled(block, 4., col);
            p.text(block.center(), Align2::CENTER_CENTER, "HEAD", FontId::new(10.5, mono_bold()), ON_ACCENT());
            text.min.x += 42.;
        } else if self.tag {
            let c = pos2(text.left() + 2., rect.center().y);
            p.add(egui::Shape::convex_polygon(
                vec![c + vec2(0., -3.), c + vec2(3., 0.), c + vec2(0., 3.), c + vec2(-3., 0.)],
                col,
                egui::Stroke::NONE,
            ));
            text.min.x += 9.;
        }
        if !self.name.is_empty() {
            draw_ref_name(&p, text, self.name, FontId::monospace(11.), col);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct HistoryLayout {
    pub height: f32,
    graph: f32,
    stacked: bool,
}

impl HistoryLayout {
    pub fn new(width: f32, lanes: usize) -> Self {
        let graph = (30. + lanes.saturating_sub(1) as f32 * LANE_W).min((width * 0.25).max(30.));
        let stacked = width - graph < 560.;
        Self {
            height: if stacked { 46. } else { 34. },
            graph,
            stacked,
        }
    }
}

fn label(p: &egui::Painter, x: f32, end: f32, y: f32, text: &str, font: FontId, color: Color32) {
    if end <= x + 6. {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(end - x);
    let g = p.layout_job(job);
    p.galley(pos2(x, y - g.size().y * 0.5), g, color);
}

impl GitView {
    /// The navigation button selects a loaded row only. In particular this
    /// does not arm history double-click checkout or alter the query.
    pub(super) fn locate_head(&mut self) {
        if let Some(c) = self.history_refs.head.and_then(|i| self.commits.get(i)) {
            let hash = c.hash.clone();
            self.history_click = None;
            self.select_commit(&hash);
            self.scroll_to_sel = true;
        }
    }

    pub(super) fn history_row(&self, ui: &mut Ui, index: usize, layout: HistoryLayout, now: i64) -> egui::Response {
        let c = &self.commits[index];
        let g = &self.rows[index];
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), layout.height), Sense::click());
        let p = ui.painter();
        let head = self.history_refs.head == Some(index);
        let selected = matches!(&self.sel, Sel::Commit(h) if h == &c.hash) || matches!(&self.sel,Sel::Compare(pair) if pair.target==c.hash);
        let base = self.compare_anchor.as_ref() == Some(&c.hash) || matches!(&self.sel,Sel::Compare(pair) if pair.base==c.hash);
        let hot = resp.hovered() || resp.has_focus() || resp.context_menu_opened();
        let accent = if base { VIOLET() } else { ACCENT() };
        let track = Rect::from_min_size(rect.min, vec2(layout.graph, layout.height));
        p.rect_filled(track, 0., BG1().gamma_multiply(0.62));
        p.vline(track.right(), track.y_range(), st(1., LINE().gamma_multiply(0.6)));
        let bounds = rect.shrink2(vec2(3., 1.));
        if selected || base {
            p.rect(
                bounds,
                R_WIDGET,
                accent.gamma_multiply(if hot { 0.18 } else { 0.11 }),
                st(1., accent.gamma_multiply(if hot { 0.52 } else { 0.27 })),
                egui::StrokeKind::Inside,
            );
            p.rect_filled(Rect::from_min_size(bounds.min + vec2(1., 5.), vec2(2.5, bounds.height() - 10.)), 2., accent);
        } else if hot {
            p.rect_filled(bounds, R_WIDGET, tint(14));
        }
        if resp.has_focus() {
            focus_ring(ui, bounds, 6., accent);
        }
        let step = (track.width() - 30.) / self.graph_w.saturating_sub(1).max(1) as f32;
        draw_graph_row(&p.with_clip_rect(track), track, g, c.parents.len() > 1, head, selected || base || hot, step);

        let left = track.right() + 9.;
        let mut right = rect.right() - 12.;
        let center = rect.center().y;
        let meta = center + if layout.stacked { 10. } else { 0. };
        if right - left >= 106. {
            let hash_color = if selected || base || hot { accent } else { TEXT3() };
            let hash = &c.hash[..7.min(c.hash.len())];
            let hash_rect = p.text(pos2(right, meta), Align2::RIGHT_CENTER, hash, FontId::monospace(11.5), hash_color);
            right = hash_rect.left() - 14.;
        }
        if right - left >= 200. {
            let time = relative(now, c.time);
            let time_rect = Rect::from_min_max(pos2(right - 84., meta - 9.), pos2(right, meta + 9.));
            p.with_clip_rect(time_rect).text(pos2(right, meta), Align2::RIGHT_CENTER, time, FontId::proportional(11.5), TEXT3());
            right -= 98.;
        }
        let mut subject_end = right;
        let mut x = left;
        // Reserve subject space before laying out badges. Keep HEAD first even
        // when a tag or another branch decorated the same commit first.
        if !layout.stacked {
            subject_end -= 124.;
        }
        let badge_limit = if layout.stacked { right } else { subject_end - 134. };
        let decorated_head = if head { c.refs.iter().find(|r| is_head(r)).map(String::as_str) } else { None };
        let head_ref = head.then_some(decorated_head.unwrap_or("HEAD"));
        let labels = head_ref.into_iter().chain(c.refs.iter().map(String::as_str).filter(|name| !is_head(name)));
        let count = c.refs.len() + usize::from(head && decorated_head.is_none());
        for (n, name) in labels.enumerate() {
            let remaining = badge_limit - x;
            if remaining < 21. {
                break;
            }
            let chip = RefChip::new(p, name, self.history_refs.ref_color(name));
            let budget = remaining.min(184.);
            let width = if chip.head && budget < 82. { 42. } else { chip.width.min(budget) };
            if width > budget || (!chip.head && width < chip.width && (n > 0 || width < 64.)) {
                let marker = format!("+{}", count.saturating_sub(n));
                label(p, x, badge_limit, meta, &marker, FontId::new(11., mono_bold()), chip.color);
                x = badge_limit;
                break;
            }
            chip.paint(p, Rect::from_min_size(pos2(x, meta - 10.), vec2(width, 20.)));
            x += width + 5.;
        }
        let author_x = if layout.stacked { x } else { subject_end + 12. };
        if right - author_x > 42. {
            if !layout.stacked {
                avatar(p, pos2(author_x + 9., meta), &c.author, 8.);
            }
            label(p, author_x + if layout.stacked { 0. } else { 23. }, right, meta, &c.author, FontId::proportional(11.5), TEXT2());
        }
        let title_y = if layout.stacked { center - 9. } else { center };
        let title_x = if layout.stacked { left } else { x };
        let end = if layout.stacked { rect.right() - 12. } else { subject_end };
        let font = if selected || base || head { FontId::new(13., bold()) } else { FontId::proportional(13.) };
        label(p, title_x, end, title_y, &c.subject, font, if selected || base || hot || head { TEXT() } else { LOG_TEXT() });

        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
            ui.set_max_width(380.);
            ui.strong(&c.subject);
            ui.weak(format!("{} · {}", c.author, absolute(c.time)));
            ui.monospace(&c.hash);
            if !c.refs.is_empty() {
                let shown = c.refs.len().min(8);
                self.history_refs.detail_labels(ui, &c.refs[..shown]);
                if c.refs.len() > shown {
                    ui.weak(format!("+{}", c.refs.len() - shown));
                }
            }
        })
    }
}

pub(super) const FILE_HEIGHT: f32 = 24.;

pub(super) fn visible_files(ui: &Ui, count: usize) -> std::ops::Range<usize> {
    let clip = ui.clip_rect();
    let top = ui.next_widget_position().y;
    let first = (((clip.top() - top) / FILE_HEIGHT).floor() as usize).min(count);
    let end = (((clip.bottom() - top) / FILE_HEIGHT).ceil() as usize).clamp(first, count);
    first..end
}

// Sum line counts on the info worker once. Scrolling a large commit then
// depends only on its visible files and does not scan the rest each frame.
pub(super) struct Details {
    pub info: CommitInfo,
    adds: u64,
    dels: u64,
}

impl Details {
    pub fn new(info: CommitInfo) -> Self {
        let (adds, dels) = info.files.iter().fold((0u64, 0u64), |(a, d), f| (a + f.adds.unwrap_or(0) as u64, d + f.dels.unwrap_or(0) as u64));
        Self { info, adds, dels }
    }

    pub fn file_summary(&self, ui: &mut Ui) {
        let (adds, dels) = (self.adds, self.dels);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
        let rect = rect.shrink2(vec2(14., 0.));
        let p = ui.painter().with_clip_rect(rect);
        let y = rect.top() + 9.;
        let mut right = rect.right();
        for (text, color) in [(format!("−{dels}"), ERR()), (format!("+{adds}"), OK())] {
            let badge = p.text(pos2(right, y), Align2::RIGHT_CENTER, text, FontId::new(11.5, mono_bold()), color);
            right = badge.left() - 9.;
        }
        label(&p, rect.left(), right, y, &tf("改动的文件  {}", &[&self.info.files.len()]), FontId::new(11.5, bold()), TEXT2());
        if adds + dels > 0 && rect.width() > 0. {
            let mid = rect.left() + rect.width() * (adds as f32 / (adds + dels) as f32);
            if adds > 0 {
                p.hline(rect.left()..=mid, rect.bottom() - 2., st(2.5, OK().gamma_multiply(0.75)));
            }
            if dels > 0 {
                p.hline(mid..=rect.right(), rect.bottom() - 2., st(2.5, ERR().gamma_multiply(0.75)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(ctx: &egui::Context) -> GitView {
        let mut view = GitView::new(GitSettings::default(), ctx.clone());
        view.commits = vec![
            Commit {
                hash: "abcd1234".into(),
                subject: "newer branch".into(),
                refs: vec!["origin/HEAD".into()],
                ..Default::default()
            },
            Commit {
                hash: "11223344".into(),
                subject: "fix UART".into(),
                author: "Engineer".into(),
                refs: vec!["tag: v1".into(), "origin/main".into(), "HEAD -> feature/very-long-firmware-branch-name".into()],
                ..Default::default()
            },
        ];
        view.branches = vec![
            Branch {
                head: true,
                name: "feature/very-long-firmware-branch-name".into(),
                hash: "11223344".into(),
                ..Default::default()
            },
            Branch {
                kind: RefKind::Remote,
                name: "origin/main".into(),
                hash: "11223344".into(),
                ..Default::default()
            },
        ];
        view.rows = git::graph(&view.commits);
        view.history_refs.refresh_branches(&view.branches, &view.commits);
        view
    }

    #[test]
    fn locate_head_keeps_filters_and_never_arms_checkout() {
        let mut view = fixture(&egui::Context::default());
        view.query = "author:Engineer".into();
        view.scope = Some(view.branches[1].clone());
        view.history_click = Some(("abcd1234".into(), Instant::now() + Duration::from_secs(2)));
        view.locate_head();
        assert!(view.sel == Sel::Commit("11223344".into()));
        assert!(view.scroll_to_sel && view.history_click.is_none());
        assert!(view.confirm.is_none() && view.busy.is_none() && view.history_choices.is_empty());
        assert_eq!(view.scope.as_ref().unwrap().name, "origin/main");
        assert_eq!(view.query, "author:Engineer");
        assert_eq!(view.history_refs.ref_color("feature/uart"), OK());
        assert_eq!(view.history_refs.ref_color("origin/main"), VIOLET());
        view.history_refs.locate_head(&view.branches, &view.commits[..1]);
        assert_eq!(view.history_refs.head, None);
        view.commits[1].refs = vec!["HEAD".into()];
        view.history_refs.locate_head(&[], &view.commits);
        assert_eq!(view.history_refs.head, Some(1));
    }

    #[test]
    fn commit_row_preserves_head_subject_and_hash_when_the_graph_is_dense() {
        for width in [245., 340., 620., 940.] {
            let ctx = egui::Context::default();
            crate::theme::load_fonts(&ctx);
            let mut view = fixture(&ctx);
            view.graph_w = MAX_LANES;
            view.rows[1].lane = MAX_LANES - 1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 170.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let layout = HistoryLayout::new(ui.available_width(), view.graph_w);
                    view.history_row(ui, 1, layout, 0);
                });
            });
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else { return None };
                    t.visual_bounding_rect().intersects(s.clip_rect).then_some(t.galley.text())
                })
                .collect::<Vec<_>>();
            for name in ["HEAD", "fix UART", "1122334"] {
                assert!(labels.contains(&name), "{width}: {name} missing in {labels:?}");
            }
        }
    }

    #[test]
    fn summary_counts_do_not_overflow_and_ignore_binary_stats() {
        let info = CommitInfo {
            files: vec![
                git::FileChange {
                    adds: Some(u32::MAX),
                    dels: Some(5),
                    ..Default::default()
                },
                git::FileChange {
                    adds: Some(1),
                    dels: Some(4),
                    ..Default::default()
                },
                git::FileChange::default(),
            ],
            ..Default::default()
        };
        let details = Details::new(info);
        assert_eq!((details.adds, details.dels), (u32::MAX as u64 + 1, 9));
    }

    #[test]
    fn only_visible_file_rows_are_laid_out_in_large_commits() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let top = ui.next_widget_position();
                ui.set_clip_rect(Rect::from_min_size(top + vec2(0., 99_995. * FILE_HEIGHT), vec2(300., 8. * FILE_HEIGHT)));
                assert_eq!(visible_files(ui, 100_000), 99_995..100_000);
                assert!(visible_files(ui, 0).is_empty());
            });
        });
    }
}

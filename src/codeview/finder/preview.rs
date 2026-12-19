//! Read-only context for the current F1 selection. Opening a preview never
//! creates an editor tab or adds a jump to navigation history.
use super::*;

const ROW: f32 = 18.0;
const MAX_ROWS: usize = 7;
const MAX_BYTES: usize = 512;

pub(super) fn height(rows: usize) -> f32 {
    if rows == 0 {
        0.0
    } else {
        34.0 + ROW * rows as f32
    }
}

pub(super) fn rows_for(budget: f32, groups: f32) -> usize {
    // Keep at least two navigable results per group before adding context.
    [MAX_ROWS, 5, 3].into_iter().find(|&n| height(n) + groups * 63.0 <= budget).unwrap_or(0)
}

struct Snippet {
    first: usize,
    target: usize,
    lines: Vec<String>,
}

impl Snippet {
    fn extract(text: &str, line: usize, buffer: Option<&Buf>) -> Self {
        let last = buffer.map_or_else(|| memchr::memchr_iter(b'\n', text.as_bytes()).count(), |b| b.lines() - 1);
        let target = line.min(last);
        let first = target.saturating_sub(MAX_ROWS / 2).min((last + 1).saturating_sub(MAX_ROWS));
        let clip = |line: &str| {
            // Bound layout and memory for generated sources and minified JS.
            if line.len() <= MAX_BYTES {
                line.trim_end_matches('\r').to_owned()
            } else {
                format!("{}…", &line[..line.floor_char_boundary(MAX_BYTES)])
            }
        };
        let lines = match buffer {
            // The UI already has line offsets, even for a multi-MiB line.
            Some(b) => (first..=(first + MAX_ROWS - 1).min(last)).map(|n| clip(b.line(n))).collect(),
            None => text.split('\n').skip(first).take(MAX_ROWS).map(clip).collect(),
        };
        Self { first, target, lines }
    }

    fn visible(&self, rows: usize) -> std::ops::Range<usize> {
        let start = (self.target - self.first).saturating_sub(rows / 2).min(self.lines.len().saturating_sub(rows));
        start..(start + rows).min(self.lines.len())
    }
}

#[derive(Default)]
pub(super) struct Preview {
    // Within one query the file list arrives before text hits and neither is
    // reordered. Changing the query drops this cache and any outstanding reply.
    ready: HashMap<usize, Option<Snippet>>,
    pending: Option<(usize, Receiver<Option<Snippet>>)>,
    selected: Option<usize>,
    due: f64,
}

impl Preview {
    fn update(&mut self, ctx: &egui::Context, now: f64, idx: usize, path: &Path, line: usize, buffer: Option<&Buf>) {
        if let Some((key, rx)) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    self.ready.insert(*key, result.ok().flatten());
                    self.pending = None;
                }
            }
        }
        if self.selected != Some(idx) {
            self.selected = Some(idx);
            self.due = now + 0.07;
        }
        if self.ready.contains_key(&idx) {
            return;
        }
        if let Some(b) = buffer {
            self.ready.insert(idx, Some(Snippet::extract(&b.text, line, Some(b))));
        } else if now < self.due {
            ctx.request_repaint_after(Duration::from_secs_f64(self.due - now));
        } else if self.pending.is_none() {
            // A quick run of arrow presses reads only the final file. Use the
            // searcher's size/encoding checks and its shared text cache.
            let (tx, rx) = mpsc::channel();
            self.pending = Some((idx, rx));
            let path = path.to_path_buf();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let snippet = cindex::cached_text(&path).map(|s| Snippet::extract(&s, line, None));
                if tx.send(snippet).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
    }
}

impl Finder {
    pub(super) fn show_preview(&mut self, ui: &mut Ui, view: &CodeView, rows: usize, now: f64) -> bool {
        let idx = self.selected;
        let (rel, line, hit) = if let Some(file) = self.files.get(idx) {
            (file.as_path(), file_location(&self.query).1.unwrap_or(1) - 1, None)
        } else if let Some(hit) = self.text.get(idx - self.files.len()) {
            (hit.path.as_path(), hit.line as usize, Some(hit))
        } else {
            return false;
        };
        let path = view.root.as_deref().unwrap_or(Path::new("")).join(rel);
        let doc = view.tabs.iter().find(|d| d.path == path && d.textual());
        self.preview.update(ui.ctx(), now, idx, &path, line, doc.map(|d| &d.buf));
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height(rows) - 6.0), Sense::click());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, R_WIDGET, highlight::pal::CANVAS());
        let result = self.preview.ready.get(&idx);
        let target = result.and_then(Option::as_ref).map_or(line, |s| s.target);
        let file = rel.file_name().unwrap_or_default().to_string_lossy();
        let name = if doc.is_some_and(Doc::dirty) {
            format!("{}  ·  {file}:{}", t("未保存"), target + 1)
        } else {
            format!("{file}:{}", target + 1)
        };
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), 22.0));
        p.rect_filled(header, R_WIDGET, BG2());
        p.text(header.left_center() + vec2(9., 0.), Align2::LEFT_CENTER, name, FontId::proportional(12.0), TEXT2());
        if let Some(Some(snippet)) = result {
            let lang = Lang::from_path(rel);
            let font = FontId::monospace(12.5);
            let gutter = 18.0 + (snippet.first + snippet.lines.len()).to_string().len() as f32 * 8.0;
            for (n, i) in snippet.visible(rows).enumerate() {
                let y = header.bottom() + 3.0 + n as f32 * ROW;
                let row = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), ROW));
                let active = snippet.first + i == snippet.target;
                if active {
                    p.rect_filled(row, 0., ACCENT().gamma_multiply(0.11));
                    p.rect_filled(Rect::from_min_size(row.min, vec2(2., ROW)), 0., ACCENT());
                }
                p.text(
                    row.left_center() + vec2(gutter - 9., 0.),
                    Align2::RIGHT_CENTER,
                    snippet.first + i + 1,
                    font.clone(),
                    if active { ACCENT() } else { TEXT3() },
                );
                let code = row.shrink2(vec2(5., 0.)).with_min_x(row.left() + gutter);
                let (job, mark) = line_job(&snippet.lines[i], hit.filter(|_| active && snippet.target == line), lang, font.clone());
                let g = ui.fonts(|f| f.layout_job(job));
                let shift = mark.map_or(0., |m| search_hit_offset(&g, g.text(), m, code.width()));
                p.with_clip_rect(code).galley(code.left_center() - vec2(shift, g.size().y * 0.5), g, TEXT());
            }
        } else {
            let msg = if result.is_some() { t("此文件无法预览") } else { t("加载中…") };
            p.text(rect.center() + vec2(0., 11.), Align2::CENTER_CENTER, msg, FontId::proportional(12.), TEXT2());
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(rel.display().to_string()).clicked()
    }
}

fn line_job(line: &str, hit: Option<&Hit>, lang: Lang, font: FontId) -> (egui::text::LayoutJob, Option<(usize, usize)>) {
    // If a source line changed since the search, prefer its current contents.
    // A clipped source line may omit the entire matching span.
    let Some(hit) =
        hit.filter(|h| line.trim() == h.text || (line.len() >= MAX_BYTES && line.ends_with('…')) || ((h.text.starts_with('…') || h.text.ends_with('…')) && line.contains(h.text.trim_matches('…'))))
    else {
        return (highlight::layout(&line.replace('\t', "    "), lang, font), None);
    };
    // Search already located the exact match, even for case-insensitive regex
    // and truncated long lines. Preserve indentation when the whole line fits.
    let mut job = egui::text::LayoutJob::default();
    let fmt = egui::TextFormat::simple(font.clone(), highlight::pal::Syntax::current(Some(lang)).get(highlight::pal::Role::TEXT));
    if line.trim() == hit.text {
        job.append(&line[..line.len() - line.trim_start().len()].replace('\t', "    "), 0., fmt.clone());
    }
    let (a, b) = hit.m;
    job.append(&hit.text[..a].replace('\t', "    "), 0., fmt.clone());
    let start = job.text.len();
    let mut mark = egui::TextFormat::simple(font, FIND_FG());
    mark.background = FIND_BG();
    job.append(&hit.text[a..b].replace('\t', "    "), 0., mark);
    let end = job.text.len();
    job.append(&hit.text[b..].replace('\t', "    "), 0., fmt);
    (job, Some((start, end)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_clamps_pasted_line_numbers_and_never_loses_the_selected_row() {
        let text = "0\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9";
        let buf = Buf::new(text.replace("\r\n", "\n"));
        for n in [0, 1, 4, 7, 8, 9, usize::MAX] {
            let disk = Snippet::extract(text, n, None);
            let open = Snippet::extract(&buf.text, n, Some(&buf));
            assert_eq!(open.lines, disk.lines);
            assert_eq!(disk.target, n.min(9));
            for rows in [3, 5, MAX_ROWS] {
                let visible = disk.visible(rows);
                assert_eq!(visible.len(), rows);
                assert!(visible.contains(&(disk.target - disk.first)));
                assert_eq!(disk.lines[disk.target - disk.first], n.min(9).to_string());
            }
        }
        assert_eq!(rows_for(180., 2.), 0);
        assert_eq!(rows_for(225., 2.), 3);
        assert_eq!(rows_for(255., 2.), 5);
        assert_eq!(rows_for(300., 2.), 7);
    }

    #[test]
    fn unsaved_preview_wins_over_disk_and_highlights_exact_utf8_match_after_tabs() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("test.c");
        std::fs::write(&path, "int old;").unwrap();
        let mut view = CodeView::new(CodeSettings::default());
        let mut doc = Doc::load(&path, temp.path()).unwrap();
        doc.ed.replace_ranges(&mut doc.buf, vec![(0..0, "head\n\t温度\tGPIO();\n".into())], 0.);
        view.tabs.push(doc);
        let mut f = Finder::default();
        f.text.push(Hit {
            path,
            line: 1,
            text: "温度\tGPIO();".into(),
            m: (7, 11),
        });
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                f.show_preview(ui, &view, 3, 1.0);
            });
        });
        assert!(f.preview.pending.is_none());
        let snippet = f.preview.ready[&0].as_ref().unwrap();
        assert_eq!(snippet.lines, ["head", "\t温度\tGPIO();", "int old;"]);
        let (job, mark) = line_job(&snippet.lines[1], Some(&f.text[0]), Lang::C, FontId::monospace(12.));
        let (a, b) = mark.unwrap();
        assert_eq!(&job.text[a..b], "GPIO");
        assert_eq!(&job.text[..a], "    温度    ");
        assert!(view.tabs[0].dirty());
        assert!(view.tabs[0].goto.is_none());
    }

    #[test]
    fn rapid_navigation_skips_intermediate_files_and_discards_stale_replies() {
        let ctx = egui::Context::default();
        let mut f = Finder::default();
        let path = Path::new("missing");
        f.preview.update(&ctx, 1., 0, path, 0, None);
        f.preview.update(&ctx, 1.04, 1, path, 0, None);
        f.preview.update(&ctx, 1.1, 1, path, 0, None);
        assert!(f.preview.pending.is_none());
        let (tx, rx) = mpsc::channel();
        f.preview.pending = Some((1, rx));
        f.changed(2.);
        assert!(tx.send(None).is_err());
        assert!(f.preview.ready.is_empty());
    }

    #[test]
    fn disk_preview_is_deferred_and_reuses_a_bounded_snippet_for_long_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.txt");
        std::fs::write(&path, format!("head\r\n{}TARGET\r\nend", "功率".repeat(120))).unwrap();
        let ctx = egui::Context::default();
        let mut cache = Preview::default();
        cache.update(&ctx, 0., 0, &path, 1, None);
        assert!(cache.pending.is_none());
        cache.update(&ctx, 0.1, 0, &path, 1, None);
        let deadline = Instant::now() + Duration::from_secs(5);
        while cache.pending.is_some() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
            cache.update(&ctx, 0.2, 0, &path, 1, None);
        }
        let line = &cache.ready[&0].as_ref().unwrap().lines[1];
        assert!(line.ends_with('…') && line.len() <= MAX_BYTES + 3);
        let hit = Hit {
            path: path.clone(),
            line: 1,
            text: "…TARGET".into(),
            m: (3, 9),
        };
        let (job, mark) = line_job(line, Some(&hit), Lang::Plain, FontId::monospace(12.));
        let (a, b) = mark.unwrap();
        assert_eq!(&job.text[a..b], "TARGET");
        assert!(line_job("changed", Some(&hit), Lang::Plain, FontId::monospace(12.)).1.is_none());
        cache.update(&ctx, 1., 0, &path, 1, None);
        assert!(cache.pending.is_none());
    }
}

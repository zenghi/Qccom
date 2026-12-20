//! Read-only Git snapshot. Paths are labels only: even a symlink is read as a blob.
use super::*;
use std::io::Read;
use std::process::{Command, Stdio};

const PREVIEW_LIMIT: usize = 2 * 1024 * 1024;
const TREE_LIMIT: usize = 16 * 1024 * 1024;
const HIT_LIMIT: usize = 500;

struct File {
    path: Vec<u8>,
    folded: String,
    oid: String,
    size: u64,
}

struct Hit {
    file: usize,
    line: usize, // 1-based for grep, 0 for name search
    excerpt: String,
}

struct Hits {
    items: Vec<Hit>,
    truncated: bool,
}

struct Document {
    text: String,
    starts: Vec<u32>,
    gbk: bool,
}

// Cap output at the pipe, not after collecting the entire tree or grep result.
pub(super) fn read_git(root: &Path, args: &[&str], limit: usize) -> Result<(Vec<u8>, bool), String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(root)
        .args(["-c", "grep.column=false", "-c", "grep.heading=false", "-c", "grep.break=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stderr = child.stderr.take().unwrap();
    let error = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.take(4096).read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).trim().to_owned()
    });
    let mut data = Vec::new();
    let result = child.stdout.take().unwrap().take(limit as u64 + 1).read_to_end(&mut data);
    let truncated = data.len() > limit;
    if truncated || result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let err = error.join().unwrap_or_default();
    result.map_err(|e| e.to_string())?;
    if !truncated && !status.success() && !(args[0] == "grep" && status.code() == Some(1)) {
        return Err(if err.is_empty() { tf("git {} 失败", &[&args[0]]) } else { err });
    }
    data.truncate(limit);
    Ok((data, truncated))
}

fn tree(root: &Path, hash: &str) -> Result<Vec<File>, String> {
    if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(t("无效的提交哈希"));
    }
    let (data, truncated) = read_git(root, &["ls-tree", "-r", "-z", "-l", "--full-tree", hash, "--"], TREE_LIMIT)?;
    if truncated {
        return Err(t("此提交的文件清单超过 16 MB，无法浏览"));
    }
    let mut files = Vec::new();
    for record in data.split(|&b| b == 0).filter(|r| !r.is_empty()) {
        let malformed = || t("无法读取提交的文件清单");
        let tab = record.iter().position(|&b| b == b'\t').ok_or_else(malformed)?;
        let meta = std::str::from_utf8(&record[..tab]).map_err(|_| malformed())?;
        let mut fields = meta.split_ascii_whitespace().skip(1);
        if fields.next() != Some("blob") {
            continue; // gitlink
        }
        let oid = fields.next().ok_or_else(malformed)?.to_owned();
        let size = fields.next().and_then(|s| s.parse().ok()).ok_or_else(malformed)?;
        let path = record[tab + 1..].to_vec();
        let folded = String::from_utf8_lossy(&path).to_lowercase();
        files.push(File { path, folded, oid, size });
    }
    files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn by_path(files: &[File], filter: &str) -> Hits {
    let filter = filter.to_lowercase().replace('\\', "/");
    let items = files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.folded.contains(&filter))
        .map(|(file, _)| Hit {
            file,
            line: 0,
            excerpt: String::new(),
        })
        .collect();
    Hits { items, truncated: false }
}

fn by_content(root: &Path, hash: &str, files: &[File], query: &str) -> Result<Hits, String> {
    let (data, mut truncated) = read_git(root, &["grep", "-I", "-z", "-n", "-i", "-F", "--no-color", "--no-textconv", "-e", query, hash, "--"], PREVIEW_LIMIT)?;
    // With -z the path and number end in NUL, but the text ends in LF.
    // Never split the path on whitespace, colons or even newlines.
    let mut bytes = data.as_slice();
    let mut items = Vec::new();
    while !bytes.is_empty() {
        if items.len() == HIT_LIMIT {
            truncated = true;
            break;
        }
        let mut fields = bytes.splitn(3, |&b| b == 0);
        let Some(path) = fields.next().and_then(|p| p.strip_prefix(hash.as_bytes())).and_then(|p| p.strip_prefix(b":")) else {
            break;
        };
        let Some(line) = fields.next().and_then(|s| std::str::from_utf8(s).ok()).and_then(|s| s.parse().ok()) else {
            break;
        };
        let Some(tail) = fields.next() else { break };
        let end = tail.iter().position(|&b| b == b'\n').unwrap_or(tail.len());
        if let Ok(file) = files.binary_search_by(|f| f.path.as_slice().cmp(path)) {
            let excerpt = String::from_utf8_lossy(&tail[..end.min(384)]).trim().to_owned();
            items.push(Hit { file, line, excerpt });
        }
        bytes = tail.get(end + 1..).unwrap_or_default();
    }
    Ok(Hits { items, truncated })
}

fn read_blob(root: &Path, file: &File) -> Result<Document, String> {
    if file.size > PREVIEW_LIMIT as u64 {
        return Err(t("文件超过 2 MB，已跳过预览"));
    }
    let (bytes, truncated) = read_git(root, &["cat-file", "blob", &file.oid], PREVIEW_LIMIT)?;
    if truncated {
        return Err(t("文件超过 2 MB，已跳过预览"));
    }
    let (text, gbk) = crate::cindex::decode(&bytes).ok_or_else(|| t("二进制文件，无法预览文本"))?;
    let starts = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i as u32 + 1))
        .filter(|&i| (i as usize) < text.len())
        .collect();
    Ok(Document { text, starts, gbk })
}

enum Job {
    Paths(String),
    Grep(String),
    Preview(usize),
}

enum Output {
    Tree(Arc<Vec<File>>),
    Matches(Hits),
    Preview(Document),
}

// One worker per modal. Coalesce successive keystrokes and ignore stale responses.
fn worker(root: PathBuf, hash: String, ctx: egui::Context, jobs: Receiver<(u64, Job)>, tx: Sender<(u64, Result<Output, String>)>) {
    let send = |id, output| {
        let sent = tx.send((id, output)).is_ok();
        ctx.request_repaint();
        sent
    };
    let files = match tree(&root, &hash) {
        Ok(files) => Arc::new(files),
        Err(e) => {
            send(0, Err(e));
            return;
        }
    };
    if !send(0, Ok(Output::Tree(files.clone()))) {
        return;
    }
    while let Ok(first) = jobs.recv() {
        let (id, job) = jobs.try_iter().last().unwrap_or(first);
        let output = match job {
            Job::Paths(filter) => Ok(Output::Matches(by_path(&files, &filter))),
            Job::Grep(query) => by_content(&root, &hash, &files, &query).map(Output::Matches),
            Job::Preview(index) => read_blob(&root, &files[index]).map(Output::Preview),
        };
        if !send(id, output) {
            break;
        }
    }
}

pub(super) struct Panel {
    hash: String,
    jobs: Sender<(u64, Job)>,
    rx: Receiver<(u64, Result<Output, String>)>,
    generation: u64,
    pending: bool,
    error: Option<String>,
    files: Option<Arc<Vec<File>>>,
    content: bool,
    query: String,
    hits: Option<Hits>,
    selected: Option<usize>,
    document: Option<Document>,
    jump: bool,
    reset_list: bool,
}

impl Panel {
    pub(super) fn new(root: PathBuf, hash: String, ctx: egui::Context) -> Self {
        let (jobs, requests) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let revision = hash.clone();
        std::thread::spawn(move || worker(root, revision, ctx, requests, tx));
        let mut panel = Self {
            hash,
            jobs,
            rx,
            generation: 0,
            pending: false,
            error: None,
            files: None,
            content: false,
            query: String::new(),
            hits: None,
            selected: None,
            document: None,
            jump: false,
            reset_list: false,
        };
        panel.submit(Job::Paths(String::new()));
        panel
    }

    fn submit(&mut self, job: Job) {
        self.generation += 1;
        self.pending = self.jobs.send((self.generation, job)).is_ok();
        self.error = (!self.pending).then(|| t("无法读取提交的文件清单"));
    }

    fn poll(&mut self) {
        while let Ok((id, output)) = self.rx.try_recv() {
            if id != 0 && id != self.generation {
                continue;
            }
            match output {
                Ok(Output::Tree(files)) => {
                    self.files = Some(files);
                    continue;
                }
                Ok(Output::Matches(hits)) => {
                    self.hits = Some(hits);
                    self.reset_list = true;
                }
                Ok(Output::Preview(doc)) => {
                    self.document = Some(doc);
                    self.jump = true;
                }
                Err(msg) => self.error = Some(msg),
            }
            self.pending = false;
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let mut search = false;
        ui.horizontal(|ui| {
            let width = ui.available_width();
            if width > 480. {
                if hash_chip(ui, self.hash.get(..8).unwrap_or(&self.hash), VIOLET()).on_hover_text(t("复制提交哈希")).clicked() {
                    ui.ctx().copy_text(self.hash.clone());
                }
                ui.colored_label(TEXT3(), t("只读"));
                ui.separator();
            }
            changed |= ui.selectable_value(&mut self.content, false, t("路径")).changed();
            changed |= ui.selectable_value(&mut self.content, true, t("内容")).changed();
            let hint = if self.content {
                t("输入文本后按回车搜索此提交")
            } else {
                t("按文件名或路径筛选")
            };
            let edit = ui.add(egui::TextEdit::singleline(&mut self.query).desired_width((ui.available_width() - 72.).max(55.)).hint_text(hint));
            changed |= edit.changed();
            search = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if !self.query.is_empty() && icon_button(ui, Icon::Close, &t("清空搜索"), false).clicked() {
                self.query.clear();
                changed = true;
                edit.request_focus();
            }
            if self.content {
                search |= icon_button(ui, Icon::Search, &t("搜索"), false).clicked();
            }
        });
        if changed || search {
            self.generation += 1;
            self.hits = None;
            self.selected = None;
            self.document = None;
            self.error = None;
            self.pending = false;
            if !self.content {
                self.submit(Job::Paths(self.query.clone()));
            } else if search && !self.query.is_empty() {
                self.submit(Job::Grep(self.query.clone()));
            }
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui) {
        self.poll();
        if self.files.is_none() {
            if let Some(err) = &self.error {
                ui.colored_label(ERR(), err);
            } else {
                ui.spinner();
            }
            return;
        }
        self.toolbar(ui);
        ui.separator();
        let width = ui.available_width();
        let height = ui.available_height().max(1.);
        if width < 565. {
            if self.selected.is_some() {
                self.viewer(ui, true);
            } else {
                self.list(ui);
            }
        } else {
            ui.horizontal_top(|ui| {
                let left = (width * 0.34).clamp(205., 345.);
                ui.allocate_ui_with_layout(vec2(left, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(left);
                    self.list(ui);
                });
                ui.separator();
                ui.allocate_ui_with_layout(ui.available_size(), egui::Layout::top_down(egui::Align::Min), |ui| self.viewer(ui, false));
            });
        }
    }

    fn list(&mut self, ui: &mut Ui) {
        let Some(hits) = self.hits.as_ref() else {
            if self.pending {
                ui.spinner();
            } else if let Some(err) = &self.error {
                ui.colored_label(ERR(), err);
            } else {
                ui.colored_label(TEXT3(), t("输入文本后按回车搜索此提交"));
            }
            return;
        };
        let count = hits.items.len();
        let summary = if hits.truncated {
            tf("已截断 · {} 处匹配", &[&count])
        } else if self.content {
            tf("{} 处匹配", &[&count])
        } else {
            tf("{} 个文件", &[&count])
        };
        ui.label(RichText::new(summary).size(12.).color(if hits.truncated { WARN() } else { TEXT3() }));
        let files = self.files.as_ref().unwrap();
        let mut clicked = None;
        let mut area = egui::ScrollArea::vertical().id_salt("snapshot-files").auto_shrink([false, false]);
        if std::mem::take(&mut self.reset_list) {
            area = area.vertical_scroll_offset(0.);
        }
        ui.spacing_mut().item_spacing.y = 0.;
        area.show_rows(ui, 42., count, |ui, rows| {
            for index in rows {
                let hit = &hits.items[index];
                let file = &files[hit.file];
                let path = String::from_utf8_lossy(&file.path);
                let (dir, name) = path.rsplit_once('/').unwrap_or((".", path.as_ref()));
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
                let p = ui.painter().with_clip_rect(r.shrink2(vec2(6., 0.)));
                let active = self.selected == Some(index);
                list_selection(&p, r, &resp, active, ACCENT());
                file_badge(&p, r.min + vec2(20., 15.), name);
                let title = if hit.line > 0 { format!("{name}  ·  L{}", hit.line) } else { name.to_owned() };
                p.text(r.min + vec2(35., 13.), Align2::LEFT_CENTER, title, FontId::new(13., bold()), if active { ACCENT() } else { TEXT() });
                p.text(
                    r.min + vec2(35., 29.),
                    Align2::LEFT_CENTER,
                    if hit.line > 0 { &hit.excerpt } else { dir },
                    FontId::proportional(11.5),
                    TEXT3(),
                );
                if resp.on_hover_text(path.as_ref()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    clicked = Some((index, hit.file));
                }
            }
        });
        if let Some((index, file)) = clicked {
            let same = self.selected.is_some_and(|i| hits.items[i].file == file);
            self.selected = Some(index);
            if same && self.document.is_some() {
                self.jump = true;
            } else {
                self.document = None;
                self.submit(Job::Preview(file));
            }
        }
    }

    fn viewer(&mut self, ui: &mut Ui, narrow: bool) {
        let Some(hit) = self.selected.and_then(|i| self.hits.as_ref()?.items.get(i)) else {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.4).max(0.));
                ui.colored_label(TEXT3(), t("选择文件预览该提交中的内容"));
            });
            return;
        };
        let file = &self.files.as_ref().unwrap()[hit.file];
        let path = String::from_utf8_lossy(&file.path);
        let mut back = false;
        ui.horizontal(|ui| {
            if narrow {
                back = icon_button(ui, Icon::Back, &t("返回文件列表"), false).clicked();
            }
            if icon_button(ui, Icon::Files, &t("复制相对路径"), false).clicked() {
                ui.ctx().copy_text(path.to_string());
            }
            if let Some(doc) = &self.document {
                if icon_button(ui, Icon::Copy, &t("复制文件内容"), false).clicked() {
                    ui.ctx().copy_text(doc.text.clone());
                }
                if doc.gbk {
                    ui.colored_label(WARN(), "GBK");
                }
            }
            ui.label(RichText::new(crate::app::human_bytes(file.size)).small().color(TEXT3()));
            ui.add(egui::Label::new(RichText::new(path.as_ref()).strong()).truncate()).on_hover_text(path.as_ref());
        });
        if back {
            self.selected = None;
            self.document = None;
            self.error = None;
            self.generation += 1;
            self.pending = false;
            return;
        }
        ui.separator();
        if let Some(err) = &self.error {
            ui.colored_label(WARN(), err);
        } else if let Some(doc) = &self.document {
            doc.show(ui, Lang::from_path(Path::new(path.as_ref())), hit.line, std::mem::take(&mut self.jump));
        } else {
            ui.spinner();
        }
    }
}

impl Document {
    fn show(&self, ui: &mut Ui, lang: Lang, target: usize, jump: bool) {
        if self.text.is_empty() {
            ui.colored_label(TEXT3(), t("空文件"));
            return;
        }
        let mut area = egui::ScrollArea::both().id_salt("snapshot-code").auto_shrink([false, false]);
        let row = 20.;
        if jump {
            let top = (target.saturating_sub(1) as f32 * row - ui.available_height() * 0.35).max(0.);
            area = area.scroll_offset(vec2(0., top));
        }
        ui.spacing_mut().item_spacing.y = 0.;
        area.show_rows(ui, row, self.starts.len(), |ui, rows| {
            for index in rows {
                let start = self.starts[index] as usize;
                let end = self.starts.get(index + 1).map_or(self.text.len(), |&v| v as usize);
                let line = self.text[start..end].trim_end_matches(['\r', '\n']);
                let shorter;
                let line = if line.len() > 2048 {
                    shorter = format!("{}…", line.chars().take(1024).collect::<String>());
                    &shorter
                } else {
                    line
                };
                let current = target == index + 1;
                if current {
                    let r = Rect::from_min_size(pos2(ui.clip_rect().left(), ui.cursor().top()), vec2(ui.clip_rect().width(), row));
                    ui.painter().rect_filled(r, 3., ACCENT().gamma_multiply(0.13));
                }
                ui.horizontal(|ui| {
                    ui.set_height(row);
                    ui.label(RichText::new(format!("{:>7}", index + 1)).monospace().size(11.5).color(if current { ACCENT() } else { TEXT3() }));
                    let job = highlight::layout(line, lang, FontId::monospace(12.5));
                    ui.add(egui::Label::new(job).extend().selectable(true));
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(root: &Path) -> String {
        git::git(root, &["init", "-q"]).unwrap();
        git::git(root, &["config", "core.autocrlf", "false"]).unwrap();
        git::git(root, &["add", "--all"]).unwrap();
        git::git(
            root,
            &["-c", "user.name=Test", "-c", "user.email=test@example.test", "-c", "commit.gpgSign=false", "commit", "-qm", "snapshot"],
        )
        .unwrap();
        git::git(root, &["rev-parse", "HEAD"]).unwrap().trim().to_owned()
    }

    #[test]
    fn snapshot_ignores_head_index_and_unsaved_worktree() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let file = root.join("src/固件 [1].c");
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(&file, "first\n-Field[1] = 42;\n").unwrap();
        let hash = snapshot(root);
        std::fs::write(&file, "new HEAD").unwrap();
        snapshot(root);
        std::fs::write(&file, "staged").unwrap();
        git::git(root, &["add", "--all"]).unwrap();
        std::fs::write(&file, "unstaged").unwrap();

        let files = tree(root, &hash).unwrap();
        let names = by_path(&files, "SRC\\固件 [1].C");
        assert_eq!(names.items.len(), 1);
        let hits = by_content(root, &hash, &files, "-field[1]").unwrap();
        assert_eq!(hits.items.len(), 1);
        let hit = &hits.items[0];
        assert_eq!(hit.file, names.items[0].file);
        assert_eq!(hit.line, 2);
        assert_eq!(hit.excerpt, "-Field[1] = 42;");
        let doc = read_blob(root, &files[hit.file]).unwrap();
        assert_eq!(doc.text, "first\n-Field[1] = 42;\n");
        assert_eq!(doc.starts, [0, 6]);
        assert!(by_content(root, &hash, &files, "staged").unwrap().items.is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "unstaged");
        assert_eq!(git::git(root, &["show", ":src/固件 [1].c"]).unwrap(), "staged");
    }

    #[test]
    fn binary_large_and_empty_files_and_capped_search() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        std::fs::write(root.join("a.bin"), b"\0match\n").unwrap();
        std::fs::write(root.join("b.dat"), vec![b'x'; PREVIEW_LIMIT + 1]).unwrap();
        std::fs::write(root.join("c.txt"), "match\n".repeat(HIT_LIMIT + 1)).unwrap();
        std::fs::write(root.join("d.txt"), "").unwrap();
        let hash = snapshot(root);
        let files = tree(root, &hash).unwrap();
        assert_eq!(files.len(), 4);
        assert!(read_blob(root, &files[0]).is_err());
        assert!(read_blob(root, &files[1]).is_err());
        assert!(read_blob(root, &files[3]).unwrap().starts.is_empty());
        let hits = by_content(root, &hash, &files, "match").unwrap();
        assert!(hits.truncated);
        assert_eq!(hits.items.len(), HIT_LIMIT);
        assert!(hits.items.iter().all(|h| h.file == 2));
        assert!(tree(root, "--help").is_err());
    }
}

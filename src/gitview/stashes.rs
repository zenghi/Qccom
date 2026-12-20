//! Inspect a stash without checking it out. Every selection is pinned to object
//! IDs, even if another client pushes a new stash while the dialog is open.
use super::*;
use std::fs;

#[derive(Clone)]
struct Entry {
    label: String,
    time: i64,
    head: String,
    work: String,
    index: String,
    extra: Option<String>,
}

fn entries(root: &Path) -> Result<Vec<Entry>, String> {
    let text = git::git(root, &["stash", "list", "--format=%H%x00%P%x00%gd%x00%ct%x00%gs"])?;
    text.lines()
        .map(|line| {
            let fields = line.splitn(5, '\0').collect::<Vec<_>>();
            let [work, parents, name, date, subject] = fields.as_slice() else {
                return Err(t("无法读取储藏快照"));
            };
            let mut parents = parents.split_whitespace();
            Ok(Entry {
                label: format!("{name}   {subject}"),
                time: date.parse().unwrap_or_default(),
                work: work.to_string(),
                head: parents.next().ok_or_else(|| t("无法读取储藏快照"))?.into(),
                index: parents.next().ok_or_else(|| t("无法读取储藏快照"))?.into(),
                extra: parents.next().map(String::from),
            })
        })
        .collect()
}

#[derive(Clone)]
struct File {
    revisions: Arc<Vec<String>>,
    path: String,
    status: char,
    before: String,
    after: String,
    original: String,
}

fn files(root: &Path, entry: &Entry) -> Result<[Vec<File>; 2], String> {
    let read = |target: &str, extra: bool| {
        let mut revs = Vec::new();
        if !extra {
            revs.push(entry.head.clone());
        }
        revs.push(target.to_owned());
        let revisions = Arc::new(revs);
        // Represent moves as a separate addition and deletion. Choosing the
        // new name must never implicitly remove a second file.
        let mut args = vec!["diff-tree", "--root", "--no-commit-id", "-r", "--no-renames", "--raw", "--no-abbrev", "-z"];
        args.extend(revisions.iter().map(String::as_str));
        args.push("--");
        let out = git::git(root, &args)?;
        let mut names = out.split_terminator('\0');
        let mut result = Vec::new();
        while let Some(meta) = names.next() {
            let fields = meta.trim_start_matches(':').split_whitespace().collect::<Vec<_>>();
            let [before, after, original, _, status] = fields.as_slice() else {
                return Err(t("无法读取储藏快照"));
            };
            result.push(File {
                revisions: revisions.clone(),
                path: names.next().ok_or_else(|| t("无法读取储藏快照"))?.into(),
                status: if extra { '?' } else { status.chars().next().unwrap_or('M') },
                before: before.to_string(),
                after: after.to_string(),
                original: original.to_string(),
            });
        }
        Ok::<_, String>(result)
    };
    let mut work = read(&entry.work, false)?;
    if let Some(extra) = &entry.extra {
        work.extend(read(extra, true)?);
    }
    Ok([work, read(&entry.index, false)?])
}

impl File {
    fn patch(&self, root: &Path, output: Option<&str>) -> Result<String, String> {
        if !safe_name(&self.path) {
            return Err(t("不支持此路径、链接或特殊文件"));
        }
        let mut args = vec![
            "--literal-pathspecs",
            "diff-tree",
            "--root",
            "--no-commit-id",
            "-r",
            "-p",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ];
        if let Some(option) = output {
            args.extend(["--binary", "--full-index", option]);
        }
        args.extend(self.revisions.iter().map(String::as_str));
        args.extend(["--", &self.path]);
        if output.is_some() {
            git::git(root, &args)
        } else {
            let (data, clipped) = archive::read_git(root, &args, 4 * 1024 * 1024)?;
            if clipped || data.iter().filter(|&&b| b == b'\n').take(100_001).count() > 100_000 {
                return Err(t("差异过大，请使用 Git 命令行查看"));
            }
            Ok(String::from_utf8_lossy(&data).into_owned())
        }
    }

    fn preview(self, root: &Path) -> Result<DiffView, String> {
        let raw = self.patch(root, None)?;
        let diff = DiffContent::prepare((raw, 0));
        Ok(DiffView {
            title: String::new(),
            lang: Lang::from_path(Path::new(&self.path)),
            path: self.path,
            lines: diff.lines,
            adds: diff.adds,
            dels: diff.dels,
            index: diff.index,
            reader: diff_ui::Reader::default(),
            raw: String::new(),
            work: None,
            staged_hunks: 0,
            loading: false,
            err: None,
            scroll_to_blame: false,
        })
    }

    fn regular(&self) -> bool {
        [&self.before, &self.after].iter().all(|mode| matches!(mode.as_str(), "100644" | "100755" | "000000"))
    }

    fn restore(&self, root: &Path, unsaved: &[PathBuf]) -> Result<(), String> {
        if !self.regular() || !safe_name(&self.path) {
            return Err(t("不支持此路径、链接或特殊文件"));
        }
        // Keep patch bytes out of UTF-8 conversion, including local encodings
        // and binary firmware. Applying without --index leaves staging intact.
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let patch = temp.path().join("change.patch");
        let patch = patch.to_str().ok_or_else(|| t("不支持此路径、链接或特殊文件"))?;
        self.patch(root, Some(&format!("--output={patch}")))?;
        // A literal pathspec can still expand into a directory on one side
        // of a file/directory replacement. Require exactly the previewed name.
        let stats = git::git(root, &["apply", "--numstat", "-z", "--", patch])?;
        if stats.splitn(3, '\t').nth(2) != Some(&format!("{}\0", self.path)) {
            return Err(t("此变更涉及多个路径，已取消恢复"));
        }
        self.check_destination(root, unsaved)?;
        git::git(root, &["apply", "--whitespace=nowarn", "--", patch])?;
        Ok(())
    }

    fn check_destination(&self, root: &Path, unsaved: &[PathBuf]) -> Result<(), String> {
        let blocked = || tf("已保护 {}，工作区、暂存区或当前提交与储藏基线不一致", &[&self.path]);
        let target = root.join(&self.path);
        let mut dst = root.to_path_buf();
        for part in self.path.split('/') {
            dst.push(part);
            match fs::symlink_metadata(&dst) {
                Ok(meta) => {
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if meta.file_attributes() & 0x400 != 0 {
                            return Err(blocked());
                        }
                    }
                    if dst == target {
                        if !meta.is_file() || self.before == "000000" {
                            return Err(blocked());
                        }
                    } else if !meta.is_dir() {
                        return Err(blocked());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && self.before == "000000" => break,
                Err(_) => return Err(blocked()),
            }
        }
        if !unsaved.is_empty() {
            let key = file_key(&target).ok_or_else(blocked)?;
            for p in unsaved {
                if file_key(&root.join(p)).ok_or_else(blocked)? == key {
                    return Err(tf("{} 在编辑器中有未保存的修改，请先保存", &[&self.path]));
                }
            }
        }
        let path = self.path.as_str();
        let head = git::git(root, &["--literal-pathspecs", "ls-tree", "-z", "HEAD", "--", path])?;
        let index = git::git(root, &["--literal-pathspecs", "ls-files", "-v", "--stage", "-z", "--", path])?;
        if self.before == "000000" {
            if !head.is_empty() || !index.is_empty() {
                return Err(blocked());
            }
        } else {
            // Verify actual content even for same-size edits whose mtime was
            // restored. Refuse skip-worktree, assume-unchanged and conflicts.
            if head != format!("{} blob {}\t{path}\0", self.before, self.original)
                || index != format!("H {} {} 0\t{path}\0", self.before, self.original)
                || git::git(root, &["hash-object", "--", path])?.trim() != self.original
                || git::git(root, &["--literal-pathspecs", "diff", "--no-ext-diff", "--quiet", "--", path]).is_err()
            {
                return Err(blocked());
            }
        }
        Ok(())
    }
}

// A deleted editor buffer can have no inode. Resolve its nearest existing
// ancestor and any dangling links before comparing names. Ambiguous paths
// fail closed, including link loops and inaccessible network volumes.
fn file_key(path: &Path) -> Option<String> {
    use std::path::Component;
    fn resolve(path: &Path, budget: &mut usize) -> Option<PathBuf> {
        match path.canonicalize() {
            Ok(real) => return Some(real),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return None,
        }
        *budget = budget.checked_sub(1)?;
        let mut parent = resolve(path.parent()?, budget)?;
        match path.components().next_back()? {
            Component::ParentDir => {
                parent.pop();
            }
            Component::Normal(part) => {
                let candidate = parent.join(part);
                if let Ok(dest) = fs::read_link(&candidate) {
                    return resolve(&parent.join(dest), budget);
                }
                parent = candidate;
            }
            _ => return None,
        }
        Some(parent)
    }
    let abs = std::path::absolute(path).ok()?;
    let resolved = resolve(&abs, &mut 64)?;
    Some(resolved.to_string_lossy().to_lowercase())
}

#[cfg(any(windows, test))]
fn windows_part(part: &str) -> bool {
    let name = part.to_ascii_uppercase();
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ');
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    !part.ends_with(['.', ' '])
        && !part.contains(['<', '>', '"', ':', '|', '?', '*'])
        && !name.starts_with("GIT~")
        && !matches!(stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !matches!(port, Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

fn safe_name(path: &str) -> bool {
    !path.contains(['\\', '\u{fffd}'])
        && !path.chars().any(char::is_control)
        && !(path.as_bytes().get(1) == Some(&b':') && path.as_bytes()[0].is_ascii_alphabetic())
        && path.split('/').all(|part| {
            #[cfg(windows)]
            if !windows_part(part) {
                return false;
            }
            !matches!(part, "" | "." | "..") && !part.eq_ignore_ascii_case(".git")
        })
}

enum Reply {
    Entries(Vec<Entry>),
    Files([Vec<File>; 2]),
    Preview(Box<DiffView>),
    Restored,
}

pub(super) struct Panel {
    root: PathBuf,
    ctx: egui::Context,
    job: Option<Receiver<Result<Reply, String>>>,
    entries: Vec<Entry>,
    entry: usize,
    layers: [Vec<File>; 2],
    layer: usize,
    selected: usize,
    preview: Option<Box<DiffView>>,
    confirm: bool,
    writing: bool,
    changed: bool,
    notice: Option<(String, Color32)>,
}

impl Panel {
    pub(super) fn new(root: PathBuf, ctx: egui::Context) -> Self {
        let mut panel = Self {
            root,
            ctx,
            job: None,
            entries: Vec::new(),
            entry: 0,
            layers: Default::default(),
            layer: 0,
            selected: 0,
            preview: None,
            confirm: false,
            writing: false,
            changed: false,
            notice: None,
        };
        panel.load(|root| entries(root).map(Reply::Entries));
        panel
    }

    pub(super) fn writing(&self) -> bool {
        self.writing
    }

    pub(super) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    fn load(&mut self, work: impl FnOnce(&Path) -> Result<Reply, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.confirm = false;
        self.notice = None;
        let ctx = self.ctx.clone();
        let root = self.root.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work(&root));
            ctx.request_repaint();
        });
    }

    fn select_entry(&mut self, index: usize) {
        self.entry = index;
        self.clear_files();
        if let Some(entry) = self.entries.get(index).cloned() {
            self.load(move |root| files(root, &entry).map(Reply::Files));
        }
    }

    fn select_file(&mut self, index: usize) {
        self.selected = index;
        self.preview = None;
        self.confirm = false;
        self.notice = None;
        if let Some(file) = self.layers[self.layer].get(index).cloned() {
            self.load(move |root| file.preview(root).map(Box::new).map(Reply::Preview));
        }
    }

    fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        let reply = match job.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(t("无法读取储藏快照")),
        };
        self.job = None;
        self.writing = false;
        match reply {
            Ok(Reply::Entries(entries)) => {
                let selected = self.entries.get(self.entry).and_then(|old| entries.iter().position(|e| e.work == old.work)).unwrap_or(0);
                self.entries = entries;
                self.select_entry(selected);
            }
            Ok(Reply::Files(layers)) => {
                self.layers = layers;
                self.layer = usize::from(self.layers[0].is_empty() && !self.layers[1].is_empty());
                self.select_file(0);
            }
            Ok(Reply::Preview(diff)) => self.preview = Some(diff),
            Ok(Reply::Restored) => {
                self.changed = true;
                self.notice = Some((t("已恢复到工作区，储藏和暂存区保持不变"), OK()));
            }
            Err(e) => self.notice = Some((e, ERR())),
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui, unsaved: &[PathBuf]) {
        self.poll();
        let busy = self.job.is_some();
        let mut pick = self.entry;
        let mut refresh = false;
        ui.horizontal(|ui| {
            if busy {
                ui.spinner();
            } else {
                refresh = icon_button(ui, Icon::Refresh, tr("刷新"), false).clicked();
            }
            if let Some(entry) = self.entries.get(self.entry) {
                let wide = ui.available_width() > 480.;
                let w = (ui.available_width() - if wide { 165. } else { 0. }).max(90.);
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("stash-entry")
                        .width(w)
                        .truncate()
                        .selected_text(&entry.label)
                        .show_ui(ui, |ui| {
                            ui.set_max_width(w);
                            for (i, e) in self.entries.iter().enumerate() {
                                ui.selectable_value(&mut pick, i, &e.label).on_hover_text(format!("{}\n{}", absolute(e.time), e.work));
                            }
                        })
                        .response
                        .on_hover_text(&entry.label);
                });
                if wide {
                    hash_chip(ui, entry.work.get(..8).unwrap_or(&entry.work), VIOLET()).on_hover_text(&entry.work);
                    ui.small(relative(now_secs(), entry.time)).on_hover_text(absolute(entry.time));
                }
            }
        });
        if refresh {
            self.clear_files();
            self.load(|root| entries(root).map(Reply::Entries));
        } else if pick != self.entry {
            self.select_entry(pick);
        }
        if let Some((msg, color)) = &self.notice {
            ui.add(egui::Label::new(RichText::new(msg).color(*color)).truncate()).on_hover_text(msg);
        }
        if self.layers.iter().all(Vec::is_empty) {
            if self.job.is_none() && self.notice.is_none() {
                ui.add_space(ui.available_height() * 0.35);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(if self.entries.is_empty() {
                            t("暂无储藏，可在 Git 菜单中暂存当前修改")
                        } else {
                            t("此储藏没有文件变更")
                        })
                        .color(TEXT2()),
                    );
                });
            }
            return;
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (layer, name) in [t("工作区快照"), t("暂存区快照")].into_iter().enumerate() {
                    let count = self.layers[layer].len();
                    if count > 0 && ui.selectable_label(layer == self.layer, format!("{name}  {count}")).clicked() && layer != self.layer {
                        self.layer = layer;
                        self.select_file(0);
                    }
                }
                if let Some(file) = self.layers[self.layer].get(self.selected) {
                    let delete = file.status == 'D';
                    if self.confirm {
                        if ui.button(t("取消")).clicked() {
                            self.confirm = false;
                        }
                        let label = if delete { t("确认删除文件") } else { t("确认恢复文件") };
                        let tone = if delete { ERR() } else { ACCENT() };
                        let confirm = ui.button(RichText::new(label).strong().color(tone)).on_hover_text(&file.path);
                        // A rapid double-click on Restore is one gesture, never confirmation.
                        if confirm.clicked() && !confirm.double_clicked() && !confirm.triple_clicked() {
                            let file = file.clone();
                            let unsaved = unsaved.to_vec();
                            self.writing = true;
                            self.load(move |root| file.restore(root, &unsaved).map(|()| Reply::Restored));
                        }
                    } else {
                        let enabled = self.preview.is_some() && file.regular();
                        let button = egui::Button::new(RichText::new(t("恢复此文件…")).color(ACCENT()));
                        if ui
                            .add_enabled(enabled, button)
                            .on_hover_text(t("仅恢复选中的文件，不改动暂存区，也不移除储藏"))
                            .on_disabled_hover_text(t("不支持此路径、链接或特殊文件"))
                            .clicked()
                        {
                            self.confirm = true;
                            self.notice = None;
                        }
                    }
                }
            });
        });
        if self.confirm {
            let file = &self.layers[self.layer][self.selected];
            let msg = if file.status == 'D' {
                tf("将从工作区删除 {}，保留储藏和暂存区", &[&file.path])
            } else {
                tf("将把 {} 恢复到工作区，保留储藏和暂存区", &[&file.path])
            };
            ui.add(egui::Label::new(RichText::new(&msg).color(WARN())).truncate()).on_hover_text(msg);
        }
        ui.separator();
        let w = ui.available_width();
        let h = ui.available_height().max(60.);
        let layout = egui::Layout::top_down(egui::Align::Min);
        if w >= 590. {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2((w * 0.32).min(310.), h), layout, |ui| self.file_list(ui));
                ui.separator();
                ui.allocate_ui_with_layout(ui.available_size(), layout, |ui| self.diff(ui));
            });
        } else {
            ui.allocate_ui_with_layout(vec2(w, (h * 0.32).clamp(28., 115.)), layout, |ui| self.file_list(ui));
            self.diff(ui);
        }
    }

    fn clear_files(&mut self) {
        self.layers = Default::default();
        self.preview = None;
    }

    fn file_list(&mut self, ui: &mut Ui) {
        let mut picked = None;
        let files = &self.layers[self.layer];
        ui.spacing_mut().item_spacing.y = 2.;
        egui::ScrollArea::vertical()
            .id_salt(("stash-files", self.entry, self.layer))
            .auto_shrink([false, false])
            .show_rows(ui, 24., files.len(), |ui, range| {
                for i in range {
                    let file = &files[i];
                    let resp = file_row(ui, file.status, &file.path, None, None, self.selected == i).on_hover_text(&file.path);
                    if resp.clicked() && self.job.is_none() {
                        picked = Some(i);
                    }
                }
            });
        if let Some(i) = picked {
            self.select_file(i);
        }
    }

    fn diff(&mut self, ui: &mut Ui) {
        let Some(diff) = &mut self.preview else {
            return;
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("+{}", diff.adds)).monospace().color(OK()));
            ui.label(RichText::new(format!("−{}", diff.dels)).monospace().color(ERR()));
            ui.add(egui::Label::new(RichText::new(&diff.path).color(TEXT2())).truncate()).on_hover_text(&diff.path);
        });
        if diff.lines.is_empty() {
            ui.small(t("没有文本差异（可能是二进制文件或只改了权限）"));
        } else {
            let id = ui.id().with(("stash-diff", self.entry, self.layer, self.selected)).value();
            diff.body(ui, id, None, true, &mut None, &mut None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "QCCOM"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.autocrlf", "false"],
        ] {
            git::git(root, args).unwrap();
        }
        fs::write(root.join("driver[1].c"), b"original\n").unwrap();
        fs::write(root.join("driver1.c"), b"unchanged\n").unwrap();
        git::git(root, &["add", "."]).unwrap();
        git::git(root, &["commit", "-qm", "base"]).unwrap();
        dir
    }

    #[test]
    fn select_pinned_snapshot_and_restore_one_literal_path_without_staging_or_popping() {
        let dir = repo();
        let root = dir.path();
        let path = root.join("driver[1].c");
        fs::write(&path, "staged\n").unwrap();
        git::git(root, &["add", "."]).unwrap();
        fs::write(&path, "work\n").unwrap();
        fs::remove_file(root.join("driver1.c")).unwrap();
        fs::write(root.join("fw dump.bin"), [0, 255, 128, 3]).unwrap();
        git::git(root, &["stash", "push", "-u", "-m", "first"]).unwrap();
        let first = entries(root).unwrap().remove(0);
        assert!(first.label.contains("first"));
        fs::write(&path, "another\n").unwrap();
        git::git(root, &["stash", "push", "-m", "second"]).unwrap();
        let [work, index] = files(root, &first).unwrap();
        let choose = |name: &str| work.iter().find(|f| f.path == name).unwrap();
        assert_eq!(index.len(), 1);
        assert!(index[0].patch(root, None).unwrap().contains("+staged"));
        let file = choose("driver[1].c");
        assert!(file.patch(root, None).unwrap().contains("+work"));
        assert_eq!(choose("fw dump.bin").status, '?');
        file.restore(root, &[]).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"work\n");
        assert_eq!(fs::read(root.join("driver1.c")).unwrap(), b"unchanged\n");
        assert!(!root.join("fw dump.bin").exists());
        assert!(index[0].restore(root, &[]).is_err());
        fs::write(&path, "original\n").unwrap();
        index[0].restore(root, &[]).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"staged\n");
        choose("driver1.c").restore(root, &[]).unwrap();
        assert!(!root.join("driver1.c").exists());
        choose("fw dump.bin").restore(root, &[]).unwrap();
        assert_eq!(fs::read(root.join("fw dump.bin")).unwrap(), [0, 255, 128, 3]);
        assert_eq!(entries(root).unwrap().len(), 2);
        assert_eq!(git::git(root, &["diff", "--cached", "--name-only"]).unwrap(), "");
    }

    #[test]
    fn refuse_unsaved_local_index_and_replaced_base_edits() {
        let dir = repo();
        let root = dir.path();
        let path = root.join("driver1.c");
        fs::write(&path, "snapshot\n").unwrap();
        git::git(root, &["stash", "push"]).unwrap();
        let file = files(root, &entries(root).unwrap()[0]).unwrap()[0].remove(0);
        assert!(file.restore(root, std::slice::from_ref(&path)).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"unchanged\n");
        fs::write(&path, "local\n").unwrap();
        assert!(file.restore(root, &[]).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"local\n");
        git::git(root, &["add", "."]).unwrap();
        fs::write(&path, "unchanged\n").unwrap();
        assert!(file.restore(root, &[]).is_err());
        git::git(root, &["commit", "-qm", "edited"]).unwrap();
        git::git(root, &["checkout", "--", "driver1.c"]).unwrap();
        assert!(file.restore(root, &[]).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"local\n");
    }

    #[test]
    fn reserved_names_are_platform_specific() {
        for name in ["COM¹", "lpt².log", "COM³", "Conin$", "CONOUT$.txt", "nul.txt", "x?", "x*", "x|", "<x>", "x\""] {
            assert!(!windows_part(name));
            assert_eq!(safe_name(name), !cfg!(windows));
        }
        assert!(windows_part("COM10.txt"));
    }

    #[test]
    fn protect_ignored_destination_and_unsafe_paths() {
        for path in ["../escape", ".git/config", "a/.GIT/hooks/x", "D:/path", "x\\..\\escape", "/abs", "x//a"] {
            assert!(!safe_name(path));
        }
        let dir = repo();
        let root = dir.path();
        fs::create_dir(root.join("nested")).unwrap();
        let path = root.join("nested/new.txt");
        fs::write(&path, "new\n").unwrap();
        git::git(root, &["stash", "push", "-u"]).unwrap();
        let file = files(root, &entries(root).unwrap()[0]).unwrap()[0].remove(0);
        fs::create_dir_all(root.join("nested")).unwrap();
        assert!(file.restore(root, &[PathBuf::from("nested/../nested/new.txt")]).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("nested", root.join("alias")).unwrap();
            std::os::unix::fs::symlink("alias/new.txt", root.join("dangling")).unwrap();
            assert!(file.restore(root, &[root.join("alias/new.txt")]).is_err());
            assert!(file.restore(root, &[root.join("dangling")]).is_err());
            assert!(!path.exists());
        }
        fs::write(root.join(".gitignore"), "nested/\n").unwrap();
        fs::write(&path, "ignored\n").unwrap();
        assert!(file.restore(root, &[]).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"ignored\n");
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            fs::remove_file(&path).unwrap();
            fs::remove_dir(root.join("nested")).unwrap();
            std::os::unix::fs::symlink(outside.path(), root.join("nested")).unwrap();
            assert!(file.restore(root, &[]).is_err());
            assert!(!outside.path().join("new.txt").exists());
        }
    }
}

//! Read-only Git release review. All Git and artifact reads happen off the UI thread.
//! A legacy size sample is useful for a trend but never counts as validation evidence.
use super::*;
mod history;
mod review;
use crate::toolbox::sizediff;
pub(super) use history::{Catalog, HistoryFilter};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};

const PROOF_LIMIT: usize = 4 * 1024 * 1024;
const CHECKS: [&str; 3] = ["串口回放", "MQTT 重连", "实机验证"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Verdict {
    #[default]
    Pending,
    Passed,
    Failed,
}

impl Verdict {
    fn label(self) -> String {
        t(match self {
            Self::Pending => "待验证",
            Self::Passed => "已通过",
            Self::Failed => "未通过",
        })
    }

    fn color(self) -> Color32 {
        match self {
            Self::Pending => WARN(),
            Self::Passed => OK(),
            Self::Failed => ERR(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Check {
    verdict: Verdict,
    note: String,
    #[serde(default)]
    log: Option<review::Attachment>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Target {
    board: String,
    config: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    toolchain: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Proof {
    commit: String,
    target: Target,
    artifact: String,
    sha256: String,
    sizes: Option<[u64; 2]>,
    recorded_at: i64,
    checks: [Check; 3],
    #[serde(default)]
    build: review::BuildRecord,
    #[serde(default)]
    device: review::DeviceRecord,
    #[serde(default)]
    rounds: Vec<review::Round>,
}

fn valid_id(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Proof {
    fn valid(&self) -> bool {
        valid_id(&self.commit)
            && self.sha256.len() == 64
            && valid_id(&self.sha256)
            && !self.target.board.trim().is_empty()
            && !self.target.config.trim().is_empty()
            && self.checks.iter().all(|c| c.verdict == Verdict::Pending || !c.note.trim().is_empty())
    }

    fn result(&self) -> Verdict {
        if !self.valid() {
            Verdict::Pending
        } else if self.checks.iter().any(|c| c.verdict == Verdict::Failed) {
            Verdict::Failed
        } else if self.checks.iter().all(|c| c.verdict == Verdict::Passed) {
            Verdict::Passed
        } else {
            Verdict::Pending
        }
    }

    fn bind(commit: String, target: Target, file: &Path) -> Result<Self, String> {
        if !valid_id(&commit) || target.board.trim().is_empty() || target.config.trim().is_empty() {
            return Err(t("请先填写板型和构建配置"));
        }
        let handle = fs::File::open(file).map_err(|e| e.to_string())?;
        let stat = handle.metadata().map_err(|e| e.to_string())?;
        const MAX: u64 = 128 * 1024 * 1024;
        if !stat.is_file() || !(1..=MAX).contains(&stat.len()) {
            return Err(t("请选择 1 B 至 128 MiB 的构建产物"));
        }
        let mut bytes = Vec::new();
        handle.take(MAX + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() as u64 != stat.len() {
            return Err(t("产物在读取时发生变化，请重试"));
        }
        // Parse and hash the very same bytes. A MAP file is a size report, not a loadable image.
        let sizes = if crate::binview::parse::is_elf(&bytes) {
            let elf = crate::binview::parse::parse_elf(&bytes)?;
            let size = sizediff::from_elf(&elf);
            (size.rom != 0 || size.ram != 0).then_some([size.rom, size.ram])
        } else if matches!(file.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(), "bin" | "hex" | "s19") {
            None
        } else {
            return Err(t("请绑定 ELF、AXF、BIN、HEX 或 S19 产物"));
        };
        Ok(Self {
            commit,
            target,
            artifact: file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            sizes,
            recorded_at: now_secs(),
            checks: Default::default(),
            ..Default::default()
        })
    }

    fn save(&self, store: &Path) -> Result<(), String> {
        if !self.valid() {
            return Err(t("请为已验证的项目填写依据"));
        }
        fs::create_dir_all(store).map_err(|e| e.to_string())?;
        let key = serde_json::to_vec(&(&self.commit, &self.target, &self.sha256)).map_err(|e| e.to_string())?;
        let path = store.join(format!("{:x}.json", Sha256::digest(key)));
        let mut tmp = tempfile::NamedTempFile::new_in(store).map_err(|e| e.to_string())?;
        let buf = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if buf.len() > PROOF_LIMIT {
            return Err(t("本机证据记录过大，请先导出报告"));
        }
        tmp.write_all(&buf).map_err(|e| e.to_string())?;
        tmp.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn read_proofs(store: &Path) -> Result<Vec<Proof>, String> {
    let mut proofs = vec![];
    let dir = match fs::read_dir(store) {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(proofs),
        Err(e) => return Err(e.to_string()),
    };
    for f in dir.flatten() {
        if f.path().extension().is_some_and(|s| s == "json") && f.metadata().is_ok_and(|m| m.is_file() && m.len() <= PROOF_LIMIT as u64) {
            if let Some(proof) = fs::read(f.path()).ok().and_then(|buf| serde_json::from_slice::<Proof>(&buf).ok()).filter(Proof::valid) {
                proofs.push(proof);
            }
        }
    }
    proofs.sort_by_key(|c| std::cmp::Reverse(c.recorded_at));
    Ok(proofs)
}

fn store_path(root: &Path) -> PathBuf {
    crate::data_dir().join("firmware").join(format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes())))
}

fn brief(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

fn display_ref(c: &Commit) -> &str {
    c.refs.iter().find_map(|n| n.strip_prefix("tag: ")).unwrap_or_else(|| brief(&c.hash))
}

#[derive(Default, Clone)]
struct Release {
    // Pinned hashes keep the numbers, inspection and export consistent through external checkouts.
    head: String,
    base: String,
    choices: Vec<Commit>,
    path: Vec<Commit>,
    graph: Vec<GraphRow>,
    lanes: usize,
    count: usize,
    current: String,
    left: usize,
    bases: Vec<String>,
    shallow: bool,
    truncated: bool,
    changes: git::ComparedFiles,
    files: usize,
    proofs: Vec<Proof>,
    legacy: HashMap<String, [u64; 2]>,
    first_parent: Vec<String>,
}

#[derive(Default, Clone)]
struct Selection {
    target: Target,
    // Distinct builds of one commit never share results, even on the same board.
    pins: HashMap<String, String>,
}

impl Selection {
    fn choose(&mut self, proof: &Proof) {
        if proof.target != self.target {
            self.target = proof.target.clone();
            self.pins.clear();
        }
        self.pins.insert(proof.commit.clone(), proof.sha256.clone());
    }
}

#[derive(Default, Clone)]
struct Samples {
    // Index by commit once per profile change, never per frame of scrolling.
    index: HashMap<String, usize>,
    sizes: HashMap<String, [u64; 2]>,
    trend: Vec<(String, [u64; 2])>,
}

impl Samples {
    fn collect(data: &Release, selection: &Selection) -> Self {
        let mut samples = Self::default();
        if selection.target.board.is_empty() {
            samples.sizes.clone_from(&data.legacy);
        } else {
            let mut ambiguous = std::collections::HashSet::new();
            for (i, p) in data.proofs.iter().enumerate() {
                if p.target == selection.target && selection.pins.get(&p.commit).is_none_or(|pin| pin == &p.sha256) && samples.index.insert(p.commit.clone(), i).is_some() {
                    ambiguous.insert(p.commit.clone());
                }
            }
            samples.index.retain(|k, _| !ambiguous.contains(k));
            for (hash, i) in &samples.index {
                if let Some(size) = data.proofs[*i].sizes {
                    samples.sizes.insert(hash.clone(), size);
                }
            }
        }
        samples.trend = data.first_parent.iter().filter_map(|id| Some((id.clone(), *samples.sizes.get(id)?))).collect();
        samples
    }

    fn proof<'a>(&self, data: &'a Release, hash: &str) -> Option<&'a Proof> {
        self.index.get(hash).and_then(|i| data.proofs.get(*i))
    }

    fn delta(&self, from: &str, to: &str, metric: usize) -> Option<i128> {
        Some(self.sizes.get(to)?[metric] as i128 - self.sizes.get(from)?[metric] as i128)
    }
}

fn delta_label(d: Option<i128>) -> String {
    d.map_or("—".into(), |v| format!("{v:+} B"))
}

fn kib(value: Option<&[u64; 2]>, i: usize) -> String {
    value.map_or("—".into(), |v| format!("{:.1} KiB", v[i] as f64 / 1024.))
}

enum Reply {
    Loaded(Release),
    Linked(review::Link),
    Attached(usize, review::Attachment),
    Saved(Proof),
    SizeSaved,
    Exported,
}

#[derive(Default)]
pub(super) struct Firmware {
    data: Option<Release>,
    task: Option<Receiver<Result<Reply, String>>>,
    generation: Option<u64>,
    selection: Selection,
    samples: Samples,
    baseline: Option<String>,
    candidate: Option<String>,
    lane_offset: usize,
    jump: bool,
    link: Option<review::Link>,
    filter: review::Filter,
    selected: String,
    metric: usize,
    details: bool,
    bind: Option<(String, Target)>,
    edit: Option<Proof>,
    error: Option<String>,
    search: String,
    observed: Option<String>,
}

impl Firmware {
    fn run(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        self.error = None;
        let ctx = ctx.clone();
        if let Err(e) = std::thread::Builder::new().name("git-firmware".into()).spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        }) {
            self.task = None;
            self.error = Some(e.to_string());
        }
    }

    fn poll(&mut self, view: &mut GitView) {
        let Some(rx) = &self.task else { return };
        let reply = match rx.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(t("后台任务已中断，请刷新重试。")),
        };
        self.task = None;
        match reply {
            Ok(Reply::Loaded(data)) => {
                if self.generation != Some(view.log_gen) {
                    return;
                }
                if self.data.is_none() {
                    if let Some(p) = data.proofs.first() {
                        self.selection.target = p.target.clone();
                    }
                }
                if !data.path.iter().any(|c| c.hash == self.selected) || self.data.as_ref().is_some_and(|old| old.head == self.selected) {
                    self.selected = data.head.clone();
                }
                if self.baseline.is_some() {
                    self.baseline = Some(data.base.clone());
                }
                if self.candidate.is_some() {
                    self.candidate = Some(data.head.clone());
                }
                self.link = None;
                self.samples = Samples::collect(&data, &self.selection);
                self.data = Some(data);
            }
            Ok(Reply::Linked(link)) => self.link = Some(link),
            Ok(Reply::Attached(index, attachment)) => {
                if let Some(proof) = self.edit.as_mut() {
                    if let Some(check) = proof.checks.get_mut(index) {
                        if check.log.as_ref().is_some_and(|prev| prev.digest != attachment.digest) {
                            check.verdict = Verdict::Pending;
                            check.note.clear();
                        }
                        if index == 2 {
                            proof.device.confirmed = false;
                        }
                        check.log = Some(attachment);
                    } else {
                        proof.build.confirmed = false;
                        proof.build.log = Some(attachment);
                    }
                }
            }
            Ok(Reply::Saved(proof)) => {
                if let Some(data) = &mut self.data {
                    self.selection.choose(&proof);
                    data.proofs.retain(|r| !(r.commit == proof.commit && r.target == proof.target && r.sha256 == proof.sha256));
                    data.proofs.insert(0, proof);
                    self.samples = Samples::collect(data, &self.selection);
                }
                self.edit = None;
                self.bind = None;
                view.load_extra();
                view.toast(t("已保存到本机"), OK());
            }
            Ok(Reply::SizeSaved) => {
                self.generation = None;
                view.load_extra();
            }
            Ok(Reply::Exported) => view.toast(t("已导出发布报告"), OK()),
            Err(e) => self.error = Some(e),
        }
    }

    fn summary(&self, data: &Release) -> String {
        let verdict = self.samples.proof(data, &data.head).map(Proof::verified).unwrap_or_default();
        format!(
            "{} {} → {}\n{} {} · {} {}\nROM {} · RAM {}\n{} · {}",
            t("版本对比"),
            data.base,
            data.head,
            data.left + data.count,
            t("次提交"),
            data.files,
            t("个文件"),
            delta_label(self.samples.delta(&data.base, &data.head, 0)),
            delta_label(self.samples.delta(&data.base, &data.head, 1)),
            t("发布验证"),
            verdict.label()
        )
    }

    fn report(&self, data: &Release) -> String {
        use std::fmt::Write as _;
        let mut out = format!("QCCOM · {}\n{}\n\n", t("固件发布"), self.summary(data));
        if self.selection.target.board.is_empty() {
            out.push_str(&t("历史采样，未核对板型与构建产物。"));
        } else {
            let _ = write!(out, "{} · {}", self.selection.target.board, self.selection.target.config);
        }
        let _ = writeln!(out, "\n{}", t("验证结论为本机人工记录。未记录的数据用 — 表示。"));
        let _ = writeln!(
            out,
            "FAE · {}
{}
{}
{}",
            stamp(now_secs()),
            data.relation(),
            data.bases.join("  "),
            t("人工记录，摘要仅识别文件。绑定时工作区不代表构建现场，回放不能替代实机，历史包含不能证明修复仍然生效。")
        );
        if let Some(link) = self.link.as_ref().filter(|l| l.hash == self.selected) {
            let _ = writeln!(
                out,
                "
{} {}
A  {}
B  {}
{}
{}
{}",
                t("选中提交"),
                link.hash,
                link.sides[0],
                link.sides[1],
                t("包含原提交的分支及标签"),
                link.references.join(
                    "
"
                ),
                t("等效补丁仅检查每端最近 128 个非合并提交。历史可达或补丁相同不能排除后续回退。")
            );
        }
        let _ = writeln!(
            out,
            "
{}   +{} / -{}",
            t("文件差异"),
            data.changes.adds,
            data.changes.dels
        );
        for f in &data.changes.files {
            let old = f.old_path.as_ref().map(|s| format!("{s:?} → ")).unwrap_or_default();
            let _ = writeln!(out, "{}  {}{:?}", f.status, old, f.path);
        }
        if data.truncated {
            let _ = writeln!(out, "{}", tf("仅列出前 {} 次独有提交和两个端点", &[&PAGE]));
        }
        for row in &data.path {
            let hash = &row.hash;
            let size = self.samples.sizes.get(hash);
            let _ = writeln!(out, "\n{hash}  {}\nROM {} · RAM {}", row.subject, kib(size, 0), kib(size, 1));
            if let Some(proof) = self.samples.proof(data, hash) {
                proof.describe(&mut out);
            } else {
                let _ = writeln!(out, "{}", t("未绑定产物"));
            }
        }
        out
    }

    fn header(&mut self, view: &mut GitView, ui: &mut Ui, data: &Release, wide: bool) {
        let compact = ui.available_width() < 650.;
        let busy = self.task.is_some();
        egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                if !compact {
                    ui.label(RichText::new(t("版本对比")).font(FontId::new(15., bold())).color(TEXT()));
                    ui.add_space(6.);
                }
                ui.add_enabled_ui(!busy, |ui| {
                    self.picker(view, ui, data, true, compact);
                    if icon_button(ui, Icon::Swap, &t("交换左右"), false).clicked() {
                        self.pair(data.head.clone(), data.base.clone());
                    }
                    self.picker(view, ui, data, false, compact);
                });
                if !wide && ui.selectable_label(self.details, if self.details { t("版本路径") } else { t("验证详情") }).clicked() {
                    self.details = !self.details;
                }
                ui.add_enabled_ui(!busy, |ui| {
                    if icon_button(ui, Icon::Compare, &t("查看版本文件差异"), false).clicked() {
                        view.start_comparison(data.base.clone(), data.head.clone());
                    }
                    if icon_button(ui, Icon::Refresh, &t("刷新"), false).clicked() {
                        self.generation = None;
                    }
                    let export = if compact {
                        icon_button(ui, Icon::Save, &t("导出报告"), false)
                    } else {
                        ui.button(t("导出报告"))
                    };
                    if export.on_hover_text(t("FAE 报告包含文件名、板卡身份、日志摘要及人工记录，请检查后再分享。")).clicked() {
                        if let (Some(root), Some(file)) = (
                            view.root.clone(),
                            crate::diagnostics::file_dialog()
                                .add_filter("FAE · TXT", &["txt"])
                                .add_filter("FAE · JSON", &["json"])
                                .set_file_name(format!("FAE-{}-{}.txt", brief(&data.base), brief(&data.head)))
                                .save_file(),
                        ) {
                            self.export(ui.ctx(), root, data, file);
                        }
                    }
                });
                if busy {
                    ui.spinner();
                } else if wide {
                    let verdict = self.samples.proof(data, &data.head).map(Proof::verified).unwrap_or_default();
                    ui.colored_label(verdict.color(), format!("B · {}", verdict.label()));
                }
            });
        });
    }

    fn line_list(&mut self, ui: &mut Ui, view: &mut GitView, data: &Release, wide: bool) {
        let w = ui.available_width();
        let compact = w < 580.;
        let graph_w = (w * 0.24).clamp(60., 220.);
        let lane_gap = if w > 620. { 31. } else { 19. };
        let lanes = 1 + ((graph_w - 53.) / lane_gap).floor().max(0.) as usize;
        let slide = data.lanes > lanes;
        let meta = if compact { 77. } else { 105. };
        let verify = if compact { 50. } else { 83. };
        let label_x = w - verify - meta;
        self.check_bar(ui, data);
        let (top, _) = ui.allocate_exact_size(vec2(w, 31.), Sense::hover());
        let p = ui.painter();
        let title = format!("{}    {} {}  ·  {} {}", t("版本路径"), data.left + data.count, t("次提交"), data.files, t("个文件"));
        draw_ref_name(p, top.shrink2(vec2(12., 1.)), &title, FontId::new(13., bold()), TEXT());
        if data.truncated {
            ui.colored_label(WARN(), tf("仅列出前 {} 次独有提交和两个端点", &[&PAGE]));
        }
        let (r, _) = ui.allocate_exact_size(vec2(w, 31.), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 0., BG2());
        let graph = if slide { format!("   +{}", data.lanes - lanes) } else { t("图谱") };
        for (x, text) in [(11., graph), (graph_w, t("提交与版本")), (label_x, t("ROM 变化")), (w - verify, t("验证"))] {
            p.text(pos2(r.left() + x, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(11.5), TEXT2());
        }
        let height = (ui.available_height() - 33.).max(40.);
        let now = now_secs();
        let row_height = if compact { 52. } else { 59. };
        self.lane_offset = self.lane_offset.min(data.lanes.saturating_sub(lanes));
        if slide {
            for (off, sign, prev) in [(0., "‹", true), (graph_w - 21., "›", false)] {
                let arrow = Rect::from_min_size(r.min + vec2(off, 2.), vec2(21., 27.));
                p.rect_filled(arrow, 4., BG3());
                p.text(arrow.center(), Align2::CENTER_CENTER, sign, FontId::proportional(17.), ACCENT());
                if ui
                    .interact(arrow, ui.make_persistent_id(("release-lanes", prev)), Sense::click())
                    .on_hover_text(t("左右翻页查看其余轨道，全景模式可自由平移"))
                    .clicked()
                {
                    self.lane_offset = if prev {
                        self.lane_offset.saturating_sub(lanes)
                    } else {
                        (self.lane_offset + lanes).min(data.lanes - lanes)
                    };
                }
            }
        }
        let mut scroll = egui::ScrollArea::vertical();
        if std::mem::take(&mut self.jump) {
            if let Some(index) = data.path.iter().position(|c| c.hash == self.selected) {
                self.lane_offset = data.graph[index].lane.saturating_sub(lanes / 2).min(data.lanes.saturating_sub(lanes));
                scroll = scroll.vertical_scroll_offset((index as f32 * row_height - height / 2.).max(0.));
            }
        }
        scroll
            .max_height(height)
            .auto_shrink([false, false])
            .id_salt(("firmware-rows", &data.base, &data.head))
            .show_rows(ui, row_height, data.path.len(), |ui, range| {
                for idx in range {
                    let c = &data.path[idx];
                    let row = &data.graph[idx];
                    let selected = self.selected == c.hash;
                    let head = c.hash == data.head;
                    let base = c.hash == data.base;
                    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click());
                    let mut p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r.expand2(vec2(0., 1.))));
                    if !selected && !response.hovered() && !self.filter.matches(self.samples.proof(data, &c.hash)) {
                        p.set_opacity(0.38);
                    }
                    let x = r.left();
                    let y = r.center().y;
                    if base {
                        p.rect_filled(r, 0., WARN().gamma_multiply(0.055));
                    }
                    list_selection(&p, r, &response, selected, ACCENT());
                    p.hline(r.x_range(), r.bottom(), st(1., LINE().gamma_multiply(0.68)));
                    if head || base {
                        let tag = Rect::from_center_size(pos2(x + 19., y), vec2(20., 21.));
                        p.rect_filled(tag, 5., if head { ACCENT() } else { TEXT2() });
                        p.text(
                            tag.center(),
                            Align2::CENTER_CENTER,
                            if head { "B" } else { "A" },
                            FontId::new(12., mono_bold()),
                            if head { ON_ACCENT() } else { BG0() },
                        );
                    }
                    let area = Rect::from_min_max(pos2(x + 30., r.top()), pos2(x + graph_w - 4., r.bottom()));
                    draw_graph_row(
                        &p.with_clip_rect(area.intersect(p.clip_rect())),
                        area.translate(vec2(-(self.lane_offset as f32) * lane_gap, 0.)),
                        row,
                        c.parents.len() > 1,
                        head,
                        selected,
                        lane_gap,
                    );
                    if row.lane < self.lane_offset || row.lane >= self.lane_offset + lanes {
                        p.text(
                            pos2(area.right() - 3., y),
                            Align2::RIGHT_CENTER,
                            if row.lane < self.lane_offset { "‹" } else { "›" },
                            FontId::monospace(11.),
                            TEXT2(),
                        );
                    }
                    let left = x + graph_w;
                    let end = x + label_x - 8.;
                    let target = if base {
                        Some(display_ref(c))
                    } else if head {
                        Some(if data.current == data.head { "HEAD" } else { "B" })
                    } else {
                        c.refs.first().map(String::as_str)
                    };
                    let offset = if let Some(tag) = target.filter(|s| s.chars().count() <= 19 && end - left > 225.) {
                        let color = if base { WARN() } else { lane_colors()[row.lane % lane_colors().len()] };
                        let width = (p.layout_no_wrap(tag.to_owned(), FontId::monospace(11.), color).size().x + 13.).min((end - left) * 0.45);
                        let bounds = Rect::from_min_size(pos2(left, y - 21.), vec2(width, 20.));
                        p.rect(bounds, 5., color.gamma_multiply(0.1), st(1., color.gamma_multiply(0.28)), egui::StrokeKind::Inside);
                        draw_ref_name(&p, bounds.shrink2(vec2(5., 0.)), tag, FontId::monospace(11.), color);
                        width + 8.
                    } else {
                        0.
                    };
                    if end > left + offset {
                        draw_ref_name(&p, Rect::from_min_max(pos2(left + offset, y - 22.), pos2(end, y + 1.)), &c.subject, FontId::proportional(13.), TEXT());
                        draw_ref_name(
                            &p,
                            Rect::from_min_max(pos2(left, y + 1.), pos2(end, y + 23.)),
                            &format!("{} · {} · {}", brief(&c.hash), c.author, relative(now, c.time)),
                            FontId::proportional(11.5),
                            TEXT3(),
                        );
                    }
                    let delta = c.parents.first().and_then(|parent| self.samples.delta(parent, &c.hash, 0));
                    let color = if delta.is_none() {
                        TEXT3()
                    } else if delta.is_some_and(|v| v < 0) {
                        OK()
                    } else {
                        TEXT2()
                    };
                    draw_ref_name(
                        &p,
                        Rect::from_min_max(pos2(x + label_x, y - 17.), pos2(x + w - verify - 3., y + 7.)),
                        &delta_label(delta),
                        FontId::monospace(11.5),
                        color,
                    );
                    if let (Some(d), Some(size)) = (delta, self.samples.sizes.get(&c.hash)) {
                        let v = ((d.abs() as f64 / size[0].max(1) as f64) * 1000.).clamp(2., 100.) as f32 / 100.;
                        let bar = Rect::from_min_size(pos2(x + label_x, y + 8.), vec2(meta - 21., 3.5));
                        p.rect_filled(bar, 2., BG3());
                        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * v, 3.5)), 2., if d < 0 { OK() } else { ACCENT() });
                    }
                    let verdict = self.samples.proof(data, &c.hash).map(Proof::verified).unwrap_or_default();
                    p.text(pos2(x + w - verify, y), Align2::LEFT_CENTER, verdict.label(), FontId::proportional(11.5), verdict.color());
                    let hint = if wide {
                        t("单击查看验证，双击查看提交详情")
                    } else {
                        t("点击验证列查看记录，双击提交查看详情")
                    };
                    let resp = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}\n{}\n{}", c.subject, c.hash, hint));
                    if resp.clicked() {
                        self.selected.clone_from(&c.hash);
                        if !wide && resp.interact_pointer_pos().is_some_and(|pos| pos.x >= x + w - verify - 5.) {
                            self.details = true;
                        }
                        if view.visible_commit(&c.hash).is_none() {
                            view.atlas.external = Some(c.clone());
                        }
                        view.select_commit(&c.hash);
                    }
                    if resp.double_clicked() {
                        view.classic_detail(&c.hash);
                    }
                    resp.context_menu(|ui| {
                        if !base && ui.button(t("设为对比基线")).clicked() {
                            self.pair(c.hash.clone(), data.head.clone());
                            ui.close_menu();
                        }
                        if !head && ui.button(t("设为候选版本")).clicked() {
                            self.pair(data.base.clone(), c.hash.clone());
                            ui.close_menu();
                        }
                        if ui.button(t("绑定构建产物")).clicked() {
                            self.selected.clone_from(&c.hash);
                            self.bind = Some((c.hash.clone(), self.selection.target.clone()));
                            ui.close_menu();
                        }
                        if ui.button(t("复制完整哈希")).clicked() {
                            ui.ctx().copy_text(c.hash.clone());
                            view.toast(t("已复制"), OK());
                            ui.close_menu();
                        }
                    });
                }
            });
        ui.horizontal_wrapped(|ui| {
            ui.add_space(6.);
            let text = if slide {
                t("部分轨道已省略，可在全景查看")
            } else {
                t("ROM 变化按第一父提交计算")
            };
            ui.label(RichText::new(text).color(TEXT3()).size(11.));
            if ui.small_button(t("提交详情")).clicked() {
                view.classic_detail(&self.selected);
            }
        });
    }

    fn summary_banner(&mut self, ui: &mut Ui, data: &Release, half: bool) {
        let w = ui.available_width();
        let (rect, rsp) = ui.allocate_exact_size(vec2(w, if half { 75. } else { 112. }), Sense::click());
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        p.rect_filled(rect, 0., ACCENT().gamma_multiply(0.06));
        let art = if half { rect.left_center() + vec2(54., 0.) } else { rect.right_center() - vec2(70., 0.) };
        let draw_art = w > if half { 565. } else { 350. };
        if draw_art {
            draw_chip(&p, art, if half { 0.64 } else { 0.92 });
        }
        let target = &self.selection.target;
        let board = if target.board.is_empty() { t("选择目标硬件") } else { target.board.clone() };
        let left = rect.left() + if half && draw_art { 104. } else { 14. };
        let end = if half { rect.left() + 0.47 * w } else { rect.right() - if draw_art { 128. } else { 12. } };
        let y = rect.center().y;
        let config = if target.config.is_empty() { t("历史体积 · 未绑定产物") } else { target.config.clone() };
        if !half {
            p.text(pos2(left, y - 31.), Align2::LEFT_CENTER, t("目标硬件"), FontId::proportional(11.5), TEXT2());
        }
        draw_ref_name(
            &p,
            Rect::from_min_max(pos2(left, y - 22.), pos2(end, y + 6.)),
            &board,
            FontId::new(if half { 15. } else { 19. }, bold()),
            TEXT(),
        );
        draw_ref_name(&p, Rect::from_min_max(pos2(left, y + 8.), pos2(end, y + 34.)), &config, FontId::proportional(12.), TEXT2());
        if half {
            let sizes = self.samples.sizes.get(&data.head);
            for i in 0..2 {
                let x = end + 0.265 * w * i as f32;
                let right = x + 0.265 * w - 5.;
                p.vline(x, (rect.top() + 15.)..=(rect.bottom() - 15.), st(1., LINE()));
                let metric = ["ROM", "RAM"][i];
                draw_ref_name(
                    &p,
                    Rect::from_min_max(pos2(x + 8., y - 21.), pos2(right, y + 1.)),
                    &format!("{metric} {}", delta_label(self.samples.delta(&data.base, &data.head, i))),
                    FontId::monospace(11.),
                    TEXT2(),
                );
                let spark = w >= 680. && self.samples.trend.len() > 1;
                let limit = if spark { right - 56. } else { right };
                draw_ref_name(&p, Rect::from_min_max(pos2(x + 8., y + 2.), pos2(limit, y + 25.)), &kib(sizes, i), FontId::new(14., bold()), TEXT());
                if spark {
                    let all = &self.samples.trend;
                    let recent = &all[all.len().saturating_sub(24)..];
                    let graph = Rect::from_min_max(pos2(limit + 3., y - 8.), pos2(right - 6., y + 19.));
                    paint_trend(&p, graph, recent, i, if i == 0 { ACCENT() } else { OK() }, true);
                }
            }
        }
        if rsp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("为选中提交绑定板型和产物")).clicked() {
            self.bind = Some((self.selected.clone(), self.selection.target.clone()));
        }
    }

    fn probe(&mut self, ui: &mut Ui, view: &mut GitView, data: &Release) {
        self.summary_banner(ui, data, false);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(15, 8)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.;
            let selected = self.selected.clone();
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("绑定产物")).on_hover_text(format!("{} · {}", t("选中提交"), selected)).clicked() {
                    self.bind = Some((selected.clone(), self.selection.target.clone()));
                }
                ui.menu_button(t("切换目标"), |ui| {
                    if ui.button(t("查看未绑定的历史体积")).clicked() {
                        self.selection = Selection::default();
                        self.samples = Samples::collect(data, &self.selection);
                        ui.close_menu();
                    }
                    ui.set_width((ui.ctx().screen_rect().width() - 60.).clamp(170., 360.));
                    egui::ScrollArea::vertical().id_salt("fw-artifacts").max_height(270.).show(ui, |ui| {
                        for p in &data.proofs {
                            let label = format!("{} · {} · {} · {} / {}", p.target.board, p.target.config, p.target.toolchain, brief(&p.commit), brief(&p.sha256));
                            if ui.add(egui::Button::new(label).truncate()).on_hover_text(format!("{}\n{}", p.artifact, p.sha256)).clicked() {
                                self.selection.choose(p);
                                self.samples = Samples::collect(data, &self.selection);
                                if data.path.iter().any(|c| c.hash == p.commit) {
                                    self.selected.clone_from(&p.commit);
                                }
                                ui.close_menu();
                            }
                        }
                    });
                });
                if self.task.is_none()
                    && self.selection.target.board.is_empty()
                    && data.head == data.current
                    && ui.button(t("记录 HEAD 体积")).on_hover_text(t("从工程中最新的 ELF / MAP 文件读取，仅用于趋势参考")).clicked()
                {
                    if let Some(root) = view.root.clone() {
                        self.run(ui.ctx(), move || crate::gitops::record_size(&root).map(|_| Reply::SizeSaved));
                    }
                }
            });
            if self.selection.target.board.is_empty() {
                ui.label(RichText::new(t("历史体积仅供参考。绑定板型和 ELF / AXF 后，可按目标核对。")).size(11.5).color(TEXT3()));
            }
            ui.separator();
            let values = self.samples.sizes.get(&data.head);
            ui.label(RichText::new(format!("A → B · {}  →  {}", brief(&data.base), brief(&data.head))).size(11.5).color(TEXT3()));
            ui.columns(2, |columns| {
                for (i, col) in columns.iter_mut().enumerate() {
                    let color = if i == 0 { ACCENT() } else { OK() };
                    let delta = delta_label(self.samples.delta(&data.base, &data.head, i));
                    let selected = i == self.metric;
                    let title = format!("{}   {}", ["ROM", "RAM"][i], delta);
                    if col.selectable_label(selected, RichText::new(title).color(color).size(12.)).clicked() {
                        self.metric = i;
                    }
                    col.label(RichText::new(kib(values, i)).font(FontId::new(19., bold())).color(TEXT()));
                }
            });
            ui.label(RichText::new(format!("{} · {}", t("主线占用"), ["ROM", "RAM"][self.metric])).font(FontId::new(13., bold())));
            self.trend_ui(ui, &data.base);
            ui.label(data.relation());
            ui.separator();
            let proof = self.samples.proof(data, &self.selected);
            let count = proof.map_or(0, |p| p.checks.iter().filter(|c| c.verdict == Verdict::Passed).count());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t("发布验证")).font(FontId::new(14., bold())));
                if hash_chip(ui, brief(&self.selected), ACCENT()).on_hover_text(&self.selected).clicked() {
                    ui.ctx().copy_text(self.selected.clone());
                    view.toast(t("已复制"), OK());
                }
                ui.label(RichText::new(format!("{count} / 3")).color(TEXT2()));
                if let Some(p) = proof {
                    if ui.button(t("记录验证")).clicked() {
                        self.edit = Some(p.clone());
                    }
                }
            });
            if let Some(p) = proof {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} · SHA-256 {} · {}", p.artifact, brief(&p.sha256), stamp(p.recorded_at)))
                            .color(TEXT2())
                            .size(11.5),
                    )
                    .truncate(),
                )
                .on_hover_text(format!("{}\n{}\n{}", p.artifact, p.sha256, t("本机人工记录")));
                ui.label(format!("{} · {}", p.target.toolchain, p.build.note(&p.commit)));
                if p.verified() == Verdict::Pending && p.result() == Verdict::Passed {
                    ui.colored_label(WARN(), t("补齐构建、板卡、实测版本、用例和各项日志摘要后方可标为已通过。"));
                }
                if !p.rounds.is_empty() {
                    ui.collapsing(t("复测历史"), |ui| {
                        egui::ScrollArea::vertical().max_height(175.).show(ui, |ui| {
                            for row in p.rounds.iter().rev() {
                                ui.small(row.describe());
                            }
                        });
                    });
                }
                if let Some(sizes) = p.sizes.as_ref().filter(|_| self.selected != data.head) {
                    ui.weak(format!("ROM {}  ·  RAM {}", kib(Some(sizes), 0), kib(Some(sizes), 1)));
                }
            } else {
                let msg = if data.proofs.iter().any(|p| p.target == self.selection.target && p.commit == self.selected) {
                    t("存在多份同配置产物，请通过切换目标选择摘要。")
                } else {
                    t("此提交尚未绑定该目标的产物。")
                };
                ui.label(RichText::new(msg).color(TEXT3()).size(12.));
            }
            for (i, kind) in CHECKS.iter().enumerate() {
                let check = proof.map(|p| &p.checks[i]);
                let state = check.map(|c| c.verdict).unwrap_or_default();
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                let p = ui.painter();
                draw_icon(
                    p,
                    Rect::from_center_size(r.left_center() + vec2(8., 0.), vec2(15., 15.)),
                    [Icon::Pulse, Icon::Relations, Icon::Plug][i],
                    TEXT3(),
                );
                let title = p.text(r.left_center() + vec2(22., 0.), Align2::LEFT_CENTER, t(kind), FontId::proportional(12.), TEXT());
                let status = p.text(r.right_center(), Align2::RIGHT_CENTER, state.label(), FontId::proportional(12.), state.color());
                if let Some(c) = check {
                    draw_ref_name(
                        p,
                        Rect::from_min_max(pos2(title.right() + 8., r.top()), pos2(status.left() - 9., r.bottom())),
                        &c.note,
                        FontId::proportional(11.5),
                        TEXT3(),
                    );
                    if !c.note.is_empty() {
                        resp.on_hover_text(&c.note);
                    }
                }
            }
            ui.separator();
            self.links_ui(view, ui, data);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("打开串口")).clicked() {
                    view.events.push(GitEvt::ReleaseSerial);
                }
                if ui.button(t("查看 MQTT")).clicked() {
                    view.events.push(GitEvt::ReleaseMqtt);
                }
                if ui.button(RichText::new(t("AI 评审")).color(VIOLET())).on_hover_text(t("仅准备评审草稿，不包含验证备注")).clicked() {
                    let prompt = format!("{}\n{}", t("请分析以下固件版本差异、验证缺口与回归测试建议。"), self.summary(data));
                    view.events.push(GitEvt::ReleaseReview(prompt));
                }
            });
        });
    }

    fn trend_ui(&mut self, ui: &mut Ui, base: &str) {
        let samples = &self.samples.trend;
        let col = if self.metric == 0 { ACCENT() } else { OK() };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if samples.is_empty() { 69. } else { 104. }), Sense::hover());
        let p = ui.painter();
        let inner = rect.shrink2(vec2(9., 12.));
        for j in 0..4 {
            p.hline(inner.x_range(), inner.top() + j as f32 * inner.height() / 3., st(0.8, LINE()));
        }
        if samples.is_empty() {
            p.text(rect.center(), Align2::CENTER_CENTER, t("暂无主线采样"), FontId::proportional(12.), TEXT3());
            return;
        }
        let n = samples.len();
        let points = paint_trend(p, inner, samples, self.metric, col, false);
        if let Some(i) = samples.iter().position(|(id, _)| id == base) {
            p.vline(points[i].x, inner.y_range(), st(1., WARN()));
            p.circle(points[i], 4., BG0(), st(2., WARN()));
        }
        if let Some(pos) = resp.hover_pos() {
            let i = (((pos.x - inner.left()) / inner.width().max(1.)).clamp(0., 1.) * (n - 1) as f32).round() as usize;
            p.vline(points[i].x, inner.y_range(), st(1., TEXT3()));
            let (id, v) = &samples[i];
            resp.on_hover_text(format!("{} · ROM {} B · RAM {} B", brief(id), v[0], v[1]));
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context, store: &Path, root: &Path) {
        let busy = self.task.is_some();
        let mut close = false;
        let mut save = None;
        let mut attach = None;
        let mut attach_log = None;
        if let Some((commit, target)) = &mut self.bind {
            egui::Window::new(t("绑定构建产物"))
                .id(egui::Id::new("firmware-bind"))
                .default_width((ctx.screen_rect().width() - 62.).clamp(236., 390.))
                .max_height((ctx.screen_rect().height() - 100.).max(195.))
                .collapsible(false)
                .resizable(false)
                .vscroll(true)
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.label(RichText::new(format!("{} · {}", t("选中提交"), brief(commit))).monospace().color(ACCENT()))
                            .on_hover_text(commit.as_str());
                        ui.label(t("请先核对提交及构建来源。仅在本机记录产物摘要、目标、绑定时工作区状态及人工证据。"));
                        ui.label(t("目标板型"));
                        ui.add(
                            egui::TextEdit::singleline(&mut target.board)
                                .hint_text("STM32F407VG / Rev.B")
                                .char_limit(96)
                                .desired_width(f32::INFINITY),
                        );
                        ui.label(t("构建配置"));
                        ui.add(
                            egui::TextEdit::singleline(&mut target.config)
                                .hint_text("Release · GCC -Os")
                                .char_limit(96)
                                .desired_width(f32::INFINITY),
                        );
                        ui.label(t("工具链及版本"));
                        ui.add(
                            egui::TextEdit::singleline(&mut target.toolchain)
                                .hint_text("arm-none-eabi-gcc 13.2")
                                .char_limit(128)
                                .desired_width(f32::INFINITY),
                        );
                        ui.weak(t("ELF / AXF 可读取 ROM 和 RAM，BIN / HEX / S19 仅绑定摘要。"));
                        if let Some(e) = &self.error {
                            ui.colored_label(ERR(), e);
                        }
                        ui.horizontal_wrapped(|ui| {
                            close = ui.button(t("取消")).clicked();
                            let enabled = !target.board.trim().is_empty() && !target.config.trim().is_empty() && !target.toolchain.trim().is_empty();
                            if ui.add_enabled(enabled, egui::Button::new(t("选择文件并绑定"))).clicked() {
                                if let Some(file) = crate::diagnostics::file_dialog().add_filter("Firmware", &["elf", "axf", "bin", "hex", "s19"]).pick_file() {
                                    let clean = Target {
                                        board: target.board.trim().into(),
                                        config: target.config.trim().into(),
                                        toolchain: target.toolchain.trim().into(),
                                    };
                                    attach = Some((commit.clone(), clean, file));
                                }
                            }
                        });
                    });
                });
        } else if let Some(proof) = &mut self.edit {
            egui::Window::new(t("记录验证"))
                .id(egui::Id::new("firmware-evidence"))
                .default_width((ctx.screen_rect().width() - 62.).clamp(236., 390.))
                .max_height((ctx.screen_rect().height() - 100.).max(195.))
                .collapsible(false)
                .resizable(false)
                .vscroll(true)
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.label(format!("{} · {} · {}", brief(&proof.commit), proof.target.board, proof.target.config));
                        ui.label(RichText::new(format!("{} · {}", proof.artifact, brief(&proof.sha256))).monospace().color(ACCENT()))
                            .on_hover_text(&proof.sha256);
                        ui.weak(t("人工记录。注明测试条件、日志编号或实测结果，勿填写密钥。"));
                        ui.strong(t("构建记录"));
                        ui.weak(proof.build.note(&proof.commit));
                        ui.label(&proof.target.toolchain);
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut proof.build.reference)
                                    .hint_text(t("构建流水号或记录编号"))
                                    .char_limit(192)
                                    .desired_width(f32::INFINITY),
                            )
                            .changed()
                        {
                            proof.build.confirmed = false;
                        }
                        if review::attach_ui(ui, &proof.build.log) {
                            attach_log = Some(3);
                        }
                        ui.checkbox(&mut proof.build.confirmed, t("已核对构建记录中的提交、工具链、配置和工作区改动"));
                        ui.weak(t("只记录日志文件名、大小和 SHA-256，不保存日志内容。"));
                        for (i, check) in proof.checks.iter_mut().enumerate() {
                            ui.push_id(i, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(t(CHECKS[i])).strong());
                                    for verdict in [Verdict::Pending, Verdict::Passed, Verdict::Failed] {
                                        ui.selectable_value(&mut check.verdict, verdict, RichText::new(verdict.label()).color(verdict.color()));
                                    }
                                });
                                if i == 2 {
                                    let mut changed = false;
                                    for (hint, v) in [
                                        (t("板卡身份或序列号"), &mut proof.device.identity),
                                        (t("设备实测固件版本"), &mut proof.device.version),
                                        (t("测试用例编号"), &mut proof.device.case_id),
                                    ] {
                                        changed |= ui.add(egui::TextEdit::singleline(v).hint_text(hint).char_limit(128).desired_width(f32::INFINITY)).changed();
                                    }
                                    if changed {
                                        proof.device.confirmed = false;
                                        check.verdict = Verdict::Pending;
                                        check.log = None;
                                        check.note.clear();
                                    }
                                }
                                ui.add(egui::TextEdit::singleline(&mut check.note).hint_text(t("验证依据")).char_limit(384).desired_width(f32::INFINITY));
                                if review::attach_ui(ui, &check.log) {
                                    attach_log = Some(i);
                                }
                                if i == 2 {
                                    ui.checkbox(&mut proof.device.confirmed, t("已核对设备实测版本及实机日志与此产物相符"));
                                }
                            });
                        }
                        if let Some(e) = &self.error {
                            ui.colored_label(ERR(), e);
                        }
                        if proof.verified() == Verdict::Pending && proof.result() == Verdict::Passed {
                            ui.colored_label(WARN(), t("补齐构建、板卡、实测版本、用例和各项日志摘要后方可标为已通过。"));
                        }
                        if !proof.valid() {
                            ui.weak(t("请为已验证的项目填写依据"));
                        }
                        ui.horizontal_wrapped(|ui| {
                            close = ui.button(t("取消")).clicked();
                            if ui.add_enabled(proof.valid(), egui::Button::new(t("保存"))).clicked() {
                                let mut updated = proof.clone();
                                updated.recorded_at = now_secs();
                                if let Some(previous) = self
                                    .data
                                    .as_ref()
                                    .and_then(|data| data.proofs.iter().find(|p| p.commit == proof.commit && p.target == proof.target && p.sha256 == proof.sha256))
                                {
                                    updated.record_changes(previous);
                                }
                                save = Some(updated);
                            }
                        });
                    });
                });
        }
        if close || (!busy && ctx.input(|i| i.key_pressed(Key::Escape))) {
            self.bind = None;
            self.edit = None;
        } else if let Some(index) = attach_log {
            if let Some(file) = crate::diagnostics::file_dialog().pick_file() {
                self.run(ctx, move || review::Attachment::capture(&file).map(|a| Reply::Attached(index, a)));
            }
        } else if let Some((hash, target, file)) = attach {
            let root = root.to_owned();
            let store = store.to_owned();
            self.run(ctx, move || {
                let mut proof = Proof::bind(hash, target, &file)?;
                proof.build = review::BuildRecord::observe(&root);
                // Rebinding the identical image restores its evidence; a different digest always starts pending.
                if let Some(same) = read_proofs(&store)?
                    .into_iter()
                    .find(|p| p.commit == proof.commit && p.target == proof.target && p.sha256 == proof.sha256)
                {
                    return Ok(Reply::Saved(same));
                }
                proof.save(&store)?;
                Ok(Reply::Saved(proof))
            });
        } else if let Some(proof) = save {
            let store = store.to_owned();
            self.run(ctx, move || {
                proof.save(&store)?;
                Ok(Reply::Saved(proof))
            });
        }
    }
}

fn paint_trend(p: &egui::Painter, inner: Rect, samples: &[(String, [u64; 2])], metric: usize, col: Color32, mini: bool) -> Vec<egui::Pos2> {
    let (lo, hi) = samples.iter().map(|(_, v)| v[metric]).fold((u64::MAX, 0), |(a, b), v| (a.min(v), b.max(v)));
    let n = samples.len();
    let points: Vec<_> = samples
        .iter()
        .enumerate()
        .map(|(i, (_, v))| {
            let t = if n == 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
            let a = if lo == hi { 0.5 } else { (v[metric] - lo) as f32 / (hi - lo) as f32 };
            pos2(inner.left() + t * inner.width(), inner.bottom() - a * inner.height())
        })
        .collect();
    let mut mesh = egui::Mesh::default();
    for (i, q) in points.iter().enumerate() {
        mesh.colored_vertex(*q, col.gamma_multiply(0.24));
        mesh.colored_vertex(pos2(q.x, inner.bottom()), col.gamma_multiply(0.01));
        if i > 0 {
            let v = 2 * i as u32;
            mesh.add_triangle(v - 2, v - 1, v);
            mesh.add_triangle(v - 1, v, v + 1);
        }
    }
    if n > 1 {
        p.add(egui::Shape::mesh(mesh));
        p.add(egui::Shape::line(points.clone(), st(2., col)));
    }
    if !mini {
        for (i, q) in points.iter().enumerate().filter(|(i, _)| n <= 45 || *i == n - 1) {
            if i == n - 1 {
                p.circle_filled(*q, 9., col.gamma_multiply(0.12));
            }
            p.circle(*q, 3.3, BG0(), st(1.8, col));
        }
    }
    points
}
fn stamp(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0).map(|v| v.to_rfc3339()).unwrap_or_default()
}

fn draw_chip(p: &egui::Painter, center: egui::Pos2, scale: f32) {
    let q = |x: f32, y: f32| center + vec2(x * scale, y * scale);
    let color = ACCENT();
    for i in 0..6 {
        let step = i as f32 * 5.;
        for sx in [-1., 1.] {
            for sy in [-1., 1.] {
                let a = q((49. - step) * sx, (3. + step * 0.65) * sy);
                let b = q((68. - step * 0.48) * sx, (4. + step) * sy);
                let c = q((78. - step * 0.48) * sx, (4. + step) * sy);
                p.add(egui::Shape::line(vec![a, b, c], st(1., color.gamma_multiply(0.24))));
                p.circle_stroke(c, 1.8, st(1., color.gamma_multiply(0.36)));
            }
        }
    }
    let tile = |s: f32, dy: f32, fill: Color32, border: Color32| {
        p.add(egui::Shape::convex_polygon(vec![q(-s, dy), q(0., dy - s * 0.64), q(s, dy), q(0., dy + s * 0.64)], fill, st(1., border)));
    };
    tile(57., 9., color.gamma_multiply(0.15), color.gamma_multiply(0.22));
    tile(51., 6., color.gamma_multiply(0.82), color);
    tile(51., 0., color, BG0());
    tile(50., -6., color, BG0());
    tile(43., -6., Color32::TRANSPARENT, ON_ACCENT().gamma_multiply(0.45));
    let glyph = vec![q(15., -8.), q(0., -18.), q(-16., -8.), q(0., 3.), q(7., -1.), q(0., -6.), q(19., 6.)];
    p.add(egui::Shape::line(glyph, st(2.6, ON_ACCENT())));
}

impl GitView {
    pub(super) fn firmware_ui(&mut self, ui: &mut Ui) {
        let Some(root) = self.root.clone() else { return };
        let mut fw = std::mem::take(&mut self.firmware);
        fw.poll(self);
        let store = store_path(&root);
        if fw.generation != Some(self.log_gen) && fw.task.is_none() && fw.bind.is_none() && fw.edit.is_none() {
            let store = store.clone();
            let root = root.clone();
            let chosen = fw.baseline.clone();
            let candidate = fw.candidate.clone();
            fw.generation = Some(self.log_gen);
            fw.run(ui.ctx(), move || Release::load_pair(&root, &store, chosen.as_deref(), candidate.as_deref()).map(Reply::Loaded));
        }
        if let Some(e) = fw.error.as_ref() {
            let mut retry = false;
            ui.horizontal_wrapped(|ui| {
                retry = ui.button(t("重试")).clicked();
                if ui.button(t("恢复自动选择")).clicked() {
                    fw.baseline = None;
                    fw.candidate = None;
                    retry = true;
                }
                ui.colored_label(ERR(), friendly_err(e)).on_hover_text(e);
            });
            if retry {
                fw.generation = None;
                fw.error = None;
            }
        }
        if let Some(data) = fw.data.take() {
            if self.selected_hash() != fw.observed.as_deref() {
                fw.observed = self.selected_hash().map(str::to_owned);
                if let Some(h) = fw.observed.as_ref().filter(|h| data.path.iter().any(|c| c.hash == **h)) {
                    fw.selected.clone_from(h);
                }
            }
            ui.add_enabled_ui(fw.bind.is_none() && fw.edit.is_none(), |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let wide = ui.available_width() >= 1010.;
                fw.header(self, ui, &data, wide);
                let width = ui.available_width();
                let show_probe = wide || fw.details;
                if show_probe {
                    let size = if wide { (width * 0.385).clamp(383., 610.) } else { width };
                    egui::SidePanel::right("release-details")
                        .resizable(false)
                        .exact_width(size)
                        .frame(egui::Frame::new().fill(BG1()))
                        .show_inside(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("release-proof")
                                .auto_shrink([false, false])
                                .show(ui, |ui| fw.probe(ui, self, &data));
                        });
                }
                if wide || !fw.details {
                    if !wide {
                        fw.summary_banner(ui, &data, true);
                    }
                    fw.line_list(ui, self, &data, wide);
                }
            });
            fw.data = Some(data);
        } else if fw.task.is_some() {
            ui.centered_and_justified(|ui| {
                ui.spinner();
            });
        }
        fw.dialogs(ui.ctx(), &store, &root);
        self.firmware = fw;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("fw");
        fs::create_dir(&root).unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "Test"],
            &["config", "user.email", "test@example.org"],
            &["config", "commit.gpgSign", "false"],
            &["commit", "-q", "--allow-empty", "-m", "base"],
        ] {
            git::git(&root, args).unwrap();
        }
        (tmp, root)
    }

    #[test]
    fn pair_reversal_keeps_pinned_tips_and_uses_real_symmetric_history() {
        let (tmp, root) = fixture();
        let store = tmp.path().join("store");
        let run = |args: &[&str]| git::git(&root, args).unwrap().trim().to_string();
        let base = run(&["rev-parse", "HEAD"]);
        run(&["checkout", "-qb", "topic"]);
        fs::write(root.join("fix.c"), "int fix;\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-qm", "fix"]);
        let patch = run(&["rev-parse", "HEAD"]);
        run(&["tag", "-a", "customer-tag", "-m", "release"]);
        let annotated = run(&["rev-parse", "customer-tag"]);
        run(&["checkout", "-qb", "different", &base]);
        fs::write(root.join("driver.c"), "int driver;\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-qm", "adapt"]);
        run(&["cherry-pick", &patch]);
        let tip = run(&["rev-parse", "HEAD"]);
        let rev = |a: &str, b: &str| Release::load_pair(&root, &store, Some(a), Some(b)).unwrap();
        let forward = rev(&annotated, &tip);
        assert_eq!(forward.base, patch);
        assert_eq!(forward.bases, vec![base.clone()]);
        assert_eq!((forward.left, forward.count, forward.files), (1, 2, 1));
        let back = rev(&tip, &patch);
        assert_eq!((back.left, back.count, back.files), (2, 1, 1));
        assert_eq!(forward.changes.adds, back.changes.dels);
        let reversed = rev(&tip, &base);
        assert_eq!((reversed.left, reversed.count), (2, 0));
        assert_eq!(reversed.path.last().unwrap().hash, base);
        for data in [&forward, &back, &reversed] {
            for (c, g) in data.path.iter().zip(&data.graph) {
                for &parent in &g.parents {
                    assert!(c.parents.contains(&data.path[parent].hash));
                }
                assert_eq!(c.parents.len(), g.parents.len() + g.missing);
            }
        }
        let linked = review::Link::inspect(&root, &patch, &patch, &tip).unwrap();
        assert_eq!(linked.sides[0], t("含原提交"));
        assert!(linked.sides[1].contains(&tip));
        assert!(linked.references.iter().any(|s| s == "refs/tags/customer-tag"));
        run(&["revert", "--no-edit", &tip]);
        let reverted = run(&["rev-parse", "HEAD"]);
        let historical = review::Link::inspect(&root, &tip, &patch, &reverted).unwrap();
        assert_eq!(historical.sides[1], t("含原提交"));
        assert!(!root.join("fix.c").exists());
        assert!(Release::load_pair(&root, &store, Some("--all"), None).is_err());
        assert_eq!(run(&["rev-parse", "HEAD"]), reverted);
    }

    #[test]
    fn verification_and_reports_require_the_right_build_board_and_logs() {
        let (tmp, root) = fixture();
        let mut data = Release::load_pair(&root, &tmp.path().join("store"), None, None).unwrap();
        let file = tmp.path().join("image.bin");
        fs::write(&file, b"local firmware").unwrap();
        let target = Target {
            board: "Rev A".into(),
            toolchain: "GCC 13".into(),
            config: "release".into(),
        };
        let mut proof = Proof::bind(data.head.clone(), target.clone(), &file).unwrap();
        proof.build = review::BuildRecord::observe(&root);
        assert_eq!(proof.build.tracked_clean, Some(true));
        fs::write(root.join("scratch.txt"), "dirty").unwrap();
        assert_eq!(review::BuildRecord::observe(&root).untracked, Some(true));
        let log = tmp.path().join("evidence.json");
        fs::write(&log, b"private payload that cannot be in reports").unwrap();
        let trace = review::Attachment::capture(&log).unwrap();
        let verified = Check {
            verdict: Verdict::Passed,
            note: "run 1".into(),
            log: Some(trace.clone()),
        };
        proof.checks[0] = verified.clone();
        assert!(review::Filter::Offline.matches(Some(&proof)));
        assert!(!review::Filter::Device.matches(Some(&proof)));
        proof.checks[1] = verified.clone();
        proof.checks[2] = verified;
        assert_eq!(proof.verified(), Verdict::Pending);
        proof.build.log = Some(trace.clone());
        proof.build.reference = "build-92".into();
        proof.build.confirmed = true;
        let before = proof.clone();
        proof.device = review::DeviceRecord {
            identity: "SN-9".into(),
            version: "build-92".into(),
            case_id: "UART-28B".into(),
            confirmed: true,
        };
        proof.record_changes(&before);
        assert_eq!(proof.verified(), Verdict::Passed);
        assert!(review::Filter::Device.matches(Some(&proof)));
        assert!(!proof.rounds.is_empty());
        let mut fw = Firmware::default();
        fw.selection.choose(&proof);
        data.proofs.push(proof.clone());
        fw.samples = Samples::collect(&data, &fw.selection);
        let json = fw.json_report(&data);
        assert_eq!(json["commits"][0]["verification"], "Passed");
        let text = fw.report(&data);
        for report in [text, json.to_string()] {
            assert!(report.contains("UART-28B") && report.contains(&trace.digest) && report.contains(&data.head));
            assert!(!report.contains("private payload"));
            assert!(!report.contains(tmp.path().to_string_lossy().as_ref()));
        }
        fs::write(&file, b"different firmware").unwrap();
        data.proofs.push(Proof::bind(data.head.clone(), target.clone(), &file).unwrap());
        fw.selection.pins.clear();
        assert!(Samples::collect(&data, &fw.selection).proof(&data, &data.head).is_none());
        fw.selection.choose(&proof);
        assert_eq!(Samples::collect(&data, &fw.selection).proof(&data, &data.head).unwrap().verified(), Verdict::Passed);
        fw.selection.target.toolchain = "GCC 14".into();
        assert!(Samples::collect(&data, &fw.selection).proof(&data, &data.head).is_none());
        proof.device.identity.clear();
        assert_eq!(proof.verified(), Verdict::Pending);
    }

    #[test]
    fn shallow_release_labels_an_unknown_history_without_inventing_parents() {
        let (tmp, root) = fixture();
        git::git(&root, &["commit", "-q", "--allow-empty", "-m", "next"]).unwrap();
        let shallow = tmp.path().join("shallow");
        git::git(&root, &["clone", "-q", "--depth=1", "--no-local", root.to_str().unwrap(), shallow.to_str().unwrap()]).unwrap();
        let data = Release::load_pair(&shallow, &tmp.path().join("store"), None, None).unwrap();
        assert!(data.shallow);
        assert_eq!(data.path.len(), 1);
        assert!(data.graph[0].parents.is_empty());
    }

    #[test]
    fn release_paths_are_pinned_and_handle_the_initial_commit() {
        let (tmp, root) = fixture();
        let store = tmp.path().join("records");
        let first = Release::load_pair(&root, &store, None, None).unwrap();
        assert_eq!((first.path.len(), first.count, first.files), (1, 0, 0));
        assert_eq!(first.base, first.head);
        git::git(&root, &["tag", "-a", "v1.0", "-m", "release"]).unwrap();
        for (n, f) in ["uart.c", "mqtt.c"].into_iter().enumerate() {
            fs::write(root.join(f), format!("int n={n};")).unwrap();
            git::git(&root, &["add", "--", f]).unwrap();
            git::git(&root, &["commit", "-qm", f]).unwrap();
        }
        let r = Release::load_pair(&root, &store, None, None).unwrap();
        assert_eq!(r.base, first.head);
        assert_eq!((r.path.len(), r.count, r.files), (3, 2, 2));
        assert_eq!(r.path[0].hash, r.head);
        assert_eq!(r.path[2].hash, r.base);
        assert_eq!(r.first_parent, vec![r.base.clone(), r.path[1].hash.clone(), r.head.clone()]);
        let changed = Release::load_pair(&root, &store, Some(&r.path[1].hash), None).unwrap();
        assert_eq!((changed.count, changed.files), (1, 1));
        assert_eq!(changed.base, r.path[1].hash);
        assert_eq!(git::git(&root, &["status", "--porcelain"]).unwrap(), "");
        assert!(!store.exists());
    }

    #[test]
    fn evidence_never_leaks_between_images_commits_or_target_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("records");
        let file = tmp.path().join("firmware.bin");
        let target = Target {
            board: "STM32F407".into(),
            config: "Release".into(),
            toolchain: "GCC".into(),
        };
        let id = "1".repeat(40);
        fs::write(&file, b"one").unwrap();
        let mut a = Proof::bind(id.clone(), target.clone(), &file).unwrap();
        assert_eq!(a.result(), Verdict::Pending);
        a.checks[0].verdict = Verdict::Passed;
        assert!(a.save(&store).is_err());
        for check in &mut a.checks[..2] {
            check.verdict = Verdict::Passed;
            check.note = "trace-01".into();
        }
        assert_eq!(a.result(), Verdict::Pending);
        a.checks[2] = Check {
            verdict: Verdict::Failed,
            note: "test-7".into(),
            ..Default::default()
        };
        assert_eq!(a.result(), Verdict::Failed);
        a.save(&store).unwrap();
        a.checks[2] = Check {
            verdict: Verdict::Passed,
            note: "test-8".into(),
            ..Default::default()
        };
        a.save(&store).unwrap();
        assert_eq!(a.result(), Verdict::Passed);
        fs::write(&file, b"two").unwrap();
        let b = Proof::bind(id.clone(), target.clone(), &file).unwrap();
        assert_ne!(a.sha256, b.sha256);
        b.save(&store).unwrap();
        fs::write(store.join("bad.json"), "broken").unwrap();
        let data = Release {
            proofs: read_proofs(&store).unwrap(),
            legacy: HashMap::from([(id.clone(), [110, 200])]),
            ..Default::default()
        };
        assert_eq!(data.proofs.len(), 2);
        let mut sel = Selection::default();
        sel.choose(&a);
        let picked = Samples::collect(&data, &sel);
        assert_eq!(picked.proof(&data, &id).unwrap().result(), Verdict::Passed);
        assert!(picked.proof(&data, &"2".repeat(40)).is_none());
        assert!(picked.sizes.is_empty());
        sel.choose(&b);
        assert_eq!(Samples::collect(&data, &sel).proof(&data, &id).unwrap().result(), Verdict::Pending);
        sel.target.config = "Debug".into();
        assert!(Samples::collect(&data, &sel).proof(&data, &id).is_none());
        sel.target = Target { board: "Rev2".into(), ..target };
        assert!(Samples::collect(&data, &sel).proof(&data, &id).is_none());
    }

    #[test]
    fn trend_uses_first_parent_and_unknown_is_not_zero() {
        let data = Release {
            head: "b".into(),
            base: "a".into(),
            first_parent: vec!["a".into(), "b".into()],
            legacy: HashMap::from([("a".into(), [1000, 500]), ("b".into(), [1200, 480]), ("branch".into(), [9999, 9999])]),
            ..Default::default()
        };
        let samples = Samples::collect(&data, &Selection::default());
        assert_eq!(samples.trend.len(), 2);
        assert_eq!(samples.delta("a", "b", 0), Some(200));
        assert_eq!(samples.delta("a", "b", 1), Some(-20));
        assert_eq!(samples.delta("none", "b", 1), None);
        let fw = Firmware { samples, ..Default::default() };
        let report = fw.report(&data);
        assert!(report.contains("+200 B") && report.contains("-20 B"));
        assert!(report.contains(&Verdict::Pending.label()));
    }

    #[test]
    fn release_controls_remain_visible_in_narrow_and_wide_windows() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut view = GitView::new(Default::default(), ctx.clone());
        view.root = Some(PathBuf::from("."));
        let commit = Commit {
            hash: "c".repeat(40),
            subject: "firmware candidate".into(),
            ..Default::default()
        };
        view.firmware = Firmware {
            generation: Some(0),
            selected: commit.hash.clone(),
            data: Some(Release {
                head: commit.hash.clone(),
                base: commit.hash.clone(),
                graph: vec![GraphRow::default()],
                path: vec![commit],
                ..Default::default()
            }),
            ..Default::default()
        };
        for (width, details) in [(480., false), (640., true), (840., false), (1240., false), (1600., false)] {
            view.firmware.details = details;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 820.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| view.firmware_ui(ui));
                },
            );
            let labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(tx) = &shape.shape else { return None };
                    let r = tx.visual_bounding_rect();
                    (r.intersects(shape.clip_rect) && r.center().x < width).then(|| tx.galley.text().to_owned())
                })
                .collect();
            assert!(labels.iter().any(|l| l.contains("HEAD")), "{width}: {labels:?}");
            if width >= 1010. || details {
                assert!(labels.contains(&t("绑定产物")), "{width}: {labels:?}");
            }
            if !details {
                assert!(labels.iter().any(|s| s.contains("firmware candidate")), "{width}: {labels:?}");
            }
        }
    }
}

//! Fixed endpoints and evidence derived from local objects only. A missing
//! common base in a shallow clone is never rendered as an invented edge.
use super::*;

fn resolve(root: &Path, id: &str) -> Result<Commit, String> {
    if !valid_id(id) {
        return Err(t("无效的提交 ID"));
    }
    let peeled = git::git(root, &["rev-parse", "--verify", &format!("{id}^{{commit}}")])?;
    let sha = peeled.trim();
    if !valid_id(sha) {
        return Err(t("无效的提交 ID"));
    }
    git::log(root, Some(sha), 1, "")?.pop().filter(|c| c.hash == sha).ok_or_else(|| t("无法定位提交"))
}

impl Release {
    pub(super) fn load_pair(root: &Path, store: &Path, a: Option<&str>, b: Option<&str>) -> Result<Self, String> {
        let current = git::git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?.trim().to_owned();
        let tip = resolve(root, b.unwrap_or(&current))?;
        let head = tip.hash.clone();
        let ancestry = git::log(root, Some(&head), PAGE, "")?;
        let baseline = if let Some(id) = a {
            resolve(root, id)?
        } else {
            ancestry
                .iter()
                .skip(1)
                .find(|c| c.refs.iter().any(|s| s.starts_with("tag: ")))
                .or_else(|| ancestry.get(1))
                .unwrap_or(&tip)
                .clone()
        };
        let base = baseline.hash.clone();
        let range = format!("{base}...{head}");
        let counts = git::git(root, &["rev-list", "--left-right", "--count", &range, "--"])?;
        let mut counts = counts.split_whitespace().map(|v| v.parse::<usize>());
        let mut count_one = || counts.next().and_then(Result::ok).ok_or_else(|| t("无法读取提交数量"));
        let (left, count) = (count_one()?, count_one()?);
        let shallow = git::git(root, &["rev-parse", "--is-shallow-repository"]).map_or(true, |s| s.trim() != "false");
        let bases = git::git(root, &["merge-base", "--all", &base, &head])
            .unwrap_or_default()
            .lines()
            .filter(|s| valid_id(s))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut path = git::log(root, Some(&range), PAGE, "")?;
        let truncated = left + count > path.len();
        // Keep each endpoint exactly once. When B is an ancestor of A, the
        // topological order is A ... B. Unrelated branches remain separate.
        for c in [tip, baseline] {
            if !path.iter().any(|r| r.hash == c.hash) {
                path.push(c)
            }
        }
        let tip_index = path.iter().position(|c| c.hash == head);
        let graph = git::graph_with_tip(&path, tip_index);
        let lanes = graph.iter().map(|r| r.width).max().unwrap_or(1);
        let changes = git::compare_commits(root, &base, &head)?.1;
        let files = changes.files.len();
        let map: HashMap<_, _> = ancestry.iter().map(|c| (&c.hash, c)).collect();
        let mut parent = Some(&head);
        let mut first_parent = vec![];
        while let Some(row) = parent.and_then(|h| map.get(h)) {
            first_parent.push(row.hash.clone());
            parent = row.parents.first();
        }
        first_parent.reverse();
        let choices = git::log(root, None, PAGE, "")?;
        Ok(Self {
            head,
            base,
            choices,
            path,
            graph,
            lanes,
            count,
            left,
            bases,
            files,
            first_parent,
            current,
            shallow,
            truncated,
            changes,
            proofs: read_proofs(store)?,
            legacy: crate::gitops::load_sizes(root).into_iter().map(|s| (s.hash, [s.rom, s.ram])).collect(),
        })
    }

    pub(super) fn relation(&self) -> String {
        let ancestor = if self.bases.is_empty() {
            t("暂未找到")
        } else {
            self.bases.iter().map(|s| brief(s)).collect::<Vec<_>>().join(", ")
        };
        format!(
            "{} {}   ·   {} A {} / B {}{}",
            t("共同祖先"),
            ancestor,
            t("独有提交"),
            self.left,
            self.count,
            if self.shallow {
                format!("  ·  {}", t("浅克隆，历史可能不完整"))
            } else {
                String::new()
            }
        )
    }
}

impl Firmware {
    pub(in crate::gitview) fn pair(&mut self, a: String, b: String) {
        self.baseline = Some(a);
        self.candidate = Some(b.clone());
        self.selected = b;
        self.generation = None;
        self.link = None;
        self.search.clear();
        self.lane_offset = 0;
        self.jump = true;
    }

    pub(super) fn picker(&mut self, view: &GitView, ui: &mut Ui, data: &Release, left: bool, compact: bool) {
        let id = if left { &data.base } else { &data.head };
        let tag = data.path.iter().find(|c| c.hash == *id).map(display_ref).unwrap_or_else(|| brief(id));
        let name = if !left && self.candidate.is_none() {
            "HEAD"
        } else if tag.chars().count() <= if compact { 9 } else { 18 } {
            tag
        } else {
            brief(id)
        };
        let title = format!("{}  {name}  ▾", if left { "A" } else { "B" });
        let mut picked = None;
        ui.menu_button(RichText::new(title).monospace().color(if left { WARN() } else { ACCENT() }), |ui| {
            ui.set_width((ui.ctx().screen_rect().width() - 44.).clamp(190., 362.));
            if ui.button(if left { t("自动选择最近的标签或上一条提交") } else { t("跟随 HEAD") }).clicked() {
                picked = Some(None);
                ui.close_menu();
            }
            if let Some(hash) = view.selected_hash().filter(|s| valid_id(s)) {
                if ui.button(format!("{}  {}", t("选中提交"), brief(hash))).clicked() {
                    picked = Some(Some(hash.to_owned()));
                    ui.close_menu();
                }
            }
            let changed = search_box(ui, &mut self.search, &t("搜索分支、标签、提交或粘贴完整 SHA"), ui.available_width());
            let q = self.search.trim().to_lowercase();
            if valid_id(&q) && ui.button(format!("{}  {}", t("使用提交"), brief(&q))).on_hover_text(&q).clicked() {
                picked = Some(Some(q.clone()));
                ui.close_menu();
            }
            let refs = view
                .branches
                .iter()
                .filter(|r| valid_id(&r.hash) && (q.is_empty() || r.name.to_lowercase().contains(&q) || r.hash.starts_with(&q)))
                .map(|r| (&r.hash, r.name.as_str()));
            let history = data
                .choices
                .iter()
                .filter(|c| q.is_empty() || c.hash.starts_with(&q) || c.subject.to_lowercase().contains(&q) || c.refs.iter().any(|s| s.to_lowercase().contains(&q)))
                .map(|c| (&c.hash, c.subject.as_str()));
            let rows = refs.chain(history).collect::<Vec<_>>();
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(("firmware-pick", left))
                .max_height((ui.ctx().screen_rect().height() - 214.).clamp(80., 294.));
            if changed {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            let rh = ui.spacing().interact_size.y.max(24.);
            scroll.show_rows(ui, rh, rows.len(), |ui, range| {
                for &(hash, label) in &rows[range] {
                    if ui
                        .add(egui::Button::new(format!("{}  {label}", brief(hash))).selected(hash == id).truncate().min_size(vec2(0., rh)))
                        .on_hover_text(format!("{label}\n{hash}"))
                        .clicked()
                    {
                        picked = Some(Some(hash.clone()));
                        ui.close_menu();
                    }
                }
            });
        })
        .response
        .on_hover_text(format!("{}\n{id}", if left { t("更换基线") } else { t("更换候选版本") }));
        if let Some(value) = picked {
            if left {
                self.baseline = value;
                self.candidate = Some(data.head.clone());
            } else {
                self.candidate = value;
                self.baseline = Some(data.base.clone());
            }
            self.selected.clear();
            self.generation = None;
            self.link = None;
            self.search.clear();
            self.lane_offset = 0;
            self.jump = true;
        }
    }
}

#[derive(Clone, Default, Serialize)]
pub(super) struct Link {
    pub hash: String,
    pub sides: [String; 2],
    pub references: Vec<String>,
}

impl Link {
    pub(super) fn inspect(root: &Path, hash: &str, a: &str, b: &str) -> Result<Self, String> {
        if ![hash, a, b].into_iter().all(valid_id) {
            return Err(t("无效的提交 ID"));
        }
        let references = git::git(root, &["for-each-ref", "--format=%(refname)", &format!("--contains={hash}"), "refs/heads", "refs/remotes", "refs/tags"])?
            .lines()
            .map(str::to_owned)
            .collect();
        let mut source = None;
        let mut classify = |tip: &str| {
            let Ok(raw) = git::git(root, &["rev-list", "--count", &format!("{tip}..{hash}"), "--"]) else {
                return t("无法判定");
            };
            if raw.trim() == "0" {
                return t("含原提交");
            }
            let patch = source.get_or_insert_with(|| matrix::patch_ids(root, hash, true).and_then(|ids| ids.into_iter().find(|p| p.1 == hash)));
            let Some((id, _)) = patch.as_ref() else { return t("无法判定") };
            let Some(patches) = matrix::patch_ids(root, tip, false) else { return t("无法判定") };
            if let Some((_, commit)) = patches.into_iter().find(|(p, _)| p == id) {
                format!("{} {commit}", t("等效补丁"))
            } else {
                t("范围内未发现")
            }
        };
        Ok(Self {
            hash: hash.to_owned(),
            sides: [classify(a), classify(b)],
            references,
        })
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Hash)]
pub(super) enum Filter {
    #[default]
    All,
    Pending,
    Failed,
    Offline,
    Device,
    Complete,
    None,
}
impl Filter {
    pub fn matches(self, proof: Option<&Proof>) -> bool {
        match self {
            Self::All => true,
            Self::None => proof.is_none(),
            Self::Pending => proof.map(Proof::verified).unwrap_or_default() == Verdict::Pending,
            Self::Failed => proof.is_some_and(|p| p.result() == Verdict::Failed),
            Self::Offline => proof.is_some_and(|p| p.checks[0].verdict == Verdict::Passed && p.checks[2].verdict == Verdict::Pending),
            Self::Device => proof.is_some_and(|p| p.checks[2].verdict == Verdict::Passed && p.device_valid()),
            Self::Complete => proof.is_some_and(|p| p.verified() == Verdict::Passed),
        }
    }
    fn label(self) -> String {
        match self {
            Self::All => t("全部"),
            Self::None => t("未绑定产物"),
            Self::Pending => t("待验证"),
            Self::Failed => t("未通过"),
            Self::Offline => t("仅回放通过"),
            Self::Device => t("实机通过"),
            Self::Complete => t("已通过"),
        }
    }
}

impl Firmware {
    pub(super) fn check_bar(&mut self, ui: &mut Ui, data: &Release) {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(7.);
            ui.menu_button(format!("{} · {} ▾", t("验证"), self.filter.label()), |ui| {
                for mode in [Filter::All, Filter::Pending, Filter::Failed, Filter::Offline, Filter::Device, Filter::Complete, Filter::None] {
                    if ui.selectable_value(&mut self.filter, mode, mode.label()).clicked() {
                        ui.close_menu();
                    }
                }
                ui.weak(t("弱化不匹配的提交，保留真实父子关系。"));
            });
            if self.filter != Filter::All {
                let hit: Vec<_> = data.path.iter().filter(|c| self.filter.matches(self.samples.proof(data, &c.hash))).collect();
                ui.weak(format!("{} / {}", hit.len(), data.path.len()));
                if !hit.is_empty() {
                    for (prev, arrow) in [(true, "↑"), (false, "↓")] {
                        if ui.small_button(arrow).clicked() {
                            let current = hit.iter().position(|c| c.hash == self.selected);
                            let next = if prev {
                                (current.unwrap_or(0) + hit.len() - 1) % hit.len()
                            } else {
                                current.map_or(0, |i| (i + 1) % hit.len())
                            };
                            self.selected.clone_from(&hit[next].hash);
                            self.jump = true;
                        }
                    }
                }
            }
            ui.add(egui::Label::new(RichText::new(data.relation()).size(11.5).color(if data.shallow || data.bases.is_empty() { WARN() } else { TEXT2() })).truncate())
                .on_hover_text(data.relation());
        });
    }

    pub(super) fn links_ui(&mut self, view: &mut GitView, ui: &mut Ui, data: &Release) {
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.task.is_none(), egui::Button::new(t("核对补丁"))).clicked() {
                if let Some(root) = view.root.clone() {
                    let (hash, a, b) = (self.selected.clone(), data.base.clone(), data.head.clone());
                    self.run(ui.ctx(), move || Link::inspect(&root, &hash, &a, &b).map(Reply::Linked));
                }
            }
            if ui.button(tr("分支修复矩阵")).clicked() {
                view.open_tool(Tool::Matrix, Some(self.selected.clone()));
            }
            if ui.button(t("提交详情")).clicked() {
                view.classic_detail(&self.selected);
            }
        });
        if let Some(link) = self.link.as_ref().filter(|l| l.hash == self.selected) {
            ui.label(format!("A   {}\nB   {}", link.sides[0], link.sides[1]));
            ui.collapsing(format!("{}  {}", t("包含原提交的分支及标签"), link.references.len()), |ui| {
                egui::ScrollArea::vertical().max_height(132.).show_rows(ui, 20., link.references.len(), |ui, range| {
                    for name in &link.references[range] {
                        ui.add(egui::Label::new(name).truncate()).on_hover_text(name);
                    }
                });
            });
        }
        ui.weak(t("等效补丁仅检查每端最近 128 个非合并提交。历史可达或补丁相同不能排除后续回退。"));
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct BuildRecord {
    pub at: i64,
    pub head: String,
    pub tracked_clean: Option<bool>,
    pub untracked: Option<bool>,
    pub reference: String,
    pub confirmed: bool,
    pub log: Option<Attachment>,
}
impl BuildRecord {
    pub fn observe(root: &Path) -> Self {
        let read_head = || git::git(root, &["rev-parse", "--verify", "HEAD^{commit}"]).unwrap_or_default().trim().to_owned();
        let head = read_head();
        let status = git::git(
            root,
            &["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v1", "-z", "--untracked-files=normal"],
        )
        .ok();
        let mut result = Self {
            at: now_secs(),
            head,
            ..Default::default()
        };
        if let Some(status) = status.filter(|_| valid_id(&result.head) && result.head == read_head()) {
            result.tracked_clean = Some(status.split_terminator('\0').all(|s| s.starts_with("?? ")));
            result.untracked = Some(status.split_terminator('\0').any(|s| s.starts_with("?? ")));
        }
        result
    }
    pub fn note(&self, commit: &str) -> String {
        if self.head != commit || self.tracked_clean.is_none() {
            return t("绑定时未处于此提交或无法核对工作区");
        }
        if self.tracked_clean != Some(true) {
            return t("绑定时有未提交改动");
        }
        if self.untracked == Some(true) {
            return t("绑定时存在未跟踪文件");
        }
        t("绑定时工作区无可见改动")
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct DeviceRecord {
    pub identity: String,
    pub version: String,
    pub case_id: String,
    pub confirmed: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Attachment {
    pub name: String,
    pub digest: String,
    pub bytes: u64,
}
impl Attachment {
    pub fn capture(path: &Path) -> Result<Self, String> {
        const MAX: u64 = 128 * 1024 * 1024;
        let file = fs::File::open(path).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || !(1..=MAX).contains(&meta.len()) {
            return Err(t("日志必须是 1 B 至 128 MiB 的普通文件"));
        }
        let mut hash = Sha256::new();
        let mut limited = file.take(MAX + 1);
        let mut chunk = [0u8; 16384];
        let mut bytes = 0;
        loop {
            let n = limited.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&chunk[..n]);
            bytes += n as u64;
        }
        if bytes != meta.len() {
            return Err(t("产物在读取时发生变化，请重试"));
        }
        Ok(Self {
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            bytes,
            digest: format!("{:x}", hash.finalize()),
        })
    }
    pub fn valid(&self) -> bool {
        self.bytes > 0 && !self.name.is_empty() && self.digest.len() == 64 && valid_id(&self.digest)
    }
    pub fn describe(&self) -> String {
        format!("{}  {} B  SHA-256 {}", self.name, self.bytes, self.digest)
    }
}

impl Proof {
    pub(super) fn device_valid(&self) -> bool {
        self.device.confirmed && [&self.device.identity, &self.device.version, &self.device.case_id].iter().all(|s| !s.trim().is_empty()) && self.checks[2].log.as_ref().is_some_and(Attachment::valid)
    }
    pub(super) fn build_valid(&self) -> bool {
        self.build.confirmed && !self.target.toolchain.trim().is_empty() && !self.build.reference.trim().is_empty() && self.build.log.as_ref().is_some_and(Attachment::valid)
    }
    pub(super) fn verified(&self) -> Verdict {
        let manual = self.result();
        if manual == Verdict::Passed && (!self.device_valid() || !self.build_valid() || self.checks.iter().any(|c| !c.log.as_ref().is_some_and(Attachment::valid))) {
            Verdict::Pending
        } else {
            manual
        }
    }
}

pub(super) fn attach_ui(ui: &mut Ui, log: &Option<Attachment>) -> bool {
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(t("绑定日志摘要")).clicked() {
            clicked = true;
        }
        if let Some(log) = log {
            ui.add(egui::Label::new(format!("{} · {}", brief(&log.digest), log.name)).truncate()).on_hover_text(log.describe());
        }
    });
    clicked
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Round {
    at: i64,
    kind: usize,
    check: Check,
    device: Option<DeviceRecord>,
    build: BuildRecord,
}

impl Proof {
    pub(super) fn record_changes(&mut self, previous: &Proof) {
        for (i, c) in self.checks.iter().enumerate() {
            if c == &previous.checks[i] && (i != 2 || self.device == previous.device) {
                continue;
            }
            if previous.checks[i].verdict != Verdict::Pending && !self.rounds.iter().any(|old| old.kind == i) {
                self.rounds.push(Round {
                    at: previous.recorded_at,
                    kind: i,
                    check: previous.checks[i].clone(),
                    device: (i == 2).then(|| previous.device.clone()),
                    build: previous.build.clone(),
                });
            }
            self.rounds.push(Round {
                at: self.recorded_at,
                kind: i,
                check: c.clone(),
                device: (i == 2).then(|| self.device.clone()),
                build: self.build.clone(),
            });
        }
    }
    pub(super) fn gaps(&self) -> Vec<String> {
        let mut notes = vec![];
        if !self.build_valid() {
            notes.push(t("构建记录不完整"))
        }
        if !self.device_valid() {
            notes.push(t("板卡身份、固件版本、用例或实机日志待核对"))
        }
        for (label, c) in CHECKS.into_iter().zip(&self.checks) {
            if c.verdict != Verdict::Passed {
                notes.push(format!("{} · {}", t(label), c.verdict.label()))
            } else if !c.log.as_ref().is_some_and(Attachment::valid) {
                notes.push(format!("{} · {}", t(label), t("缺少日志摘要")))
            }
        }
        notes
    }
    pub(super) fn describe(&self, out: &mut String) {
        use std::fmt::Write as _;
        let _ = writeln!(out, "{} · {}  / {}  / {}", t("构建记录"), self.target.board, self.target.config, self.target.toolchain);
        let _ = writeln!(
            out,
            "{}   SHA-256 {}\n{} · {} · {}  HEAD {}",
            self.artifact,
            self.sha256,
            self.build.reference,
            stamp(self.build.at),
            self.build.note(&self.commit),
            self.build.head
        );
        if let Some(log) = &self.build.log {
            let _ = writeln!(out, "{}", log.describe());
        }
        let _ = writeln!(
            out,
            "{} · {}   {} · {}   {} · {}",
            t("板卡身份或序列号"),
            self.device.identity,
            t("设备实测固件版本"),
            self.device.version,
            t("测试用例编号"),
            self.device.case_id
        );
        let _ = writeln!(out, "{} · {}   {}", t("发布验证"), self.verified().label(), stamp(self.recorded_at));
        for (c, label) in self.checks.iter().zip(CHECKS) {
            let _ = writeln!(out, "  {} · {}   {}", t(label), c.verdict.label(), c.note);
            if let Some(log) = &c.log {
                let _ = writeln!(out, "  {}", log.describe());
            }
        }
        for gap in self.gaps() {
            let _ = writeln!(out, "  ! {gap}");
        }
        if !self.rounds.is_empty() {
            let _ = writeln!(out, "{}", t("复测历史"));
        }
        for row in &self.rounds {
            let _ = writeln!(out, "  {}", row.describe());
        }
    }
}

impl Round {
    pub(super) fn describe(&self) -> String {
        let label = CHECKS.get(self.kind).copied().unwrap_or("—");
        let device = self.device.as_ref().map(|d| format!("{} / {} / {}", d.identity, d.version, d.case_id)).unwrap_or_default();
        let trace = self.check.log.as_ref().map(Attachment::describe).unwrap_or_default();
        format!(
            "{} · {} · {}   {}   {}   {}   {}",
            stamp(self.at),
            t(label),
            self.check.verdict.label(),
            self.build.reference,
            device,
            self.check.note,
            trace
        )
    }
}

impl Firmware {
    pub(super) fn json_report(&self, data: &Release) -> serde_json::Value {
        use serde_json::json;
        let rows: Vec<_> = data
            .path
            .iter()
            .map(|c| {
                let p = self.samples.proof(data, &c.hash);
                json!({"hash":c.hash,"parents":c.parents,"subject":c.subject,"author":c.author,"time":c.time,
                "rom_ram_bytes":self.samples.sizes.get(&c.hash),"manual_evidence":p,"verification":p.map(Proof::verified).unwrap_or_default(),
                "open_items":p.map(Proof::gaps).unwrap_or_else(||vec![t("未绑定产物")])})
            })
            .collect();
        let files: Vec<_> = data
            .changes
            .files
            .iter()
            .map(|f| json!({"path":f.path,"previous":f.old_path,"status":f.status,"added":f.adds,"removed":f.dels}))
            .collect();
        json!({"format":"qccom.fae.release.v1","generated_at":now_secs(),"baseline":data.base,"candidate":data.head,
            "merge_bases":data.bases,"exclusive_commits":{"A":data.left,"B":data.count},"shallow_or_unknown":data.shallow,
            "history_truncated":data.truncated,"target":self.selection.target,"checks":["serial_replay","mqtt_reconnect","physical_device"],
            "net_files":files,"commits":rows,"selected":self.selected,"historical_evidence":self.link.as_ref().filter(|l|l.hash==self.selected),
            "rom_delta_bytes":self.samples.delta(&data.base,&data.head,0),"ram_delta_bytes":self.samples.delta(&data.base,&data.head,1),
            "notice":t("人工记录，摘要仅识别文件。绑定时工作区不代表构建现场，回放不能替代实机，历史包含不能证明修复仍然生效。")})
    }

    pub(super) fn export(&mut self, ctx: &egui::Context, root: PathBuf, data: &Release, file: PathBuf) {
        let mut fw = Self {
            selection: self.selection.clone(),
            samples: self.samples.clone(),
            selected: self.selected.clone(),
            link: self.link.clone(),
            ..Default::default()
        };
        let snapshot = data.clone();
        self.run(ctx, move || {
            if !fw.link.as_ref().is_some_and(|l| l.hash == fw.selected) {
                fw.link = Link::inspect(&root, &fw.selected, &snapshot.base, &snapshot.head).ok();
            }
            let bytes = if file.extension().is_some_and(|s| s.eq_ignore_ascii_case("json")) {
                serde_json::to_vec_pretty(&fw.json_report(&snapshot)).map_err(|e| e.to_string())?
            } else {
                fw.report(&snapshot).into_bytes()
            };
            crate::history::save_file(&file, &bytes)?;
            Ok(Reply::Exported)
        });
    }
}

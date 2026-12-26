//! A lightweight index for the classic view and panorama. Never infer a
//! device result from the most recent file when two builds share a revision.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(in crate::gitview) enum HistoryFilter {
    #[default]
    All,
    Pending,
    Failed,
    Complete,
    Multiple,
    Missing,
}

impl HistoryFilter {
    pub(in crate::gitview) fn active(self) -> bool {
        self != Self::All
    }
    fn caption(self) -> String {
        match self {
            Self::All => t("全部"),
            Self::Pending => t("待验证"),
            Self::Failed => t("未通过"),
            Self::Complete => t("已通过"),
            Self::Multiple => t("多个构建"),
            Self::Missing => t("未绑定产物"),
        }
    }
    fn color(self) -> Color32 {
        match self {
            Self::Multiple => VIOLET(),
            Self::Pending => WARN(),
            Self::Failed => ERR(),
            Self::Complete => OK(),
            _ => TEXT3(),
        }
    }
    pub(in crate::gitview) fn controls(&mut self, ui: &mut Ui) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(t("发布验证"));
            for val in [Self::All, Self::Complete, Self::Failed, Self::Pending, Self::Multiple, Self::Missing] {
                ui.selectable_value(self, val, RichText::new(val.caption()).color(val.color()));
            }
        });
        if self.active() {
            ui.weak(t("弱化不匹配的提交，保留真实父子关系。"));
        }
    }
}

#[derive(Default)]
pub(in crate::gitview) struct Catalog {
    rows: HashMap<String, (HistoryFilter, String)>,
}

impl Catalog {
    pub(in crate::gitview) fn read(root: &Path) -> Self {
        let store = store_path(root);
        let mut index = Self::default();
        for p in read_proofs(&store).unwrap_or_default() {
            index.insert(&p);
        }
        index
    }
    fn insert(&mut self, proof: &Proof) {
        let value = match proof.verified() {
            Verdict::Passed => HistoryFilter::Complete,
            Verdict::Failed => HistoryFilter::Failed,
            Verdict::Pending => HistoryFilter::Pending,
        };
        self.rows.entry(proof.commit.clone()).and_modify(|v| *v = (HistoryFilter::Multiple, String::new())).or_insert_with(|| {
            (
                value,
                format!("{} / {} / {} · {}", proof.target.board, proof.target.config, proof.target.toolchain, brief(&proof.sha256)),
            )
        });
    }
    fn get(&self, hash: &str) -> HistoryFilter {
        self.rows.get(hash).map_or(HistoryFilter::Missing, |r| r.0)
    }
    fn describe(&self, hash: &str) -> String {
        match self.rows.get(hash) {
            Some((HistoryFilter::Multiple, _)) => t("多个构建，请在固件发布中选择目标和产物。"),
            Some((value, caption)) => format!("{} · {}", value.caption(), caption),
            None => t("未绑定产物"),
        }
    }
}

impl GitView {
    pub(in crate::gitview) fn evidence_matches(&self, hash: &str) -> bool {
        !self.atlas.evidence_filter.active() || self.ops.evidence.get(hash) == self.atlas.evidence_filter
    }
    pub(in crate::gitview) fn evidence_icon(&self, p: &egui::Painter, point: egui::Pos2, hash: &str) {
        let status = self.ops.evidence.get(hash);
        if status == HistoryFilter::Missing {
            return;
        }
        let color = status.color();
        p.circle(point, 4.8, BG0(), st(1.2, color));
        match status {
            HistoryFilter::Complete => {
                p.add(egui::Shape::line(vec![point + vec2(-2., 0.), point + vec2(-0.4, 1.8), point + vec2(2., -1.6)], st(1.3, color)));
            }
            HistoryFilter::Failed => {
                for dx in [-1., 1.] {
                    let d = vec2(1.8 * dx, 1.8);
                    p.line_segment([point - d, point + d], st(1.3, color));
                }
            }
            HistoryFilter::Multiple => {
                p.circle_filled(point, 2., color);
            }
            _ => {}
        }
    }
    pub(in crate::gitview) fn evidence_hover(&self, ui: &mut Ui, hash: &str) {
        let status = self.ops.evidence.get(hash);
        if status != HistoryFilter::Missing || self.atlas.evidence_filter.active() {
            ui.colored_label(status.color(), self.ops.evidence.describe(hash));
        }
    }
    pub(in crate::gitview) fn release_commit(&mut self, hash: &str) {
        self.change_layout(atlas::Layout::Firmware);
        // Opening from a specific row should also work when the revision is
        // outside the previous release range or the current history filter.
        self.firmware.candidate = Some(hash.to_owned());
        if self.firmware.baseline.as_deref() == Some(hash) {
            self.firmware.baseline = None;
        }
        self.firmware.selected = hash.to_owned();
        self.firmware.observed = Some(hash.to_owned());
        self.firmware.generation = None;
        self.firmware.link = None;
        self.firmware.jump = true;
        self.firmware.details = true;
    }
    pub(in crate::gitview) fn evidence_button(&mut self, ui: &mut Ui, hash: &str) {
        let status = self.ops.evidence.get(hash);
        let caption = if status == HistoryFilter::Missing { t("发布验证") } else { status.caption() };
        if ui.small_button(RichText::new(caption).color(status.color())).on_hover_text(self.ops.evidence.describe(hash)).clicked() {
            self.release_commit(hash);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_does_not_borrow_another_devices_result() {
        let mut index = Catalog::default();
        let mut one = Proof {
            commit: "a".repeat(40),
            target: Target {
                board: "Rev-A".into(),
                config: "Debug".into(),
                toolchain: "GCC".into(),
            },
            sha256: "b".repeat(64),
            ..Default::default()
        };
        one.checks[0].verdict = Verdict::Failed;
        one.checks[0].note = "Test failed".into();
        assert_eq!(index.get(&one.commit), HistoryFilter::Missing);
        index.insert(&one);
        assert_eq!(index.get(&one.commit), HistoryFilter::Failed);
        assert!(index.describe(&one.commit).contains("Rev-A"));
        one.target.board = "Rev-B".into();
        index.insert(&one);
        assert_eq!(index.get(&one.commit), HistoryFilter::Multiple);
        assert!(!index.describe(&one.commit).contains("Rev-A"));
        let mut view = GitView::new(Default::default(), egui::Context::default());
        view.ops.evidence = index;
        view.atlas.evidence_filter = HistoryFilter::Multiple;
        assert!(view.evidence_matches(&one.commit));
        assert!(!view.evidence_matches("missing"));
        view.release_commit(&one.commit);
        assert_eq!(view.firmware.candidate.as_deref(), Some(one.commit.as_str()));
        assert!(view.firmware.details && view.confirm.is_none());
    }
}

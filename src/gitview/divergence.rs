//! Compare local snapshots of the current and selected branch. Never switch
//! branches or fetch from a remote. Counts cover the full graph, while the
//! existing history search and paging apply to the rows underneath.
use super::*;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub(super) enum Direction {
    #[default]
    All,
    Current,
    Selected,
}

pub(super) struct Divergence {
    current: String,
    selected: String,
    left: usize,
    right: usize,
}

impl Divergence {
    fn read(root: &Path, reference: &str) -> Option<Self> {
        let tips = git::git(root, &["rev-parse", "HEAD^{commit}", &format!("{reference}^{{commit}}"), "--"]).ok()?;
        let mut tips = tips.lines();
        let current = tips.next()?.to_owned();
        let selected = tips.next()?.to_owned();
        if [&current, &selected].iter().any(|id| !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit())) {
            return None;
        }
        let counts = git::git(root, &["rev-list", "--left-right", "--count", &format!("{current}...{selected}"), "--"]).ok()?;
        let mut counts = counts.split_whitespace();
        Some(Self {
            current,
            selected,
            left: counts.next()?.parse().ok()?,
            right: counts.next()?.parse().ok()?,
        })
    }

    fn range(&self, mode: Direction) -> String {
        match mode {
            Direction::All => self.selected.clone(),
            Direction::Current => format!("{}..{}", self.selected, self.current),
            Direction::Selected => format!("{}..{}", self.current, self.selected),
        }
    }
}

pub(super) fn read_log(root: &Path, g: u64, branch: Option<&Branch>, mode: Direction, limit: usize, query: &str) -> Msg {
    let reference = branch.map(|b| b.refname.as_str());
    let delta = branch.filter(|b| !b.head && b.kind != RefKind::Tag).and_then(|b| Divergence::read(root, &b.refname));
    let range = delta.as_ref().map(|delta| delta.range(mode));
    let log = git::log(root, range.as_deref().or(reference), limit.saturating_add(1), query);
    Msg::Log(g, log.map(|rows| atlas::Prepared::page(rows, limit)), delta)
}

impl GitView {
    pub(super) fn branch_comparison(&mut self, ui: &mut Ui, branch: &Branch) {
        let Some(delta) = self.divergence.as_ref() else { return };
        let mut mode = self.direction;
        let mut compare = false;
        let current = self.head_name();
        let current = if current.is_empty() { "HEAD" } else { current.as_str() };
        ui.add_space(2.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding = vec2(7., 4.);
            for (direction, text, color, hint) in [
                (Direction::All, t("全部"), TEXT2(), t("只看此分支的提交")),
                (Direction::Current, format!("{}  {}", t("仅当前"), delta.left), ACCENT(), format!("{current}  −  {}", branch.name)),
                (Direction::Selected, format!("{}  {}", t("仅所选"), delta.right), VIOLET(), format!("{}  −  {current}", branch.name)),
            ] {
                let active = direction == mode;
                let btn = egui::Button::new(RichText::new(text).size(12.).color(if active { TEXT() } else { color }))
                    .fill(if active { color.gamma_multiply(0.18) } else { BG2() })
                    .stroke(st(1., if active { color.gamma_multiply(0.55) } else { LINE() }))
                    .corner_radius(5.);
                if ui.add(btn).on_hover_text(hint).clicked() {
                    mode = direction;
                }
            }
            let tip = format!("{current}  →  {}\n{}  →  {}", branch.name, &delta.current[..8], &delta.selected[..8]);
            let button = egui::Button::new(RichText::new(t("文件差异")).size(12.).color(ACCENT())).frame(false);
            compare = ui.add_enabled(!self.loading_log, button).on_hover_text(tip).clicked();
        });
        if compare {
            self.start_comparison(delta.current.clone(), delta.selected.clone());
        } else if mode != self.direction {
            self.direction = mode;
            self.history_click = None;
            self.show_narrow_commit = false;
            self.sel = Sel::None;
            self.blame_target = None;
            self.info = None;
            self.file_sel = None;
            self.diff = None;
            self.clear_history();
            self.history_refs.head = None;
            self.reset_log();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_both_directions_without_touching_branch_index_or_dirty_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| git::git(root, args).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "lab@example.test"]);
        let path = root.join("board.ini");
        let add = |name| {
            std::fs::write(&path, name).unwrap();
            git(&["add", "board.ini"]);
            git(&["commit", "-qm", name]);
        };
        add("base");
        git(&["checkout", "-qb", "customer/v1"]);
        add("customer");
        git(&["checkout", "-q", "main"]);
        add("fix");
        add("test");
        std::fs::write(&path, "staged").unwrap();
        git(&["add", "board.ini"]);
        std::fs::write(&path, "draft").unwrap();
        let branch = git::branches(root).unwrap().into_iter().find(|b| b.name == "customer/v1").unwrap();
        let read = |mode, filter: &str| {
            let Msg::Log(_, Ok(commits), Some(delta)) = read_log(root, 0, Some(&branch), mode, 100, filter) else {
                panic!("missing branch delta")
            };
            assert_eq!((delta.left, delta.right), (2, 1));
            commits.commits.into_iter().map(|c| c.subject).collect::<Vec<_>>()
        };
        assert_eq!(read(Direction::Selected, ""), ["customer"]);
        assert_eq!(read(Direction::Current, ""), ["test", "fix"]);
        assert_eq!(read(Direction::Current, "fix"), ["fix"]);
        assert_eq!(read(Direction::All, ""), ["customer", "base"]);
        assert_eq!(git(&["symbolic-ref", "--short", "HEAD"]).trim(), "main");
        assert_eq!(git(&["show", ":board.ini"]), "staged");
        assert_eq!(std::fs::read_to_string(path).unwrap(), "draft");
    }
}

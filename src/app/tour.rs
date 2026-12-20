//! A searchable, offline tour. Drawings, topic selection and step changes
//! never use the live session. Only the explicit Open action navigates.
mod demo;
mod landscape;
mod manual;
mod movie;
mod steps;

use super::*;
use toolbox::Tool;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Topic {
    Serial,
    Recording,
    Syntax,
    Identity,
    Wave,
    Snapshot,
    Mqtt,
    Ble,
    Network,
    Ssh,
    Code,
    Git,
    GitArchive,
    GitMatrix,
    GitTrace,
    GitBits,
    GitSplit,
    GitStash,
    GitTrees,
    GitRecover,
    Compare,
    Circuit,
    Layout,
    Look,
    Tools,
}

use Topic::*;
const TOPICS: [Topic; 25] = [
    Serial,
    Recording,
    Identity,
    Snapshot,
    Wave,
    Mqtt,
    Ble,
    Network,
    Ssh,
    Code,
    Syntax,
    Git,
    GitArchive,
    GitMatrix,
    GitTrace,
    GitBits,
    GitSplit,
    GitStash,
    GitTrees,
    GitRecover,
    Compare,
    Circuit,
    Layout,
    Look,
    Tools,
];

impl Topic {
    fn title(self) -> &'static str {
        match self {
            Serial => t("串口调试"),
            Recording => t("串口自动录制"),
            Syntax => t("代码配色"),
            Identity => t("设备身份色"),
            Wave => t("波形图"),
            Snapshot => t("终端快照对比"),
            Mqtt => "MQTT",
            Ble => "BLE",
            Network => "TCP",
            Ssh => "SSH / SFTP",
            Code => t("代码编辑器"),
            Git => "Git",
            GitArchive => t("浏览此版本"),
            GitMatrix => t("分支修复矩阵"),
            GitTrace => t("追踪函数或选区演变"),
            GitBits => t("寄存器位差异"),
            GitSplit => t("拆分提交"),
            GitStash => t("浏览储藏"),
            GitTrees => t("并行工作树"),
            GitRecover => t("找回提交"),
            Compare => t("文件比较"),
            Circuit => t("电路仿真"),
            Layout => t("布局"),
            Look => t("外观"),
            Tools => t("工具箱"),
        }
    }
    fn icon(self) -> Icon {
        match self {
            Serial => Icon::Pulse,
            Recording => Icon::Record,
            Syntax => Icon::Palette,
            Identity => Icon::Palette,
            Wave => Icon::Chart,
            Snapshot => Icon::Terminal,
            Mqtt => Icon::Relations,
            Ble => Icon::Plug,
            Network => Icon::Swap,
            Ssh => Icon::Terminal,
            Code => Icon::Code,
            Git => Icon::Branch,
            GitArchive => Icon::Files,
            GitMatrix => Icon::Relations,
            GitTrace => Icon::History,
            GitBits => Icon::Pulse,
            GitSplit => Icon::Commit,
            GitStash => Icon::Bookmark,
            GitTrees => Icon::Split,
            GitRecover => Icon::History,
            Compare => Icon::Compare,
            Circuit => Icon::Chart,
            Layout => Icon::Split,
            Look => Icon::Palette,
            Tools => Icon::Toolbox,
        }
    }
    fn git_tool(self) -> Option<crate::gitview::GuideTool> {
        use crate::gitview::GuideTool;
        Some(match self {
            GitArchive => GuideTool::Archive,
            GitMatrix => GuideTool::Matrix,
            GitTrace => GuideTool::Evolution,
            GitBits => GuideTool::Registers,
            GitSplit => GuideTool::Split,
            GitStash => GuideTool::Stash,
            GitTrees => GuideTool::Worktrees,
            GitRecover => GuideTool::Recovery,
            _ => return None,
        })
    }

    fn tool(self) -> Option<Tool> {
        match self {
            Mqtt => Some(Tool::Mqtt),
            Ble => Some(Tool::Ble),
            Ssh => Some(Tool::Ssh),
            Network => Some(Tool::Tcp),
            Circuit => Some(Tool::Circuit),
            _ => None,
        }
    }
    fn matches(self, query: &str) -> bool {
        let aliases = match self {
            Serial => "uart serial com at 115200",
            Recording => "auto capture log record 保存路径 自动保存",
            Syntax => "变量 函数 函数定义 函数调用 方法 参数 成员字段 语法高亮 color syntax variable function method field parameter",
            Identity => "color colour device",
            Snapshot => "terminal diff a/b snapshot ctrl+`",
            Wave => "plot csv waveform",
            Code => "f1 sdk json rust c++",
            Git => "blame diff commit",
            GitArchive => "git archive snapshot history grep 历史 快照 搜索 旧版 查代码 只读",
            GitMatrix => "git patch patch-id cherry-pick backport matrix 客户分支 移植 等效 补丁",
            GitTrace => "git log -l evolution line history 函数历史 演变 行历史 追溯 选区",
            GitBits => "git bit register xor svd gpio 寄存器 位域 掩码 宏定义 数值差异",
            GitSplit => "git split stage hunk index patch 分块 部分提交 暂存 代码 测试",
            GitStash => "git stash restore pop 储藏 暂存恢复 单文件 找回",
            GitTrees => "git worktree linked checkout 并行 双开 多窗口 分支 目录",
            GitRecover => "git reflog recover reset restore 丢失 找回 已删除分支 误删 恢复",
            Compare => "diff merge",
            Layout => "layout",
            Look => "theme ui",
            _ => "",
        };
        let text = format!(
            "{} {} {} {} {}",
            self.title(),
            aliases,
            crate::i18n::py_initials(self.title()),
            steps::steps(self).join(" "),
            steps::tips(self).join(" ")
        )
        .to_lowercase();
        query.split_whitespace().all(|q| text.contains(q))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shelf {
    Demos,
    Manual,
    Tools,
}

impl Shelf {
    fn icon(self) -> Icon {
        match self {
            Self::Demos => Icon::Play,
            Self::Manual => Icon::Outline,
            Self::Tools => Icon::Toolbox,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Demos => wording("动图演示", "Demos"),
            Self::Manual => wording("使用手册", "Manual"),
            Self::Tools => t("工具箱"),
        }
    }
}

fn chinese() -> bool {
    matches!(i18n::current(), 0 | 2)
}

fn wording(zh: &'static str, en: &'static str) -> &'static str {
    if chinese() {
        zh
    } else {
        en
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PageRef {
    Demo(Topic),
    Tool(Tool),
    Chapter(usize),
}

impl PageRef {
    fn shelf(self) -> Shelf {
        match self {
            Self::Demo(_) => Shelf::Demos,
            Self::Tool(_) => Shelf::Tools,
            Self::Chapter(_) => Shelf::Manual,
        }
    }

    fn title(self, manual: &manual::Manual) -> &str {
        match self {
            Self::Demo(topic) => topic.title(),
            Self::Tool(tool) => toolbox::tool_text(tool).0,
            Self::Chapter(i) => manual.title(i),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Demo(topic) => topic.icon(),
            Self::Tool(tool) => Pane::Tool(tool).icon(),
            Self::Chapter(_) => Icon::Lines,
        }
    }

    fn count(self) -> usize {
        if matches!(self, Self::Demo(_)) {
            3
        } else {
            1
        }
    }
}

const RECIPES: &str = concat!(include_str!("../../assets/tour/communication.tsv"), include_str!("../../assets/tour/engineering.tsv"));

fn recipe(tool: Tool) -> Option<[&'static str; 4]> {
    let key = format!("{tool:?}");
    let row = RECIPES.lines().find(|s| s.split_once('\t').is_some_and(|(name, _)| name == key))?;
    let mut columns = row.split('\t').skip(if chinese() { 1 } else { 5 });
    Some([columns.next()?, columns.next()?, columns.next()?, columns.next()?])
}

fn pages(manual: &manual::Manual, shelf: Shelf, query: &str) -> Vec<PageRef> {
    let q = query.trim().to_lowercase();
    let mut result = Vec::new();
    let searching = !q.is_empty();
    let tools = if searching { toolbox::matching_tools(&q) } else { Vec::new() };
    if searching || shelf == Shelf::Demos {
        for topic in TOPICS {
            if !searching || topic.matches(&q) || topic.tool().is_some_and(|t| tools.contains(&t)) {
                result.push(PageRef::Demo(topic));
            }
        }
    }
    if searching || shelf == Shelf::Tools {
        for (group, items) in toolbox::groups() {
            for &tool in items {
                if searching && !tools.contains(&tool) {
                    let (name, desc) = toolbox::tool_text(tool);
                    let detail = recipe(tool).unwrap_or_default().join(" ");
                    let key = format!("{group} {tool:?} {name} {desc} {detail}").to_lowercase();
                    if !q.split_whitespace().all(|term| key.contains(term)) {
                        continue;
                    }
                }
                result.push(PageRef::Tool(tool));
            }
        }
    }
    if searching || shelf == Shelf::Manual {
        for i in 0..manual.len() {
            if !searching || manual.matches(i, &q) {
                result.push(PageRef::Chapter(i));
            }
        }
    }
    if searching {
        result.sort_by_key(|p| {
            let name = p.title(manual).to_lowercase();
            if name == q || matches!(p, PageRef::Tool(tool) if toolbox::tool_mark(*tool).eq_ignore_ascii_case(&q)) {
                0
            } else if name.contains(&q) {
                1
            } else {
                2
            }
        });
    }
    result
}

struct Location {
    shelf: Shelf,
    query: String,
    current: usize,
    step: usize,
}

pub(super) struct Guide {
    first: bool,
    player: movie::Player,
    manual: manual::Manual,
    shelf: Shelf,
    history: VecDeque<Location>,
    query: String,
    results: Vec<PageRef>,
    current: usize,
    step: usize,
    reveal: bool,
    reveal_step: bool,
    reset_scroll: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Stay,
    Dismiss,
    Open(PageRef),
}

impl Guide {
    pub(super) fn new(first: bool) -> Self {
        let manual = manual::Manual::new();
        let shelf = Shelf::Demos;
        let results = pages(&manual, shelf, "");
        Self {
            first,
            player: movie::Player::default(),
            manual,
            shelf,
            history: VecDeque::new(),
            query: String::new(),
            results,
            current: 0,
            step: 0,
            reveal: false,
            reveal_step: false,
            reset_scroll: true,
        }
    }

    fn select(&mut self, index: usize) {
        self.player = Default::default();
        self.current = index.min(self.results.len().saturating_sub(1));
        self.step = 0;
        self.reveal = true;
        self.reveal_step = false;
        self.reset_scroll = true;
    }

    fn search(&mut self) {
        self.results = pages(&self.manual, self.shelf, &self.query);
        self.select(0);
    }

    fn jump(&mut self, shelf: Shelf, target: Option<PageRef>) {
        if self.history.len() == 24 {
            self.history.pop_front();
        }
        self.history.push_back(Location {
            shelf: self.shelf,
            query: std::mem::take(&mut self.query),
            current: self.current,
            step: self.step,
        });
        self.shelf = shelf;
        self.search();
        if let Some(index) = target.and_then(|p| self.results.iter().position(|&r| r == p)) {
            self.select(index);
        }
    }

    fn back(&mut self) {
        if let Some(loc) = self.history.pop_back() {
            self.shelf = loc.shelf;
            self.query = loc.query;
            self.search();
            self.select(loc.current);
            self.step = loc.step;
        }
    }

    fn related(&self, page: PageRef) -> Option<PageRef> {
        match page {
            PageRef::Demo(topic) => {
                let (zh, en) = match topic {
                    Serial => ("串口连接", "Serial connection"),
                    Recording => ("串口录制与自动保存", "Serial recording and automatic saving"),
                    Identity => ("设备身份色", "Device colors"),
                    Wave => ("看日志", "Reading the log"),
                    Snapshot => ("对比终端快照", "Compare terminal snapshots"),
                    Mqtt => ("MQTT 配置与发布模板", "MQTT connections and publish presets"),
                    Ble => ("低功耗蓝牙（BLE）", "Bluetooth LE"),
                    Network => ("TCP、UDP、MQTT 和 WebSocket", "TCP, UDP, MQTT and WebSocket"),
                    Ssh => ("SSH 和 Telnet", "SSH and Telnet"),
                    Code => ("代码浏览器", "Code viewer"),
                    Syntax => ("代码配色和语法高亮", "Code colors and highlighting"),
                    Git => ("Git 查看器", "Git viewer"),
                    GitArchive => ("浏览此版本", "Browse this revision"),
                    GitMatrix => ("分支修复矩阵", "Branch fix matrix"),
                    GitTrace => ("追踪函数或选区演变", "Track function or selection history"),
                    GitBits => ("寄存器位差异", "Register bit changes"),
                    GitSplit => ("拆分提交", "Split changes"),
                    GitStash => ("浏览储藏", "Browse stashes"),
                    GitTrees => ("并行工作树", "Parallel worktrees"),
                    GitRecover => ("找回提交", "Recover a commit"),
                    Compare => ("比较与合并", "Compare and merge"),
                    Circuit => ("电路和接线", "Circuits and wiring"),
                    Layout => ("副页面", "Side page"),
                    Look => ("主题", "Theme"),
                    Tools => ("工具箱", "Toolbox"),
                };
                (0..self.manual.len()).find(|&i| [zh, en].contains(&self.manual.title(i))).map(PageRef::Chapter)
            }
            PageRef::Chapter(_) => TOPICS.into_iter().map(PageRef::Demo).find(|&demo| self.related(demo) == Some(page)),
            PageRef::Tool(t) => TOPICS.into_iter().find(|topic| topic.tool() == Some(t)).map(PageRef::Demo),
        }
    }

    fn advance(&mut self, forward: bool) -> Action {
        let Some(&page) = self.results.get(self.current) else { return Action::Stay };
        self.player = Default::default();
        self.reveal_step = true;
        if forward {
            if self.step + 1 < page.count() {
                self.step += 1;
            } else if self.last() {
                return Action::Dismiss;
            } else {
                self.select(self.current + 1);
            }
        } else if self.step > 0 {
            self.step -= 1;
        } else if self.current > 0 {
            self.select(self.current - 1);
            self.step = self.results[self.current].count() - 1;
        }
        Action::Stay
    }

    fn last(&self) -> bool {
        self.current + 1 >= self.results.len()
    }

    fn tabs(&mut self, ui: &mut egui::Ui, width: f32) {
        let (bar, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
        let pad = 3.;
        let w = (bar.width() - pad * 2.) / 3.;
        let tools: usize = toolbox::groups().iter().map(|(_, members)| members.len()).sum();
        let choices = [(Shelf::Demos, TOPICS.len()), (Shelf::Manual, self.manual.len()), (Shelf::Tools, tools)];
        for (i, (shelf, count)) in choices.into_iter().enumerate() {
            let r = Rect::from_min_size(bar.min + vec2(i as f32 * (w + pad), 0.), vec2(w, bar.height()));
            let resp = ui.interact(r, ui.id().with(("shelf", i)), Sense::click());
            let selected = self.shelf == shelf && self.query.trim().is_empty();
            let p = ui.painter_at(r);
            let c = if selected { ink(ACCENT()) } else { TEXT2() };
            if selected || resp.hovered() {
                p.rect_filled(r, 7., if selected { BG2().lerp_to_gamma(ACCENT(), 0.12) } else { BG2() });
            }
            let mut x = r.left() + 7.;
            if w > 104. {
                draw_icon(&p, Rect::from_center_size(pos2(x + 8., r.center().y), vec2(15., 15.)), shelf.icon(), c);
                x += 21.;
            }
            let mut available = r.right() - x - 5.;
            if w >= 117. {
                p.text(r.right_center() - vec2(9., 0.), Align2::RIGHT_CENTER, count.to_string(), FontId::monospace(11.), c);
                available -= 22.;
            }
            let font = FontId::new(if w < 92. { 12. } else { 13.5 }, bold());
            let g = crate::termview::session_label(ui, shelf.name().into(), font, c, available);
            p.galley(pos2(x, r.center().y - g.size().y * 0.5), g, c);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{} · {count}", shelf.name())).clicked() && !selected {
                self.jump(shelf, None);
            }
        }
    }

    fn search_box(&mut self, ui: &mut egui::Ui, width: f32) -> bool {
        let (r, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
        ui.painter().rect_filled(r, 7., BG0());
        ui.painter().rect_stroke(r, 7., st(1., LINE()), egui::StrokeKind::Inside);
        draw_icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(16., 0.), vec2(14., 14.)), Icon::Search, TEXT3());
        let area = Rect::from_min_max(r.left_top() + vec2(31., 6.), r.right_bottom() - vec2(32., 4.));
        let edit = egui::TextEdit::singleline(&mut self.query)
            .hint_text(t("搜索功能、工具或快捷键"))
            .frame(false)
            .desired_width(area.width());
        let response = ui.put(area, edit);
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            response.request_focus();
        }
        if response.has_focus() {
            focus_ring(ui, r, 7., ACCENT());
        }
        let clear = if self.query.is_empty() {
            false
        } else {
            let x = Rect::from_center_size(r.right_center() - vec2(15., 0.), vec2(24., 24.));
            let resp = ui.interact(x, ui.id().with("reset-search"), Sense::click());
            draw_icon(ui.painter(), x.shrink(6.), Icon::Close, if resp.hovered() { TEXT() } else { TEXT3() });
            resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("清空搜索")).clicked()
        };
        if clear {
            self.query.clear();
            response.request_focus();
        }
        if clear || response.changed() {
            self.search();
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            self.select(self.current + 1);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            self.select(self.current.saturating_sub(1));
        }
        response.has_focus()
    }

    fn list(&mut self, ui: &mut egui::Ui, height: f32) {
        let searching = !self.query.trim().is_empty();
        egui::ScrollArea::vertical().id_salt("tour-pages").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            let mut previous = None;
            for i in 0..self.results.len() {
                let page = self.results[i];
                if !searching {
                    let group = match page {
                        PageRef::Tool(tool) => Some(toolbox::groups()[toolbox::group_of(tool)].0),
                        PageRef::Demo(Serial) => Some(wording("设备调试", "Devices")),
                        PageRef::Demo(Mqtt) => Some(t("通信调试")),
                        PageRef::Demo(Code) => Some(wording("开发与协作", "Development")),
                        PageRef::Demo(Circuit) => Some(wording("工作台", "Workspace")),
                        _ => None,
                    };
                    if let Some(name) = group.filter(|g| previous != Some(*g)) {
                        ui.add_space(if i == 0 { 2. } else { 7. });
                        ui.label(RichText::new(name).size(12.).color(TEXT3()));
                        previous = Some(name);
                    }
                }
                let selected = self.current == i;
                let h = if searching { 44. } else { 30. };
                let (r, resp) = ui.allocate_exact_size(vec2((ui.available_width() - 6.).max(40.), h), Sense::click());
                if selected && std::mem::take(&mut self.reveal) {
                    ui.scroll_to_rect(r, None);
                }
                let title = page.title(&self.manual);
                if ui.is_rect_visible(r) {
                    let p = ui.painter_at(r);
                    let sub = !searching && matches!(page, PageRef::Chapter(k) if self.manual.subheading(k));
                    if selected {
                        p.rect_filled(r, 7., BG2().lerp_to_gamma(ACCENT(), 0.14));
                        p.rect_filled(Rect::from_center_size(r.left_center() + vec2(2., 0.), vec2(3., 15.)), 2., ACCENT());
                    } else if resp.hovered() {
                        p.rect_filled(r, 6., BG3());
                    }
                    let y = r.center().y - if searching { 8. } else { 0. };
                    let x = r.left() + if sub { 29. } else { 18. };
                    let color = if selected { ink(ACCENT()) } else { TEXT3() };
                    if sub {
                        p.circle_filled(pos2(x, y), 2., color);
                    } else {
                        draw_icon(&p, Rect::from_center_size(pos2(x, y), vec2(14., 14.)), page.icon(), color);
                    }
                    let font = FontId::proportional(if sub { 12.5 } else { 13.5 });
                    let g = crate::termview::session_label(ui, title.into(), font, if selected { TEXT() } else { TEXT2() }, (r.right() - x - 20.).max(10.));
                    p.galley(pos2(x + 14., y - g.size().y / 2.), g, TEXT());
                    if searching {
                        p.text(pos2(x + 14., y + 17.), Align2::LEFT_CENTER, page.shelf().name(), FontId::proportional(11.), color);
                    }
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(title).clicked() {
                    self.select(i);
                }
            }
        });
    }

    fn instruction(ui: &mut egui::Ui, number: usize, text: &str, active: bool, clickable: bool) -> (Rect, bool) {
        let width = ui.available_width();
        let color = if active { TEXT() } else { TEXT2() };
        let galley = ui.painter().layout(text.into(), FontId::proportional(14.), color, (width - 59.).max(24.));
        let sense = if clickable { Sense::click() } else { Sense::hover() };
        let (r, mut resp) = ui.allocate_exact_size(vec2(width, (galley.size().y + 16.).max(37.)), sense);
        let p = ui.painter_at(r);
        if active || (clickable && resp.hovered()) {
            p.rect_filled(r, 8., if active { BG2().lerp_to_gamma(ACCENT(), 0.095) } else { BG2() });
        }
        let center = pos2(r.left() + 20., r.center().y);
        p.circle_filled(center, 11., if active { ACCENT() } else { BG3() });
        let number_color = if active { ON_ACCENT() } else { ink(ACCENT()) };
        p.text(center, Align2::CENTER_CENTER, (number + 1).to_string(), FontId::new(11.5, mono_bold()), number_color);
        p.galley(pos2(r.left() + 41., r.center().y - galley.size().y / 2.), galley, color);
        if clickable {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        (r, resp.clicked())
    }

    fn tip(ui: &mut egui::Ui, text: &str) {
        let width = ui.available_width();
        let galley = ui.painter().layout(text.into(), FontId::proportional(13.), TEXT2(), (width - 52.).max(20.));
        let (r, _) = ui.allocate_exact_size(vec2(width, (galley.size().y + 18.).max(41.)), Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 8., BG2().lerp_to_gamma(VIOLET(), 0.065));
        draw_icon(&p, Rect::from_center_size(r.left_center() + vec2(19., 0.), vec2(15., 15.)), Icon::Info, ink(VIOLET()));
        p.galley(pos2(r.left() + 37., r.center().y - galley.size().y / 2.), galley, TEXT2());
    }

    fn article(&mut self, ui: &mut egui::Ui, page: PageRef, height: f32) {
        let mut scroll = egui::ScrollArea::vertical().id_salt("tour-body").max_height(height).auto_shrink([false, false]);
        if std::mem::take(&mut self.reset_scroll) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            ui.set_width((ui.available_width() - 9.).max(50.));
            ui.spacing_mut().item_spacing.y = 5.;
            ui.horizontal_wrapped(|ui| {
                let section = match page {
                    PageRef::Tool(tool) => toolbox::groups()[toolbox::group_of(tool)].0,
                    _ => page.shelf().name(),
                };
                ui.label(RichText::new(section).size(12.).color(ink(ACCENT())));
                let position = format!("{:02} / {:02}", self.current + 1, self.results.len());
                ui.label(RichText::new(position).font(FontId::monospace(11.5)).color(TEXT3()));
                if let Some(link) = self.related(page) {
                    ui.label(RichText::new("·").color(TEXT3()));
                    let name = if link.shelf() == Shelf::Manual {
                        wording("阅读详情", "Read more")
                    } else {
                        wording("观看演示", "Watch demo")
                    };
                    if ui.link(name).on_hover_text(link.title(&self.manual)).clicked() {
                        self.jump(link.shelf(), Some(link));
                        ui.ctx().request_repaint();
                        return;
                    }
                }
                if let PageRef::Demo(topic) = page {
                    if let Some(tool) = topic.tool() {
                        if ui.link(wording("操作细节", "Tool steps")).clicked() {
                            self.jump(Shelf::Tools, Some(PageRef::Tool(tool)));
                            ui.ctx().request_repaint();
                        }
                    }
                }
            });
            if self.reset_scroll {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(page.title(&self.manual)).font(FontId::new(21., bold())).color(TEXT()));
                if let PageRef::Demo(topic) = page {
                    self.player.controls(ui, topic);
                }
            });
            ui.add_space(4.);
            match page {
                PageRef::Demo(topic) => {
                    self.player.draw(ui, topic, &mut self.step);
                    ui.add_space(4.);
                    for (i, text) in steps::steps(topic).into_iter().enumerate() {
                        let active = self.step == i;
                        let (r, clicked) = Self::instruction(ui, i, text, active, true);
                        if active && std::mem::take(&mut self.reveal_step) {
                            ui.scroll_to_rect(r, None);
                        }
                        if clicked {
                            self.player = Default::default();
                            self.step = i;
                            self.reveal_step = true;
                        }
                    }
                    ui.add_space(3.);
                    Self::tip(ui, steps::tips(topic)[self.step]);
                }
                PageRef::Tool(tool) => {
                    ui.label(RichText::new(toolbox::tool_text(tool).1).size(14.).color(TEXT2()));
                    ui.add_space(6.);
                    if let Some(lines) = recipe(tool) {
                        for (i, line) in lines[..3].iter().enumerate() {
                            Self::instruction(ui, i, line, false, false);
                        }
                        ui.add_space(4.);
                        Self::tip(ui, lines[3]);
                    }
                    ui.add_space(9.);
                    ui.label(RichText::new(steps::steps(Tools)[2]).size(12.5).color(TEXT3()));
                }
                PageRef::Chapter(i) => {
                    self.manual.draw(ui, i, &self.query);
                }
            }
            ui.add_space(6.);
        });
    }

    fn content(&mut self, ui: &mut egui::Ui, size: egui::Vec2) -> Action {
        ui.set_width(size.x);
        ui.spacing_mut().item_spacing = vec2(7., 6.);
        let wide = size.x >= 606.;
        let mut action = Action::Stay;
        let top = ui.cursor().min.y;
        if landscape::header(ui, size.y < 545. || !wide) {
            action = Action::Dismiss;
        }
        let editing = if wide {
            ui.horizontal(|ui| {
                let w = (size.x * 0.58).min(448.);
                self.tabs(ui, w);
                self.search_box(ui, (ui.available_width() - 1.).max(75.))
            })
            .inner
        } else {
            self.tabs(ui, size.x);
            self.search_box(ui, size.x)
        };
        if !editing {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)) {
                action = self.advance(true);
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
                action = self.advance(false);
            }
        }
        ui.separator();
        if !wide && !self.results.is_empty() {
            let current = self.results[self.current].title(&self.manual).to_owned();
            egui::ComboBox::from_id_salt("tour-list").width(size.x).truncate().selected_text(current).show_ui(ui, |ui| {
                for i in 0..self.results.len() {
                    let page = self.results[i];
                    let title = page.title(&self.manual);
                    let label = if self.query.is_empty() {
                        title.to_string()
                    } else {
                        format!("{}  ·  {title}", page.shelf().name())
                    };
                    if ui.selectable_label(i == self.current, label).clicked() {
                        self.select(i);
                    }
                }
            });
        }
        let h = (top + size.y - ui.cursor().min.y - 54.).max(52.);
        if let Some(page) = self.results.get(self.current).copied() {
            if wide {
                ui.horizontal_top(|ui| {
                    let left = (size.x * 0.258).clamp(154., 234.);
                    ui.allocate_ui_with_layout(vec2(left, h), egui::Layout::top_down(Align::Min), |ui| self.list(ui, h));
                    let (bar, _) = ui.allocate_exact_size(vec2(1., h), Sense::hover());
                    ui.painter().vline(bar.center().x, bar.y_range(), st(1., LINE()));
                    ui.add_space(5.);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), egui::Layout::top_down(Align::Min), |ui| self.article(ui, page, h));
                });
            } else {
                self.article(ui, page, h);
            }
        } else {
            let (rect, _) = ui.allocate_exact_size(vec2(size.x, h), Sense::hover());
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, t("无结果"), FontId::proportional(15.), TEXT3());
        }
        ui.separator();
        ui.horizontal(|ui| {
            if !self.history.is_empty() && icon_button(ui, Icon::Back, wording("返回上次阅读", "Go back"), false).clicked() {
                self.back();
            }
            if ui.button(if self.first { t("跳过") } else { t("关闭") }).clicked() {
                action = Action::Dismiss;
            }
            if let Some(page) = self.results.get(self.current).copied() {
                if !matches!(page, PageRef::Chapter(_)) {
                    let destination = match page {
                        PageRef::Demo(Snapshot | Identity | Wave) => t("串口调试"),
                        _ => page.title(&self.manual),
                    };
                    if ui.button(t("打开")).on_hover_text(destination).clicked() {
                        action = Action::Open(page);
                    }
                }
                if size.x > 670. {
                    let hint = if matches!(page, PageRef::Demo(topic) if topic.git_tool().is_some()) {
                        wording("离线演示，不会修改仓库", "Offline demo. Your repository stays unchanged.")
                    } else if matches!(page, PageRef::Demo(_)) {
                        t("示例演示，不会向设备发送指令")
                    } else {
                        wording("Ctrl+F 搜索    ↑ ↓ 切换条目", "Ctrl+F  Search    ↑ ↓  Browse")
                    };
                    ui.label(RichText::new(hint).size(12.).color(TEXT3()));
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let last = self.last() && self.step + 1 == page.count();
                    let name = if last {
                        t("完成")
                    } else if self.step + 1 < page.count() {
                        t("下一步")
                    } else {
                        t("下一个")
                    };
                    let label = if size.x < 378. && !last { "→" } else { name };
                    let button = egui::Button::new(RichText::new(label).strong().color(ON_ACCENT())).fill(ACCENT());
                    if ui.add(button.min_size(vec2(if size.x < 378. { 32. } else { 78. }, 29.))).on_hover_text(name).clicked() {
                        action = self.advance(true);
                    }
                    let prev = egui::Button::new("←").min_size(vec2(30., 29.));
                    if ui.add_enabled(self.current > 0 || self.step > 0, prev).on_hover_text(t("上一个")).clicked() {
                        action = self.advance(false);
                    }
                });
            }
        });
        action
    }

    fn show(&mut self, ctx: &egui::Context) -> Action {
        let size = ctx.screen_rect().size();
        let inner = vec2((size.x - 58.).clamp(230., 944.), (size.y - 58.).clamp(233., 702.));
        let frame = egui::Frame::new()
            .fill(BG1())
            .inner_margin(17)
            .corner_radius(15)
            .stroke(st(1., LINE_HI()))
            .shadow(ctx.style().visuals.window_shadow);
        let modal = egui::Modal::new(egui::Id::new("qccom-tour"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(if is_light() { 100 } else { 155 }))
            .show(ctx, |ui| self.content(ui, inner));
        let close = modal.should_close();
        // The raw VT reader and application shortcuts also read egui events
        // outside normal widgets. The guide owns the entire input batch,
        // including the key/click that closed it. Background receive continues.
        ctx.input_mut(|i| {
            i.events.clear();
            i.raw.events.clear();
            i.raw.dropped_files.clear();
            i.raw.hovered_files.clear();
        });
        if close {
            Action::Dismiss
        } else {
            modal.inner
        }
    }
}

impl App {
    pub(super) fn open_tour(&mut self) {
        self.tour = Some(Box::new(Guide::new(false)));
        self.ctx.request_repaint();
    }

    pub(super) fn show_tour(&mut self, ctx: &egui::Context) {
        let Some(guide) = self.tour.as_mut() else { return };
        let action = guide.show(ctx);
        if action == Action::Stay {
            return;
        }
        if guide.first && self.s.telemetry && !self.s.telemetry_noticed {
            crate::hub::set_enabled(true);
            crate::hub::start_telemetry();
        }
        self.s.tour_seen = true;
        self.tour = None;
        ctx.request_repaint();
        match action {
            Action::Open(PageRef::Tool(tool)) => self.goto_pane(Pane::Tool(tool)),
            Action::Open(PageRef::Demo(topic)) => match topic {
                Recording | Syntax => {
                    let (cat, key) = if topic == Recording {
                        (prefs::Cat::Log, t("连接串口时自动录制"))
                    } else {
                        (prefs::Cat::Editor, t("代码配色"))
                    };
                    self.open_settings(cat);
                    self.prefs.search = key.to_owned();
                }
                Look => self.open_settings(prefs::Cat::Appearance),
                Layout => ctx.memory_mut(|m| m.open_popup(egui::Id::new("work-layout-pop"))),
                Tools => {
                    self.tb.catalog_open = true;
                    self.tb.catalog_focus = true;
                }
                Code => self.goto_pane(Pane::Code),
                Git => self.goto_pane(Pane::Git),
                GitTrace => {
                    self.goto_pane(Pane::Code);
                    if let Some((path, start, end, text)) = self.code.evolution_range() {
                        self.gitv.open_evolution(path, start, end, text);
                    } else {
                        self.toast(t("代码页右键可追踪函数或选区演变").to_owned(), ACCENT());
                    }
                }
                Compare => self.goto_pane(Pane::Compare),
                _ => {
                    if let Some(tool) = topic.git_tool() {
                        self.goto_pane(Pane::Git);
                        self.gitv.open_from_guide(tool);
                    } else if let Some(tool) = topic.tool() {
                        self.goto_pane(Pane::Tool(tool));
                    } else {
                        self.goto_pane(Pane::Debug);
                    }
                }
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_covers_each_tool_once_and_matches_shortcuts_and_marks() {
        let manual = manual::Manual::new();
        let pages = |q: &str| pages(&manual, Shelf::Tools, q);
        let all = pages("");
        assert_eq!(all.len(), RECIPES.lines().count());
        assert!(RECIPES.lines().all(|row| row.split('\t').filter(|v| !v.trim().is_empty()).count() == 9));
        for (_, group) in toolbox::groups() {
            for &tool in group.iter() {
                let n = all
                    .iter()
                    .filter(|page| match page {
                        PageRef::Demo(_) | PageRef::Chapter(_) => false,
                        PageRef::Tool(t) => *t == tool,
                    })
                    .count();
                assert_eq!(n, 1, "{tool:?}");
                assert!(recipe(tool).is_some(), "{tool:?}");
            }
        }
        assert!(pages(" F1 ").contains(&PageRef::Demo(Code)));
        assert_eq!(pages("crc").first(), Some(&PageRef::Tool(Tool::Checksum)));
        assert_eq!(pages("mqtt").first(), Some(&PageRef::Demo(Mqtt)));
        assert!(pages("terminal snapshot").contains(&PageRef::Demo(Snapshot)));
    }

    #[test]
    fn guide_has_a_short_main_path_and_handles_empty_search() {
        let mut tour = Guide::new(true);
        for i in 0..TOPICS.len() * 3 {
            assert_eq!(tour.results[tour.current], PageRef::Demo(TOPICS[i / 3]));
            assert_eq!(tour.step, i % 3);
            assert_eq!(tour.advance(true) == Action::Dismiss, i + 1 == TOPICS.len() * 3);
        }
        tour.query = "qccom-no-such-feature-219".into();
        tour.search();
        assert!(tour.results.is_empty());
        assert!(tour.advance(false) == Action::Stay);
        assert!(tour.advance(true) == Action::Stay);
        tour.query = "mqtt".into();
        tour.search();
        assert_eq!((tour.current, tour.step), (0, 0));
        tour.query.clear();
        tour.search();
        tour.select(1);
        tour.advance(false);
        assert_eq!((tour.current, tour.step), (0, 2));
    }

    #[test]
    fn demos_link_to_the_handbook_and_return_to_the_selected_step() {
        let mut guide = Guide::new(false);
        for topic in TOPICS {
            assert!(guide.related(PageRef::Demo(topic)).is_some(), "{topic:?}");
        }
        guide.query = "F1".into();
        guide.search();
        assert!(guide.results.iter().any(|p| p.shelf() == Shelf::Manual));
        let selected = guide.results.iter().position(|p| *p == PageRef::Demo(Code)).unwrap();
        guide.select(selected);
        guide.step = 2;
        let detail = guide.related(PageRef::Demo(Code));
        guide.jump(Shelf::Manual, detail);
        assert_eq!(Some(guide.results[guide.current]), detail);
        assert!(guide.query.is_empty());
        guide.back();
        assert_eq!((guide.current, guide.step, guide.query.as_str()), (selected, 2, "F1"));
    }

    #[test]
    fn git_demos_have_searchable_steps_and_distinct_round_trip_links() {
        let guide = Guide::new(false);
        let mut count = 0;
        for topic in TOPICS.into_iter().filter(|topic| topic.git_tool().is_some()) {
            count += 1;
            assert!(topic.matches("git"));
            let page = PageRef::Demo(topic);
            let chapter = guide.related(page).unwrap();
            assert_eq!(guide.related(chapter), Some(page));
            for text in steps::steps(topic).into_iter().chain(steps::tips(topic)) {
                assert!(!text.trim().is_empty());
            }
        }
        assert_eq!(count, 8);
        assert!(GitTrace.matches("git log -l"));
        assert!(GitRecover.matches("reflog"));
        assert!(GitMatrix.matches("cherry-pick"));
    }

    #[test]
    fn guide_keeps_directory_and_buttons_inside_the_window() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut guide = Guide::new(true);
        for (size, shelf) in [
            (vec2(1240., 754.), Shelf::Demos),
            (vec2(680., 525.), Shelf::Demos),
            (vec2(565., 480.), Shelf::Demos),
            (vec2(565., 480.), Shelf::Manual),
            (vec2(680., 525.), Shelf::Tools),
            (vec2(1240., 754.), Shelf::Manual),
        ] {
            guide.jump(shelf, None);
            let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    guide.show(ctx);
                });
            }
            let rect = ctx.memory(|m| m.area_rect(egui::Id::new("qccom-tour"))).unwrap();
            assert!(screen.contains_rect(rect), "{screen:?} / {rect:?}");
        }
    }

    #[test]
    fn guide_owns_input_before_background_terminal() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut guide = Guide::new(false);
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Text("AT+CSQ".into()));
        input.events.push(egui::Event::Paste("AT".into()));
        input.dropped_files.push(Default::default());
        let _ = ctx.run(input, |ctx| {
            assert!(guide.show(ctx) == Action::Stay);
            ctx.input(|i| {
                assert!(i.events.is_empty());
                assert!(i.raw.events.is_empty());
                assert!(i.raw.dropped_files.is_empty());
            });
        });
    }
}

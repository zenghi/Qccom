//! A view change is a local UI action. Only complete, explicitly typed
//! requests are eligible. No paths, window titles or tool arguments.
use super::{Op, Plan};
use crate::{
    app::{
        toolbox::Tool,
        work::{DockPos, Pane},
        App,
    },
    i18n::{t, tf},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app::studio) enum View {
    Show(Pane),
    Split(Pane, Pane, DockPos),
    SerialSplit(u16, u16, DockPos),
    Beside(Pane, DockPos),
    Swap,
    Hide,
    Restore,
    Ambiguous,
}

fn pane(text: &str) -> Option<Pane> {
    let text = text.trim();
    let text = text.strip_prefix("qccom").unwrap_or(text).trim();
    let text = ["调试页面", "调试界面", "调试页", "页面", "界面", "视图", "面板", "页", " page", " view", " panel"]
        .iter()
        .find_map(|s| text.strip_suffix(s))
        .unwrap_or(text)
        .trim();
    Some(match text {
        "调试" | "串口" | "串口调试" | "serial" | "serial port" | "serial monitor" => Pane::Debug,
        "代码" | "代码编辑器" | "编辑器" | "code" | "editor" => Pane::Code,
        "git" | "版本控制" => Pane::Git,
        "比较" | "对比" | "文件比较" | "文件对比" | "compare" | "diff" => Pane::Compare,
        name => Pane::Tool(match name {
            "mqtt" | "mqtt调试" => Tool::Mqtt,
            "ble" | "蓝牙" | "低功耗蓝牙" | "蓝牙调试" => Tool::Ble,
            "tcp" | "tcp调试" => Tool::Tcp,
            "udp" | "udp调试" => Tool::Udp,
            "websocket" | "ws" => Tool::Ws,
            "ssh" | "ssh 终端" | "ssh终端" | "ssh / telnet" => Tool::Ssh,
            _ => return None,
        }),
    })
}
fn prefix<'a>(text: &'a str, words: &[&str]) -> Option<&'a str> {
    words.iter().find_map(|s| text.strip_prefix(s)).map(str::trim_start)
}
fn suffix<'a>(text: &'a str, words: &[&str]) -> Option<&'a str> {
    words.iter().find_map(|s| text.strip_suffix(s)).map(str::trim_end)
}
fn com_number(text: &str) -> Option<u16> {
    let text = text.trim();
    let name = text.strip_prefix("串口").unwrap_or(text).trim();
    let n = name.strip_prefix("com")?.trim_start();
    ((1..=4).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|c| c.is_ascii_digit()))
        .then(|| n.parse().ok())
        .flatten()
}

fn serial_pair(app: &App, a: u16, b: u16) -> Option<[usize; 2]> {
    // Use existing log tabs only. An unplugged adapter can still have a log.
    // Resolve both before changing either pane, including for duplicate names.
    let slots = app.serial_log_slots();
    let resolve = |n: u16| {
        let name = format!("COM{n}");
        let mut matched = slots.iter().copied().filter(|&i| allowed(app, Pane::Serial(i)) && app.serial_port_for(i).eq_ignore_ascii_case(&name));
        let slot = matched.next()?;
        matched.next().is_none().then_some(slot)
    };
    let pair = [resolve(a)?, resolve(b)?];
    (pair[0] != pair[1]).then_some(pair)
}

fn pair(first: &str, second: &str, pos: DockPos) -> Option<View> {
    match (com_number(first), com_number(second)) {
        (Some(a), Some(b)) if a != b => return Some(View::SerialSplit(a, b, pos)),
        (Some(_), _) | (_, Some(_)) => return Some(View::Ambiguous),
        _ => {}
    }
    match (pane(first), pane(second)) {
        (Some(a), Some(b)) if a != b => Some(View::Split(a, b, pos)),
        (None, None) => None,
        // Don't fall through to OS window matching for a partial QCCOM pair.
        _ => Some(View::Ambiguous),
    }
}
fn paired(text: &str, pos: DockPos) -> Option<View> {
    let (a, b) = ["和", "与", "、", " and "].iter().find_map(|s| text.split_once(s))?;
    pair(a, b, pos)
}

fn allowed(app: &App, p: Pane) -> bool {
    if let Pane::Serial(slot) = p {
        return app.serial_tabs.contains(&slot) && (slot == app.session_slot || app.sessions.get(slot).is_some_and(Option::is_some));
    }
    matches!(
        p,
        Pane::Code | Pane::Git | Pane::Compare | Pane::Debug | Pane::Tool(Tool::Mqtt | Tool::Tcp | Tool::Udp | Tool::Ble | Tool::Ssh | Tool::Ws)
    )
}

fn can_restore(app: &App) -> bool {
    app.side_pane().is_none()
        && !app.work.hidden.is_empty()
        && app
            .work
            .hidden
            .iter()
            .all(|&p| allowed(app, p) && Some(p) != app.main_pane() && !matches!(p,Pane::Serial(slot) if slot==app.selected_serial))
}

impl View {
    pub(super) fn parse(input: &str) -> Option<Self> {
        if input.len() > 180 || input.chars().any(char::is_control) || super::intent::has_quote(input) || input.contains(['?', '？']) {
            return None;
        }
        let s = input.trim_end_matches(['。', '.', '!', '！']).trim();
        let s = prefix(s, &["请帮我", "帮我", "请", "please "]).unwrap_or(s);
        let s = prefix(s, &["在qccom中", "在qccom里", "在 qccom 中", "在 qccom 里", "in qccom "]).unwrap_or(s);
        match s {
            "交换主副页面" | "交换主副页" | "交换分屏" | "对调分屏" | "互换主副页" | "swap panes" | "swap panels" => return Some(Self::Swap),
            "收起副页面" | "收起副页" | "收起分屏" | "隐藏副页面" | "取消分屏" | "hide side pane" | "collapse split" => return Some(Self::Hide),
            "恢复分屏" | "恢复副页面" | "展开副页" | "restore split" | "restore side pane" => return Some(Self::Restore),
            _ => {}
        }
        if let Some(target) = prefix(
            s,
            &[
                "切换到",
                "切到",
                "打开",
                "转到",
                "进入",
                "回到",
                "返回",
                "跳到",
                "显示",
                "open ",
                "show ",
                "go to ",
                "switch to ",
                "go back to ",
            ],
        ) {
            let target = prefix(target, &["刚才的", "之前的", "the "]).unwrap_or(target);
            if let Some(p) = pane(target) {
                return Some(Self::Show(p));
            }
        }
        let body = prefix(s, &["把", "将", "让", "tile ", "show ", "split ", "put "]).unwrap_or(s);
        for (pos, start, middle, ends, side) in [
            (
                DockPos::Right,
                ["左边", "左侧", "左边放", "左侧放"],
                ["右边放", "右侧放", "右边", "右侧"],
                &["左右分屏", "左右并排", "左右排列", "左右布局", "并排显示", "并排打开", "并排", " side by side"][..],
                &["放在右侧", "放到右侧", "放右侧", "放右边", "放到右边", "放在右边", " on the right"][..],
            ),
            (
                DockPos::Bottom,
                ["上面", "上方", "上面放", "上方放"],
                ["下面放", "下方放", "下面", "下方"],
                &["上下分屏", "上下排列", "上下布局", "上下显示", " vertically"][..],
                &["放在下方", "放到下方", "放下方", "放下面", "放到下面", "放在下面", " below"][..],
            ),
        ] {
            if let Some(a) = start.iter().rev().find_map(|pre| body.strip_prefix(pre)) {
                if let Some((a, b)) = middle.iter().find_map(|mid| a.split_once(mid)) {
                    return pair(a.trim_end_matches([',', '，', ' ']), b, pos);
                }
            }
            if let Some(target) = suffix(body, side) {
                return pane(target).map(|p| Self::Beside(p, pos));
            }
            if let Some(names) = suffix(body, ends) {
                return paired(names, pos);
            }
        }
        if let Some(names) = body.strip_suffix("分屏") {
            return paired(names, DockPos::Right);
        }
        if let Some(names) = prefix(s, &["并排查看", "并排看", "并排打开", "并排显示", "分屏显示", "左右分屏显示", "左右分屏", "分屏看"]) {
            return paired(names, DockPos::Right);
        }
        if let Some(names) = prefix(s, &["上下分屏显示", "上下分屏", "上下排列", "上下显示", "stack "]) {
            return paired(names, DockPos::Bottom);
        }
        None
    }

    pub(in crate::app::studio) fn show(self, app: &mut App) -> Result<String, &'static str> {
        let invalid = t("请指定两个不同的页面，例如“并排看代码和串口”。");
        let unavailable = t("当前没有可调整的副页面。");
        if self == Self::Ambiguous {
            return Err(invalid);
        }
        if app.work.detached && !matches!(self, Self::Show(_)) {
            return Err(t("副页面在独立窗口中，请先停靠后再调整分屏。"));
        }
        // Opening Code for the first time can restore the saved workspace.
        // Do that first so its saved split cannot replace this request.
        if matches!(self, Self::Show(Pane::Code) | Self::Split(Pane::Code, ..) | Self::Split(_, Pane::Code, _) | Self::Beside(Pane::Code, _)) && app.code.root().is_none() {
            app.code.activate();
            if let Some(root) = app.code.root().map(std::path::Path::to_path_buf) {
                app.work_project_changed(&root);
            }
        }
        let mut focus_detached = false;
        let message = match self {
            Self::Show(p) => {
                app.nav_manual();
                if let Some(i) = app.work.tabs.iter().position(|&tab| tab == p) {
                    app.select_side_tab(i);
                    app.work.focus_side = true;
                    app.work.serial_devices_side = p == Pane::Debug;
                    focus_detached = app.work.detached;
                } else {
                    app.goto_pane(p);
                    app.work.serial_devices_side = false;
                }
                tf("已显示 {}。", &[&p.label()])
            }
            Self::SerialSplit(a, b, pos) => {
                let [main, side] = serial_pair(app, a, b).ok_or_else(|| t("请确认两个 COM 口都有且仅有一个已打开的串口日志标签。"))?;
                app.nav_manual();
                if app.work.tabs.contains(&Pane::Debug) {
                    app.goto_pane(Pane::Debug);
                }
                app.goto_pane(Pane::Serial(main));
                app.open_serial_side(side, pos, false);
                app.work.serial_devices_side = false;
                tf("已分屏 · {} 和 {}", &[&format!("COM{a}"), &format!("COM{b}")])
            }
            Self::Split(_, _, _) | Self::Beside(_, _) => {
                let (main, side, pos) = match self {
                    Self::Split(a, b, pos) => (a, b, pos),
                    Self::Beside(b, pos) => (app.main_pane().ok_or(invalid)?, b, pos),
                    _ => unreachable!(),
                };
                if main == side || !allowed(app, main) || !allowed(app, side) || app.work.detached {
                    return Err(invalid);
                }
                app.nav_manual();
                if app.main_pane() != Some(main) {
                    app.goto_pane(main);
                }
                app.work.side_maximized = false;
                app.open_side(side, Some(pos), true);
                app.work.focus_side = matches!(self, Self::Beside(..));
                app.work.serial_devices_side = app.work.focus_side && side == Pane::Debug;
                tf("已分屏 · {} 和 {}", &[&main.label(), &side.label()])
            }
            Self::Swap => {
                let (Some(main), Some(side)) = (app.main_pane().filter(|&p| allowed(app, p)), app.side_pane().filter(|&p| allowed(app, p))) else {
                    return Err(unavailable);
                };
                // A blank serial tab would be discarded by the native
                // swap. Do not claim a pair was swapped in that case.
                if let Pane::Serial(slot) = side {
                    if main == Pane::Debug && (slot == app.selected_serial || !app.serial_log_slots().contains(&app.selected_serial)) {
                        return Err(unavailable);
                    }
                }
                app.swap_side();
                app.work.serial_devices_side = false;
                tf("已分屏 · {} 和 {}", &[&side.label(), &main.label()])
            }
            Self::Hide if !app.work.tabs.is_empty() && app.work.tabs.iter().all(|&p| allowed(app, p)) => {
                app.work.auto = None;
                app.close_side();
                t("已收起副页面。").to_owned()
            }
            Self::Restore if can_restore(app) => {
                app.work.pair = None;
                app.toggle_side();
                t("已恢复分屏。").to_owned()
            }
            _ => return Err(unavailable),
        };
        app.tb.catalog_open = false;
        app.work.pending = None;
        app.work.pair = None;
        app.studio_reveal_project();
        if focus_detached {
            app.ctx.send_viewport_cmd_to(App::detached_viewport_id(), eframe::egui::ViewportCommand::Focus);
        }
        Ok(message)
    }
}

impl Plan {
    // The action strip describes the layout now on screen. Hide it if
    // the user changed panes manually or undocked the side window.
    pub(in crate::app::studio) fn resolved_view(&self, app: &App) -> Self {
        if matches!(self.view(), Some(View::Split(..) | View::SerialSplit(..) | View::Beside(..) | View::Restore | View::Swap)) {
            if let (Some(a), Some(b)) = (app.main_pane(), app.side_pane()) {
                return Self(vec![Op::View(View::Split(a, b, app.work.pos))]);
            }
        }
        self.clone()
    }

    pub(in crate::app::studio) fn view_actions(&self, app: &App) -> &'static [(&'static str, &'static str)] {
        if app.work.detached {
            return &[];
        }
        match self.view() {
            Some(View::Split(a, b, pos)) if app.main_pane() == Some(a) && app.side_pane() == Some(b) && app.work.pos == pos => {
                let hide = app.work.tabs.iter().all(|&p| allowed(app, p));
                if hide && super::log::Comparison::slots(app).is_some() {
                    &[("交换主副页", "Swap panes"), ("收起分屏", "Collapse split"), ("对比两路日志", "Compare both logs")]
                } else if hide {
                    &[("交换主副页", "Swap panes"), ("收起分屏", "Collapse split")]
                } else {
                    &[("交换主副页", "Swap panes")]
                }
            }
            Some(View::Hide) if can_restore(app) => &[("恢复分屏", "Restore split")],
            _ => &[],
        }
    }

    pub(in crate::app::studio) fn view(&self) -> Option<View> {
        match self.0.as_slice() {
            [Op::View(v)] => Some(*v),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan(s: &str) -> Plan {
        Plan::parse(s).unwrap_or_else(|| panic!("{s}"))
    }
    fn run(app: &mut App, s: &str) {
        let ctx = app.ctx.clone();
        app.studio.input = s.to_owned();
        app.run_studio_computer(&ctx, app.studio_root(), false, plan(s), false);
        assert!(app.studio.input.is_empty() && app.studio.in_flight.is_none() && app.studio.computer_job.is_none(), "{s}");
        assert!(app.studio.previous_exchange(app.studio_root().as_deref()).is_none());
    }

    #[test]
    fn explicit_views_are_local_single_turn_and_distinct_from_desktop_windows() {
        for (text, target) in [
            ("打开 MQTT", Pane::Tool(Tool::Mqtt)),
            ("请切换到串口调试界面", Pane::Debug),
            ("帮我回到刚才的 Git 页面", Pane::Git),
            ("打开 SSH 终端", Pane::Tool(Tool::Ssh)),
            ("Open the WebSocket panel", Pane::Tool(Tool::Ws)),
            ("Show code", Pane::Code),
        ] {
            let p = plan(text);
            assert_eq!(p.view(), Some(View::Show(target)), "{text}");
            assert!(!p.refreshable() && !p.diagnostic());
        }
        for text in ["左边代码，右边串口", "并排看代码和串口", "把代码和串口左右分屏", "Show code and serial side by side"] {
            assert_eq!(plan(text).view(), Some(View::Split(Pane::Code, Pane::Debug, DockPos::Right)), "{text}");
        }
        assert_eq!(plan("把代码和串口上下分屏").view(), Some(View::Split(Pane::Code, Pane::Debug, DockPos::Bottom)));
        assert_eq!(plan("上面放 Git，下面放代码").view(), Some(View::Split(Pane::Git, Pane::Code, DockPos::Bottom)));
        assert_eq!(plan("把 TCP 放到下面").view(), Some(View::Beside(Pane::Tool(Tool::Tcp), DockPos::Bottom)));
        assert_eq!(plan("把 MQTT 和 MQTT 并排").view(), Some(View::Ambiguous));
        for text in [
            "不要打开 MQTT",
            "打开SSH？",
            "打开 SSH 连接 example.invalid",
            "打开MQTT并发送消息",
            "open mqtt; echo bad",
            "示例：交换主副页",
            "请用代码实现打开 Git 页面",
            "Open a shell",
            "打开 `SSH`",
            "把记事本和计算器左右分屏",
            "把“代码”和“串口”左右分屏",
        ] {
            assert!(Plan::parse(text).is_none_or(|p| p.view().is_none()), "{text}");
        }
    }

    #[test]
    fn fixed_serial_tabs_can_swap_hide_and_restore_without_losing_either_log() {
        let mut app = crate::app::studio::tests::fixture();
        app.studio.open = true;
        app.serial_opened = true;
        app.s.port = "COM51".into();
        app.on_rx(b"left\r\n".to_vec());
        let first = app.session_slot;
        let second = app.new_serial_log_slot();
        app.with_session(second, |a| {
            a.serial_opened = true;
            a.s.port = "COM52".into();
            a.on_rx(b"right\r\n".to_vec());
        });
        app.open_serial_side(second, DockPos::Right, false);
        let sample = |a: &mut App| (a.s.port.clone(), a.buf.total(), a.rx_bytes, a.tx_bytes, a.conn_gen);
        let left = app.with_session(first, sample);
        let right = app.with_session(second, sample);
        let count = app.sessions.len();
        run(&mut app, "交换主副页");
        assert_eq!(app.side_pane(), Some(Pane::Serial(first)));
        assert_eq!(app.session_slot, second);
        assert!(app.studio.output.contains("已分屏") || app.studio.output.contains("Split"));
        run(&mut app, "收起分屏");
        assert!(app.side_pane().is_none() && can_restore(&app));
        run(&mut app, "恢复分屏");
        assert_eq!(app.side_pane(), Some(Pane::Serial(first)));
        run(&mut app, "交换主副页");
        assert_eq!(app.side_pane(), Some(Pane::Serial(second)));
        assert_eq!(app.sessions.len(), count);
        assert_eq!(app.with_session(first, sample), left);
        assert_eq!(app.with_session(second, sample), right);
        assert!(!allowed(&app, Pane::Serial(usize::MAX)));
        assert!(app.conn.is_none() && app.reconnect.is_none());
    }

    #[test]
    fn named_split_binds_two_log_tabs_before_moving_either_one() {
        for text in ["左侧 COM51，右侧 COM52", "并排看串口 COM51 和串口 COM52", "Split COM 51 and COM52 side by side"] {
            assert_eq!(plan(text).view(), Some(View::SerialSplit(51, 52, DockPos::Right)));
        }
        for text in [
            "把 COM51 和 COM51 并排",
            "左边 COM51 右边 COM0",
            "不要把 COM51 和 COM52 分屏",
            "把 COM51 和 COM52 分屏并连接",
            "把 COM51 和 COM52 分屏？",
        ] {
            assert!(!matches!(Plan::parse(text).and_then(|p| p.view()), Some(View::SerialSplit(..))), "{text}");
        }
        let mut app = crate::app::studio::tests::fixture();
        app.studio.open = true;
        app.serial_opened = true;
        app.s.port = "COM51".into();
        app.on_rx(
            b"left
"
            .to_vec(),
        );
        let a = app.session_slot;
        let b = app.new_serial_log_slot();
        app.with_session(b, |s| {
            s.serial_opened = true;
            s.s.port = "COM52".into();
            s.on_rx(
                b"right
"
                .to_vec(),
            );
        });
        let sample = |s: &mut App| (s.s.port.clone(), s.buf.total(), s.rx_bytes, s.tx_bytes, s.conn_gen);
        let before = (app.sessions.len(), app.with_session(a, sample), app.with_session(b, sample));
        run(&mut app, "打开 MQTT");
        run(&mut app, "把 COM52 和 COM51 上下分屏");
        assert_eq!((app.session_slot, app.side_pane(), app.work.pos), (b, Some(Pane::Serial(a)), DockPos::Bottom));
        let actions = plan("把 COM52 和 COM51 上下分屏").resolved_view(&app);
        assert!(actions.view_actions(&app).iter().any(|x| x.0 == "对比两路日志"));
        run(&mut app, "左边 COM51，右边 COM52");
        assert_eq!((app.session_slot, app.side_pane(), app.work.pos), (a, Some(Pane::Serial(b)), DockPos::Right));
        run(&mut app, "把 COM52 和 COM53 上下分屏");
        assert_eq!((app.session_slot, app.side_pane(), app.work.pos), (a, Some(Pane::Serial(b)), DockPos::Right));
        assert_eq!((app.sessions.len(), app.with_session(a, sample), app.with_session(b, sample)), before);
        assert!(app.conn.is_none() && app.reconnect.is_none());
        let dupe = app.new_serial_log_slot();
        app.with_session(dupe, |s| {
            s.serial_opened = true;
            s.s.port = "com52".into();
        });
        assert!(serial_pair(&app, 51, 52).is_none());
    }

    #[test]
    fn split_swap_hide_restore_and_focus_preserve_session_data() {
        let mut app = crate::app::studio::tests::fixture();
        app.studio.open = true;
        let extra = app.new_serial_log_slot();
        app.use_session(extra);
        app.s.port = "COM99".into();
        app.on_rx(b"preserved\r\n".to_vec());
        let expected = (app.buf.total(), app.conn_gen, app.rx_bytes, app.tx_bytes);
        app.work.frac = 0.42;
        app.tb.catalog_open = true;
        run(&mut app, "并排看 MQTT 和串口");
        assert_eq!(app.main_pane(), Some(Pane::Tool(Tool::Mqtt)));
        assert_eq!(app.side_pane(), Some(Pane::Debug));
        assert!(!app.tb.catalog_open);
        app.s.net.mqtt.pass = "private-fixture".into();
        for _ in 0..2 {
            run(&mut app, "把 MQTT 和串口上下分屏");
            assert_eq!(app.work.pos, DockPos::Bottom);
            assert_eq!(app.work.tabs.len(), 1);
            assert_eq!(app.work.frac, 0.42);
        }
        run(&mut app, "打开串口页面");
        assert!(app.work.focus_side && app.work.serial_devices_side);
        run(&mut app, "交换主副页");
        assert_eq!(app.main_pane(), Some(Pane::Debug));
        assert_eq!(app.session_slot, extra);
        assert_eq!((app.buf.total(), app.conn_gen, app.rx_bytes, app.tx_bytes), expected);
        assert!(app.conn.is_none() && app.reconnect.is_none());
        run(&mut app, "收起分屏");
        assert_eq!(app.side_pane(), None);
        run(&mut app, "恢复分屏");
        assert_eq!(app.side_pane(), Some(Pane::Tool(Tool::Mqtt)));
        run(&mut app, "交换主副页");
        assert_eq!(app.s.net.mqtt.pass, "private-fixture");
        assert!(!app.studio.output.contains("private") && app.conn.is_none() && app.reconnect.is_none());
    }

    #[test]
    fn stale_private_or_replayed_actions_cannot_move_panes() {
        let mut app = crate::app::studio::tests::fixture();
        let ctx = app.ctx.clone();
        let old = app.main_pane();
        let prompt = "打开 BLE";
        for i in 0..6 {
            app.studio.open = i != 0;
            app.studio.input = if i == 1 { "打开 MQTT" } else { prompt }.into();
            app.studio.safety.source = i == 2;
            app.studio.inline = i == 3;
            let root = (i == 5).then(|| std::path::PathBuf::from("stale-project"));
            app.run_studio_computer(&ctx, root, false, plan(prompt), i == 4);
            assert_eq!(app.main_pane(), old);
            assert!(!app.studio.input.is_empty() && app.studio.in_flight.is_none());
        }
        app.work.detached = true;
        run(&mut app, "并排看 MQTT 和 BLE");
        assert!(app.work.detached && app.side_pane().is_none());
        assert_eq!(app.main_pane(), old);
    }
}

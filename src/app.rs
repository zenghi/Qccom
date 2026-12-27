//! 主界面。
//!
//! 布局：左侧边栏（设备、连接、链路状态、显示设置）| 右侧（搜索与筛选、日志、命令栏）| 底部状态栏。
//! 设计上靠底色深浅和细分隔线分层，青色只留给焦点元素（连接按钮、当前端口、速率曲线）。

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, epaint, pos2, text::LayoutJob, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Layout, Modifiers, Rect, RichText, Sense, Shape, TextFormat, TextStyle};
use serde::{Deserialize, Serialize};

use crate::atcmds;
use crate::cmds::{default_groups, CmdAction, CmdGroup, CmdPanel, QuickCmd};
use crate::codeview::{CodeEvt, CodeSettings, CodeView};
use crate::gitview::{GitEvt, GitSettings, GitView};
use crate::highlight::LogPreset;
use crate::i18n::{self, t, tf};
use crate::keymap::{self, Act, Keymap, Overrides, Scope};
use crate::logbuf::{format_line, Dir, Encoding, Level, Line, LogBuf, ViewMode};
use crate::net::{self, NetConfig, Transport};
use crate::serial::{self, Cmd, Connection, Evt, PortConfig, PortEntry, COMMON_BAUDS};
use crate::shell::{ShellEvt, ShellSettings, Shells};
use crate::termview::TermView;
use crate::theme::*;
use crate::update::{self, Release, UpdEvt};
use dbgtools::check_combo;
use work::{Pane, SerialTarget};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEnding {
    None,
    Lf,
    Cr,
    CrLf,
}

const DEFAULT_REPEAT_MS: u32 = 1000;
const DEFAULT_LINE_GAP_MS: u32 = 100;

impl LineEnding {
    fn for_transport(self, transport: Transport) -> Self {
        if transport == Transport::Mqtt {
            Self::None
        } else {
            self
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            LineEnding::None => t("无换行"),
            LineEnding::Lf => "LF",
            LineEnding::Cr => "CR",
            LineEnding::CrLf => "CRLF",
        }
    }
    pub fn bytes(self) -> &'static [u8] {
        match self {
            LineEnding::None => b"",
            LineEnding::Lf => b"\n",
            LineEnding::Cr => b"\r",
            LineEnding::CrLf => b"\r\n",
        }
    }
}

// RON used a tuple for the original fixed pair. Decode both tuple and list
// through SeqAccess so nested command options retain their enum types.
fn read_buttons<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<QuickCmd>, D::Error> {
    struct Buttons;
    impl<'de> serde::de::Visitor<'de> for Buttons {
        type Value = Vec<QuickCmd>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list of send buttons")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
            Vec::deserialize(serde::de::value::SeqAccessDeserializer::new(seq))
        }
    }
    de.deserialize_any(Buttons)
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub port: String,
    pub cfg: PortConfig,
    pub encoding: Encoding,
    pub view: ViewMode,
    pub show_ts: bool,
    pub show_ln: bool,
    pub show_tx: bool,
    pub ansi: bool,
    pub level_color: bool,
    pub log_preset: LogPreset,
    #[serde(skip_serializing)]
    pub min_level: Level,
    log_tags: log_tags::Config,
    pub auto_reconnect: bool,
    pub follow_new_port: bool,
    pub line_ending: LineEnding,
    pub hex_send: bool,
    #[serde(deserialize_with = "read_buttons")]
    pub send_buttons: Vec<QuickCmd>,
    pub wrap_log: bool,
    /// Startup view for the workbench preview.
    pub simple_serial: bool,
    pub shell_menu_noticed: bool,
    tour_seen: bool,
    pub history: Vec<String>,
    pub keywords: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub keyword_colors: BTreeMap<String, logx::ManualColor>,
    pub max_lines: usize,
    pub font_size: f32,
    pub fonts: FontSettings,
    pub frame_gap_ms: u32,
    pub dtr: bool,
    pub rts: bool,
    pub repeat_ms: u32,
    pub sidebar: bool,
    pub advanced_open: bool,
    /// 编辑器 / 终端背景图
    pub bg: crate::bgimg::BgCfg,
    /// 侧边栏里折叠起来的分组（"dev" / "baud" / "link" / "view"）
    pub folded: Vec<String>,
    pub serial_link_open: bool,
    /// 设置的版本号，用来迁移旧默认值
    pub rev: u32,
    /// 是否已经按黄金比例摆过窗口（只在第一次启动时做）
    /// 发送匿名使用统计（设备随机 ID、版本、系统、语言、使用时长、页面打开次数）
    pub telemetry: bool,
    /// 已经提示过一次「会发送匿名统计」
    pub telemetry_noticed: bool,
    /// 社区里已经看过的最新公告
    pub seen_notice: i64,
    pub groups: Vec<CmdGroup>,
    pub cur_group: usize,
    pub cmd_panel: bool,
    protocol_command_panels: [bool; sess::SLOTS - 1],
    /// 终端模式（键盘直通设备）还是日志模式
    pub terminal: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    serial_del_ports: std::collections::BTreeSet<String>,
    /// 当前显示的连接方式（串口 / TCP / UDP / MQTT / BLE / WebSocket）
    pub transport: Transport,
    /// TCP 工具是客户端还是服务器
    pub tcp_mode: Transport,
    pub net: NetConfig,
    mqtt_last: String,
    pub code: CodeSettings,
    pub git: GitSettings,
    pub shell: ShellSettings,
    /// 界面语言："auto" 跟随系统
    pub lang: String,
    pub auto_update: bool,
    /// 用户选择跳过的版本，不再提示
    pub skip_version: String,
    /// 主题："system" 跟随系统 / "dark" / "light"
    pub theme: String,
    pub material: Material,
    pub density: Density,
    pub reduce_motion: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    scenes: Vec<studio::Scene>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    local_ai_projects: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ai_code_local: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ai_logs_local: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ai_attachments_local: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ai_ids_local: Vec<PathBuf>,
    #[serde(skip_serializing_if = "identity::Identities::is_empty")]
    identities: identity::Identities,
    /// 用户改过的快捷键
    pub keys: Overrides,
    #[serde(skip_serializing)]
    desktop_keys: LegacyDesktopKeys,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    command_shortcuts: Vec<crate::keymap::CommandShortcut>,
    /// 快捷键方案
    pub key_scheme: crate::keymap::Scheme,
    /// 复制日志时带上时间戳
    pub copy_ts: bool,
    /// 界面缩放（1.0 = 100%）
    pub ui_scale: f32,
    /// 命令面板最近用过的命令
    pub recent_cmds: Vec<String>,
    /// 时间戳后面显示和上一行的时间差
    pub show_delta: bool,
    /// 日志计时的两个关键字
    pub timing_a: String,
    pub timing_b: String,
    pub timing_re: bool,
    pub rules: Vec<logx::Rule>,
    pub frame: logx::FrameCfg,
    /// 录制分段：单卷大小（MiB）及分钟数（0 = 不限）
    pub rec_split_mb: u32,
    pub rec_split_min: u32,
    pub auto_record_serial: bool,
    pub auto_record_dir: PathBuf,
    /// 端口别名：端口名 → 显示的名字
    pub aliases: std::collections::BTreeMap<String, String>,
    /// 双口监听的第二个串口（空 = 不监听）
    pub sniff_port: String,
    /// 串口转 TCP 的端口
    pub bridge_port: u16,
    pub reset: serialx::ResetKind,
    /// 当前配置方案的名字
    pub profile: String,
    pub triggers: Vec<dock::Trigger>,
    pub scripts: Vec<dock::Script>,
    /// 右侧面板的标签：0 命令 1 应答 2 脚本
    pub dock_tab: u8,
    pub plot: plot::PlotCfg,
    labs: std::collections::BTreeMap<String, lab::Config>,
    /// 侧边栏选了「API」标签（HTTP 接口调试），这时主区域换成请求编辑器
    pub api_mode: bool,
    pub api: crate::api::ApiSettings,
    pub mb: dbgtools::MbCfg,
    /// 工具箱页的配置
    pub tb: toolbox::ToolboxCfg,
    /// 比较页
    pub cmp: crate::compareview::CompareSettings,
    /// HEX 发送时自动追加的校验
    pub send_check: crate::checksum::Check,
    /// 命令栏多行模式；逐行发送时每行之间的间隔
    pub multiline: bool,
    pub line_by_line: bool,
    pub line_gap_ms: u32,
    /// 副页面和工作台
    pub work: work::WorkCfg,
}

// Read the old desktop settings so they can be migrated to QCCOM's inputs.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct LegacyDesktopKeys {
    right_paste: bool,
    commands: Vec<crate::keymap::CommandShortcut>,
}

impl Settings {
    fn backspace_port(&self) -> std::borrow::Cow<'_, str> {
        if cfg!(windows) {
            self.port.trim_start_matches(r"\\.\").to_ascii_uppercase().into()
        } else {
            self.port.as_str().into()
        }
    }

    fn serial_backspace(&self) -> Option<crate::termview::SerialBackspace> {
        use crate::termview::SerialBackspace::{Bs, Del};
        (self.transport == Transport::Serial).then(|| if self.serial_del_ports.contains(self.backspace_port().as_ref()) { Del } else { Bs })
    }

    fn toggle_serial_backspace(&mut self) {
        let port = self.backspace_port().into_owned();
        if !self.serial_del_ports.remove(&port) {
            self.serial_del_ports.insert(port);
        }
    }

    fn commands_open(&self) -> bool {
        match sess::slot_of(self.transport) {
            0 => self.cmd_panel,
            slot => self.protocol_command_panels[slot - 1],
        }
    }

    fn show_commands(&mut self, visible: bool) {
        match sess::slot_of(self.transport) {
            0 => self.cmd_panel = visible,
            slot => self.protocol_command_panels[slot - 1] = visible,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: String::new(),
            cfg: PortConfig::default(),
            encoding: Encoding::Utf8,
            view: ViewMode::Text,
            show_ts: true,
            show_ln: true,
            show_tx: true,
            ansi: true,
            level_color: true,
            log_preset: LogPreset::None,
            min_level: Level::None,
            log_tags: Default::default(),
            auto_reconnect: true,
            follow_new_port: true,
            line_ending: LineEnding::CrLf,
            hex_send: false,
            send_buttons: vec![QuickCmd::default(); 2],
            wrap_log: false,
            simple_serial: true,
            shell_menu_noticed: false,
            tour_seen: false,
            history: vec![],
            keywords: String::new(),
            keyword_colors: BTreeMap::new(),
            max_lines: 100_000,
            font_size: 13.0,
            fonts: Default::default(),
            frame_gap_ms: 0,
            dtr: true,
            rts: false,
            repeat_ms: DEFAULT_REPEAT_MS,
            sidebar: true,
            advanced_open: false,
            folded: vec![],
            serial_link_open: false,
            bg: Default::default(),
            rev: SETTINGS_REV,
            telemetry: true,
            telemetry_noticed: false,
            seen_notice: 0,
            groups: default_groups(),
            cur_group: 0,
            cmd_panel: true,
            protocol_command_panels: [false; sess::SLOTS - 1],
            terminal: false,
            serial_del_ports: Default::default(),
            transport: Transport::Serial,
            tcp_mode: Transport::TcpClient,
            net: NetConfig::default(),
            mqtt_last: String::new(),
            code: CodeSettings::default(),
            git: GitSettings::default(),
            shell: ShellSettings::default(),
            lang: "auto".into(),
            auto_update: true,
            skip_version: String::new(),
            theme: "system".into(),
            material: Material::default(),
            density: Density::default(),
            reduce_motion: false,
            scenes: Vec::new(),
            local_ai_projects: Vec::new(),
            ai_code_local: Vec::new(),
            ai_logs_local: Vec::new(),
            ai_attachments_local: Vec::new(),
            ai_ids_local: Vec::new(),
            keys: Overrides::new(),
            desktop_keys: Default::default(),
            command_shortcuts: Vec::new(),
            key_scheme: Default::default(),
            copy_ts: false,
            ui_scale: 1.0,
            recent_cmds: Vec::new(),
            show_delta: false,
            timing_a: String::new(),
            timing_b: String::new(),
            timing_re: false,
            rules: vec![],
            frame: Default::default(),
            rec_split_mb: crate::record::DEFAULT_SPLIT_MIB,
            rec_split_min: 0,
            auto_record_serial: false,
            auto_record_dir: PathBuf::new(),
            aliases: Default::default(),
            identities: Default::default(),
            sniff_port: String::new(),
            bridge_port: 7000,
            reset: serialx::ResetKind::Dtr,
            profile: String::new(),
            triggers: vec![],
            scripts: vec![],
            dock_tab: 0,
            plot: Default::default(),
            labs: Default::default(),
            api_mode: false,
            api: Default::default(),
            mb: Default::default(),
            tb: Default::default(),
            cmp: Default::default(),
            send_check: Default::default(),
            multiline: false,
            line_by_line: false,
            line_gap_ms: DEFAULT_LINE_GAP_MS,
            work: Default::default(),
        }
    }
}

fn kw_colors() -> [Color32; 6] {
    [VIOLET(), WARN(), ink(Color32::from_rgb(0xf4, 0x72, 0xb6)), DEBUG(), ink(Color32::from_rgb(0xfb, 0x92, 0x3c)), ACCENT()]
}

const RATE_HISTORY: usize = 60;
const MIN_LOG_PANE_WIDTH: f32 = 380.0;

/// 左侧活动栏切换的页面：调试（串口/网络）、代码查看、Git
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Debug,
    Code,
    Git,
    Compare,
    Tools,
    Settings,
    /// 社区：需求投票、求助、分享、公告
    Community,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum DebugDrawer {
    Devices,
    Commands,
}

/// 自动更新的界面状态
enum Upd {
    Idle,
    Checking { manual: bool },
    Available(Release),
    Downloading(Release, u64, u64),
    Ready(Release, tempfile::TempPath),
    Failed(Release, String),
}

const SETTINGS_REV: u32 = 2;

mod apiview;
mod auto_record;
mod blex;
mod dbgtools;
mod diagnostics;
mod dock;
mod frame_time;
mod identity;
mod lab;
mod log_tags;
mod log_wrap;
mod logx;
mod minitools;
mod mqtt_ui;
mod nav;
mod palette;
mod plot;
mod prefs;
mod preview_ui;
mod send_preview;
mod serialx;
mod sess;
mod sshfiles;
mod sshview;
pub(crate) mod studio;
pub(crate) mod toolbox;
mod toolbox2;
mod toolbox3;
mod toolbox4;
mod toolbox5;
mod tour;
mod work;
mod workui;

/// 日志里按字选择的范围：(行号, 字符位置)，字符位置按这一行显示出来的文字计（含时间戳等前缀）
#[derive(Clone, Copy, PartialEq)]
struct TSel {
    a: (u64, usize),
    b: (u64, usize),
    drag: bool,
}

impl TSel {
    fn ordered(&self) -> ((u64, usize), (u64, usize)) {
        if self.a <= self.b {
            (self.a, self.b)
        } else {
            (self.b, self.a)
        }
    }
}

pub struct App {
    s: Settings,
    buf: LogBuf,
    tag_state: log_tags::TagState,
    tag_patterns: Vec<(usize, logx::Matcher)>,
    tag_editor: Option<log_tags::Editor>,
    recording_jobs: Vec<auto_record::RecordingJob>,
    ports: Vec<PortEntry>,
    ports_seen: bool,
    port_updates: Receiver<Vec<PortEntry>>,
    /// 命令行指定的端口（比如 Linux 的 /dev/pts/3 虚拟串口，系统扫描不到）
    extra_port: Option<String>,
    evt_tx: Sender<Evt>,
    evt_rx: Receiver<Evt>,
    ctx: egui::Context,

    conn: Option<Connection>,
    conn_gen: u64,
    connected: Option<String>,
    connected_at: Option<Instant>,
    autobaud: Option<u32>,
    reconnect: Option<(String, Instant)>,
    last_error: Option<String>,

    paused: bool,
    pause_buf: Vec<u8>,
    auto_scroll: bool,

    search: String,
    filter_only: bool,
    keywords: Vec<(String, Color32)>,
    view_ids: VecDeque<u64>,
    view_checked: u64,
    view_dirty: bool,
    view_hides_samples: bool,
    search_hit: Option<u64>,
    scroll_to: Option<u64>,
    focus_search: bool,
    focus_send: bool,
    send_button_edit: Option<(usize, QuickCmd)>,
    /// 选中的行（锚点, 终点），绝对行号
    sel: Option<(u64, u64)>,
    /// 按字选中的文字
    tsel: Option<TSel>,
    /// 拖选到日志区边缘时每帧滚动的距离
    drag_scroll: f32,
    wrap_index: log_wrap::WrapIndex,
    log_scroll_y: f32,
    log_top: Option<(u64, f32)>,

    send_text: String,
    hist_pos: Option<usize>,
    repeat: bool,
    last_repeat: Instant,
    classic_commands: bool,
    baud_text: String,

    rx_bytes: u64,
    tx_bytes: u64,
    rate: f64,
    rate_acc: u64,
    rate_t: Instant,
    rate_hist: VecDeque<f32>,

    toast: Option<(String, Color32, Instant)>,
    logo: egui::TextureHandle,
    cmd_ui: CmdPanel,
    api: apiview::ApiUi,
    /// 蓝牙后台线程，第一次切到 BLE 标签时才启动
    ble: Option<crate::ble::Hub>,
    ble_filter: String,
    /// 整组依次发送的队列：(组, 剩余数据, 下一条的时间)
    seq: Option<(usize, VecDeque<sess::QueuedSend>, Instant)>,
    last_rx_at: Option<Instant>,
    last_tx_at: Option<Instant>,
    at_bottom: bool,
    jump_bottom: bool,
    /// 滚动条旁的概览标记：(缓存键, 算的时刻, 每格的标记位)
    ov: (u64, Instant, Vec<u8>),
    /// 中键自动滚动的锚点
    auto_anchor: Option<egui::Pos2>,
    /// 离开底部那一刻的总行数（「回到最新」上显示新增多少行）
    bottom_total: Option<u64>,
    /// Ctrl+G 跳到时间的输入框
    goto_time: Option<String>,

    /// 串口终端模式
    tv: TermView,

    /// TCP 服务器当前的客户端数
    peers: Option<usize>,
    /// 网络连接的自动重连是静默尝试（失败不刷屏）
    quiet_open: bool,
    sub_input: String,
    mq: mqtt_ui::Panel,

    page: Page,
    tour: Option<Box<tour::Guide>>,
    code: CodeView,
    gitv: GitView,
    cmpv: crate::compareview::CompareView,
    /// 电路页（第一次打开时才创建）
    circ: Option<Box<crate::circuitview::CircuitView>>,
    /// 社区页
    comm: crate::community::Community,
    diagnostics: diagnostics::DiagnosticsUi,
    frame_times: frame_time::FrameTimes,
    /// 其他进程转来的打开 / 比较请求（系统右键菜单）
    fwd: Option<std::sync::Arc<std::sync::Mutex<Vec<crate::shellint::Req>>>>,
    /// 比较页有未保存修改时第一次关窗口被拦下，再关一次就直接退出
    close_anyway: bool,
    /// 底部的命令行终端面板
    shells: Shells,
    upd: Upd,
    upd_tx: Sender<UpdEvt>,
    upd_rx: Receiver<UpdEvt>,
    /// 启动后多久自动检查更新
    upd_check_at: Option<Instant>,
    upd_card: bool,

    km: Keymap,
    palette: Option<palette::Palette>,
    prefs: prefs::Prefs,
    /// 上一次的工程文件夹（共享目录是否跟着换用）
    last_project: String,
    workspace_focused: bool,
    /// 打开设置前所在的页面（关闭设置时回去）
    prev_page: Page,
    nav: nav::Nav,
    startup_window_frames: u8,
    /// 命令面板选中后、需要下一帧在对应页面执行的命令
    pending_acts: Vec<Act>,
    bitcalc: crate::tools::BitCalc,
    tb: toolbox::ToolboxUi,

    // ---- v1.0 调试增强
    rules_rt: Vec<logx::RuleRt>,
    marker_n: u32,
    replay: Option<logx::Replay>,
    log_load: logx::LogLoader,
    stats: logx::Stats,
    wins: logx::Wins,
    mini: minitools::Mini,
    dock: dock::Dock,
    mb: dbgtools::Mb,
    xf: dbgtools::Xf,
    calc: dbgtools::Calc,
    plot: plot::Plot,
    ai: lab::Ai,
    studio: studio::Studio,
    /// 串口输入信号线 [CTS, DSR, RI, CD]
    signals: Option<[bool; 4]>,
    sniff: serialx::Sniff,
    bridge: Option<crate::bridge::Bridge>,
    /// 串口暂时让给了终端里的命令（烧录等），命令跑完自动重新打开
    lent: Option<serialx::Lent>,
    serial_ui: serialx::SerialUi,
    /// AT 助手提示里选中的一项
    at_sel: usize,
    /// 命令行指定、启动后要打开 / 回放的日志
    open_log: Option<(PathBuf, bool)>,
    /// 停在后台的其它连接（当前连接所在的槽位为 None）
    sessions: Vec<Option<sess::Sess>>,
    session_slot: usize,
    session_unread: bool,
    serial_tabs: Vec<usize>,
    selected_serial: usize,
    serial_opened: bool,
    /// 正在处理后台连接（不驱动 Modbus / 文件传输这些只属于当前连接的工具）
    bg: bool,
    /// 调试页画在副页面里：标题栏换成连接下拉、少放几个按钮
    compact_header: bool,
    debug_narrow: bool,
    debug_drawer: Option<DebugDrawer>,
    /// 副页面和工作台
    work: work::Work,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<String>, startup: Vec<crate::shellint::Req>) -> Self {
        // 先按系统语言，这样第一次启动生成的默认快捷命令等也是对应语言
        i18n::apply("auto");
        let mut s: Settings = cc.storage.and_then(|st| eframe::get_value(st, eframe::APP_KEY)).unwrap_or_default();
        if s.rev < 2 {
            // v0.2 之前默认保留 20 万行，现在改为 10 万行以节省内存
            if s.max_lines == 200_000 {
                s.max_lines = 100_000;
            }
            s.rev = SETTINGS_REV;
        }
        if !crate::preview::is_workbench() {
            s.theme = shared_mode();
        }
        i18n::apply(&s.lang);
        #[cfg(windows)]
        if crate::instance() == 1 && crate::preview::is_workbench() {
            crate::jump::register();
        }
        Self::with_settings(cc, s, args, startup)
    }

    fn with_settings(cc: &eframe::CreationContext<'_>, mut s: Settings, args: Vec<String>, startup: Vec<crate::shellint::Req>) -> Self {
        update::cleanup();
        let standalone = !crate::preview::is_workbench();
        if standalone {
            s.auto_update = false;
            s.telemetry = false;
        }
        serialx::recover_missing_profile(&mut s);
        let just_updated = args.iter().any(|a| a == "--updated");
        // --open 文件 / --replay 文件：启动后打开或回放日志
        let mut open_log = None;
        let mut extra_port = None;
        // 参数是文件夹：在代码页打开这个工程（qccom ~/fw）
        let mut open_dir = None;
        // --file / --project / --compare 和已有文件的参数由 main 交给 shellint 处理
        let mut it = args.into_iter();
        let mut in_req = false;
        while let Some(a) = it.next() {
            match a.as_str() {
                "--open" | "--replay" => open_log = it.next().map(|p| (PathBuf::from(p), a == "--replay")),
                "--file" | "--project" | "--compare" => in_req = true,
                _ if a.starts_with("--") => in_req = false,
                _ if in_req || std::path::Path::new(&a).is_file() => {}
                _ if std::path::Path::new(&a).is_dir() => open_dir = Some(PathBuf::from(&a)),
                _ if extra_port.is_none() => extra_port = Some(a),
                _ => {}
            }
        }
        if let Some(p) = &extra_port {
            s.port = p.clone();
        }
        // 调试页只放串口，网络连接都在工具箱里；启动时先显示串口
        if s.transport == Transport::TcpServer {
            s.tcp_mode = Transport::TcpServer;
        }
        s.transport = Transport::Serial;
        s.api_mode = false;
        let (upd_tx, upd_rx) = mpsc::channel();
        let code = CodeView::new(std::mem::take(&mut s.code));
        let last_project = code.s.root.clone();
        let gitv = GitView::new(std::mem::take(&mut s.git), cc.egui_ctx.clone());
        let cmpv = crate::compareview::CompareView::new(std::mem::take(&mut s.cmp));
        // Direct file/port requests and independent tool windows go straight to work.
        let show_tour = !standalone && !s.tour_seen && open_dir.is_none() && open_log.is_none() && extra_port.is_none() && startup.is_empty() && crate::instance() == 1;
        let wait_for_notice = show_tour && s.telemetry && !s.telemetry_noticed;
        crate::hub::set_enabled(s.telemetry && !wait_for_notice);
        if !standalone && !wait_for_notice {
            crate::hub::start_telemetry();
        }
        let mut comm = crate::community::Community::default();
        comm.seen_notice = s.seen_notice;
        let mut shell_s = std::mem::take(&mut s.shell);
        let legacy = std::mem::take(&mut s.desktop_keys);
        shell_s.right_click_paste |= legacy.right_paste;
        if s.command_shortcuts.is_empty() {
            s.command_shortcuts = legacy.commands;
        }
        shell_s.open = false; // 启动时不自动开 shell
        let shells = Shells::new(shell_s);
        let auto_update = s.auto_update;
        let km = Keymap::with_scheme(&s.keys, s.key_scheme);
        if (s.ui_scale - 1.0).abs() > 0.01 {
            cc.egui_ctx.set_zoom_factor(s.ui_scale);
        }
        set_font_preferences(&cc.egui_ctx, &s.fonts);
        set_material(s.material);
        set_density(s.density, s.reduce_motion);
        apply(&cc.egui_ctx, s.font_size, &s.theme);
        code.s.colors.apply();
        let (evt_tx, evt_rx) = mpsc::channel();
        let (port_tx, port_updates) = mpsc::channel();
        serial::spawn_port_scanner(extra_port.clone(), port_tx, cc.egui_ctx.clone());
        let mut buf = LogBuf::new(s.max_lines);
        buf.frame_gap_ms = s.frame_gap_ms;
        let mut app = Self {
            baud_text: s.cfg.baud.to_string(),
            tour: show_tour.then(|| Box::new(tour::Guide::new(true))),
            s,
            buf,
            tag_state: Default::default(),
            tag_patterns: vec![],
            tag_editor: None,
            recording_jobs: Vec::new(),
            ports: vec![],
            ports_seen: false,
            port_updates,
            extra_port,
            evt_tx,
            evt_rx,
            ctx: cc.egui_ctx.clone(),
            conn: None,
            conn_gen: 0,
            connected: None,
            connected_at: None,
            autobaud: None,
            reconnect: None,
            last_error: None,
            paused: false,
            pause_buf: vec![],
            auto_scroll: true,
            search: String::new(),
            filter_only: false,
            keywords: vec![],
            view_ids: VecDeque::new(),
            view_checked: 0,
            view_dirty: true,
            view_hides_samples: false,
            search_hit: None,
            scroll_to: None,
            focus_search: false,
            focus_send: true,
            send_button_edit: None,
            sel: None,
            tsel: None,
            drag_scroll: 0.0,
            wrap_index: Default::default(),
            log_scroll_y: 0.0,
            log_top: None,
            send_text: String::new(),
            hist_pos: None,
            repeat: false,
            last_repeat: Instant::now(),
            classic_commands: false,
            rx_bytes: 0,
            tx_bytes: 0,
            rate: 0.0,
            rate_acc: 0,
            rate_t: Instant::now(),
            rate_hist: VecDeque::from(vec![0.0; RATE_HISTORY]),
            toast: None,
            logo: cc.egui_ctx.load_texture(
                "logo",
                egui::ColorImage::from_rgba_unmultiplied([96, 96], include_bytes!("../assets/logo96.rgba")),
                egui::TextureOptions::LINEAR,
            ),
            cmd_ui: CmdPanel::default(),
            api: Default::default(),
            ble: None,
            ble_filter: String::new(),
            seq: None,
            last_rx_at: None,
            last_tx_at: None,
            at_bottom: true,
            jump_bottom: false,
            ov: (0, Instant::now(), vec![]),
            auto_anchor: None,
            bottom_total: None,
            goto_time: None,
            tv: {
                let mut tv = TermView::new(("term-view", 0usize), 100, 30);
                tv.focus_req = true;
                tv
            },
            peers: None,
            quiet_open: false,
            sub_input: String::new(),
            mq: Default::default(),
            page: Page::Debug,
            code,
            gitv,
            cmpv,
            circ: None,
            comm,
            diagnostics: diagnostics::DiagnosticsUi::new(),
            frame_times: Default::default(),
            close_anyway: false,
            fwd: None,
            shells,
            upd: Upd::Idle,
            upd_tx,
            upd_rx,
            // 刚更新完的这次启动不再检查，避免服务器版本号没改时反复提示
            upd_check_at: (auto_update && !just_updated).then(|| Instant::now() + Duration::from_secs(3)),
            upd_card: false,
            km,
            palette: None,
            prefs: prefs::Prefs::default(),
            last_project,
            workspace_focused: true,
            prev_page: Page::Debug,
            nav: Default::default(),
            startup_window_frames: 2,
            pending_acts: Vec::new(),
            bitcalc: Default::default(),
            tb: Default::default(),
            rules_rt: vec![],
            marker_n: 0,
            replay: None,
            log_load: Default::default(),
            stats: Default::default(),
            wins: Default::default(),
            mini: Default::default(),
            dock: Default::default(),
            mb: Default::default(),
            xf: Default::default(),
            calc: Default::default(),
            plot: Default::default(),
            ai: Default::default(),
            studio: Default::default(),
            signals: None,
            sniff: Default::default(),
            bridge: None,
            lent: None,
            serial_ui: Default::default(),
            at_sel: 0,
            open_log,
            sessions: (0..sess::SLOTS).map(|_| None).collect(),
            session_slot: 0,
            session_unread: false,
            serial_tabs: vec![0],
            selected_serial: 0,
            serial_opened: false,
            bg: false,
            compact_header: false,
            debug_narrow: false,
            debug_drawer: None,
            work: Default::default(),
        };
        app.init_log_tags();
        app.parse_keywords();
        app.compile_rules();
        app.compile_triggers();
        app.apply_frame();
        // Migrate the legacy shared QoS once. Future publish settings never change subscriptions.
        let m = &mut app.s.net.mqtt;
        for topic in &m.subs {
            m.sub_qos.entry(topic.clone()).or_insert(m.qos.min(2));
        }
        app.mq.restore(m, &app.s.mqtt_last);
        let restore_main = !standalone && open_dir.is_none() && app.open_log.is_none() && app.extra_port.is_none() && startup.is_empty();
        app.restore_startup_workspace(restore_main);
        if let Some(d) = open_dir {
            app.code.open_root(d);
            app.set_page(Page::Code);
        }
        app.load_window_layout(cc.storage);
        if let Some(l) = crate::instance_listener() {
            crate::shellint::register_window(cc);
            app.fwd = Some(crate::shellint::listen(l, cc.egui_ctx.clone()));
        }
        for r in startup {
            app.handle_req(r);
        }
        if standalone {
            app.startup_window_frames = 0;
            match crate::preview::mode() {
                Some(crate::preview::Mode::Tool(tool)) => app.open_tool(tool),
                Some(crate::preview::Mode::Catalog) => app.tb.catalog_focus = true,
                _ => app.set_page(Page::Debug),
            }
        } else {
            app.restore_startup_dock();
        }
        if just_updated {
            app.toast(tf("已更新到 v{}", &[&env!("CARGO_PKG_VERSION")]), OK());
        } else if !app.code.recovery.is_empty() && app.page != Page::Code {
            app.toast(tf("有 {} 个上次没保存的文件可以恢复，到代码页处理", &[&app.code.recovery.len()]), WARN());
        }
        app
    }

    fn toast(&mut self, msg: impl Into<String>, color: Color32) {
        self.toast = Some((msg.into(), color, Instant::now()));
    }

    fn parse_keywords(&mut self) {
        let palette = logx::manual_palette();
        self.keywords = self
            .s
            .keywords
            .split([',', '，', ';', ' '])
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .enumerate()
            .map(|(i, k)| {
                let default = palette[i % palette.len()];
                let color = self.s.keyword_colors.get(&k.to_ascii_lowercase()).map_or(default, |color| color.resolve(&palette));
                (k.to_string(), color)
            })
            .collect();
        self.repaint_log_windows(&self.ctx);
    }

    // ------------------------------------------------------------ 串口

    fn connect(&mut self) {
        self.connect_inner(false);
    }

    /// quiet = 自动重连时的尝试，失败不刷屏
    fn connect_inner(&mut self, quiet: bool) {
        if self.s.transport != Transport::Serial {
            self.disconnect();
            self.conn_gen += 1;
            self.quiet_open = quiet;
            self.peers = None;
            if !quiet {
                self.buf.sys(tf("正在连接 {} …", &[&self.s.net.label(self.s.transport)]));
            }
            if self.s.transport == Transport::Ble {
                self.conn = self.ble_connect();
                return;
            }
            match net::open(self.conn_gen, self.s.transport, self.s.net.clone(), self.evt_tx.clone(), self.ctx.clone()) {
                Ok(c) => self.conn = Some(c),
                Err(e) => self.toast(e, ERR()),
            }
            return;
        }
        if self.s.port.is_empty() || !self.serial_port_present(&self.s.port) {
            self.toast(t("没有可用的串口"), WARN());
            return;
        }
        if self.lent.is_some() {
            if !quiet {
                self.toast(t("设备串口正在被其他任务使用"), WARN());
            }
            return;
        }
        if self.conn.is_none() && self.serial_port_busy(&self.s.port) {
            if !quiet {
                self.toast(t("该串口正在使用"), WARN());
            }
            return;
        }
        self.disconnect();
        self.conn_gen += 1;
        match serial::open(self.conn_gen, &self.s.port, self.s.cfg, self.s.dtr, self.s.rts, self.evt_tx.clone(), self.ctx.clone()) {
            Ok(c) => {
                self.conn = Some(c);
                self.quiet_open = quiet;
                self.last_error = None;
                self.signals = None;
            }
            Err(_) if quiet => {}
            Err(e) => {
                let msg = tf("打开 {} 失败：{}", &[&self.s.port, &e]);
                self.buf.sys(format!("✗ {msg}"));
                self.last_error = Some(msg.clone());
                self.toast(msg, ERR());
            }
        }
    }

    fn disconnect(&mut self) {
        self.disconnect_with(Cmd::Close);
    }

    fn disconnect_with(&mut self, cmd: Cmd) {
        self.retest_disconnected();
        self.drain_serial_recording();
        self.capture_closed(None);
        self.tv.cancel_preedit();
        self.receive_disconnected();
        self.plot.lab.reset_decoder();
        self.reconnect = None;
        if let Some(c) = self.conn.take() {
            if self.s.transport == Transport::Serial && self.connected.is_none() {
                // A cancelled driver open may still complete and enqueue events.
                self.conn_gen += 1;
            }
            let _ = c.cmd.send(cmd);
        }
        self.connected = None;
        self.connected_at = None;
        self.repeat = false;
        self.signals = None;
        if self.s.transport == Transport::Serial {
            self.close_sniff();
            self.stop_serial_recording();
        }
    }

    /// 收到数据（串口、TCP、回放都走这里）
    fn on_rx(&mut self, mut d: Vec<u8>) {
        self.studio.capture.receive(self.session_slot, self.conn_gen, self.connected_at, &d);
        self.note_rx(d.len());
        let consumed = self.receive_data(&d);
        if consumed == d.len() {
            return;
        }
        if consumed > 0 {
            d.drain(..consumed);
        }
        if let Some(data) = self.finish_ack_filter(d) {
            self.terminal_rx(data);
        }
    }

    fn terminal_rx(&mut self, d: Vec<u8>) {
        if self.s.transport == Transport::Serial
            && self.conn.is_some()
            && self.s.view == ViewMode::Text
            && !self.s.terminal
            && !self.plot.lab.binary_stream()
            && self.xf.run.is_none()
            && !self.receiving()
            && !self.s.port.starts_with(crate::circuit::simport::PREFIX)
            && self.stats.text_watch.observe(Instant::now(), &d)
            && self.stats.line_notice.is_none()
        {
            self.stats.line_notice = Some(t("接收文本持续异常，请检查波特率").to_owned());
        }
        self.instrument_rx(&d);
        // Never interpret binary float packets as terminal escape sequences.
        if !self.plot.lab.binary_stream() {
            let r = self.tv.feed(&d);
            // Keep scrollback for a later switch to Terminal, but random bytes
            // in a passive serial log must not elicit VT device replies.
            if !r.is_empty() && (self.s.transport != Transport::Serial || self.s.terminal) {
                self.send_raw(r);
            }
        }
        self.tools_rx(&d);
        if let Some(b) = self.bridge.as_ref().filter(|_| self.s.transport == Transport::Serial) {
            b.forward(&d);
        }
        self.append_rx(d);
    }

    fn note_rx(&mut self, len: usize) {
        self.rx_bytes += len as u64;
        self.last_rx_at = Some(Instant::now());
        self.rate_acc += len as u64;
    }

    fn append_rx(&mut self, d: Vec<u8>) {
        if self.paused {
            self.pause_buf.extend_from_slice(&d);
        } else {
            self.buf.push_rx(&d, self.s.encoding);
        }
    }

    fn auto_reconnect_changed(&mut self) {
        if !self.s.auto_reconnect {
            for slot in self.serial_tabs.clone() {
                self.with_session(slot, |app| {
                    app.reconnect = None;
                    app.sniff.reconnect = None;
                    app.quiet_open = false;
                    if let Some(quiet) = &mut app.sniff.opening_quiet {
                        *quiet = false;
                    }
                });
            }
        }
    }

    fn toggle_connect(&mut self) {
        if self.conn.is_some() || self.reconnect.is_some() {
            self.disconnect();
        } else {
            self.connect();
            if self.s.transport == Transport::Serial && self.s.terminal && self.conn.is_some() {
                self.tv.focus_req = true;
            }
        }
    }

    fn start_autobaud(&mut self) {
        if self.s.port.is_empty() || self.autobaud.is_some() {
            return;
        }
        self.disconnect();
        self.autobaud = Some(0);
        self.buf.sys(tf("正在自动识别 {} 的波特率，请让设备持续输出日志…", &[&self.s.port]));
        serial::spawn_autobaud(self.s.port.clone(), self.s.cfg, self.evt_tx.clone(), self.ctx.clone());
    }

    fn send_bytes(&mut self, data: Vec<u8>) {
        self.send_data(data, true);
    }

    /// 终端按键只计入发送统计。
    fn send_raw(&mut self, data: Vec<u8>) {
        self.send_data(data, false);
    }

    fn serial_open_pending(&self) -> bool {
        self.s.transport == Transport::Serial && self.conn.is_some() && self.connected.is_none()
    }

    fn can_send(&self) -> bool {
        self.conn.is_some() && !self.serial_open_pending() && !self.receiving()
    }

    fn send_data(&mut self, data: Vec<u8>, echo: bool) -> bool {
        if self.receiving() {
            return false;
        }
        self.write_connection(data, echo)
    }

    fn write_connection(&mut self, data: Vec<u8>, echo: bool) -> bool {
        if self.retest_busy() {
            self.toast(t("自动复测占用串口"), WARN());
            return false;
        }
        if self.serial_open_pending() {
            return false;
        }
        if data.is_empty() {
            return true;
        }
        if self.s.transport == Transport::Mqtt && !net::mqtt::valid_topic(&self.s.net.mqtt.pub_topic, false) {
            self.repeat = false;
            self.toast(t("发布主题不能为空或含有通配符"), WARN());
            return false;
        }
        if let Some(conn) = &self.conn {
            let sent = if echo && matches!(self.s.transport, Transport::TcpClient | Transport::TcpServer) {
                self.connected.is_some() && conn.cmd.send(Cmd::SendObserved(data)).is_ok()
            } else if echo {
                if conn.cmd.send(Cmd::Send(data.clone())).is_ok() {
                    self.record_tx(data);
                    return true;
                }
                false
            } else {
                let len = data.len();
                if conn.cmd.send(Cmd::Send(data)).is_ok() {
                    self.note_tx(len);
                    return true;
                }
                false
            };
            if !sent {
                self.toast(t("未连接"), WARN());
            }
            return sent;
        }
        self.toast(t("未连接"), WARN());
        false
    }

    fn note_tx(&mut self, len: usize) {
        self.tx_bytes += len as u64;
        self.last_tx_at = Some(Instant::now());
    }

    fn record_tx(&mut self, data: Vec<u8>) {
        self.note_tx(data.len());
        self.buf.push_line(Dir::Tx, data, self.s.encoding);
    }

    fn send_input(&mut self, from_timer: bool) {
        let packets = match self.prepare_input(&self.send_text) {
            Ok(packets) => packets,
            Err(error) => {
                self.repeat = false;
                self.toast(error, ERR());
                return;
            }
        };
        if !from_timer && !self.send_text.is_empty() {
            self.remember(self.send_text.clone());
        }
        self.hist_pos = None;
        match packets {
            send_preview::Packets::Single(data) => self.send_bytes(data),
            send_preview::Packets::Lines(lines) => self.queue_input_lines(lines),
        }
    }

    /// 命令栏的一段文字 → 要发的字节（HEX 模式自动加校验，文本模式加换行符）
    fn encode_input(&self, text: &str) -> Result<Vec<u8>, String> {
        if self.s.hex_send {
            let mut d = parse_hex(text)?;
            let c = self.s.send_check.bytes(&d);
            d.extend_from_slice(&c);
            Ok(d)
        } else {
            let mut d = self.s.encoding.encode(text);
            d.extend_from_slice(self.line_ending().bytes());
            Ok(d)
        }
    }

    fn remember(&mut self, text: String) {
        self.s.history.retain(|h| h != &text);
        self.s.history.push(text);
        if self.s.history.len() > 100 {
            self.s.history.remove(0);
        }
    }

    /// MQTT 每条消息本身就是一包，默认不加换行
    fn line_ending(&self) -> LineEnding {
        self.s.line_ending.for_transport(self.s.transport)
    }

    fn send_quick(&mut self, c: &QuickCmd) {
        match self.prepare_quick(c) {
            Ok(packet) => {
                self.dispatch_queued(packet);
            }
            Err(error) => self.toast(error, ERR()),
        }
    }

    fn send_group(&mut self, gi: usize) {
        let Some(g) = self.s.groups.get(gi) else { return };
        let mut q = VecDeque::new();
        for c in &g.cmds {
            match self.prepare_quick(c) {
                Ok(d) => q.push_back(d),
                Err(e) => {
                    self.toast(tf("「{}」{}", &[&c.name, &e]), ERR());
                    return;
                }
            }
        }
        self.seq = Some((gi, q, Instant::now()));
    }

    fn handle_events(&mut self) {
        self.process_events(false);
    }

    // An unplug scan, manual stop, or tab close may run before this frame's
    // serial events. Finish the queued prefix while its generation and writer
    // are still active. A marker avoids chasing a continuously sending device.
    fn drain_serial_recording(&mut self) {
        if self.s.transport != Transport::Serial || self.conn.is_none() {
            return;
        }
        let opening = self.connected.is_none() && self.s.auto_record_serial;
        if (opening || self.buf.recording_path().is_some() || self.studio.capture.bound_to(self.session_slot, self.conn_gen)) && self.evt_tx.send(Evt::RecordingBoundary).is_ok() {
            self.process_events(true);
        }
    }

    fn process_events(&mut self, draining: bool) {
        self.configure_recording();
        let started = Instant::now();
        let accept_serial_data = draining || self.s.transport != Transport::Serial || self.serial_port_present(&self.s.port);
        for index in 0.. {
            if !draining && (index >= 128 || started.elapsed() >= Duration::from_millis(4)) {
                break;
            }
            let Ok(e) = self.evt_rx.try_recv() else { return };
            match e {
                Evt::RecordingBoundary => return,
                Evt::Opened(gen, name) if self.is_sniff_gen(gen) && self.sniff.conn.is_some() => {
                    self.sniff.opening_quiet = None;
                    self.buf.sys(tf("监听口 B：{}（显示为 B ›）", &[&name]));
                }
                Evt::Opened(gen, name) if gen == self.conn_gen && self.conn.is_some() => {
                    if self.s.transport == Transport::Serial {
                        self.start_serial_recording(&name);
                        self.connected = Some(name.clone());
                        self.connected_at = Some(Instant::now());
                        self.capture_reopened(&name);
                        self.serial_opened = true;
                        self.stats = Default::default();
                        if !self.s.sniff_port.is_empty() {
                            self.open_sniff();
                        }
                        let c = self.s.cfg;
                        self.buf.sys(tf("已连接 {}  {} {}", &[&name, &c.baud, &c.short()]));
                        if name.starts_with(crate::circuit::simport::PREFIX) {
                            self.work.sim_opened = true;
                        }
                    } else {
                        self.buf.sys(tf("✓ 已连接 {}", &[&name]));
                        self.connected = Some(name);
                        self.connected_at = Some(Instant::now());
                        self.last_error = None;
                        self.reconnect = None;
                    }
                }
                Evt::Sys(m) => self.buf.sys(m),
                Evt::Peers(n) => self.peers = Some(n),
                Evt::Packet(tag, d) => {
                    if self.s.transport == Transport::Mqtt {
                        self.retest_mqtt(&tag, &d);
                        self.mq.received(&tag);
                    }
                    self.rx_bytes += d.len() as u64;
                    self.last_rx_at = Some(Instant::now());
                    self.rate_acc += d.len() as u64;
                    self.instrument_rx(&d);
                    let bytes = d.as_slice();
                    // 每包一行，前面带上来源（MQTT 主题 / UDP 对方地址）
                    let mut line = self.s.encoding.encode(&format!("\x1b[36m[{tag}]\x1b[0m "));
                    let end = bytes.iter().rposition(|&b| b != b'\r' && b != b'\n').map_or(0, |i| i + 1);
                    line.extend_from_slice(&bytes[..end]);
                    line.push(b'\n');
                    self.tv.feed(&line);
                    self.tv.feed(b"\r");
                    if self.paused {
                        self.pause_buf.extend_from_slice(&line);
                    } else {
                        self.buf.close_open();
                        self.buf.push_rx(&line, self.s.encoding);
                    }
                }
                Evt::Opened(..) => {}
                Evt::Data(gen, d) if gen == self.conn_gen && accept_serial_data => {
                    self.retest_rx(&d);
                    self.on_rx(d);
                }
                Evt::Data(..) => {}
                Evt::Sent(gen, d) if gen == self.conn_gen && accept_serial_data => self.record_tx(d),
                Evt::Sent(..) => {}
                Evt::RetestSent(gen, d, permit) if gen == self.conn_gen && accept_serial_data => {
                    self.retest_sent(&d, &permit);
                    self.record_tx(d);
                }
                Evt::RetestSent(..) => {}
                Evt::DataB(gen, d) if self.is_sniff_gen(gen) && accept_serial_data => self.on_sniff_data(d),
                Evt::DataB(..) => {}
                Evt::DriverFault(gen, flags, at) => {
                    if gen == self.conn_gen && self.conn.is_some() {
                        self.capture_driver(flags, at);
                    }
                }
                Evt::LineNotice(gen, message) => {
                    if gen == self.conn_gen && self.conn.is_some() {
                        self.stats.line_notice = Some(message);
                    } else if self.is_sniff_gen(gen) && self.sniff.conn.is_some() {
                        self.toast(format!("{} · {message}", self.s.sniff_port), WARN());
                    }
                }
                Evt::Signals(gen, sig) => {
                    if gen == self.conn_gen {
                        self.signals = Some(sig);
                    }
                }
                Evt::Closed(gen, reason) if self.is_sniff_gen(gen) => {
                    if self.sniff.conn.take().is_some() {
                        self.flush_sniff();
                        let opening = self.sniff.opening_quiet.take();
                        if let Some(e) = reason {
                            if let Some(quiet) = opening {
                                if quiet {
                                    self.sniff.reconnect = Some(Instant::now());
                                } else {
                                    self.buf.sys(tf("✗ 打开监听口 B {} 失败：{}", &[&self.s.sniff_port, &e]));
                                    self.toast(tf("监听口 B 打开失败：{}", &[&e]), ERR());
                                }
                                continue;
                            }
                            if self.s.auto_reconnect && self.conn.is_some() {
                                self.sniff.reconnect = Some(Instant::now());
                            }
                            self.buf.sys(tf("✗ 监听口 B 断开：{}", &[&e]));
                        }
                    }
                }
                Evt::Closed(gen, reason) => {
                    if gen != self.conn_gen || (self.s.transport == Transport::Serial && self.conn.is_none()) {
                        continue;
                    }
                    self.capture_closed(reason.as_deref());
                    self.retest_disconnected();
                    let was_open = self.connected.is_some();
                    let net = self.s.transport != Transport::Serial;
                    if !net {
                        self.close_sniff();
                        self.stop_serial_recording();
                    }
                    let name = self.connected.take().unwrap_or_else(|| if net { self.s.net.label(self.s.transport) } else { self.s.port.clone() });
                    self.tv.cancel_preedit();
                    self.receive_disconnected();
                    self.conn = None;
                    self.connected_at = None;
                    self.repeat = false;
                    self.peers = None;
                    match reason {
                        Some(err) if !was_open => {
                            if self.quiet_open {
                                self.reconnect = Some((name, Instant::now()));
                            } else if !net {
                                let msg = tf("打开 {} 失败：{}", &[&name, &err]);
                                self.buf.sys(format!("✗ {msg}"));
                                self.last_error = Some(msg.clone());
                                self.toast(msg, ERR());
                            } else {
                                self.buf.sys(format!("✗ {err}"));
                                self.toast(err.clone(), ERR());
                                self.last_error = Some(err);
                            }
                        }
                        Some(err) if net => {
                            self.buf.sys(tf("✗ {} 连接中断：{}", &[&name, &err]));
                            self.last_error = Some(err);
                            if self.s.auto_reconnect {
                                self.buf.sys(t("3 秒后自动重连…"));
                                self.reconnect = Some((name, Instant::now()));
                            }
                        }
                        None => self.buf.sys(tf("已断开 {}", &[&name])),
                        Some(err) => {
                            self.buf.sys(tf("✗ {} 连接中断：{}", &[&name, &err]));
                            self.last_error = Some(err);
                            if self.s.auto_reconnect {
                                self.buf.sys(t("等待设备重新出现，自动重连中…"));
                                self.reconnect = Some((name, Instant::now()));
                            }
                        }
                    }
                }
                Evt::AutoBaudProgress(b) => self.autobaud = Some(b),
                Evt::AutoBaudDone(r) => {
                    self.autobaud = None;
                    match r {
                        Ok((baud, score)) => {
                            self.s.cfg.baud = baud;
                            self.baud_text = baud.to_string();
                            self.buf.sys(tf("✓ 识别到波特率 {}（置信度 {}%）", &[&baud, &format!("{:.0}", score * 100.0)]));
                            self.toast(tf("波特率 {}", &[&baud]), OK());
                            self.connect();
                        }
                        Err(e) => {
                            self.buf.sys(tf("✗ 自动识别失败：{}", &[&e]));
                            self.toast(t("自动识别失败"), ERR());
                        }
                    }
                }
            }
        }
        self.ctx.request_repaint();
    }

    fn on_ports(&mut self, list: Vec<PortEntry>) {
        let new: Vec<_> = list
            .iter()
            .filter(|p| !self.ports.iter().any(|o| sess::serial_name_eq(&o.name, &p.name)))
            .map(|p| p.name.clone())
            .collect();
        let first_scan = !self.ports_seen;
        self.ports_seen = true;
        if !first_scan {
            let old = std::mem::take(&mut self.ports);
            self.note_plugs(&old, &list);
        }
        self.ports = list;
        self.reconcile_missing_serial_ports(first_scan);
        self.with_slot(0, |app| app.select_after_port_scan(first_scan, &new));
    }

    fn paint_toast(&mut self, ctx: &egui::Context) {
        if let Some((msg, col, at)) = self.toast.clone() {
            let age = at.elapsed().as_secs_f32();
            if age > 3.0 {
                self.toast = None;
            } else {
                let a = (3.0 - age).min(1.0) * (age * 6.0).min(1.0);
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(Align2::RIGHT_BOTTOM, vec2(-28.0, -86.0 - (1.0 - (age * 6.0).min(1.0)) * 8.0))
                    .interactable(false)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        let r = egui::Frame::new()
                            .fill(BG2().gamma_multiply(a))
                            .stroke(st(1.0, LINE_HI().gamma_multiply(a)))
                            .corner_radius(R_CARD)
                            .shadow(epaint::Shadow {
                                offset: [0, 6],
                                blur: 20,
                                spread: 0,
                                color: shade((160.0 * a) as u8),
                            })
                            .inner_margin(egui::Margin {
                                left: 16,
                                right: 16,
                                top: 9,
                                bottom: 9,
                            })
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).color(TEXT().gamma_multiply(a)));
                            })
                            .response
                            .rect;
                        ui.painter()
                            .rect_filled(Rect::from_min_size(r.min + vec2(0.0, 8.0), vec2(3.0, r.height() - 16.0)), 1.5, col.gamma_multiply(a));
                    });
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    fn update_connections(&mut self) {
        while let Ok(ports) = self.port_updates.try_recv() {
            self.on_ports(ports);
        }
        self.tick_background();
        self.handle_events();
        self.tick();
        self.poll_recordings();
        self.scan_log_tick();
        self.link_tick();
    }

    fn select_after_port_scan(&mut self, first_scan: bool, new: &[String]) {
        let empty_log = self.buf.total() == self.buf.dropped;
        if !first_scan {
            for name in new {
                let owner = self.serial_tabs.iter().copied().find(|&slot| sess::serial_name_eq(self.serial_port_for(slot), name));
                self.with_session(owner.unwrap_or(self.session_slot), |app| app.buf.sys(tf("检测到串口 {}", &[name])));
            }
        }
        if self.conn.is_some() || self.autobaud.is_some() || self.reconnect.is_some() || !self.serial_port_present(&self.s.port) || new.iter().any(|p| sess::serial_name_eq(p, &self.s.port)) {
            return;
        }
        let free = |name: &str| !self.serial_port_busy(name) && !self.serial_tabs.iter().any(|&slot| slot != self.session_slot && sess::serial_name_eq(self.serial_port_for(slot), name));
        if !first_scan && self.s.follow_new_port && empty_log && self.serial_tabs.len() == 1 {
            if let Some(name) = new.iter().find(|name| free(name)) {
                if self.serial_opened {
                    self.choose_serial_port(name, false);
                } else {
                    self.s.port = name.clone();
                }
                self.toast(tf("新设备 {}", &[&name]), ACCENT());
                return;
            }
        }
        if self.s.port.is_empty() {
            if let Some(port) = self.ports.iter().find(|p| free(&p.name)) {
                self.s.port = port.name.clone();
            }
        }
    }

    fn tick(&mut self) {
        self.tick_awake();
        self.tick_replay();
        self.tick_dock();
        self.tick_tools();
        if self.s.transport == Transport::Serial {
            self.tick_sniff();
            self.poll_bridge();
        }
        self.tick_conn();
    }

    /// 每个连接自己的定时工作：自动重连、速率、定时 / 整组发送、录制（后台连接也跑）
    fn tick_conn(&mut self) {
        self.tick_wave();
        self.tick_stats();
        // 自动重连：设备重新出现后稍等一下（等驱动就绪）再连
        if let Some((_, since)) = &self.reconnect {
            if self.s.transport != Transport::Serial && self.conn.is_none() && since.elapsed() > Duration::from_secs(3) {
                self.reconnect = None;
                self.connect_inner(true);
            }
        }
        if let Some((name, since)) = self.reconnect.as_ref().filter(|_| self.s.transport == Transport::Serial) {
            if self.conn.is_none() && since.elapsed() > Duration::from_millis(600) && self.ports.iter().any(|p| sess::serial_name_eq(&p.name, name)) {
                self.s.port = name.clone();
                let n = name.clone();
                self.reconnect = None;
                self.connect_inner(true);
                if self.conn.is_none() {
                    self.reconnect = Some((n, Instant::now()));
                }
            }
            self.ctx.request_repaint_after(Duration::from_millis(300));
        }
        // 速率统计（每秒一个点，给侧边栏曲线用）
        let dt = self.rate_t.elapsed().as_secs_f64();
        if dt >= 1.0 {
            self.rate = self.rate_acc as f64 / dt;
            self.rate_acc = 0;
            self.rate_t = Instant::now();
            self.rate_hist.push_back(self.rate as f32);
            while self.rate_hist.len() > RATE_HISTORY {
                self.rate_hist.pop_front();
            }
            self.tick_stats_second();
        }
        if self.can_send() {
            self.ctx.request_repaint_after(Duration::from_millis(1000));
        }
        // 定时发送
        if self.repeat && self.can_send() {
            let iv = Duration::from_millis(self.s.repeat_ms.max(10) as u64);
            if self.last_repeat.elapsed() >= iv {
                self.last_repeat = Instant::now();
                self.send_input(true);
            }
            self.ctx.request_repaint_after(iv.saturating_sub(self.last_repeat.elapsed()));
        }
        // 整组依次发送（gi = usize::MAX 是命令栏多行逐行发送）
        if let Some((gi, mut q, next)) = self.seq.take() {
            if Instant::now() >= next {
                let row_interval = q.front().and_then(|packet| packet.interval_ms);
                if q.pop_front().is_some_and(|packet| self.dispatch_queued(packet)) && !q.is_empty() {
                    let ms = if gi == usize::MAX {
                        self.s.line_gap_ms
                    } else {
                        row_interval.unwrap_or_else(|| self.s.groups.get(gi).map_or(200, |g| g.interval_ms))
                    };
                    let interval = Duration::from_millis(ms as u64);
                    self.seq = Some((gi, q, Instant::now() + interval));
                    self.ctx.request_repaint_after(interval);
                }
            } else {
                self.ctx.request_repaint_after(next - Instant::now());
                self.seq = Some((gi, q, next));
            }
        }
        self.instrument_tick();
        let committed = std::mem::take(&mut self.buf.committed);
        if self.plot.lab.active {
            for &id in &committed {
                if let Some(line) = self.buf.get(id) {
                    self.plot.lab.log_event(line);
                }
            }
        }
        // 新收完的行：应答规则、脚本、波形图
        // 自动应答、脚本、波形图只跟当前显示的连接
        let want = !self.bg && (!self.dock.trig_rt.iter().all(Option::is_none) || self.dock.script.is_some() || self.s.plot.on);
        if want || self.plot.recording() {
            let texts: Vec<String> = committed
                .iter()
                .filter_map(|id| self.buf.get(*id))
                .filter(|l| matches!(l.dir, Dir::Rx | Dir::Rx2))
                .map(|l| l.plain.clone())
                .collect();
            for tx in texts {
                if !self.bg {
                    self.on_line(&tx, false);
                }
                self.plot_line(&tx);
            }
        }
        match self.buf.flush_recording() {
            Ok(true) if !self.bg => {
                if let Some(path) = self.buf.recording_path() {
                    self.toast(tf("录制换到新文件：{}", &[&path.display()]), ACCENT());
                }
            }
            Ok(_) => {}
            Err(e) => self.recording_failed(e),
        }
    }

    fn configure_recording(&mut self) {
        self.buf.recording_options(self.s.view, self.s.rec_split_mb, self.s.rec_split_min);
    }

    fn recording_failed(&mut self, error: std::io::Error) {
        let message = tf("录制写入失败：{}", &[&error]);
        self.buf.sys(message.clone());
        self.toast(message, ERR());
    }

    // ------------------------------------------------------------ 过滤

    fn hide_text_samples(&self) -> bool {
        self.s.view == ViewMode::Text && self.plot.lab.hide_text_samples()
    }

    fn filtering(&self) -> bool {
        !self.s.show_tx || self.tag_state.selected != 0 || (self.filter_only && !self.search.is_empty()) || self.rules_filter() || self.hide_text_samples()
    }

    fn visible(&self, l: &Line) -> bool {
        if !self.s.show_tx && l.dir == Dir::Tx {
            return false;
        }
        if !self.passes_tag(l) {
            return false;
        }
        if self.filter_only && !self.search.is_empty() && find_ci(&l.plain, &self.search).is_none() {
            return false;
        }
        if self.hide_text_samples() && l.dir == Dir::Rx && crate::capture::hideable_sample(&l.raw) {
            return false;
        }
        self.rules_pass(l)
    }

    fn update_view(&mut self) {
        self.update_tag_counts();
        let hide = self.hide_text_samples();
        if hide != self.view_hides_samples {
            self.view_hides_samples = hide;
            self.view_dirty = true;
        }
        if !self.filtering() {
            return;
        }
        if self.view_dirty {
            self.wrap_index.reset();
            self.view_ids.clear();
            self.view_checked = self.buf.dropped;
            self.view_dirty = false;
        }
        while self.view_ids.front().is_some_and(|&id| id < self.buf.dropped) {
            self.wrap_index.reset();
            self.view_ids.pop_front();
        }
        self.view_checked = self.view_checked.max(self.buf.dropped);
        let upto = self.buf.completed_end();
        for id in self.view_checked..upto {
            if self.buf.get(id).is_some_and(|l| self.visible(l)) {
                self.view_ids.push_back(id);
            }
        }
        self.view_checked = self.view_checked.max(upto);
    }

    /// 当前显示的行数，以及（过滤时）未收完的最后一行
    fn rows(&self) -> (usize, Option<u64>) {
        if !self.filtering() {
            return (self.buf.lines.len(), None);
        }
        let total = self.buf.total();
        let open = total.checked_sub(1).filter(|&id| self.buf.is_open(id) && self.buf.get(id).is_some_and(|l| self.visible(l)));
        (self.view_ids.len() + open.is_some() as usize, open)
    }

    fn row_id(&self, i: usize, open: Option<u64>) -> u64 {
        if !self.filtering() {
            self.buf.dropped + i as u64
        } else if i < self.view_ids.len() {
            self.view_ids[i]
        } else {
            open.unwrap_or(0)
        }
    }

    fn row_index(&self, id: u64) -> Option<usize> {
        if !self.filtering() {
            id.checked_sub(self.buf.dropped).map(|i| i as usize)
        } else {
            self.view_ids.binary_search(&id).ok()
        }
    }

    fn find_next(&mut self, back: bool) {
        if self.search.is_empty() || self.buf.lines.is_empty() {
            return;
        }
        let total = self.buf.total();
        // A selected hit may already have left the bounded log while data kept arriving.
        let start = self
            .search_hit
            .filter(|&id| (self.buf.dropped..total).contains(&id))
            .unwrap_or(if back { total } else { self.buf.dropped.wrapping_sub(1) });
        let n = self.buf.lines.len() as u64;
        for k in 1..=n {
            let id = if back {
                self.buf.dropped + (start + n * 2 - self.buf.dropped - k) % n
            } else {
                self.buf.dropped + (start.wrapping_add(k).wrapping_sub(self.buf.dropped)) % n
            };
            if let Some(l) = self.buf.get(id) {
                if self.visible(l) && find_ci(&l.plain, &self.search).is_some() {
                    self.search_hit = Some(id);
                    self.scroll_to = Some(id);
                    self.auto_scroll = false;
                    return;
                }
            }
        }
        self.toast(t("没有匹配"), WARN());
    }

    fn selected_text(&self, with_ts: bool) -> Option<String> {
        let (a, b) = self.sel?;
        let (a, b) = (a.min(b), a.max(b));
        let mut out = String::new();
        for id in a..=b {
            if let Some(l) = self.buf.get(id) {
                if self.visible(l) {
                    if with_ts {
                        out.push_str(&format_line(l, self.s.view));
                    } else {
                        let (txt, pre) = self.display_text(id, l);
                        out.extend(txt.chars().skip(pre));
                    }
                    out.push('\n');
                }
            }
        }
        Some(out)
    }

    /// 一行显示出来的文字，以及开头时间戳、方向标记占几个字符
    fn display_text(&self, id: u64, l: &Line) -> (String, usize) {
        let job = self.line_job(id, l, &FontId::monospace(12.0), LogPreset::None);
        let mut pre = if self.s.show_ts { 14 } else { 0 };
        if self.s.show_delta {
            pre += 8;
        }
        pre += match l.dir {
            Dir::Tx => 5,
            Dir::Rx2 => 4,
            Dir::Sys => 2,
            Dir::Rx => 0,
        };
        (job.text, pre)
    }

    /// 按字选中的文字；不带时间戳时，每行开头落在时间戳里的部分去掉
    fn tsel_text(&self, with_ts: bool) -> Option<String> {
        let (a, b) = self.tsel?.ordered();
        let mut out = String::new();
        for id in a.0..=b.0 {
            let Some(l) = self.buf.get(id) else { continue };
            if !self.visible(l) {
                continue;
            }
            let (txt, pre) = self.display_text(id, l);
            let n = txt.chars().count();
            let mut from = if id == a.0 { a.1 } else { 0 };
            let to = if id == b.0 { b.1.min(n) } else { n };
            if !with_ts {
                from = from.max(pre);
            }
            if from < to {
                out.extend(txt.chars().skip(from).take(to - from));
            }
            if id != b.0 {
                out.push('\n');
            }
        }
        Some(out)
    }

    fn copy_selection(&mut self, ctx: &egui::Context, with_ts: bool) {
        let txt = if self.tsel.is_some() { self.tsel_text(with_ts) } else { self.selected_text(with_ts) };
        if let Some(tv) = txt.filter(|x| !x.is_empty()) {
            ctx.copy_text(tv);
            self.toast(t("已复制"), OK());
        }
    }

    fn select_all(&mut self) {
        let (n, open) = self.rows();
        if n > 0 {
            self.tsel = None;
            self.sel = Some((self.row_id(0, open), self.row_id(n - 1, open)));
        }
    }

    // ------------------------------------------------------------ 渲染一行

    fn text_color(&self, l: &Line) -> Color32 {
        match l.dir {
            Dir::Sys => ACCENT().gamma_multiply(0.9),
            Dir::Tx => VIOLET(),
            Dir::Rx2 => ink(Color32::from_rgb(0xfb, 0xbf, 0x24)),
            Dir::Rx => {
                if !self.s.level_color {
                    return LOG_TEXT();
                }
                match l.level {
                    Level::Error => ink(Color32::from_rgb(0xfc, 0xa5, 0xa5)),
                    Level::Warn => ink(Color32::from_rgb(0xfc, 0xd3, 0x4d)),
                    Level::Debug => TEXT2(),
                    Level::Trace => TRACE(),
                    _ => LOG_TEXT(),
                }
            }
        }
    }

    fn line_job(&self, id: u64, l: &Line, font: &FontId, preset: LogPreset) -> LayoutJob {
        let mut job = LayoutJob::default();
        let bold_font = FontId::new(font.size, mono_bold());
        let fmt = |fg: Color32, bg: Color32| TextFormat {
            font_id: font.clone(),
            color: fg,
            background: bg,
            ..Default::default()
        };
        if self.s.show_ts {
            job.append(&l.ts.format("%H:%M:%S%.3f").to_string(), 0.0, fmt(TEXT3(), Color32::TRANSPARENT));
            job.append("  ", 0.0, fmt(TEXT3(), Color32::TRANSPARENT));
        }
        if self.s.show_delta {
            // 和上一行（不管显示没显示）的时间差；超过 1 秒的用黄色，一眼看出卡在哪
            let ms = id.checked_sub(1).and_then(|p| self.buf.get(p)).map_or(0, |p| (l.ts - p.ts).num_milliseconds());
            let c = if ms >= 1000 { WARN() } else { TEXT3() };
            job.append(&logx::fmt_delta(ms), 0.0, fmt(c, Color32::TRANSPARENT));
        }
        match l.dir {
            Dir::Tx => job.append(
                "TX › ",
                0.0,
                TextFormat {
                    font_id: bold_font.clone(),
                    color: VIOLET(),
                    ..Default::default()
                },
            ),
            Dir::Rx2 => job.append(
                "B › ",
                0.0,
                TextFormat {
                    font_id: bold_font.clone(),
                    color: ink(Color32::from_rgb(0xfb, 0xbf, 0x24)),
                    ..Default::default()
                },
            ),
            Dir::Sys => job.append("◆ ", 0.0, fmt(ACCENT(), Color32::TRANSPARENT)),
            Dir::Rx => {}
        }
        let hex = || {
            let mut h = String::with_capacity(l.raw.len() * 3);
            for b in &l.raw {
                h.push_str(&format!("{b:02X} "));
            }
            h
        };
        let hex_color = if l.dir == Dir::Tx { VIOLET() } else { ink(Color32::from_rgb(0x93, 0xc5, 0xfd)) };
        // 按帧格式切出来的帧（二进制，所以文本视图也按 HEX 显示）：帧头 / 长度 / 校验分别上色，校验错标红
        if let Some(ok) = l.check_ok {
            let roles = self.s.frame.roles(l.raw.len());
            for (b, r) in l.raw.iter().zip(roles) {
                let c = match r {
                    0 => ACCENT(),
                    1 => VIOLET(),
                    3 if ok => OK(),
                    3 => ERR(),
                    _ if !ok => ink(Color32::from_rgb(0xfc, 0xa5, 0xa5)),
                    _ => hex_color,
                };
                job.append(&format!("{b:02X} "), 0.0, fmt(c, Color32::TRANSPARENT));
            }
            if !ok {
                job.append(t("  校验错误"), 0.0, fmt(ERR(), Color32::TRANSPARENT));
            }
            if self.s.view == ViewMode::Mixed {
                job.append("   ", 0.0, fmt(TEXT3(), Color32::TRANSPARENT));
                let txt: String = l.raw.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '·' }).collect();
                job.append(&txt, 0.0, fmt(TEXT3(), Color32::TRANSPARENT));
            }
            return job;
        }
        if l.dir != Dir::Sys && self.s.view == ViewMode::Hex {
            job.append(&hex(), 0.0, fmt(hex_color, Color32::TRANSPARENT));
            return job;
        }
        self.text_sections(&mut job, l, font, &bold_font, preset);
        if l.dir != Dir::Sys && self.s.view == ViewMode::Mixed {
            // 混合视图：先文本，后面跟着暗色的 HEX，长行也一眼能看到文字
            job.append("   ", 0.0, fmt(TEXT3(), Color32::TRANSPARENT));
            job.append(&hex(), 0.0, fmt(hex_color.gamma_multiply(0.55), Color32::TRANSPARENT));
        }
        job
    }

    fn text_sections(&self, job: &mut LayoutJob, l: &Line, font: &FontId, bold_font: &FontId, preset: LogPreset) {
        let text = &l.plain;
        let n = text.len();
        if n == 0 {
            return;
        }
        let base = self.text_color(l);
        let mut fg = vec![base; n];
        let mut bg = vec![Color32::TRANSPARENT; n];
        let mut strong = vec![false; n];
        if l.dir != Dir::Sys {
            preset.for_each_color(text, |range, color| fg[range].fill(color));
        }
        let ansi_colored = self.s.ansi && l.spans.iter().any(|s| s.fg.is_some());
        if self.s.ansi {
            for s in &l.spans {
                for i in s.start..s.end.min(n) {
                    if let Some(c) = s.fg {
                        fg[i] = ink(c);
                    }
                    if let Some(c) = s.bg {
                        bg[i] = c;
                    }
                    strong[i] |= s.bold;
                }
            }
        }
        // 级别标记本身（[ERROR]、E (12)、<inf>）用级别色加粗
        if self.s.level_color && !ansi_colored && l.dir == Dir::Rx {
            if let (Some((a, b)), Some(c)) = (l.level_span, level_color(l.level)) {
                if b <= n && text.is_char_boundary(a) && text.is_char_boundary(b) {
                    fg[a..b].fill(c);
                    strong[a..b].fill(true);
                }
            }
        }
        for (kw, col) in &self.keywords {
            for (a, b) in find_all_ci(text, kw) {
                fg[a..b].fill(*col);
                bg[a..b].fill(col.gamma_multiply(0.16));
            }
        }
        if l.dir != Dir::Sys {
            for r in self.rules_rt.iter().filter(|r| r.act != logx::RuleAct::Hide) {
                for (a, b) in r.m.all(text) {
                    if b <= n && text.is_char_boundary(a) && text.is_char_boundary(b) {
                        fg[a..b].fill(r.color);
                        bg[a..b].fill(r.color.gamma_multiply(0.16));
                    }
                }
            }
        }
        // 代码页里选中的文字（并排时）：日志里淡紫色底
        if !self.work.link.is_empty() && l.dir != Dir::Sys {
            for (a, b) in find_all_ci(text, &self.work.link) {
                bg[a..b].fill(VIOLET().gamma_multiply(0.22));
            }
        }
        if !self.search.is_empty() {
            for (a, b) in find_all_ci(text, &self.search) {
                fg[a..b].fill(FIND_FG());
                bg[a..b].fill(FIND_BG());
            }
        }
        // 源码位置 main.c:42：打开了工程时加下划线，Ctrl+点击跳过去
        let mut ul = vec![false; n];
        if l.dir != Dir::Sys && self.code.root().is_some() {
            if let Some((a, b, _, _)) = work::src_ref(text) {
                ul[a..b].fill(true);
                fg[a..b].fill(ACCENT());
            }
        }
        let mut start = 0;
        for (i, _) in text.char_indices().skip(1).chain(std::iter::once((n, ' '))) {
            if i == n || fg[i] != fg[start] || bg[i] != bg[start] || strong[i] != strong[start] || ul[i] != ul[start] {
                let f = if strong[start] { bold_font.clone() } else { font.clone() };
                job.append(
                    &text[start..i],
                    0.0,
                    TextFormat {
                        font_id: f,
                        color: fg[start],
                        background: bg[start],
                        underline: if ul[start] { st(1.0, fg[start].gamma_multiply(0.6)) } else { egui::Stroke::NONE },
                        ..Default::default()
                    },
                );
                start = i;
            }
        }
    }

    // ------------------------------------------------------------ 侧边栏

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        if self.page == Page::Debug && self.s.transport == Transport::Serial {
            self.work.serial_device_rect = Some(ui.max_rect().intersect(ui.clip_rect()));
        }
        if self.page == Page::Tools {
            // 工具箱里的网络工具：标题换成工具名，配置方案只属于串口
            let (title, desc) = toolbox::tool_text(self.s.tb.tool);
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(FontId::new(18.0, bold())).color(TEXT()));
                let (label, color) = if self.connected.is_some() {
                    (t("已连接"), OK())
                } else if self.conn.is_some() {
                    (t("正在连接…"), WARN())
                } else {
                    (t("未连接"), TEXT3())
                };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(label).small().color(color));
                    let dot = ui.allocate_space(vec2(6., 6.)).1;
                    ui.painter().circle_filled(dot.center(), 3., color);
                });
            })
            .response
            .on_hover_text(desc);
        } else {
            let logo = self.logo.clone();
            brand(ui, &logo, |ui| self.profile_button(ui));
        }
        ui.add_space(14.0);

        // 限宽：哪个控件多出几像素也不会把侧边栏撑宽（切换标签时宽度保持一致）
        let w = ui.available_width();
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_width(w).show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 0,
                    right: 10,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if self.s.api_mode {
                        self.api_sidebar(ui);
                        return;
                    }
                    if self.s.transport != Transport::Serial {
                        self.protocol_controls(ui);
                    } else {
                        self.serial_devices(ui);
                        let slot = self.serial_sidebar_slot();
                        self.with_session(slot, |app| {
                            ui.push_id(("serial-device-controls", slot), |ui| {
                                app.serial_device_controls(ui);
                                app.sidebar_more(ui);
                            });
                        });
                    }
                });
        });
    }

    fn serial_device_controls(&mut self, ui: &mut egui::Ui) {
        let busy = self.conn.is_some() || self.autobaud.is_some();
        ui.add_space(12.0);

        // ---- 波特率
        let baud_sum = format!("{} {}", self.s.cfg.baud, self.s.cfg.short());
        let baud_open = self.fold_head(ui, "baud", t("波特率"), "", &baud_sum);
        ui.add_enabled_ui(!busy, |ui| {
            if !baud_open {
                return;
            }
            ui.horizontal(|ui| {
                // 右边留给下拉箭头和「自动」按钮，别让这一行把侧边栏撑宽
                let w = ui.available_width() - 94.0;
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.baud_text)
                        .desired_width(w - 34.0)
                        .font(FontId::new(14.0, FontFamily::Monospace))
                        .margin(vec2(8.0, 5.0)),
                );
                if r.changed() {
                    if let Ok(b) = self.baud_text.trim().parse::<u32>() {
                        if b > 0 {
                            self.s.cfg.baud = b;
                        }
                    }
                }
                if r.lost_focus() {
                    self.baud_text = self.s.cfg.baud.to_string();
                }
                ui.spacing_mut().item_spacing.x = 4.0;
                egui::ComboBox::from_id_salt("baud").width(22.0).height(400.0).selected_text("").show_ui(ui, |ui| {
                    for &b in COMMON_BAUDS {
                        if ui.selectable_label(self.s.cfg.baud == b, RichText::new(b.to_string()).monospace()).clicked() {
                            self.s.cfg.baud = b;
                            self.baud_text = b.to_string();
                        }
                    }
                });
                ui.spacing_mut().item_spacing.x = 8.0;
                let auto = egui::Button::new(RichText::new(t("⚡ 自动")).color(ACCENT()))
                    .fill(ACCENT().gamma_multiply(0.08))
                    .stroke(st(1.0, ACCENT().gamma_multiply(0.35)))
                    .min_size(vec2(ui.available_width(), 28.0));
                if ui
                    .add_enabled(!self.s.port.is_empty() && self.autobaud.is_none(), auto)
                    .on_hover_text(t("自动识别波特率：依次尝试 18 种常用波特率，选出能解出正常文字的那个。\n需要设备此时在输出日志。"))
                    .clicked()
                {
                    self.start_autobaud();
                }
            });
        });
        if baud_open {
            ui.label(
                RichText::new(tf("{}  ·  流控 {}", &[&self.s.cfg.short(), &[t("无"), t("软件"), t("硬件")][self.s.cfg.flow.min(2) as usize]]))
                    .small()
                    .color(TEXT3()),
            );
        }
        ui.add_space(10.0);

        self.connect_button(ui);
        ui.add_space(12.0);
        self.serial_sharing(ui);
        ui.add_space(4.0);
    }

    fn sidebar_more(&mut self, ui: &mut egui::Ui) {
        let title = if self.conn.is_some() || self.rx_bytes != 0 || self.tx_bytes != 0 {
            format!("{}   {}", t("更多"), self.link_summary())
        } else {
            t("更多").to_owned()
        };
        // A new disclosure starts closed for existing profiles too, independently of their old inner folds.
        egui::CollapsingHeader::new(title).id_salt(("sidebar-more", self.session_slot)).show(ui, |ui| {
            let key = if self.s.transport == Transport::Serial { "serial-link" } else { "link" };
            if self.fold_head(ui, key, t("链路"), &self.uptime(), &self.link_summary()) {
                self.link_card(ui);
            }
            self.serial_recovery_buttons(ui, false);
            self.sidebar_display(ui);
        });
    }

    fn sidebar_display(&mut self, ui: &mut egui::Ui) {
        let view_sum = format!("{} · {}", self.s.encoding.name(), [t("文本"), "HEX", t("混合")][self.s.view as usize]);
        if !self.fold_head(ui, "view", t("显示"), "", &view_sum) {
            ui.add_space(12.0);
            self.advanced_fold(ui);
            return;
        }
        let old = self.s.encoding;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("编码")).color(TEXT2()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt("enc").width(130.0).selected_text(self.s.encoding.name()).show_ui(ui, |ui| {
                    for e in Encoding::ALL {
                        ui.selectable_value(&mut self.s.encoding, e, e.name());
                    }
                });
            });
        });
        if old != self.s.encoding {
            self.tag_state.invalidate();
            self.buf.rerender(self.s.encoding);
            self.view_dirty = true;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("视图")).color(TEXT2()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                segmented(ui, &mut self.s.view, &[(ViewMode::Text, t("文本")), (ViewMode::Hex, "HEX"), (ViewMode::Mixed, t("混合"))]);
            });
        });
        switch_row(ui, &mut self.s.show_ts, t("时间戳"), t("每行前显示接收时间（毫秒）"));
        switch_row(ui, &mut self.s.show_ln, t("行号"), t("左侧显示行号"));
        if switch_row(ui, &mut self.s.show_tx, t("发送回显"), t("在日志里显示自己发送的数据")) {
            self.invalidate_log_views();
        }
        let ansi_changed = switch_row(ui, &mut self.s.ansi, t("ANSI 颜色"), t("解析终端颜色转义码（\\x1b[31m 等）"));
        let level_changed = switch_row(ui, &mut self.s.level_color, t("级别着色"), t("ERROR / WARN 整行上色，级别标记高亮"));
        if ansi_changed || level_changed {
            self.repaint_log_windows(ui.ctx());
        }
        switch_row(ui, &mut self.s.wrap_log, t("自动换行"), t("长日志按窗口宽度折行，不改变原始数据"));
        switch_row(ui, &mut self.auto_scroll, t("自动滚动"), t("新数据到来时自动滚到底部；往上翻时自动停住"));
        switch_row(ui, &mut self.s.show_delta, t("时间差"), t("每行前显示和上一行相隔的时间，看时序很方便"));
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("协议分帧")).color(TEXT2()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.s.frame.on { t("已开启") } else { t("设置…") };
                let b = egui::Button::new(RichText::new(label).size(12.0).color(if self.s.frame.on { ACCENT() } else { TEXT2() }))
                    .fill(BG2())
                    .stroke(st(1.0, if self.s.frame.on { ACCENT().gamma_multiply(0.4) } else { LINE() }))
                    .min_size(vec2(0.0, 22.0));
                if ui.add(b).on_hover_text(t("按帧头 + 长度 + 校验切分二进制数据，校验错误标红")).clicked() {
                    self.wins.frame = !self.wins.frame;
                }
            });
        });
        ui.add_space(4.0);
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.s.keywords)
                .hint_text(t("高亮关键词，逗号分隔"))
                .desired_width(f32::INFINITY)
                .margin(vec2(8.0, 5.0)),
        );
        if r.changed() {
            self.parse_keywords();
        }
        if !self.keywords.is_empty() {
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (keyword, color) in &self.keywords {
                    let button = egui::Button::new(RichText::new(keyword).font(FontId::monospace(10.5)).color(*color))
                        .fill(color.gamma_multiply(0.12))
                        .stroke(st(1.0, color.gamma_multiply(0.38)));
                    let response = ui.add(button).on_hover_text(t("换颜色"));
                    let key = keyword.to_ascii_lowercase();
                    let mut choice = self.s.keyword_colors.get(&key).copied();
                    if logx::highlight_color_popup(ui, &response, &mut choice, *color, true) {
                        if let Some(choice) = choice {
                            self.s.keyword_colors.insert(key, choice);
                        } else {
                            self.s.keyword_colors.remove(&key);
                        }
                        changed = true;
                    }
                }
            });
            if changed {
                self.parse_keywords();
            }
        }
        ui.add_space(12.0);

        self.advanced_fold(ui);
        ui.add_space(8.0);
    }

    fn serial_device_entries(&self) -> Vec<PortEntry> {
        let mut ports = self.ports.clone();
        for &slot in &self.serial_tabs {
            for name in [self.serial_port_for(slot), self.serial_sniff_port_for(slot)] {
                if !self.serial_port_present(name) && !ports.iter().any(|port| sess::serial_name_eq(&port.name, name)) {
                    ports.push(PortEntry {
                        name: name.to_owned(),
                        desc: String::new(),
                    });
                }
            }
        }
        ports
    }

    fn serial_choice_label(&self, name: &str, label: String) -> RichText {
        if self.serial_port_present(name) {
            RichText::new(label)
        } else {
            RichText::new(format!("{label} · {}", t("设备丢失"))).color(TEXT3())
        }
    }

    fn serial_devices(&mut self, ui: &mut egui::Ui) {
        let ports = self.serial_device_entries();
        eyebrow(ui, t("设备"), &tf("{} 个", &[&ports.len()]));
        if ports.is_empty() {
            ui.label(RichText::new(t("没有可用的串口")).small().color(TEXT3()));
            return;
        }

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let split = self.serial_split_active();
            for port in ports {
                let slot = self.serial_sidebar_slot();
                let selected = sess::serial_name_eq(self.serial_port_for(slot), &port.name);
                let occupied = self.serial_port_busy(&port.name);
                let alias = self.port_alias(&port.name).cloned();
                let live = self.serial_port_connected(&port.name);
                let missing = !self.serial_port_present(&port.name);
                let status = if missing {
                    Some((t("设备丢失"), TEXT3()))
                } else if live {
                    Some((t("已连接"), OK()))
                } else if occupied {
                    Some((t("正在使用"), WARN()))
                } else {
                    None
                };
                let side_b = self.serial_sniff_port_for(slot) == port.name;
                ui.push_id(&port.name, |ui| {
                    let row = ui
                        .horizontal(|ui| {
                            let show_menu = split || selected;
                            let width = ui.available_width() - if show_menu { 34.0 } else { 0.0 };
                            let response = serial_port_row(ui, &port, alias.as_deref(), selected, side_b, status, missing, width.max(72.0));
                            identity::stripe(ui, response.rect, self.s.identities.serial_color(&port.name));
                            if show_menu {
                                ui.menu_button("⋯", |ui| {
                                    self.serial_device_menu(ui, &port);
                                })
                                .response
                                .on_hover_text(t("更多"));
                            }
                            response
                        })
                        .inner;
                    row.context_menu(|ui| {
                        self.serial_device_menu(ui, &port);
                    });
                    if row.clicked() || row.double_clicked() {
                        self.choose_serial_port(&port.name, row.double_clicked());
                    }
                });
            }
        });
    }

    fn serial_device_choice(&mut self, ui: &mut egui::Ui, target: SerialTarget) {
        let port = &self.s.port;
        let label = if port.is_empty() {
            t("选择串口").to_owned()
        } else {
            truncate(port.strip_prefix("/dev/").unwrap_or(port), 18)
        };
        let mut picked = None;
        let choice = egui::ComboBox::from_id_salt(("split_serial_port", self.session_slot))
            .width(94.0)
            .height(260.0)
            .truncate()
            .selected_text(self.serial_choice_label(port, label))
            .show_ui(ui, |ui| {
                let ports = self.serial_device_entries();
                if ports.is_empty() {
                    ui.label(t("没有可用的串口"));
                }
                for entry in ports {
                    let short = entry.name.strip_prefix("/dev/").unwrap_or(&entry.name);
                    let label = self.port_alias(&entry.name).map_or_else(|| short.to_owned(), |alias| format!("{short} · {alias}"));
                    let r = ui.selectable_label(sess::serial_name_eq(&entry.name, port), self.serial_choice_label(&entry.name, label));
                    identity::stripe(ui, r.rect, self.s.identities.serial_color(&entry.name));
                    if r.on_hover_text(&entry.name).clicked() {
                        picked = Some(entry.name);
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text(if port.is_empty() { t("选择串口") } else { port });
        identity::stripe(ui, choice.rect, self.s.identities.serial_color(port));
        choice.context_menu(|ui| {
            if let Some(key) = identity::serial(port) {
                self.s.identities.menu(ui, &key);
            }
        });
        if let Some(name) = picked {
            self.choose_serial_port_in(&name, false, target);
        }
    }

    fn serial_device_menu(&mut self, ui: &mut egui::Ui, port: &PortEntry) {
        if self.serial_split_active() {
            if menu_item(ui, t("在主区域显示"), "") {
                self.choose_serial_port_in(&port.name, false, SerialTarget::Main);
                ui.close_menu();
                return;
            }
            if menu_item(ui, t("在分屏区域显示"), "") {
                self.choose_serial_port_in(&port.name, false, SerialTarget::Side);
                ui.close_menu();
                return;
            }
            ui.separator();
        }
        let slot = self.serial_sidebar_slot();
        let present = self.serial_port_present(&port.name);
        self.with_session(slot, |app| app.port_menu(ui, port, present));
    }

    fn serial_sharing(&mut self, ui: &mut egui::Ui) {
        if self.conn.is_some() || self.bridge.is_some() {
            self.bridge_ui(ui);
        }
    }

    fn protocol_controls(&mut self, ui: &mut egui::Ui) {
        if self.s.transport == Transport::Ble {
            self.ble_sidebar(ui);
            self.sidebar_more(ui);
            return;
        }
        if self.s.transport == Transport::Mqtt {
            self.mqtt_profiles(ui, self.conn.is_some() || self.reconnect.is_some());
        }
        self.net_form(ui, self.conn.is_some() || self.autobaud.is_some() || self.reconnect.is_some());
        ui.add_space(5.0);
        self.connect_button(ui);
        if self.s.transport == Transport::Mqtt {
            ui.add_space(8.0);
            self.mqtt_subscriptions(ui);
        }
        ui.add_space(8.0);
        self.sidebar_more(ui);
    }

    fn mqtt_publish_bar(&mut self, ui: &mut egui::Ui) {
        let m = &mut self.s.net.mqtt;
        let options = (m.qos, m.retain);
        let mut topic_changed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("发布")).font(FontId::new(12., bold())).color(ACCENT()));
            let width = (ui.available_width() - if m.retain { 108. } else { 82. }).max(42.0);
            let topic = ui
                .add(
                    egui::TextEdit::singleline(&mut m.pub_topic)
                        .desired_width((width - 10.).max(36.))
                        .margin(vec2(8., 5.))
                        .font(FontId::new(12.5, FontFamily::Monospace))
                        .hint_text(t("发布到哪个主题")),
                )
                .on_hover_text(t("命令栏、快捷命令发出的内容都会发布到这个主题"));
            topic_changed = topic.changed();
            if topic.has_focus() {
                let c = identity::mqtt(m).and_then(|key| self.s.identities.color(&key));
                focus_ring(ui, topic.rect, R_WIDGET.nw as f32, c.unwrap_or_else(ACCENT));
            }
            let label = format!("QoS {}{}", m.qos, if m.retain { " · R" } else { "" });
            ui.menu_button(label, |ui| {
                for qos in 0..=2 {
                    ui.selectable_value(&mut m.qos, qos, format!("QoS {qos}"));
                }
                ui.separator();
                ui.checkbox(&mut m.retain, t("保留消息")).on_hover_text(t("服务器保存最后一条，新订阅者一连上就能收到"));
            });
        });
        if topic_changed || options != (m.qos, m.retain) {
            self.repeat = false;
            self.mqtt_sync();
        }
    }

    fn net_form(&mut self, ui: &mut egui::Ui, busy: bool) {
        match self.s.transport {
            Transport::TcpClient | Transport::TcpServer => {
                ui.add_enabled_ui(!busy, |ui| {
                    tab_strip(ui, &mut self.s.transport, &[(Transport::TcpClient, t("客户端")), (Transport::TcpServer, t("服务器"))], 26.0);
                    ui.add_space(8.0);
                    let n = &mut self.s.net;
                    card(ui, |ui| {
                        if self.s.transport == Transport::TcpClient {
                            form_row(ui, t("地址"), |ui| text_field(ui, &mut n.tcp_host, t("IP 或域名")));
                            form_row(ui, t("端口"), |ui| num_field(ui, "tcp_port", &mut n.tcp_port));
                            egui::CollapsingHeader::new(t("高级设置"))
                                .id_salt("tcp_advanced")
                                .default_open(!n.tcp_source.is_empty())
                                .show(ui, |ui| form_row(ui, t("本地 IP"), |ui| text_field(ui, &mut n.tcp_source, t("留空使用系统路由"))));
                        } else {
                            form_row(ui, t("监听端口"), |ui| num_field(ui, "srv_port", &mut n.server_port));
                        }
                    });
                });
                if self.s.transport == Transport::TcpServer {
                    let endpoint = format!("{}:{}", local_ip(ui.ctx()), self.s.net.server_port);
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(t("复制地址")).on_hover_text(t("复制给设备端填写")).clicked() {
                            ui.ctx().copy_text(endpoint.clone());
                        }
                        ui.label(RichText::new(&endpoint).small().monospace().color(TEXT2()));
                        if let Some(n) = self.peers {
                            ui.label(RichText::new(tf("{} 个客户端", &[&n])).small().color(TEXT3()));
                        }
                    })
                    .response
                    .on_hover_text(t("等设备连上来；多个客户端时发送内容会广播给所有人"));
                }
            }
            Transport::Udp => {
                ui.add_enabled_ui(!busy, |ui| {
                    let n = &mut self.s.net;
                    card(ui, |ui| {
                        form_row(ui, t("本地端口"), |ui| num_field(ui, "udp_local", &mut n.udp_local));
                        form_row(ui, t("目标地址"), |ui| text_field(ui, &mut n.udp_host, t("留空 = 回复给发送方")));
                        form_row(ui, t("目标端口"), |ui| num_field(ui, "udp_port", &mut n.udp_port));
                    });
                });
                ui.label(RichText::new(tf("本机 {}  ·  每个数据包单独一行，前面标出来源", &[&local_ip(ui.ctx())])).small().color(TEXT3()));
            }
            Transport::Mqtt => {
                ui.add_enabled_ui(!busy, |ui| {
                    let m = &mut self.s.net.mqtt;
                    let old = (m.host.clone(), m.port, m.tls, m.user.clone());
                    card(ui, |ui| {
                        ui.label(RichText::new(t("服务器")).small().strong().color(TEXT2()));
                        ui.horizontal(|ui| {
                            let w = ui.available_width() - 40.0;
                            ui.add_sized(
                                vec2(w, 26.0),
                                egui::TextEdit::singleline(&mut m.host)
                                    .hint_text(t("broker 地址"))
                                    .font(FontId::new(13.0, FontFamily::Monospace))
                                    .margin(vec2(6.0, 4.0)),
                            );
                            ui.menu_button(RichText::new("⋯").color(TEXT2()), |ui| {
                                ui.label(RichText::new(t("公共测试服务器")).small().color(TEXT3()));
                                for (h, port) in [("broker.emqx.io", 1883), ("test.mosquitto.org", 1883), ("broker.hivemq.com", 1883), ("127.0.0.1", 1883)] {
                                    if ui.button(RichText::new(h).monospace()).clicked() {
                                        m.host = h.into();
                                        m.port = if m.tls { 8883 } else { port };
                                        ui.close_menu();
                                    }
                                }
                            });
                        });
                        form_row(ui, t("端口"), |ui| num_field(ui, "mq_port", &mut m.port));
                        let was = m.tls;
                        switch_row(ui, &mut m.tls, t("TLS 加密（mqtts）"), t("用 TLS 加密连接，端口一般是 8883"));
                        if m.tls != was {
                            if m.tls && m.port == 1883 {
                                m.port = 8883;
                            } else if !m.tls && m.port == 8883 {
                                m.port = 1883;
                            }
                        }
                        egui::CollapsingHeader::new(t("高级设置")).id_salt("mqtt_advanced").show(ui, |ui| {
                            form_row(ui, t("客户端 ID"), |ui| text_field(ui, &mut m.client_id, t("留空自动生成")));
                            form_row(ui, t("用户名"), |ui| text_field(ui, &mut m.user, t("可选")));
                            form_row(ui, t("密码"), |ui| {
                                ui.add_sized(
                                    vec2(ui.available_width(), 26.0),
                                    egui::TextEdit::singleline(&mut m.pass).password(true).hint_text(t("可选")).margin(vec2(6.0, 4.0)),
                                );
                            });
                            form_row(ui, t("心跳"), |ui| {
                                let mut k = m.keepalive;
                                num_field(ui, "mq_keep", &mut k);
                                m.keepalive = k.clamp(5, 3600);
                            });
                            ui.checkbox(&mut m.clean, t("清除会话"));
                            ui.checkbox(&mut m.will, t("遗嘱消息"));
                            if m.will {
                                text_field(ui, &mut m.will_topic, t("主题"));
                                text_field(ui, &mut m.will_message, t("内容"));
                                ui.horizontal_wrapped(|ui| {
                                    ui.menu_button(format!("QoS {}", m.will_qos), |ui| {
                                        for q in 0..=2 {
                                            ui.selectable_value(&mut m.will_qos, q, format!("QoS {q}"));
                                        }
                                    });
                                    ui.checkbox(&mut m.will_retain, t("保留消息"));
                                });
                            }
                        });
                    });
                    if (&old.0, old.1, old.2, &old.3) != (&m.host, m.port, m.tls, &m.user) {
                        m.pass.clear();
                        self.mq.endpoint_changed();
                    }
                });
            }
            Transport::Ws => {
                ui.add_enabled_ui(!busy, |ui| {
                    let w = &mut self.s.net.ws;
                    card(ui, |ui| {
                        form_row(ui, "URL", |ui| text_field(ui, &mut w.url, "ws://192.168.4.1:81/"));
                        form_row(ui, t("发送"), |ui| {
                            let mut txt = w.text;
                            tab_strip(ui, &mut txt, &[(true, t("文本")), (false, t("二进制"))], 24.0);
                            w.text = txt;
                        });
                        form_row(ui, "Ping", |ui| {
                            ui.add(egui::DragValue::new(&mut w.ping_s).range(0..=600).suffix(" s"))
                                .on_hover_text(t("每隔多少秒发一次 Ping 保活，0 = 不发"));
                        });
                        ui.add_space(4.0);
                        ui.label(RichText::new(t("额外请求头（每行一个，比如 Authorization: Bearer …）")).small().color(TEXT3()));
                        ui.add(
                            egui::TextEdit::multiline(&mut w.headers)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .font(FontId::new(12.0, FontFamily::Monospace)),
                        );
                    });
                });
                ui.label(RichText::new(t("每条消息单独一行，前面标出 txt / bin")).small().color(TEXT3()));
            }
            Transport::Serial | Transport::Ble => {}
        }
    }

    /// 外部文件拖在窗口上时，提示松手会做什么
    fn drop_hint(&mut self, ctx: &egui::Context, pos: Option<egui::Pos2>) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect());
        let n = ctx.input(|i| i.raw.hovered_files.len());
        if n == 0 {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        let Some(pos) = pos else { return };
        let what = if files.len() == 1 {
            files[0].file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        } else {
            tf("{} 个文件", &[&n])
        };
        let shift = ctx.input(|i| i.modifiers.shift);
        let msg = if self.shells.s.open && self.shells.rect.is_some_and(|r| r.contains(pos)) {
            t("插入路径到终端").to_string()
        } else {
            match self.page {
                Page::Code => match self.code.drop_dir_at(pos) {
                    Some(d) => {
                        let root = self.code.root().map(|r| r.to_path_buf()).unwrap_or_default();
                        let rel = d.strip_prefix(&root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                        let dir = if rel.is_empty() {
                            root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                        } else {
                            rel
                        };
                        if shift {
                            tf("移动到 {}/", &[&dir])
                        } else {
                            tf("复制到 {}/（按住 Shift 移动）", &[&dir])
                        }
                    }
                    None if files.len() == 1 && files[0].is_dir() => t("作为工程打开").to_string(),
                    None => t("在编辑器中打开").to_string(),
                },
                Page::Compare => t("添加到比较").to_string(),
                Page::Tools => t("交给当前工具").to_string(),
                _ => t("作为日志打开").to_string(),
            }
        };
        egui::Area::new(egui::Id::new("drop-hint"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos + vec2(16.0, 14.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(format!("{what}  →  {msg}")).size(12.5).color(TEXT())).extend());
                });
            });
    }

    /// 侧边栏最下面的「高级设置」折叠块
    fn advanced_fold(&mut self, ui: &mut egui::Ui) {
        let id = ui.make_persistent_id("adv");
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, self.s.advanced_open);
        let open = state.is_open();
        let r = ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            let c = rect.center();
            let pts = if open {
                vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.5), c + vec2(4.0, -2.0)]
            } else {
                vec![c + vec2(-2.0, -4.0), c + vec2(2.5, 0.0), c + vec2(-2.0, 4.0)]
            };
            ui.painter().add(Shape::line(pts, st(1.4, TEXT2())));
            ui.add(egui::Label::new(RichText::new(t("高级设置")).color(TEXT2())).sense(Sense::click()))
        });
        let r = r.inner | r.response.interact(Sense::click());
        if r.clicked() {
            state.toggle(ui);
            self.s.advanced_open = !open;
        }
        state.store(ui.ctx());
        if open {
            self.advanced(ui);
        }
    }

    /// 侧边栏分组标题：点击折叠 / 展开，折叠后在右边显示一句摘要；右键可以全部折叠或展开。返回是否展开
    fn fold_head(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, summary: &str) -> bool {
        let serial_link = key == "serial-link";
        let open = if serial_link { self.s.serial_link_open } else { !self.s.folded.iter().any(|k| k == key) };
        let r = ui
            .horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(10.0, 12.0), Sense::hover());
                let c = rect.center();
                let pts = if open {
                    vec![c + vec2(-3.5, -1.5), c + vec2(0.0, 2.0), c + vec2(3.5, -1.5)]
                } else {
                    vec![c + vec2(-1.5, -3.5), c + vec2(2.0, 0.0), c + vec2(-1.5, 3.5)]
                };
                ui.painter().add(Shape::line(pts, st(1.3, TEXT3())));
                ui.label(RichText::new(title).font(FontId::new(11.0, bold())).color(TEXT3()).extra_letter_spacing(1.5));
                let right = if open { note } else { summary };
                if !right.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let c = if open { TEXT3() } else { TEXT2() };
                        ui.add(egui::Label::new(RichText::new(right).font(FontId::new(10.5, FontFamily::Monospace)).color(c)).truncate());
                    });
                }
            })
            .response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            if serial_link {
                self.s.serial_link_open = !open;
            } else if open {
                self.s.folded.push(key.to_string());
            } else {
                self.s.folded.retain(|k| k != key);
            }
        }
        r.context_menu(|ui| {
            if ui.button(t("全部折叠")).clicked() {
                self.s.folded = ["dev", "baud", "link", "view"].iter().map(|s| s.to_string()).collect();
                self.s.serial_link_open = false;
                ui.close_menu();
            }
            if ui.button(t("全部展开")).clicked() {
                self.s.folded.clear();
                self.s.serial_link_open = true;
                ui.close_menu();
            }
        });
        ui.add_space(2.0);
        open
    }

    /// 链路分组折叠时的摘要：收发字节数
    fn link_summary(&self) -> String {
        format!("RX {}  TX {}", human_bytes(self.rx_bytes), human_bytes(self.tx_bytes))
    }

    fn uptime(&self) -> String {
        match self.connected_at {
            Some(t) => {
                let s = t.elapsed().as_secs();
                format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            }
            None => String::new(),
        }
    }

    fn connect_button(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let net = self.s.transport != Transport::Serial;
        let ble_ok = self.s.transport != Transport::Ble || !self.s.net.ble.id.is_empty();
        let enabled = self.autobaud.is_none() && ble_ok && (net || !self.s.port.is_empty() || self.conn.is_some());
        let connecting = self.conn.is_some() && self.connected.is_none();
        let action = if self.autobaud.is_some() {
            t("正在识别波特率")
        } else if connecting {
            t("取消")
        } else if self.conn.is_some() {
            t("断开连接")
        } else if self.reconnect.is_some() {
            t("取消重连")
        } else {
            t("连接")
        };
        let resp = ui.add_enabled(enabled, egui::Button::new(RichText::new(action).color(Color32::TRANSPARENT)).frame(false).min_size(vec2(w, 40.0)));
        let rect = resp.rect;
        let shortcut = self.km.label(Act::Connect);
        let resp = if enabled && !shortcut.is_empty() {
            resp.on_hover_text(format!("{action} ({shortcut})"))
        } else {
            resp.on_hover_text(action)
        };
        let hov = resp.hovered() && enabled;
        let p = ui.painter();
        let tv = ui.input(|i| i.time) as f32;
        let r = CornerRadius::same(7);
        if let Some(b) = self.autobaud {
            p.rect(rect, r, BG2(), st(1.0, ACCENT().gamma_multiply(0.5)), egui::StrokeKind::Inside);
            // 扫描进度条动画
            let x = rect.left() + (tv * 0.8).fract() * rect.width();
            let bar = Rect::from_min_max(pos2((x - 40.0).max(rect.left()), rect.bottom() - 2.0), pos2(x.min(rect.right()), rect.bottom()));
            p.rect_filled(bar, 1.0, ACCENT());
            let txt = if b > 0 { tf("正在识别 {} …", &[&b]) } else { t("正在识别 …").into() };
            p.text(rect.center(), Align2::CENTER_CENTER, txt, FontId::new(13.5, bold()), ACCENT());
            ui.ctx().request_repaint();
        } else if connecting {
            p.rect(rect, r, BG2(), st(1.0, ACCENT().gamma_multiply(0.5)), egui::StrokeKind::Inside);
            let x = rect.left() + (tv * 0.8).fract() * rect.width();
            let bar = Rect::from_min_max(pos2((x - 40.0).max(rect.left()), rect.bottom() - 2.0), pos2(x.min(rect.right()), rect.bottom()));
            p.rect_filled(bar, 1.0, ACCENT());
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                if hov { t("取消") } else { t("正在连接 …") },
                FontId::new(13.5, bold()),
                if hov { ERR() } else { ACCENT() },
            );
            ui.ctx().request_repaint();
        } else if self.conn.is_some() {
            p.rect(
                rect,
                r,
                if hov { ERR().gamma_multiply(0.12) } else { BG2() },
                st(1.0, if hov { ERR() } else { OK().gamma_multiply(0.6) }),
                egui::StrokeKind::Inside,
            );
            let (txt, col) = if hov {
                (t("断开连接"), ERR())
            } else if net {
                (t("● 已连接"), OK())
            } else {
                (t("断开连接"), TEXT())
            };
            p.text(rect.center(), Align2::CENTER_CENTER, txt, FontId::new(13.5, bold()), col);
        } else if self.reconnect.is_some() {
            p.rect(rect, r, BG2(), st(1.0, WARN().gamma_multiply(0.6)), egui::StrokeKind::Inside);
            let wait = if net { t("等待自动重连…") } else { t("等待设备重新插入…") };
            p.text(rect.center(), Align2::CENTER_CENTER, if hov { t("取消重连") } else { wait }, FontId::new(13.5, bold()), WARN());
        } else {
            let fill = if !enabled {
                BG3()
            } else if hov {
                accent_hover()
            } else {
                ACCENT()
            };
            if enabled {
                p.add(
                    epaint::Shadow {
                        offset: [0, 2],
                        blur: 6,
                        spread: 0,
                        color: shade(if hov { 65 } else { 38 }),
                    }
                    .as_shape(rect, r),
                );
            }
            let pressed = resp.is_pointer_button_down_on();
            let fill = if pressed { fill.lerp_to_gamma(ON_ACCENT(), 0.1) } else { fill };
            p.rect(rect, r, fill, st(1., tint(if pressed { 10 } else { 46 })), egui::StrokeKind::Inside);
            let tc = if enabled { ON_ACCENT() } else { TEXT3() };
            let font = FontId::new(11.0, FontFamily::Monospace);
            let key_width = ui.fonts(|f| f.layout_no_wrap(shortcut.clone(), font.clone(), tc).size().x);
            let label = t("连接");
            let label_font = FontId::new(14.0, bold());
            let label_width = ui.fonts(|f| f.layout_no_wrap(label.into(), label_font.clone(), tc).size().x);
            let show_key = !shortcut.is_empty() && (w - label_width) * 0.5 >= key_width + 18.0;
            p.text(rect.center() - vec2(if show_key { 10.0 } else { 0.0 }, 0.0), Align2::CENTER_CENTER, label, label_font, tc);
            if show_key {
                p.text(rect.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, shortcut, font, tc.gamma_multiply(0.6));
            }
        }
        if resp.has_focus() {
            focus_ring(ui, rect.expand(2.0), 9., ACCENT());
        }
        if let Some(key) = self.s.identity_key() {
            resp.context_menu(|ui| self.s.identities.menu(ui, &key));
        }
        if resp.clicked() && enabled {
            self.toggle_connect();
        }
        if hov {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    fn link_card(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            // 每列最宽 100，列多时平分，别撑宽侧边栏
            let cols = if self.peers.is_some() { 3.0 } else { 2.0 };
            let sw = ((ui.available_width() - 8.0 * (cols - 1.0)) / cols).min(100.0);
            ui.horizontal(|ui| {
                stat(ui, sw, "RX", &human_bytes(self.rx_bytes), ACCENT());
                stat(ui, sw, "TX", &human_bytes(self.tx_bytes), VIOLET());
                if let Some(n) = self.peers {
                    stat(ui, sw, t("客户端"), &n.to_string(), OK());
                }
            });
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            sparkline(ui.painter(), rect, &self.rate_hist, ACCENT());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}/s", human_bytes(self.rate as u64)))
                        .font(FontId::new(12.0, FontFamily::Monospace))
                        .color(TEXT()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("60s").small().color(TEXT3()));
                });
            });
            if self.s.transport == Transport::Serial && self.conn.is_some() {
                self.signals_ui(ui);
            }
        });
    }

    fn advanced(&mut self, ui: &mut egui::Ui) {
        let busy = self.conn.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new("pg").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new(t("数据位")).color(TEXT2()));
                combo_u8(ui, "db", &mut self.s.cfg.data_bits, &[(5, "5"), (6, "6"), (7, "7"), (8, "8")]);
                ui.end_row();
                ui.label(RichText::new(t("校验")).color(TEXT2()));
                combo_u8(ui, "par", &mut self.s.cfg.parity, &[(0, t("无 None")), (1, t("奇 Odd")), (2, t("偶 Even"))]);
                ui.end_row();
                ui.label(RichText::new(t("停止位")).color(TEXT2()));
                combo_u8(ui, "sb", &mut self.s.cfg.stop_bits, &[(1, "1"), (2, "2")]);
                ui.end_row();
                ui.label(RichText::new(t("流控")).color(TEXT2()));
                combo_u8(ui, "fc", &mut self.s.cfg.flow, &[(0, t("无")), (1, t("软件 XON/XOFF")), (2, t("硬件 RTS/CTS"))]);
                ui.end_row();
            });
        });
        if busy {
            ui.label(RichText::new(t("断开后可修改串口参数")).small().color(TEXT3()));
        }
        ui.add_space(4.0);
        if switch_row(ui, &mut self.s.dtr, "DTR", t("部分开发板（如 ESP32）用 DTR/RTS 控制复位和下载模式")) {
            if let Some(c) = &self.conn {
                let _ = c.cmd.send(Cmd::SetDtr(self.s.dtr));
            }
        }
        if switch_row(ui, &mut self.s.rts, "RTS", t("部分开发板（如 ESP32）用 DTR/RTS 控制复位和下载模式")) {
            if let Some(c) = &self.conn {
                let _ = c.cmd.send(Cmd::SetRts(self.s.rts));
            }
        }
        if switch_row(ui, &mut self.s.auto_reconnect, t("拔出后自动重连"), t("设备断开后等它重新出现，自动连回去")) {
            self.auto_reconnect_changed();
        }
        switch_row(ui, &mut self.s.follow_new_port, t("自动选中新设备"), t("插入新串口时自动切换过去"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("字号")).color(TEXT2()));
            if ui.add(egui::Slider::new(&mut self.s.font_size, 10.0..=22.0).step_by(0.5)).changed() {
                self.refresh_log_font_size(ui.ctx());
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("保留")).color(TEXT2()));
            if ui.add(egui::DragValue::new(&mut self.s.max_lines).range(1000..=2_000_000).speed(1000).suffix(t(" 行"))).changed() {
                self.buf.max_lines = self.s.max_lines;
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("空闲分帧")).color(TEXT2()));
            if ui
                .add(egui::DragValue::new(&mut self.s.frame_gap_ms).range(0..=5000).suffix(" ms"))
                .on_hover_text(t("两次数据间隔超过这个时间就另起一行（0 = 只按换行符分行）。\n看二进制协议时很好用。"))
                .changed()
            {
                self.buf.frame_gap_ms = self.s.frame_gap_ms;
            }
        });
    }

    // ------------------------------------------------------------ 顶部：搜索与筛选

    fn toggle_debug_panel(&mut self, panel: DebugDrawer, narrow: bool) {
        if narrow {
            self.debug_drawer = if self.debug_drawer == Some(panel) { None } else { Some(panel) };
        } else {
            match panel {
                DebugDrawer::Devices => self.s.sidebar = !self.s.sidebar,
                DebugDrawer::Commands => self.s.show_commands(!self.s.commands_open()),
            }
        }
    }

    fn debug_panel_button(&mut self, ui: &mut egui::Ui, panel: DebugDrawer, narrow: bool) {
        let (icon, tip, docked) = match panel {
            DebugDrawer::Devices => (Icon::Sidebar, t("侧边栏  Ctrl+B"), self.s.sidebar),
            DebugDrawer::Commands => (Icon::Commands, t("快捷命令面板  Ctrl+J"), self.s.commands_open()),
        };
        let active = if narrow { self.debug_drawer == Some(panel) } else { docked };
        let button = if narrow && panel == DebugDrawer::Devices {
            ui.add(
                egui::Button::new(if self.s.transport == Transport::Serial { t("设备") } else { t("配置") })
                    .selected(active)
                    .min_size(vec2(44.0, 26.0)),
            )
            .on_hover_text(tip)
        } else {
            icon_button(ui, icon, tip, active)
        };
        if button.clicked() {
            self.toggle_debug_panel(panel, narrow);
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let serial = self.s.transport == Transport::Serial;
        let stacked = ui.available_width()
            < if serial || self.s.terminal {
                730.
            } else if narrow {
                610.
            } else {
                490.
            };
        let modes = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            if self.compact_header && serial {
                self.serial_device_choice(ui, SerialTarget::Side);
                ui.menu_button(self.s.cfg.baud.to_string(), |ui| self.classic_parameters(ui)).response.on_hover_text(t("串口参数"));
            } else {
                self.debug_panel_button(ui, DebugDrawer::Devices, narrow);
            }
            if narrow && !self.s.api_mode {
                if self.s.transport == Transport::Ble && self.conn.is_none() && self.reconnect.is_none() {
                    self.ble_scan_shortcut(ui);
                }
                if self.s.transport != Transport::Ble || !self.s.net.ble.id.is_empty() || self.conn.is_some() || self.reconnect.is_some() {
                    self.conn_toggle(ui);
                }
            }
            if self.s.transport == Transport::Serial {
                self.serial_layout_button(ui);
            }
            if stacked || ui.available_width() > 245.0 {
                self.identity_picker(ui);
            }
            let was = self.s.terminal;
            segmented(ui, &mut self.s.terminal, &[(true, t("终端")), (false, t("日志"))]);
            if self.s.terminal != was {
                self.tv.focus_req = self.s.terminal;
            }
            if !stacked {
                ui.add_space(4.0);
                self.header_toolbar(ui, narrow);
            }
        };
        if stacked {
            ui.horizontal_wrapped(modes);
            ui.horizontal(|ui| self.header_toolbar(ui, narrow));
        } else {
            ui.horizontal(modes);
        }
    }

    fn header_toolbar(&mut self, ui: &mut egui::Ui, narrow: bool) {
        if self.s.terminal {
            self.term_header(ui, narrow);
        } else {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.header_right(ui, narrow);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.header_left(ui));
            });
        }
    }

    fn header_left(&mut self, ui: &mut egui::Ui) {
        // 搜索框
        let search_id = ui.make_persistent_id("search");
        // Reserve the measured width of the configured tags. If only a
        // subset fits, the strip will keep the active one and an overflow menu.
        let avail = ui.available_width();
        let controls = if self.search.is_empty() { 90. } else { 112. };
        let no_pills = avail < controls + 62.;
        let reserve = if no_pills {
            0.
        } else {
            let active_width = self.tag_width(ui, self.tag_state.selected) + 12.;
            self.tag_strip_width(ui).min((avail - controls - 115.).max(active_width))
        };
        let search_w = (avail - controls - reserve).clamp(24., 260.);
        let field = egui::Frame::new()
            .fill(BG2())
            .stroke(st(1.0, LINE()))
            .corner_radius(R_WIDGET)
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    draw_icon(ui.painter(), r, Icon::Search, TEXT3());
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .id(search_id)
                            .frame(false)
                            .hint_text(if search_w < 120.0 { t("搜索") } else { t("搜索日志   Ctrl+F") })
                            .desired_width(search_w),
                    );
                    if self.focus_search {
                        r.request_focus();
                        self.focus_search = false;
                    }
                    if r.changed() {
                        self.search_hit = None;
                        if self.filter_only {
                            self.view_dirty = true;
                        }
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        let back = ui.input(|i| i.modifiers.shift);
                        self.find_next(back);
                        r.request_focus();
                    }
                    r.on_hover_text(t("回车：下一个    Shift+回车：上一个"));
                    if !self.search.is_empty() {
                        let (r, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
                        draw_icon(ui.painter(), r, Icon::Close, if resp.hovered() { TEXT() } else { TEXT3() });
                        if resp.on_hover_text(t("清空搜索")).clicked() {
                            self.search.clear();
                            self.search_hit = None;
                            self.view_dirty = true;
                        }
                    }
                    // 搜索框里的「只看匹配」开关，不占工具栏位置
                    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::click());
                    let on = self.filter_only;
                    if on {
                        ui.painter().rect_filled(r, 4.0, ACCENT().gamma_multiply(0.15));
                    }
                    draw_icon(
                        ui.painter(),
                        r.shrink(2.0),
                        Icon::Lines,
                        if on {
                            ACCENT()
                        } else if resp.hovered() {
                            TEXT()
                        } else {
                            TEXT3()
                        },
                    );
                    if resp.on_hover_text(format!("{}\n{}", t("只看匹配"), t("只显示包含搜索词的行"))).clicked() {
                        self.filter_only = !self.filter_only;
                        self.view_dirty = true;
                    }
                });
            });
        if ui.memory(|m| m.has_focus(search_id)) {
            focus_ring(ui, field.response.rect, R_WIDGET.nw as f32, ACCENT());
        }
        if !no_pills {
            ui.add_space(6.);
            self.tag_strip(ui);
        }
    }

    fn header_right(&mut self, ui: &mut egui::Ui, narrow: bool) {
        // 右侧：操作按钮（从右往左）
        let minimal = ui.available_width() < 240.0;
        self.debug_panel_button(ui, DebugDrawer::Commands, narrow);
        let more = icon_button(ui, Icon::More, t("更多：标记、帧格式、统计、回放、Modbus、发送文件…"), false);
        if self.tag_state.selected != 0 && ui.available_width() < 360. {
            ui.painter().circle_filled(more.rect.right_top() + vec2(-3., 4.), 2.5, ACCENT());
        }
        let pop = ui.make_persistent_id("log_more");
        if more.clicked() {
            ui.memory_mut(|m| m.toggle_popup(pop));
        }
        let condensed = ui.available_width() < 360.0;
        let levels_in_menu = ui.available_width() < 435.0;
        // The overflow button is at the right edge of the toolbar.
        let mut popup_anchor = more.clone();
        popup_anchor.rect.min.x = (more.rect.right() - 260.0).max(ui.ctx().screen_rect().left());
        egui::popup::popup_below_widget(ui, pop, &popup_anchor, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            if condensed || levels_in_menu {
                ui.set_min_width(240.0);
                if minimal {
                    if menu_item(ui, t("清屏"), &self.km.label(Act::LogClear)) {
                        self.clear();
                    }
                    let pause = if self.paused { t("继续") } else { t("暂停") };
                    if menu_item(ui, pause, &self.km.label(Act::LogPause)) {
                        self.toggle_pause();
                    }
                }
                if menu_item(ui, t("保存日志"), &self.km.label(Act::LogSave)) {
                    self.save();
                }
                let record = if self.buf.recording_path().is_some() { t("停止录制") } else { t("开始录制") };
                if menu_item(ui, record, "") {
                    self.toggle_record();
                }
                ui.separator();
            }
            ui.menu_button(t("按级别筛选"), |ui| self.tag_menu(ui));
            self.more_menu(ui);
        });
        let rules_on = self.s.log_preset != LogPreset::None || self.s.rules.iter().any(|r| r.on);
        if minimal {
            return;
        }
        if condensed {
            // 窄窗口只留暂停和清屏，其它在 ⋯ 里
            if icon_button(ui, Icon::Trash, t("清屏  Ctrl+L"), false).clicked() {
                self.clear();
            }
            let paused = self.paused;
            if icon_button(
                ui,
                if paused { Icon::Play } else { Icon::Pause },
                if paused {
                    t("继续  Ctrl+P")
                } else {
                    t("暂停（后台继续接收，不丢数据）  Ctrl+P")
                },
                paused,
            )
            .clicked()
            {
                self.toggle_pause();
            }
            return;
        }
        if rules_on || self.wins.rules {
            if icon_button(ui, Icon::Filter, &format!("{}  {}", t("过滤与高亮规则"), self.km.label(Act::LogRules)), true).clicked() {
                self.wins.rules = !self.wins.rules;
            }
        }
        let rec = self.buf.recording_path().is_some();
        let record = icon_button(ui, Icon::Record, if rec { t("停止录制") } else { t("录制：把之后收到的每一行实时写入文件") }, rec);
        if record.clicked() {
            self.toggle_record();
        }
        if self.s.transport == Transport::Serial {
            record.context_menu(|ui| self.record_menu(ui));
        }
        if icon_button(ui, Icon::Save, t("保存日志  Ctrl+S"), false).clicked() {
            self.save();
        }
        if icon_button(ui, Icon::Trash, t("清屏  Ctrl+L"), false).clicked() {
            self.clear();
        }
        let paused = self.paused;
        if icon_button(
            ui,
            if paused { Icon::Play } else { Icon::Pause },
            if paused {
                t("继续  Ctrl+P")
            } else {
                t("暂停（后台继续接收，不丢数据）  Ctrl+P")
            },
            paused,
        )
        .clicked()
        {
            self.toggle_pause();
        }
        ui.add_space(8.0);
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if !self.paused {
            self.flush_paused_rx();
        }
    }

    fn clear(&mut self) {
        if self.s.transport == Transport::Mqtt {
            self.mq.clear_topics();
        }
        self.buf.clear();
        self.view_dirty = true;
        self.search_hit = None;
        self.sel = None;
        self.rx_bytes = 0;
        self.tx_bytes = 0;
    }

    fn export_rows(&self) -> impl Iterator<Item = String> + '_ {
        let (n, open) = self.rows();
        (0..n).filter_map(move |i| self.buf.get(self.row_id(i, open))).map(move |line| format_line(line, self.s.view))
    }

    fn export_text(&self) -> String {
        let mut out = String::new();
        for line in self.export_rows() {
            out.push_str(&line);
            out.push('\n');
        }
        out
    }

    fn save(&mut self) {
        let name = chrono::Local::now().format("uart_%Y%m%d_%H%M%S.log").to_string();
        if let Some(path) = crate::diagnostics::file_dialog().set_file_name(&name).add_filter(t("日志"), &["log", "txt"]).save_file() {
            let result = (|| {
                use std::io::Write;
                let mut out = std::io::BufWriter::new(std::fs::File::create(&path)?);
                for line in self.export_rows() {
                    writeln!(out, "{line}")?;
                }
                out.flush()
            })();
            match result {
                Ok(_) => self.toast(tf("已保存 {}", &[&path.display()]), OK()),
                Err(e) => self.toast(tf("保存失败：{}", &[&e]), ERR()),
            }
        }
    }

    fn toggle_record(&mut self) {
        self.configure_recording();
        if self.buf.recording_path().is_some() {
            self.drain_serial_recording();
            if self.s.transport == Transport::Serial {
                self.flush_sniff();
            }
            if self.buf.auto_recording() {
                self.flush_paused_rx();
            }
            match self.buf.stop_recording(self.s.encoding) {
                Ok(Some(path)) => self.buf.sys(tf("录制结束：{}", &[&path.display()])),
                Ok(None) => {}
                Err(e) => self.recording_failed(e),
            }
            return;
        }
        let name = chrono::Local::now().format("uart_rec_%Y%m%d_%H%M%S.log").to_string();
        if let Some(path) = crate::diagnostics::file_dialog().set_file_name(&name).save_file() {
            if self.s.transport == Transport::Serial {
                self.flush_sniff();
            }
            match self.buf.start_recording(path, self.s.encoding) {
                Ok(()) => {
                    if let Some(path) = self.buf.recording_path() {
                        self.toast(tf("开始录制到 {}", &[&path.display()]), OK());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => self.toast(t("文件已存在，请换一个录制文件名"), ERR()),
                Err(e) => self.toast(tf("无法创建文件：{}", &[&e]), ERR()),
            }
        }
    }

    // ------------------------------------------------------------ 命令栏

    fn command_editor(&mut self, ui: &mut egui::Ui, send_id: egui::Id, focused: bool, w: f32, hint_area: Rect) {
        if focused {
            let enter = if self.s.multiline { egui::Modifiers::COMMAND } else { egui::Modifiers::NONE };
            crate::keymap::mark_command_input(ui.ctx(), send_id, enter);
        }
        let full = if self.s.hex_send {
            t("HEX，例如 AA 55 01 0D 0A")
        } else {
            t("输入命令，回车发送    ↑↓ 历史    Ctrl+K 聚焦")
        };
        // 提示按段（四个空格分隔）截断，放不下的段整段去掉，不显示半截
        let font = FontId::new(13.5, FontFamily::Monospace);
        let mut hint = String::new();
        for seg in full.split("    ") {
            let cand = if hint.is_empty() { seg.to_string() } else { format!("{hint}    {seg}") };
            if !hint.is_empty() && ui.fonts(|f| f.layout_no_wrap(cand.clone(), font.clone(), TEXT3()).size().x) > w - 8.0 {
                break;
            }
            hint = cand;
        }
        let id = send_id;
        // AT 指令提示：输入 AT 开头时弹出候选，↑↓ 选择、Tab 补全
        let dismiss = send_id.with("dismiss-completion");
        if focused && ui.input(|i| i.key_pressed(Key::Escape)) {
            ui.data_mut(|d| d.insert_temp(dismiss, true));
        }
        let show_hints = focused && !self.s.hex_send && !self.s.multiline && hint_area.height() >= 62. && hint_area.width() >= 132. && !ui.data(|d| d.get_temp::<bool>(dismiss).unwrap_or(false));
        let at = if show_hints { atcmds::matches(&self.send_text, 7) } else { vec![] };
        if at.is_empty() {
            self.at_sel = 0;
        } else {
            self.at_sel = self.at_sel.min(at.len() - 1);
        }
        let mut completed = false;
        if !at.is_empty() {
            let (tab, up, down) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, Key::Tab),
                    i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                )
            });
            if up {
                self.at_sel = self.at_sel.checked_sub(1).unwrap_or(at.len() - 1);
            }
            if down {
                self.at_sel = (self.at_sel + 1) % at.len();
            }
            if tab {
                self.send_text = at[self.at_sel].0.to_string();
                completed = true;
            }
        }
        let font = FontId::new(13.5, FontFamily::Monospace);
        let r = if self.s.multiline {
            // Enter 换行，Ctrl+Enter 发送
            let send_now = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
            let r = egui::ScrollArea::vertical()
                .id_salt(send_id.with("multiline"))
                .min_scrolled_height(1.)
                .max_width(w)
                .max_height(80.)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.send_text)
                            .id(id)
                            .frame(false)
                            .hint_text(RichText::new(t("多行输入：Enter 换行，Ctrl+Enter 发送")).color(TEXT3()))
                            .desired_width(w)
                            .desired_rows(3)
                            .font(font),
                    )
                })
                .inner;
            if send_now {
                self.send_input(false);
            }
            r
        } else {
            ui.add(
                egui::TextEdit::singleline(&mut self.send_text)
                    .id(id)
                    .frame(false)
                    .hint_text(RichText::new(hint).color(TEXT3()))
                    .desired_width(w)
                    .font(font),
            )
        };
        if completed {
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                let n = self.send_text.chars().count();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
                state.store(ui.ctx(), id);
            }
        }
        if self.focus_send {
            r.request_focus();
            self.focus_send = false;
        }
        if r.changed() || !r.has_focus() {
            ui.data_mut(|d| d.remove::<bool>(dismiss));
        }
        if show_hints && r.has_focus() && !ui.memory(|m| m.any_popup_open()) {
            if !at.is_empty() {
                self.at_popup(ui, r.rect, hint_area, &at);
            } else if let Some(d) = atcmds::describe(&self.send_text) {
                self.at_popup(ui, r.rect, hint_area, &[("", d)]);
            }
        }
        if r.has_focus() && !self.s.multiline && at.is_empty() {
            let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
            let h = &self.s.history;
            if up && !h.is_empty() {
                let p = self.hist_pos.map_or(h.len() - 1, |p| p.saturating_sub(1));
                self.hist_pos = Some(p);
                self.send_text = h[p].clone();
            } else if down {
                if let Some(p) = self.hist_pos {
                    if p + 1 < h.len() {
                        self.hist_pos = Some(p + 1);
                        self.send_text = h[p + 1].clone();
                    } else {
                        self.hist_pos = None;
                        self.send_text.clear();
                    }
                }
            }
        }
        if !self.s.multiline && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.send_input(false);
            r.request_focus();
        }
    }

    fn command_bar(&mut self, ui: &mut egui::Ui, hint_area: Rect) {
        let send_id = ui.make_persistent_id("send");
        let focused = ui.memory(|m| m.has_focus(send_id));
        let can_send = self.can_send();
        let target = self.s.target_color();
        let bar = egui::Frame::new()
            .fill(BG2())
            .stroke(st(1.0, LINE()))
            .corner_radius(R_CARD)
            .inner_margin(egui::Margin {
                left: 12,
                right: 6,
                top: 5,
                bottom: 5,
            })
            .surface(ui, focused, |ui| {
                let slim = ui.available_width() < 820.;
                let stacked = ui.available_width() < 410.;
                ui.horizontal_wrapped(|ui| {
                    if slim {
                        if self.repeat && ui.button(RichText::new(t("停止")).color(WARN())).on_hover_text(t("停止定时发送")).clicked() {
                            self.repeat = false;
                        }
                        let menu = if ui.available_width() >= 460. { t("发送选项") } else { "⋯" };
                        ui.menu_button(menu, |ui| {
                            ui.set_min_width(190.);
                            self.send_preview_menu(ui);
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut self.repeat, t("定时")).changed() {
                                    self.last_repeat = Instant::now() - Duration::from_secs(3600);
                                }
                                ui.add(egui::DragValue::new(&mut self.s.repeat_ms).range(10..=3_600_000).suffix(" ms"));
                            });
                            ui.checkbox(&mut self.s.multiline, t("多行输入"));
                            if self.s.multiline {
                                ui.checkbox(&mut self.s.line_by_line, t("逐行"));
                            }
                            if self.s.hex_send {
                                check_combo(ui, &mut self.s.send_check);
                            }
                        })
                        .response
                        .on_hover_text(t("发送选项"));
                    } else {
                        self.send_preview_menu(ui);
                    }
                    let available = ui.available_size_before_wrap().x;
                    let right_w = if stacked {
                        8.0
                    } else if slim {
                        223.0
                    } else {
                        580.0
                    };
                    let w = (available - right_w + if self.s.transport == Transport::Mqtt && !stacked { 60. } else { 0. }).max(48.0);
                    self.command_editor(ui, send_id, focused, w, hint_area);
                    if stacked {
                        ui.end_row();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let send = egui::Button::new(
                            RichText::new(if self.s.transport == Transport::Mqtt { t("发布") } else { t("发送") })
                                .font(FontId::new(13.0, bold()))
                                .color(if can_send { ON_ACCENT() } else { TEXT2() }),
                        )
                        .fill(if can_send { VIOLET() } else { BG3() })
                        .corner_radius(CornerRadius::same(6))
                        .min_size(vec2(if stacked { 52.0 } else { 64.0 }, 28.0));
                        let glow = ui.painter().add(Shape::Noop);
                        let r = ui.add_enabled(can_send, send);
                        if can_send {
                            let a = if r.hovered() { 0.2 } else { 0.08 };
                            ui.painter().set(
                                glow,
                                epaint::Shadow {
                                    offset: [0, 2],
                                    blur: 14,
                                    spread: 0,
                                    color: VIOLET().gamma_multiply(a),
                                }
                                .as_shape(r.rect, CornerRadius::same(6)),
                            );
                        }
                        if r.clicked() {
                            self.send_input(false);
                        }
                        if !slim {
                            ui.add(egui::DragValue::new(&mut self.s.repeat_ms).range(10..=3_600_000).suffix(" ms").speed(10));
                            if toggle_chip(ui, &mut self.repeat, t("定时"), t("按间隔重复发送输入框内容")) {
                                self.last_repeat = Instant::now() - Duration::from_secs(3600);
                            }
                            if self.s.hex_send {
                                check_combo(ui, &mut self.s.send_check);
                            }
                        }
                        toggle_chip(ui, &mut self.s.hex_send, "HEX", t("按十六进制字节发送"));
                        if !slim && toggle_chip(ui, &mut self.s.multiline, "¶", t("多行输入：Enter 换行，Ctrl+Enter 发送")) {
                            self.focus_send = true;
                        }
                        if self.s.multiline && !slim {
                            toggle_chip(ui, &mut self.s.line_by_line, t("逐行"), t("每行单独发一包，间隔可在设置里调整"));
                        }
                        if self.s.transport != Transport::Mqtt {
                            ui.add_enabled_ui(!self.s.hex_send, |ui| {
                                egui::ComboBox::from_id_salt("le")
                                    .width(if stacked { 54.0 } else { 64.0 })
                                    .selected_text(self.line_ending().name())
                                    .show_ui(ui, |ui| {
                                        for le in [LineEnding::None, LineEnding::Lf, LineEnding::Cr, LineEnding::CrLf] {
                                            ui.selectable_value(&mut self.s.line_ending, le, le.name());
                                        }
                                    });
                            });
                        }
                    });
                });
                if self.s.transport == Transport::Mqtt {
                    self.mqtt_actions(ui);
                } else {
                    self.quick_send_buttons(ui);
                }
            });
        self.sender_outline(ui, bar.response.rect, send_id, R_CARD, target);
    }

    fn sender_outline(&self, ui: &egui::Ui, rect: Rect, id: egui::Id, radius: CornerRadius, target: Option<Color32>) {
        if ui.memory(|m| m.has_focus(id)) {
            focus_ring(ui, rect, radius.nw as f32, target.unwrap_or_else(ACCENT));
        } else if target.is_some() {
            identity::stripe(ui, rect, target);
        }
    }

    fn quick_send_buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            self.command_strip(ui);
        });
    }

    fn command_strip(&mut self, ui: &mut egui::Ui) {
        let count = self.s.send_buttons.len();
        let mut first_hidden = count;
        for i in 0..count {
            let cmd = &self.s.send_buttons[i];
            let label = if cmd.name.is_empty() { tf("自定义发送 {}", &[&(i + 1)]) } else { truncate(&cmd.name, 20) };
            let width = ui.fonts(|f| f.layout_no_wrap(label.clone(), FontId::proportional(14.), TEXT()).size().x);
            if i >= 5 || ui.available_size_before_wrap().x < width + 130.0 {
                first_hidden = i;
                break;
            }
            let r = ui.push_id(i, |ui| ui.small_button(label)).inner.on_hover_text(format!("{}\n{}", cmd.payload, t("右键编辑")));
            if r.secondary_clicked() || (r.clicked() && cmd.payload.is_empty()) {
                self.send_button_edit = Some((i, cmd.clone()));
            } else if r.clicked() {
                self.send_quick(&cmd.clone());
            }
        }
        if first_hidden < count {
            ui.menu_button(format!("+{}", count - first_hidden), |ui| {
                egui::ScrollArea::vertical().max_height(250.).show(ui, |ui| {
                    for i in first_hidden..count {
                        let cmd = &self.s.send_buttons[i];
                        let label = if cmd.name.is_empty() { tf("自定义发送 {}", &[&(i + 1)]) } else { truncate(&cmd.name, 22) };
                        let (edit, send) = ui
                            .push_id(i, |ui| {
                                ui.horizontal(|ui| {
                                    let edit = icon_button(ui, Icon::Edit, t("编辑发送按钮"), false).clicked();
                                    let r = ui.button(label).on_hover_text(&cmd.payload);
                                    (edit || r.secondary_clicked() || (r.clicked() && cmd.payload.is_empty()), r.clicked())
                                })
                                .inner
                            })
                            .inner;
                        if edit {
                            self.send_button_edit = Some((i, cmd.clone()));
                            ui.close_menu();
                        } else if send {
                            self.send_quick(&cmd.clone());
                            ui.close_menu();
                        }
                    }
                });
            });
        }
        if ui.small_button(t("+ 命令")).on_hover_text(t("将输入内容添加为发送按钮")).clicked() {
            self.send_button_edit = Some((
                count,
                QuickCmd {
                    payload: self.send_text.clone(),
                    hex: self.s.hex_send,
                    ..Default::default()
                },
            ));
            ui.close_menu();
        }
    }

    fn send_button_dialog(&mut self, ctx: &egui::Context) {
        let Some((slot, cmd)) = self.send_button_edit.as_mut() else { return };
        let mut open = true;
        let mut save = false;
        let mut remove = false;
        egui::Window::new(t("编辑发送按钮"))
            .id(egui::Id::new("edit-send-button"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(t("名称"));
                ui.text_edit_singleline(&mut cmd.name);
                ui.label(t("发送内容"));
                ui.text_edit_multiline(&mut cmd.payload);
                ui.checkbox(&mut cmd.hex, "HEX");
                let valid = !cmd.name.trim().is_empty() && !cmd.payload.trim().is_empty();
                let bytes = cmd.bytes(self.s.encoding, self.s.line_ending);
                if let Err(e) = &bytes {
                    ui.colored_label(ERR(), e);
                }
                ui.horizontal(|ui| {
                    save = ui.add_enabled(valid && bytes.is_ok(), egui::Button::new(t("保存"))).clicked();
                    if *slot < self.s.send_buttons.len() {
                        ui.menu_button(RichText::new(t("删除")).color(ERR()), |ui| {
                            remove = ui.button(t("确认删除此命令")).clicked();
                        });
                    }
                });
            });
        if remove {
            self.s.send_buttons.remove(*slot);
        }
        if save {
            if *slot == self.s.send_buttons.len() {
                self.s.send_buttons.push(cmd.clone());
            } else if let Some(current) = self.s.send_buttons.get_mut(*slot) {
                *current = cmd.clone();
            }
        }
        if save || remove || !open {
            self.send_button_edit = None;
        }
    }

    /// 命令栏上方的 AT 指令候选列表
    fn at_popup(&self, ui: &egui::Ui, anchor: Rect, area: Rect, items: &[(&str, &str)]) {
        // Keep completion above the whole sender and inside this session. A
        // short log shows a moving slice around the keyboard selection.
        let rows = (((area.height() - 42.) / 28.) as usize).clamp(1, items.len());
        let start = self.at_sel.saturating_sub(rows / 2).min(items.len() - rows);
        let width = (area.width() - 24.).min(376.);
        egui::Area::new(ui.make_persistent_id("at_popup"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(pos2((anchor.left() - 4.).min(area.right() - width - 20.), area.bottom()))
            .constrain_to(area)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(area));
                ui.spacing_mut().item_spacing.y = 2.;
                ui.spacing_mut().interact_size.y = 18.;
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    for (i, (cmd, desc)) in items.iter().enumerate().skip(start).take(rows) {
                        let on = i == self.at_sel && !cmd.is_empty();
                        egui::Frame::new()
                            .fill(if on { ACCENT().gamma_multiply(0.12) } else { Color32::TRANSPARENT })
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    if !cmd.is_empty() {
                                        ui.label(RichText::new(*cmd).font(FontId::new(12.5, FontFamily::Monospace)).color(if on { ACCENT() } else { TEXT() }));
                                    }
                                    ui.add(egui::Label::new(RichText::new(*desc).size(12.0).color(TEXT2())).truncate());
                                });
                            });
                    }
                    if !items[0].0.is_empty() {
                        ui.label(RichText::new(t("↑↓ 选择    Tab 补全")).small().color(TEXT3()));
                    }
                });
            });
    }

    // ------------------------------------------------------------ 状态栏

    /// 首次运行告知一次匿名统计（第一次上报在启动 30 秒后，这条先出现）。点任一按钮或 × 后不再显示
    fn telemetry_notice(&mut self, ctx: &egui::Context) {
        if self.s.telemetry_noticed || !self.s.telemetry {
            return;
        }
        egui::TopBottomPanel::bottom("telemetry-notice")
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(14, 5)))
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    draw_icon(ui.painter(), r, Icon::Info, ACCENT());
                    ui.add(
                        egui::Label::new(
                            RichText::new(t("QCCOM 会发送匿名使用统计（随机设备 ID、版本、系统、使用时长、打开过哪些页面），不含日志、文件和串口数据。"))
                                .size(12.0)
                                .color(TEXT2()),
                        )
                        .wrap(),
                    );
                    ui.menu_button(t("收集了什么"), |ui| {
                        ui.set_min_width(300.0);
                        ui.label(RichText::new(crate::hub::what_we_send()).font(FontId::new(12.0, FontFamily::Monospace)).color(TEXT2()));
                    });
                    if ui.button(t("知道了")).clicked() {
                        self.s.telemetry_noticed = true;
                    }
                    if ui.button(t("关闭统计")).clicked() {
                        self.s.telemetry = false;
                        self.s.telemetry_noticed = true;
                        crate::hub::set_enabled(false);
                        self.toast(t("已关闭匿名统计，可以在设置里重新打开"), OK());
                    }
                    if icon_button(ui, Icon::Close, t("知道了"), false).clicked() {
                        self.s.telemetry_noticed = true;
                    }
                });
            });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let narrow = ui.available_width() < 810.0;
            let (col, text) = if self.autobaud.is_some() {
                (ACCENT(), t("正在识别波特率").to_string())
            } else if let Some(p) = &self.connected {
                if self.s.transport == Transport::Serial {
                    (OK(), format!("{p}  ·  {}  ·  {}", self.s.cfg.baud, self.s.cfg.short()))
                } else if let Some(n) = self.peers {
                    (OK(), tf("{}  ·  {} 个客户端", &[&p, &n]))
                } else {
                    (OK(), p.clone())
                }
            } else if self.conn.is_some() {
                (ACCENT(), tf("正在连接 {}", &[&self.s.net.label(self.s.transport)]))
            } else if let Some((p, _)) = &self.reconnect {
                if self.s.transport == Transport::Serial {
                    (WARN(), tf("等待 {} 重新插入", &[&p]))
                } else {
                    (WARN(), tf("等待重连 {}", &[&p]))
                }
            } else if self.last_error.is_some() {
                (ERR(), t("未连接").to_string())
            } else {
                (TEXT3(), t("未连接").to_string())
            };
            let connected = self.connected.is_some() && self.autobaud.is_none();
            let state_label = if connected && !narrow { t("已连接") } else { &text };
            let shown_state = if narrow { truncate(state_label, 20) } else { state_label.to_owned() };
            // This indicator always describes the debug transport, even on pages with their own connection.
            let shown_state = if self.page == Page::Debug { shown_state } else { tf("调试连接 · {}", &[&shown_state]) };
            let indicator = egui::Frame::new()
                .fill(BG2())
                .stroke(st(1.0, LINE()))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                        if connected {
                            ui.painter().circle_filled(r.center(), 3.0, col);
                        } else {
                            ui.painter().circle_stroke(r.center(), 2.5, st(1.5, col));
                        }
                        ui.label(RichText::new(shown_state).size(11.5).color(TEXT()));
                    });
                })
                .response;
            identity::stripe(ui, indicator.rect, self.s.target_color());
            indicator.on_hover_text(self.last_error.as_deref().filter(|_| !connected).unwrap_or(&text));
            if connected && !narrow {
                ui.label(RichText::new(truncate(&text, 38)).font(FontId::new(11.5, FontFamily::Monospace)).color(TEXT2()))
                    .on_hover_text(&text);
            }
            let classic = self.page == Page::Debug && self.s.simple_serial;
            if !narrow && !classic && (self.conn.is_some() || self.rx_bytes != 0 || self.tx_bytes != 0) {
                ui.label(
                    RichText::new(format!("RX {}   TX {}", human_bytes(self.rx_bytes), human_bytes(self.tx_bytes)))
                        .monospace()
                        .small()
                        .color(TEXT2()),
                );
            }
            if self.paused && ui.available_width() > 320. {
                ui.label(RichText::new(tf("已暂停，缓冲 {}", &[&human_bytes(self.pause_buf.len() as u64)])).small().color(WARN()));
            }
            if let Some(p) = self.buf.recording_path() {
                let badge = if self.buf.auto_recording() { "● AUTO REC" } else { "● REC" };
                let response = ui
                    .add(egui::Label::new(RichText::new(badge).font(FontId::new(11.0, mono_bold())).color(ERR())).sense(Sense::click()))
                    .on_hover_text(p.display().to_string());
                if self.s.transport == Transport::Serial {
                    response.context_menu(|ui| self.record_menu(ui));
                }
            }
            let more = icon_button(ui, Icon::More, t("状态"), false);
            let popup = ui.id().with("status-more");
            if more.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(popup));
            }
            egui::popup::popup_above_or_below_widget(ui, popup, &more, egui::AboveOrBelow::Above, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.set_min_width(148.0);
                self.status_extras(ui);
                self.status_conns(ui);
                if narrow {
                    self.work_chip(ui);
                }
                if ui.button(t("⌨ 快捷键")).on_hover_ui(|ui| shortcuts_help(ui, &self.km)).clicked() {
                    self.open_settings(prefs::Cat::Keys);
                    ui.close_menu();
                }
                ui.separator();
                ui.label(RichText::new(format!("{}  ·  v{}", self.s.encoding.name(), env!("CARGO_PKG_VERSION"))).small().color(TEXT3()));
            });
            if !narrow {
                self.work_chip(ui);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.work_status(ui);
                let br = self.code.branch();
                if !narrow && !br.is_empty() && ui.available_width() > 170. {
                    let r = ui
                        .add(egui::Label::new(RichText::new(truncate(&br, 24)).small().color(TEXT3())).truncate().sense(Sense::click()))
                        .on_hover_text(t("当前 Git 分支，点击打开 Git 页"));
                    let (ir, _) = ui.allocate_exact_size(vec2(11.0, 11.0), Sense::hover());
                    draw_icon(ui.painter(), ir, Icon::Branch, TEXT3());
                    if r.clicked() {
                        self.set_page(Page::Git);
                    }
                }
                if !narrow {
                    if let Some(p) = self.km.pending() {
                        ui.label(RichText::new(tf("已按下 {}，等待第二个按键…", &[&p])).small().color(ACCENT()));
                    }
                }
                if ui.available_width() < 92. {
                    return;
                }
                let r = ui
                    .add(egui::Label::new(RichText::new(tf("{} 行", &[&group_digits(self.buf.lines.len() as u64)])).small().color(TEXT3())).sense(Sense::click()))
                    .on_hover_text(t("点击查看统计"));
                if r.clicked() {
                    self.wins.stats = !self.wins.stats;
                }
            });
        });
    }

    /// 状态栏里其它在线的连接：点一下切过去
    fn status_conns(&mut self, ui: &mut egui::Ui) {
        let shown = matches!(self.page, Page::Debug | Page::Tools);
        let mut go = None;
        for c in self.live_conns() {
            // 当前页面正显示着的连接左边已经有了
            if (c.current && shown) || c.transport == Transport::Serial {
                continue;
            }
            ui.add_space(6.0);
            let kind = match c.transport {
                Transport::Serial => t("串口"),
                Transport::TcpClient | Transport::TcpServer => "TCP",
                Transport::Udp => "UDP",
                Transport::Mqtt => "MQTT",
                Transport::Ble => "BLE",
                Transport::Ws => "WS",
            };
            let col = if c.up { OK() } else { WARN() };
            let text = format!("● {kind} {}", truncate(&c.name, 22));
            let r = ui.add(egui::Label::new(RichText::new(text).size(11.5).color(if c.unread { col } else { col.gamma_multiply(0.75) })).sense(Sense::click()));
            if r.on_hover_text(t("后台连接：点击切过去")).clicked() {
                go = Some(c.slot);
            }
        }
        if let Some(k) = go {
            self.goto_slot(k);
        }
    }

    /// 跳到某个连接所在的页面
    fn goto_slot(&mut self, k: usize) {
        match toolbox::tool_of_slot(k) {
            Some(tool) => self.open_tool(tool),
            None => self.set_page(Page::Debug),
        }
        self.use_session(k);
    }

    /// 状态栏里的回放、脚本、网络共享、监听口指示（点一下就能操作）
    fn status_extras(&mut self, ui: &mut egui::Ui) {
        let chip = |ui: &mut egui::Ui, text: String, col: Color32, tip: &str| ui.add(egui::Label::new(RichText::new(text).size(11.5).color(col)).sense(Sense::click())).on_hover_text(tip);
        if let Some(r) = &self.replay {
            let (name, pct, speed, paused) = (r.name.clone(), r.progress(), r.speed, r.paused);
            ui.add_space(6.0);
            let text = if paused {
                format!("▶ {} · {}", t("已暂停"), truncate(&name, 24))
            } else {
                format!("▶ {} {:.0}%", truncate(&name, 24), pct * 100.0)
            };
            if chip(ui, text, if paused { WARN() } else { ACCENT() }, t("回放中：点击暂停 / 继续")).clicked() {
                if let Some(r) = self.replay.as_mut() {
                    r.paused = !r.paused;
                }
            }
            let sp = if speed >= 1000.0 { t("最快").to_string() } else { format!("{speed}×") };
            if chip(ui, sp, TEXT2(), t("点击切换回放速度")).clicked() {
                if let Some(r) = self.replay.as_mut() {
                    r.speed = match r.speed {
                        s if s < 1.0 => 1.0,
                        s if s < 2.0 => 2.0,
                        s if s < 4.0 => 4.0,
                        s if s < 10.0 => 10.0,
                        s if s < 1000.0 => 1000.0,
                        _ => 0.5,
                    };
                }
            }
            if chip(ui, "■".into(), TEXT3(), t("停止回放")).clicked() {
                self.replay = None;
                self.buf.sys(t("回放已停止"));
            }
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        if self.s.frame.on {
            ui.add_space(6.0);
            if chip(ui, t("按帧格式分帧").to_string(), ACCENT(), t("收到的数据正按帧格式切分：点击修改或关闭")).clicked() {
                self.wins.frame = true;
            }
        }
        if let Some(sc) = &self.dock.script {
            let name = sc.name.clone();
            ui.add_space(6.0);
            if chip(ui, format!("▶ {}", truncate(&name, 20)), VIOLET(), t("脚本运行中：点击停止")).clicked() {
                if let Some(sc) = &self.dock.script {
                    sc.stop();
                }
            }
        }
        if let Some(b) = &self.bridge {
            ui.add_space(6.0);
            let text = format!("TCP :{} · {}", b.port, b.clients);
            if chip(ui, text, if b.clients > 0 { OK() } else { TEXT2() }, t("串口已共享到网络：点击停止")).clicked() {
                self.toggle_bridge();
            }
        }
        if self.sniff.conn.is_some() {
            ui.add_space(6.0);
            let port = self.s.sniff_port.rsplit(['/', '\\']).next().unwrap_or("").to_string();
            chip(ui, format!("B {port}"), WARN(), t("监听口 B 已打开，收到的数据以 B › 标出"));
        }
    }

    // ------------------------------------------------------------ 日志区

    fn log_font(&self) -> FontId {
        FontId::monospace(self.s.font_size)
    }

    pub(super) fn repaint_log_windows(&self, ctx: &egui::Context) {
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        if self.work.detached && !ctx.embed_viewports() {
            ctx.request_repaint_of(Self::detached_viewport_id());
        }
    }

    pub(super) fn refresh_font_preferences(&self, ctx: &egui::Context) {
        set_font_preferences(ctx, &self.s.fonts);
        self.repaint_log_windows(ctx);
    }

    pub(super) fn refresh_log_font_size(&self, ctx: &egui::Context) {
        ctx.all_styles_mut(|style| {
            style.text_styles.insert(TextStyle::Monospace, self.log_font());
        });
        self.repaint_log_windows(ctx);
    }

    fn log_view(&mut self, ui: &mut egui::Ui) {
        let preview_serial = crate::preview::mode() == Some(crate::preview::Mode::Serial);
        let card_rect = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect(card_rect, R_CARD, BG0(), st(1.0, LINE()), egui::StrokeKind::Inside);
        // 顶部一道渐隐的青色细线，点到为止的科技感
        hgrad_line(&painter, card_rect.top() + 0.5, card_rect.x_range(), ACCENT().gamma_multiply(0.55));

        let font = self.log_font();
        let row_h = (ui.fonts(|f| f.row_height(&font)) + 4.0).round();
        let (n, open) = self.rows();

        let idle_serial = self.s.transport == Transport::Serial && (self.s.simple_serial || preview_serial);
        if n == 0 && self.filtering() && !self.buf.lines.is_empty() {
            painter.text(card_rect.center(), Align2::CENTER_CENTER, t("没有匹配项"), FontId::new(14., bold()), TEXT2());
        } else if n == 0 && self.s.transport == Transport::Mqtt && !self.filtering() {
            self.mqtt_empty(&painter, card_rect);
        } else if n == 0 && !idle_serial {
            if self.s.transport == Transport::Ble {
                let (title, hint) = self.ble_empty_hint();
                empty_state(ui, card_rect, title, &hint, Some(toolbox::Tool::Ble), &self.logo, &self.km);
            } else {
                let (title, hint) = if self.can_send() {
                    (t("已连接，等待数据"), t("设备有输出时会实时显示在这里"))
                } else if self.s.transport == Transport::Serial && self.ports.is_empty() {
                    (t("未发现串口"), t("插入 USB 转串口适配器后，在「设备」中选择端口"))
                } else if self.debug_narrow {
                    (t("准备就绪"), t("在上方选好连接，点「连接」"))
                } else if self.s.transport != Transport::Serial {
                    (t("准备就绪"), t("左侧填好地址，点「连接」"))
                } else {
                    (t("准备就绪"), t("左侧选好端口，点「连接」；不知道波特率就点「⚡ 自动」"))
                };
                let tool = matches!(self.s.transport, Transport::TcpClient | Transport::TcpServer).then_some(toolbox::Tool::Tcp);
                empty_state(ui, card_rect, title, hint, tool, &self.logo, &self.km);
            }
        }

        let inner = card_rect.shrink2(vec2(1.0, 6.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        const BAR_WIDTH: f32 = 10.0;
        const BAR_INNER_MARGIN: f32 = 8.0;
        const BAR_OUTER_MARGIN: f32 = 2.0;
        // Egui's floating style enables translucency. Reserve enough space to
        // keep even the expanded handle outside the clipped log.
        let scroll = egui::style::ScrollStyle {
            bar_width: BAR_WIDTH,
            bar_inner_margin: BAR_INNER_MARGIN,
            bar_outer_margin: BAR_OUTER_MARGIN,
            handle_min_length: 30.0,
            floating_width: 3.0,
            floating_allocated_width: BAR_WIDTH + BAR_INNER_MARGIN + BAR_OUTER_MARGIN,
            dormant_handle_opacity: 0.32,
            active_handle_opacity: 0.54,
            interact_handle_opacity: 0.67,
            ..egui::style::ScrollStyle::floating()
        };
        let wrap = self.s.wrap_log;
        let reserved = vec2(scroll.allocated_width(), if wrap { 0. } else { scroll.allocated_width() });
        let viewport = Rect::from_min_size(inner.min, (inner.size() - reserved).max(egui::Vec2::ZERO));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        child.spacing_mut().scroll = scroll;
        child.visuals_mut().clip_rect_margin = 0.0;
        let digits = (self.buf.total().max(1) as f64).log10().floor() as usize + 1;
        let char_w = ui.fonts(|f| f.glyph_width(&font, '0'));
        let gutter = if self.s.show_ln { (digits.max(4) as f32) * char_w + 22.0 } else { 10.0 };

        let dragging = self.tsel.is_some_and(|s| s.drag);
        // Virtual rows only measure the lines on screen. Reserving both gutters keeps
        // the viewport stable as scrolling exposes lines of different lengths.
        let width = (viewport.width() - gutter - 8.).max(1.);
        let mut index = std::mem::take(&mut self.wrap_index);
        if wrap {
            let filtered = self.filtering();
            index.prepare(&self.s, width, if filtered { 0 } else { self.buf.dropped }, filtered, n);
        } else {
            index.reset();
        }
        let visual = index.start(n);
        let mut sa = egui::ScrollArea::new([!wrap, true])
            .auto_shrink([false, false])
            .min_scrolled_width(0.0)
            .min_scrolled_height(0.0)
            .scroll_bar_visibility(if n == 0 {
                egui::scroll_area::ScrollBarVisibility::AlwaysHidden
            } else {
                egui::scroll_area::ScrollBarVisibility::AlwaysVisible
            });
        let shift = ui.input(|i| i.modifiers.shift);
        let (pressed, down, ptr) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos()));
        let mut clicked: Option<u64> = None;
        let mut ctx_copy: Option<String> = None;
        let mut ctx_cmd: Option<u8> = None;
        let mut diagnose = None;
        let mut ctx_copy_line: Option<String> = None;
        let mut ctx_mark: Option<u64> = None;
        let mut ctx_trigger: Option<String> = None;
        let mut ctx_regs: Option<String> = None;
        let mut ctx_tool: Option<(&'static str, String)> = None;
        let has_svd = self.code.svd.is_some();
        let sel = self.sel.map(|(a, b)| (a.min(b), a.max(b)));
        let tsel = self.tsel.map(|s| s.ordered());
        let sel_fill = ui.visuals().selection.bg_fill;
        // 按下 / 拖动 / 双击落在哪一行哪个字
        let mut press_at: Option<(u64, usize)> = None;
        let mut drag_at: Option<(u64, usize)> = None;
        let mut word_at: Option<(u64, usize, usize)> = None;
        let mut vis_first: Option<(u64, usize)> = None;
        let mut vis_last: Option<(u64, usize)> = None;
        // —— 快速滚动：Alt+滚轮 十倍速、翻页 / 首尾键、中键自动滚动 ——
        let hovered = ui.rect_contains_pointer(viewport);
        let max_y = (visual as f32 * row_h - viewport.height()).max(0.0);
        let mut want = if dragging {
            Some(self.log_scroll_y + self.drag_scroll)
        } else if self.auto_scroll && self.at_bottom {
            Some(max_y)
        } else {
            // Keep the same record in view when the bounded buffer drops older lines.
            self.log_top.and_then(|(id, fraction)| {
                if id < self.buf.dropped {
                    Some(0.0)
                } else {
                    let row = if open == Some(id) { n.checked_sub(1) } else { self.row_index(id) }?;
                    Some((index.start(row) as f32 + fraction.min((index.start(row + 1) - index.start(row)) as f32 - 0.001)) * row_h)
                }
            })
        };
        if let Some(row) = self.scroll_to.take().and_then(|id| self.row_index(id)) {
            want = Some(index.start(row) as f32 * row_h - viewport.height() / 3.0);
        }
        if hovered {
            let (alt, dy) = ui.input(|i| (i.modifiers.alt, i.raw_scroll_delta.y));
            if alt && dy != 0.0 {
                want = Some(self.log_scroll_y - dy * 10.0);
                ui.input_mut(|i| {
                    i.smooth_scroll_delta = egui::Vec2::ZERO;
                    i.raw_scroll_delta = egui::Vec2::ZERO;
                });
            }
        }
        if ui.memory(|m| m.focused().is_none()) && self.goto_time.is_none() {
            let page = (viewport.height() - row_h * 2.0).max(row_h);
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::PageUp) {
                    want = Some(self.log_scroll_y - page);
                }
                if i.consume_key(Modifiers::NONE, Key::PageDown) {
                    want = Some(self.log_scroll_y + page);
                }
                if i.consume_key(Modifiers::COMMAND, Key::Home) {
                    want = Some(0.0);
                }
                if i.consume_key(Modifiers::COMMAND, Key::End) {
                    self.jump_bottom = true;
                    self.auto_scroll = true;
                }
            });
        }
        let (mid_down, mid_up, other_click, esc, hover) = ui.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Middle),
                i.pointer.button_released(egui::PointerButton::Middle),
                i.pointer.primary_pressed() || i.pointer.secondary_pressed(),
                i.key_pressed(Key::Escape),
                i.pointer.hover_pos(),
            )
        });
        if let Some(a) = self.auto_anchor {
            // 再按一下中键 / 任意点击 / Esc 退出；按住拖动后松开也退出
            if mid_down || other_click || esc || mid_up && hover.is_some_and(|p| (p.y - a.y).abs() > 16.0) {
                self.auto_anchor = None;
            } else if let Some(p) = hover {
                let d = p.y - a.y;
                if d.abs() > 8.0 {
                    let dt = ui.input(|i| i.stable_dt).min(0.05);
                    want = Some(self.log_scroll_y + d.signum() * (d.abs() - 8.0).powf(1.25) * 4.0 * dt);
                }
                ui.ctx().set_cursor_icon(if d > 8.0 {
                    egui::CursorIcon::ResizeSouth
                } else if d < -8.0 {
                    egui::CursorIcon::ResizeNorth
                } else {
                    egui::CursorIcon::AllScroll
                });
                ui.ctx().request_repaint();
            }
        } else if mid_down && hovered && n > 0 {
            self.auto_anchor = hover;
        }
        if std::mem::take(&mut self.jump_bottom) {
            want = Some(max_y);
        }
        if let Some(y) = want {
            sa = sa.vertical_scroll_offset(y.clamp(0.0, max_y));
        }
        let now = chrono::Local::now();
        let mut fading = false;
        let mut src_click: Option<(String, usize)> = None;
        let mut measured = Vec::new();
        let out = sa.show_rows(&mut child, row_h, visual, |ui, range| {
            let min_w = ui.available_width();
            let first = index.logical(range.start);
            let last = index.logical(range.end.saturating_sub(1)).saturating_add(1).min(n);
            for i in first..last {
                let id = self.row_id(i, open);
                let Some(l) = self.buf.get(id) else { continue };
                let mut job = self.line_job(id, l, &font, self.s.log_preset);
                if wrap {
                    job.wrap.max_width = width;
                    job.wrap.break_anywhere = true;
                }
                let galley = ui.fonts(|f| f.layout_job(job));
                let w = if wrap { min_w } else { min_w.max(gutter + galley.size().x + 24.) };
                let h = if wrap { ((galley.size().y + 3.) / row_h).ceil().max(1.) as usize } else { 1 };
                if wrap {
                    measured.push((i, h));
                }
                let skip = range.start.saturating_sub(index.start(i)).min(h - 1);
                let (_, mut rect) = ui.allocate_space(vec2(w, (h - skip) as f32 * row_h));
                rect.min.y -= skip as f32 * row_h;
                let resp = ui.interact(rect, ui.id().with(("log-row", id)), Sense::click_and_drag());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let text_pos = pos2(rect.left() + gutter, if wrap { rect.top() + 2. } else { rect.center().y - galley.size().y / 2.0 });
                let nchars = galley.job.text.chars().count();
                let char_at = |pos: egui::Pos2| galley.cursor_from_pos(pos - text_pos).ccursor.index.min(nchars);
                if viewport.intersects(rect) {
                    vis_first.get_or_insert((id, 0));
                    vis_last = Some((id, nchars));
                }
                let in_text = ptr.is_some_and(|pp| pp.x >= text_pos.x - 4.0);
                if let Some(pp) = ptr {
                    if resp.hovered() && in_text {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                    }
                    if pressed && resp.hovered() && in_text {
                        press_at = Some((id, char_at(pp)));
                    }
                    if down && (rect.top()..rect.bottom()).contains(&pp.y) {
                        drag_at = Some((id, char_at(pp)));
                    }
                    if resp.double_clicked() && in_text {
                        let c = char_at(pp);
                        let chars: Vec<char> = galley.job.text.chars().collect();
                        let is_w = |ch: char| ch.is_alphanumeric() || ch == '_';
                        let (mut a, mut b) = (c.min(chars.len()), c.min(chars.len()));
                        while a > 0 && is_w(chars[a - 1]) {
                            a -= 1;
                        }
                        while b < chars.len() && is_w(chars[b]) {
                            b += 1;
                        }
                        if a < b {
                            word_at = Some((id, a, b));
                        }
                    }
                    if resp.triple_clicked() && in_text {
                        word_at = Some((id, 0, nchars));
                    }
                    // Ctrl+点击 main.c:42：在旁边打开代码
                    let ctrl = ui.input(|i| i.modifiers.command);
                    if !preview_serial && ctrl && resp.hovered() && in_text && self.code.root().is_some() {
                        if let Some((_, _, f, line)) = work::src_ref(&l.plain) {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            if resp.clicked() {
                                src_click = Some((f, line));
                            }
                        }
                    }
                }
                let p = ui.painter();
                let hit = self.search_hit == Some(id);
                let selected = sel.is_some_and(|(a, b)| id >= a && id <= b);
                // 行底色：选中 > 搜索命中 > 错误/警告 > 悬停
                let bg = if selected {
                    Some(ACCENT().gamma_multiply(0.13))
                } else if hit {
                    Some(WARN().gamma_multiply(0.14))
                } else if self.s.level_color && l.dir == Dir::Rx && l.level == Level::Error {
                    Some(ERR().gamma_multiply(0.07))
                } else if self.s.level_color && l.dir == Dir::Rx && l.level == Level::Warn {
                    Some(WARN().gamma_multiply(0.045))
                } else if resp.hovered() {
                    Some(tint(6))
                } else {
                    // 新到的行淡入一下青色，看得出“正在来数据”
                    let age = (now - l.ts).num_milliseconds();
                    if l.dir == Dir::Rx && (0..500).contains(&age) {
                        fading = true;
                        Some(ACCENT().gamma_multiply(0.09 * (1.0 - age as f32 / 500.0)))
                    } else {
                        None
                    }
                };
                if let Some(c) = bg {
                    p.rect_filled(rect, 0.0, c);
                }
                // 左侧色条
                let bar = if selected {
                    Some(ACCENT())
                } else if hit {
                    Some(WARN())
                } else {
                    match l.dir {
                        Dir::Tx => Some(VIOLET().gamma_multiply(0.8)),
                        Dir::Rx2 => Some(ink(Color32::from_rgb(0xfb, 0xbf, 0x24)).gamma_multiply(0.7)),
                        Dir::Sys => Some(ACCENT().gamma_multiply(0.5)),
                        Dir::Rx if self.s.level_color => match l.level {
                            Level::Error => Some(ERR()),
                            Level::Warn => Some(WARN()),
                            _ => None,
                        },
                        Dir::Rx => None,
                    }
                };
                if let Some(c) = bar {
                    p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, c);
                }
                if self.s.show_ln {
                    let lane = Rect::from_min_size(rect.min + vec2(2., 0.), vec2(gutter - 8., rect.height()));
                    p.rect_filled(lane, 0., BG1().gamma_multiply(if selected || hit { 0.22 } else { 0.55 }));
                    p.vline(lane.right(), lane.y_range(), st(1., LINE().gamma_multiply(0.65)));
                    let lc = if selected {
                        ACCENT()
                    } else if hit {
                        WARN()
                    } else if resp.hovered() {
                        TEXT()
                    } else {
                        TEXT3()
                    };
                    p.text(
                        pos2(rect.left() + gutter - 12.0, rect.top() + row_h * 0.5),
                        Align2::RIGHT_CENTER,
                        (id + 1).to_string(),
                        font.clone(),
                        lc,
                    );
                }
                if l.bookmark {
                    // 书签：行号左边一个小旗
                    let x = rect.left() + 6.0;
                    let y = rect.top() + row_h * 0.5;
                    p.add(Shape::convex_polygon(
                        vec![pos2(x, y - 5.0), pos2(x + 6.0, y - 5.0), pos2(x + 6.0, y + 5.0), pos2(x + 3.0, y + 2.5), pos2(x, y + 5.0)],
                        ACCENT(),
                        egui::Stroke::NONE,
                    ));
                }
                if let Some(((sa_id, sa_i), (sb_id, sb_i))) = tsel {
                    if id >= sa_id && id <= sb_id {
                        let a = if id == sa_id { sa_i.min(nchars) } else { 0 };
                        let b = if id == sb_id { sb_i.min(nchars) } else { nchars };
                        let mut offset = 0;
                        for part in &galley.rows {
                            let end = offset + part.char_count_excluding_newline();
                            let left = a.max(offset);
                            let right = b.min(end);
                            if left <= right {
                                let xa = part.x_offset(left - offset);
                                let xb = part.x_offset(right - offset) + if id != sb_id && end == nchars { char_w * 0.6 } else { 0. };
                                if xb > xa {
                                    let r = Rect::from_min_max(text_pos + vec2(xa, part.rect.top() - 1.), text_pos + vec2(xb, part.rect.bottom() + 1.));
                                    p.rect_filled(r, 2., sel_fill);
                                }
                            }
                            offset += part.char_count_including_newline();
                        }
                    }
                }
                p.galley(text_pos, galley, LOG_TEXT());
                if resp.clicked() && !in_text {
                    clicked = Some(id);
                }
                resp.context_menu(|ui| {
                    ui.checkbox(&mut self.s.wrap_log, t("自动换行"));
                    let has_sel = tsel.is_some() || sel.is_some();
                    if has_sel && menu_item(ui, t("复制"), "Ctrl+C") {
                        ctx_cmd = Some(1);
                        ui.close_menu();
                    }
                    if has_sel && menu_item(ui, t("复制（含时间戳）"), "") {
                        ctx_cmd = Some(2);
                        ui.close_menu();
                    }
                    if menu_item(ui, t("日志诊断 · 查看事件与原始字节"), "AI") {
                        diagnose = Some(id);
                        ui.close_menu();
                    }
                    if menu_item(ui, t("故障追溯 · 关联代码与 Git"), "AI") {
                        ctx_cmd = Some(if has_sel { 6 } else { 7 });
                        ctx_copy_line = Some(l.plain.clone());
                        ui.close_menu();
                    }
                    if menu_item(ui, t("复制此行"), "") {
                        ctx_copy = Some(if self.s.copy_ts { format_line(l, self.s.view) } else { l.plain.clone() });
                        ui.close_menu();
                    }
                    if l.dir != Dir::Sys && menu_item(ui, t("复制为 HEX"), "") {
                        ctx_copy = Some(l.raw.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "));
                        ui.close_menu();
                    }
                    if menu_item(ui, if l.bookmark { t("移除书签") } else { t("添加书签") }, &self.km.label(Act::LogBookmark)) {
                        ctx_mark = Some(id);
                        ui.close_menu();
                    }
                    if !preview_serial {
                        if has_svd && l.plain.contains(|c: char| c == '=' || c == ':') && menu_item(ui, t("按 SVD 解码寄存器值"), "") {
                            ctx_regs = Some(l.plain.clone());
                            ui.close_menu();
                        }
                        if let Some((_, _, f, line)) = self.code.root().and_then(|_| work::src_ref(&l.plain)) {
                            if menu_item(ui, &tf("在旁边打开 {}:{}", &[&f, &line]), "Ctrl+Click") {
                                src_click = Some((f, line));
                                ui.close_menu();
                            }
                        }
                        ui.menu_button(t("用工具打开"), |ui| {
                            ui.set_min_width(200.0);
                            let line = if self.s.view == ViewMode::Hex && l.dir != Dir::Sys {
                                l.raw.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
                            } else {
                                l.plain.clone()
                            };
                            if menu_item(ui, t("数据转换"), "") {
                                ctx_tool = Some(("convert", line.clone()));
                                ui.close_menu();
                            }
                            if menu_item(ui, t("校验计算"), "") {
                                ctx_tool = Some(("crc", line.clone()));
                                ui.close_menu();
                            }
                        });
                        if menu_item(ui, t("发到社区求助"), "") {
                            ctx_cmd = Some(if has_sel { 4 } else { 5 });
                            ctx_copy_line = Some(l.plain.clone());
                            ui.close_menu();
                        }
                        if l.dir != Dir::Sys && !l.plain.trim().is_empty() && menu_item(ui, t("用此行新建应答规则"), "") {
                            ctx_trigger = Some(l.plain.trim().to_string());
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if menu_item(ui, t("全选"), "Ctrl+A") {
                        ctx_cmd = Some(3);
                        ui.close_menu();
                    }
                });
            }
        });
        // 行号区：整行选择（Shift 扩展）
        if let Some(id) = clicked {
            self.tsel = None;
            self.sel = match self.sel {
                Some((a, _)) if shift => Some((a, id)),
                Some((a, b)) if a == id && b == id => None,
                _ => Some((id, id)),
            };
        }
        // 文字区：按字拖选
        if let Some(at) = press_at {
            self.sel = None;
            match self.tsel.as_mut() {
                Some(ts) if shift => {
                    ts.b = at;
                    ts.drag = true;
                }
                _ => self.tsel = Some(TSel { a: at, b: at, drag: true }),
            }
        }
        self.drag_scroll = 0.0;
        if let Some(ts) = self.tsel.as_mut().filter(|s| s.drag) {
            if down {
                if let Some(at) = drag_at {
                    ts.b = at;
                }
                // 拖出日志区上下边缘：自动滚动，离得越远滚得越快
                if let Some(pp) = ptr {
                    if pp.y < viewport.top() {
                        self.drag_scroll = -((viewport.top() - pp.y) * 0.5).clamp(4.0, 60.0);
                        if let Some(f) = vis_first {
                            ts.b = f;
                        }
                    } else if pp.y > viewport.bottom() {
                        self.drag_scroll = ((pp.y - viewport.bottom()) * 0.5).clamp(4.0, 60.0);
                        if let Some(l) = vis_last {
                            ts.b = l;
                        }
                    }
                }
                ui.ctx().request_repaint();
            } else {
                ts.drag = false;
                if ts.a == ts.b {
                    self.tsel = None;
                }
            }
        }
        if let Some((id, a, b)) = word_at {
            self.sel = None;
            self.tsel = Some(TSel { a: (id, a), b: (id, b), drag: false });
        }
        if let Some(id) = diagnose {
            self.diagnose_row(id);
        }
        match ctx_cmd {
            Some(1) => self.copy_selection(ui.ctx(), false),
            Some(2) => self.copy_selection(ui.ctx(), true),
            Some(3) => self.select_all(),
            Some(6) | Some(7) => {
                let selected = if ctx_cmd == Some(7) {
                    None
                } else if self.tsel.is_some() {
                    self.tsel_text(false)
                } else {
                    self.selected_text(false)
                };
                if let Some(text) = selected.filter(|s| !s.trim().is_empty()).or(ctx_copy_line) {
                    self.studio_trace(text);
                }
            }
            Some(4) | Some(5) => {
                let sel = if ctx_cmd == Some(5) {
                    None
                } else if self.tsel.is_some() {
                    self.tsel_text(true)
                } else {
                    self.selected_text(true)
                };
                if let Some(text) = sel.filter(|x| !x.trim().is_empty()).or(ctx_copy_line) {
                    self.comm.ask_with(&text, "log");
                    self.set_page(Page::Community);
                }
            }
            _ => {}
        }
        if let Some(tv) = ctx_copy {
            ui.ctx().copy_text(tv);
            self.toast(t("已复制"), OK());
        }
        if let Some(id) = ctx_mark {
            self.toggle_bookmark(id);
        }
        if let Some((f, line)) = src_click {
            self.open_src_ref(&f, line);
        }
        if let Some((kind, line)) = ctx_tool {
            let sel = if self.tsel.is_some() { self.tsel_text(false) } else { self.selected_text(false) };
            self.code_to_tool(kind, sel.filter(|x| !x.trim().is_empty()).unwrap_or(line));
        }
        if let Some(text) = ctx_regs {
            if !self.code.decode_regs(&text) {
                self.toast(t("这一行里没认出寄存器值"), TEXT3());
            }
        }
        if let Some(pat) = ctx_trigger {
            self.s.triggers.push(dock::Trigger { pat, ..Default::default() });
            self.dock.trig_open = Some(self.s.triggers.len() - 1);
            self.compile_triggers();
            self.s.dock_tab = 1;
            self.s.show_commands(true);
        }
        if fading {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        self.log_scroll_y = out.state.offset.y;
        let top = self.log_scroll_y / row_h;
        let row = index.logical(top.floor() as usize);
        self.log_top = (row < n).then(|| (self.row_id(row, open), top - index.start(row) as f32));
        for (i, h) in measured {
            if index.measure(i, h) {
                ui.ctx().request_repaint();
            }
        }
        self.wrap_index = index;
        self.at_bottom = self.log_scroll_y >= max_y - 1.0;
        if self.at_bottom {
            self.bottom_total = None;
        } else if self.bottom_total.is_none() {
            self.bottom_total = Some(self.buf.total());
        }
        if visual as f32 * row_h > out.inner_rect.height() {
            let rect = out.inner_rect.translate(vec2(scroll.bar_inner_margin, 0.0));
            self.overview(ui, rect, n, open);
        }
        if let Some(a) = self.auto_anchor {
            let p = ui.painter();
            p.circle(a, 13.0, BG2().gamma_multiply(0.92), st(1.0, ACCENT().gamma_multiply(0.7)));
            p.circle_filled(a, 2.0, ACCENT());
            for s in [-1.0f32, 1.0] {
                let c = a + vec2(0.0, s * 7.0);
                p.add(Shape::convex_polygon(
                    vec![c + vec2(-3.5, -s * 1.5), c + vec2(3.5, -s * 1.5), c + vec2(0.0, s * 2.5)],
                    ACCENT(),
                    egui::Stroke::NONE,
                ));
            }
        }
        if n == 0 && idle_serial && self.goto_time.is_none() {
            self.serial_idle(ui, card_rect);
        }
        self.goto_time_box(ui, card_rect, n, open);
        // 往上翻时出现「回到最新」浮动按钮，带上离开后新来了多少行
        if !self.at_bottom && n > 0 {
            let fresh = self.bottom_total.map(|b| self.buf.total().saturating_sub(b)).unwrap_or(0);
            let label = if fresh > 0 { tf("回到最新（+{} 行）", &[&fresh]) } else { t("回到最新").to_string() };
            let lw = ui.fonts(|f| f.layout_no_wrap(label.clone(), FontId::new(12.5, bold()), TEXT()).size().x);
            let r = Rect::from_center_size(pos2(card_rect.center().x, card_rect.bottom() - 26.0), vec2(lw + 48.0, 30.0));
            let resp = ui.interact(r, ui.id().with("jump"), Sense::click());
            let p = ui.painter();
            p.add(
                epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: shade(170),
                }
                .as_shape(r, CornerRadius::same(15)),
            );
            p.rect(
                r,
                CornerRadius::same(15),
                if resp.hovered() { BG3() } else { BG2() },
                st(1.0, ACCENT().gamma_multiply(0.5)),
                egui::StrokeKind::Inside,
            );
            let a = pos2(r.left() + 20.0, r.center().y);
            p.add(Shape::line(vec![a + vec2(-4.0, -2.0), a + vec2(0.0, 2.5), a + vec2(4.0, -2.0)], st(1.5, ACCENT())));
            p.text(pos2(r.left() + 32.0, r.center().y), Align2::LEFT_CENTER, label, FontId::new(12.5, bold()), TEXT());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.jump_bottom = true;
                self.auto_scroll = true;
                ui.ctx().request_repaint();
            }
        }
    }
}

impl App {
    /// 滚动条旁的概览：错误红、警告黄、书签青、搜索命中白，一眼看出整份日志哪里有事
    fn overview(&mut self, ui: &egui::Ui, rect: Rect, n: usize, open: Option<u64>) {
        use std::hash::{Hash, Hasher};
        let cells = ((rect.height() / 3.0) as usize).max(1);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (n, cells, self.buf.total(), self.buf.dropped, &self.search, self.tag_state.selected, self.s.show_tx).hash(&mut h);
        let key = h.finish();
        let stale = self.ov.1.elapsed() > Duration::from_millis(if key == self.ov.0 { 2000 } else { 300 });
        if stale || self.ov.2.len() != cells {
            let mut v = vec![0u8; cells];
            let search = (!self.search.is_empty()).then_some(self.search.as_str());
            for i in 0..n {
                let Some(l) = self.buf.get(self.row_id(i, open)) else { continue };
                let mut m = match l.level {
                    Level::Error => 1,
                    Level::Warn => 2,
                    _ => 0,
                };
                if l.bookmark {
                    m |= 4;
                }
                if search.is_some_and(|q| find_ci(&l.plain, q).is_some()) {
                    m |= 8;
                }
                if m != 0 {
                    v[i * cells / n] |= m;
                }
            }
            self.ov = (key, Instant::now(), v);
        }
        let p = ui.painter();
        let ch = rect.height() / cells as f32;
        for (i, &m) in self.ov.2.iter().enumerate() {
            if m == 0 {
                continue;
            }
            let y = rect.top() + i as f32 * ch;
            let c = if m & 1 != 0 {
                ERR()
            } else if m & 2 != 0 {
                WARN()
            } else if m & 4 != 0 {
                ACCENT()
            } else {
                TEXT()
            };
            let r = Rect::from_min_max(pos2(rect.right() - 4.0, y), pos2(rect.right() - 1.0, y + ch.max(2.0)));
            p.rect_filled(r, 0.0, c.gamma_multiply(0.85));
            // 搜索命中同时有错误时，左边再补一道白
            if m & 8 != 0 && m & 7 != 0 {
                p.rect_filled(r.translate(vec2(-4.0, 0.0)), 0.0, TEXT().gamma_multiply(0.7));
            }
        }
    }

    /// Ctrl+G：输入时间，跳到那个时刻（或之后第一行）
    fn goto_time_box(&mut self, ui: &mut egui::Ui, card: Rect, n: usize, open: Option<u64>) {
        let Some(mut text) = self.goto_time.take() else { return };
        let mut keep = true;
        let mut go = false;
        let r = Rect::from_center_size(pos2(card.center().x, card.top() + 30.0), vec2(300.0, 36.0));
        let first = (n > 0).then(|| self.buf.get(self.row_id(0, open)).map(|l| l.ts)).flatten();
        let last = (n > 0).then(|| self.buf.get(self.row_id(n - 1, open)).map(|l| l.ts)).flatten();
        egui::Area::new(ui.id().with("goto_time")).fixed_pos(r.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(BG2())
                .stroke(st(1.0, ACCENT().gamma_multiply(0.5)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .shadow(epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: shade(170),
                })
                .show(ui, |ui| {
                    ui.set_width(r.width() - 20.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("跳到时间")).color(TEXT2()).size(12.5));
                        let hint = first.map(|f| f.format("%H:%M:%S").to_string()).unwrap_or_else(|| "12:30:05".into());
                        let te = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(120.0).font(TextStyle::Monospace));
                        if !te.has_focus() && !te.lost_focus() {
                            te.request_focus();
                        }
                        if te.lost_focus() {
                            if ui.input(|i| i.key_pressed(Key::Enter)) {
                                go = true;
                            } else {
                                keep = false;
                            }
                        }
                        if let (Some(f), Some(l)) = (first, last) {
                            ui.label(RichText::new(format!("{}–{}", f.format("%H:%M"), l.format("%H:%M"))).color(TEXT3()).size(11.5));
                        }
                    });
                });
        });
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            keep = false;
        }
        if go {
            match (parse_hms(&text), first, last) {
                (Some(tm), Some(f), Some(l)) => {
                    // 先按最后一行的日期拼；比最后一行还晚就往前一天（跨零点的日志）
                    let mut target = l.date_naive().and_time(tm);
                    if target > l.naive_local() && l.date_naive() > f.date_naive() {
                        target -= chrono::Duration::days(1);
                    }
                    let (mut lo, mut hi) = (0usize, n);
                    while lo < hi {
                        let mid = (lo + hi) / 2;
                        let ts = self.buf.get(self.row_id(mid, open)).map(|l| l.ts.naive_local());
                        if ts.is_some_and(|t| t < target) {
                            lo = mid + 1;
                        } else {
                            hi = mid;
                        }
                    }
                    let i = lo.min(n - 1);
                    let id = self.row_id(i, open);
                    self.auto_scroll = false;
                    self.scroll_to = Some(id);
                    self.sel = Some((id, id));
                    keep = false;
                }
                (None, _, _) => {
                    self.toast(t("时间格式：时:分[:秒[.毫秒]]"), WARN());
                }
                _ => keep = false,
            }
        }
        if keep {
            self.goto_time = Some(text);
        }
    }
}

/// "12:30"、"12:30:05"、"12:30:05.250" → 时间
fn parse_hms(s: &str) -> Option<chrono::NaiveTime> {
    let s = s.trim().replace('：', ":");
    for f in ["%H:%M:%S%.f", "%H:%M:%S", "%H:%M"] {
        if let Ok(t) = chrono::NaiveTime::parse_from_str(&s, f) {
            return Some(t);
        }
    }
    None
}

// ---------------------------------------------------------------- 终端

impl App {
    fn serial_backspace_ui(&mut self, ui: &mut egui::Ui) {
        use crate::termview::SerialBackspace::{Bs, Del};
        let label = match self.s.serial_backspace() {
            Some(Bs) => t("退格 BS"),
            Some(Del) => t("退格 DEL"),
            None => return,
        };
        if ui
            .add_enabled(!self.s.port.is_empty(), egui::Button::new(label).small())
            .on_hover_text(t("点击切换 BS (0x08) 和 DEL (0x7F)，按串口记忆。Ctrl+Backspace 临时发送另一种。"))
            .clicked()
        {
            self.s.toggle_serial_backspace();
            self.tv.focus_req = true;
        }
    }

    fn term_view(&mut self, ui: &mut egui::Ui) {
        self.tv.serial_backspace = self.s.serial_backspace();
        let enc = self.s.encoding;
        let empty = if self.serial_open_pending() {
            let e = (t("终端模式"), t("正在连接…"));
            [e, e]
        } else if !self.can_send() {
            let e = (
                t("终端模式"),
                if self.s.transport == Transport::Serial {
                    t("先在左侧连接串口，然后在这里直接和设备交互")
                } else {
                    t("先连接设备")
                },
            );
            [e, e]
        } else {
            [(t("已连接"), t("点击这里，键盘输入会直接发给设备")), (t("已连接"), t("直接打字，按回车唤出设备的提示符"))]
        };
        self.tv.set_target_color(self.s.target_color());
        if self.tv.snapshot_open() {
            self.tv.set_snapshot_source(&self.s.snapshot_source());
        }
        let o = self.tv.show(ui, &|s| enc.encode(s), Some(empty), false, None);
        if !o.input.is_empty() {
            self.send_raw(o.input);
        }
        if let Some(m) = o.toast {
            self.toast(m, OK());
        }
    }

    fn term_header(&mut self, ui: &mut egui::Ui, narrow: bool) {
        if self.tv.snapshot_open() {
            self.tv.snapshot_button(ui);
            pill(ui, t("只读"), VIOLET());
            return;
        }
        self.serial_backspace_ui(ui);
        let s = &self.tv.term.s;
        if ui.available_width() >= 240.0 {
            let mono = FontId::new(11.5, FontFamily::Monospace);
            ui.label(RichText::new(format!("{}×{}", s.cols, s.rows)).font(mono).color(TEXT3()))
                .on_hover_text(t("终端当前的列数 × 行数（随窗口大小变化）"));
        }
        if s.in_alt() && ui.available_width() >= 260.0 {
            pill(ui, t("全屏程序"), VIOLET());
        }
        if self.tv.scroll > 0 && ui.available_width() >= 260.0 {
            pill(ui, &tf("回滚 {} 行", &[&self.tv.scroll]), WARN());
        }
        let hint = if !self.can_send() {
            if self.s.transport == Transport::Serial {
                t("先在左侧连接串口")
            } else {
                t("先连接设备")
            }
        } else if ui.memory(|m| m.has_focus(self.tv.id())) {
            t("键盘直接发给设备  ·  Ctrl+` 回到日志")
        } else {
            t("点击下方终端区域开始输入")
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.debug_panel_button(ui, DebugDrawer::Commands, narrow);
            ui.add_space(2.0);
            let (r, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
            ui.painter().vline(r.center().x, r.y_range(), st(1.0, LINE()));
            ui.add_space(2.0);
            if ui.available_width() >= 150.0 {
                self.tv.snapshot_button(ui);
            }
            if self.tv.snapshot_open() {
                return;
            }
            if icon_button(ui, Icon::Copy, t("复制整屏文本"), false).clicked() {
                let tv = self.tv.screen_text();
                ui.ctx().copy_text(tv);
                self.toast(t("已复制整屏"), OK());
            }
            if icon_button(ui, Icon::Trash, t("清屏并重置终端（不影响设备）"), false).clicked() {
                self.tv.reset();
                self.tv.scroll = 0;
                self.tv.sel = None;
                self.tv.focus_req = true;
            }
            if matches!(self.s.transport, Transport::Serial | Transport::TcpClient | Transport::TcpServer) {
                let tip = t("把当前行列数告诉设备（发送 stty rows R cols C），\nvi、top、less 等全屏程序就能铺满窗口。\n只适用于 Linux shell，请在提示符下点击。");
                let connected = self.can_send();
                let sync = if ui.available_width() < 190.0 {
                    ui.add_enabled_ui(connected, |ui| icon_button(ui, Icon::Maximize, t("同步窗口大小"), false)).inner.on_hover_text(tip)
                } else {
                    let button = egui::Button::new(RichText::new(t("同步窗口大小")).size(12.0).color(TEXT2()))
                        .fill(BG2())
                        .stroke(st(1.0, LINE()))
                        .corner_radius(R_WIDGET)
                        .min_size(vec2(0.0, 24.0));
                    ui.add_enabled(connected, button).on_hover_text(tip)
                };
                if sync.clicked() {
                    let (c, r) = (self.tv.term.s.cols, self.tv.term.s.rows);
                    self.send_raw(format!("stty rows {r} cols {c}\r").into_bytes());
                    self.tv.focus_req = true;
                }
            }
            if ui.available_width() >= 100.0 {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(hint).size(12.0).color(TEXT3())).truncate()).on_hover_text(hint);
                });
            }
        });
    }
}

impl App {
    fn run_command_shortcut(&mut self, ctx: &egui::Context) -> bool {
        if self.prefs.recording_keys() || self.palette.is_some() || self.s.command_shortcuts.is_empty() {
            return false;
        }
        let Some(enter_modifiers) = crate::keymap::command_input(ctx) else { return false };
        let Some(shortcut) = crate::keymap::CommandShortcut::poll(&self.s.command_shortcuts, ctx) else {
            return false;
        };
        self.km.clear_pending();
        if self.shells.focused(ctx) {
            if !self.shells.focused_command_ready() {
                return true;
            }
            if shortcut.enter {
                let port = self.serial_port_for(self.serial_sidebar_slot()).to_owned();
                let cwd = self.shell_cwd();
                if self.shells.run_focused_command(ctx, &cwd, &shortcut.text, &port) {
                    return true;
                }
            }
        }
        ctx.input_mut(|input| {
            input.events.push(egui::Event::Text(shortcut.text));
            if shortcut.enter {
                input.events.push(egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    modifiers: enter_modifiers,
                    pressed: true,
                    repeat: false,
                });
            }
        });
        true
    }

    /// Dispatch a viewport's keyboard events to its focused pane and connection.
    fn pane_shortcuts(&mut self, ctx: &egui::Context, pane: Option<Pane>, queued: Vec<Act>) -> Vec<Act> {
        let slot = pane.and_then(|p| p.debug_session(self.selected_serial));
        let scope = match pane {
            Some(Pane::Code | Pane::Files) => Scope::Code,
            Some(Pane::Git) => Scope::Git,
            _ if slot.is_some() => Scope::Debug,
            _ => Scope::Global,
        };
        let ssh_terminal = if pane == Some(Pane::Tool(toolbox::Tool::Ssh)) {
            let ssh = &mut self.tb.ssh;
            ssh.tabs.get_mut(ssh.active).is_some_and(|session| ctx.memory(|m| m.has_focus(session.tv().id())))
        } else {
            false
        };
        let term_focused = ssh_terminal || self.shells.focused(ctx) || slot.is_some_and(|slot| self.with_session(slot, |app| app.s.terminal && ctx.memory(|m| m.has_focus(app.tv.id()))));
        if self.tag_editor.is_some() {
            return Vec::new();
        }
        let mut acts = if self.prefs.recording_keys() || self.palette.is_some() || self.run_command_shortcut(ctx) {
            vec![]
        } else {
            self.km.poll(ctx, scope, term_focused)
        };
        acts.extend(queued);
        let acts = if crate::preview::is_workbench() {
            self.run_global(ctx, acts)
        } else {
            if acts.contains(&Act::ToggleStudio) {
                self.toggle_studio();
            }
            acts
        };
        if let Some(slot) = slot {
            self.with_session(slot, |app| app.shortcuts(ctx, &acts, term_focused));
        }
        acts
    }

    /// 调试页的命令（按键已经由 Keymap 翻译好）
    fn shortcuts(&mut self, ctx: &egui::Context, acts: &[Act], term_focused: bool) {
        for a in acts {
            match *a {
                Act::ToggleTerminal => {
                    self.s.terminal = !self.s.terminal;
                    self.tv.focus_req = self.s.terminal;
                }
                Act::Connect => {
                    if self.autobaud.is_none() {
                        self.toggle_connect();
                    }
                }
                Act::LogFind => {
                    if !self.s.terminal {
                        self.focus_search = true;
                    }
                }
                Act::LogGotoTime => {
                    if !self.s.terminal {
                        self.goto_time = Some(String::new());
                    }
                }
                Act::LogClear => self.clear(),
                Act::LogSave => self.save(),
                Act::LogPause => self.toggle_pause(),
                Act::LogSelectAll => self.select_all(),
                Act::FocusCmdBar => self.focus_send = true,
                Act::ToggleSidebar => self.toggle_debug_panel(DebugDrawer::Devices, self.debug_narrow),
                Act::ToggleCmdPanel if self.s.transport == Transport::Serial && (self.s.simple_serial || crate::preview::mode() == Some(crate::preview::Mode::Serial)) => {
                    self.classic_commands = !self.classic_commands
                }
                Act::ToggleCmdPanel => self.toggle_debug_panel(DebugDrawer::Commands, self.debug_narrow),
                Act::LogMarker => self.insert_marker(),
                Act::LogBookmark => {
                    let id = self.sel.map(|s| s.1).unwrap_or(self.buf.total().saturating_sub(1));
                    self.toggle_bookmark(id);
                }
                Act::LogNextMark => self.next_bookmark(false),
                Act::LogPrevMark => self.next_bookmark(true),
                Act::LogRules => self.wins.rules = !self.wins.rules,
                Act::LogStats => self.wins.stats = !self.wins.stats,
                Act::LogOpen => self.open_log_file(false),
                Act::TogglePlot => self.s.plot.on = !self.s.plot.on,
                Act::Modbus => self.mb.open = !self.mb.open,
                Act::SendFile => self.xf.open = !self.xf.open,
                Act::Quick(n) => {
                    let c = self.s.groups.get(self.s.cur_group).and_then(|g| g.cmds.get(n as usize)).cloned();
                    if let Some(c) = c {
                        self.send_quick(&c);
                    }
                }
                _ => {}
            }
        }
        if term_focused {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !ctx.wants_keyboard_input() {
            self.sel = None;
            self.tsel = None;
        }
        // 没有输入框聚焦时，Ctrl+C 复制选中的内容
        let nothing_focused = ctx.memory(|m| m.focused().is_none());
        if nothing_focused && (self.sel.is_some() || self.tsel.is_some()) && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            self.copy_selection(ctx, self.s.copy_ts);
        }
    }

    /// 和页面无关的命令：命令面板、设置、切换页面、主题…；返回剩下的交给页面处理
    fn run_global(&mut self, ctx: &egui::Context, acts: Vec<Act>) -> Vec<Act> {
        let mut rest = vec![];
        for a in acts {
            match a {
                Act::Palette => self.open_palette(),
                Act::Settings => self.open_settings(prefs::Cat::General),
                Act::Keymap => self.open_settings(prefs::Cat::Keys),
                Act::OpenProject => {
                    self.set_page(Page::Code);
                    self.code.pick_project();
                }
                Act::PageDebug | Act::PageCode | Act::PageGit | Act::PageTools | Act::PageCompare => {
                    self.nav_manual();
                    match a {
                        Act::PageDebug => self.set_page(Page::Debug),
                        Act::PageCode => self.set_page(Page::Code),
                        Act::PageGit => self.set_page(Page::Git),
                        Act::PageTools => {
                            self.tb.catalog_open = !self.tb.catalog_open;
                            self.tb.catalog_focus = self.tb.catalog_open;
                        }
                        _ => self.set_page(Page::Compare),
                    }
                }
                Act::NavBack => self.nav_go(true),
                Act::NavFwd => self.nav_go(false),
                Act::ToggleStudio => self.toggle_studio(),
                Act::SideToggle => self.toggle_side(),
                Act::SideRight => self.set_dock_pos(work::DockPos::Right),
                Act::SideBottom => self.set_dock_pos(work::DockPos::Bottom),
                Act::SideSwap => self.swap_side(),
                Act::FocusMode => {
                    self.work.focus = !self.work.focus;
                    self.toast(
                        if self.work.focus {
                            t("专注模式：暂停自动弹出副页面")
                        } else {
                            t("已退出专注模式")
                        },
                        ACCENT(),
                    );
                }
                Act::ThemeToggle => {
                    let light = !is_light();
                    self.set_theme(ctx, if light { "light" } else { "dark" });
                }
                Act::CheckUpdate => self.check_update(true),
                Act::BitCalc => self.bitcalc.toggle(),
                Act::ToggleBg => {
                    if crate::bgimg::any(&self.s.bg) {
                        self.s.bg.on = !self.s.bg.on;
                    } else {
                        self.open_settings(prefs::Cat::Appearance);
                    }
                }
                Act::Checksum => self.calc.open = !self.calc.open,
                Act::NewWindow => self.new_window(),
                Act::ToggleShell => {
                    if std::mem::take(&mut self.tb.catalog_open) && self.shells.s.open {
                        continue;
                    }
                    let cwd = self.shell_cwd();
                    self.shells.toggle(ctx, &cwd);
                }
                Act::NewShell => {
                    self.tb.catalog_open = false;
                    let cwd = self.shell_cwd();
                    self.shells.new_shell(ctx, None, &cwd);
                }
                _ => rest.push(a),
            }
        }
        rest
    }

    pub(crate) fn set_theme(&mut self, ctx: &egui::Context, mode: &str) {
        self.s.theme = mode.to_string();
        apply(ctx, self.s.font_size, mode);
        self.code.s.colors.apply();
        self.repaint_log_windows(ctx);
        if crate::preview::is_workbench() {
            if let Err(error) = crate::history::store::write_atomic(&crate::shared_dir().join("theme"), mode.as_bytes()) {
                self.toast(error.to_string(), WARN());
            }
        }
        self.parse_keywords();
        self.compile_rules();
    }

    /// 主题设成跟随系统时，系统切换深浅色后跟着变
    fn follow_system_theme(&mut self, ctx: &egui::Context) {
        if self.s.theme == "system" && (ctx.system_theme() == Some(egui::Theme::Light)) != is_light() {
            apply(ctx, self.s.font_size, "system");
            self.code.s.colors.apply();
            self.repaint_log_windows(ctx);
            self.parse_keywords();
            self.compile_rules();
        }
    }

    /// 代码页换了工程：Git 页、终端、HTTP / TFTP 共享目录跟着换
    fn project_changed(&mut self, p: &std::path::Path) {
        self.gitv.follow_project(p);
        let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
        let ps = p.to_string_lossy().to_string();
        let prev = std::mem::replace(&mut self.last_project, ps.clone());
        if prev != ps {
            self.shells.project_changed();
        }
        for r in [&mut self.s.tb.tftp_root, &mut self.s.tb.http_root] {
            if r.is_empty() || *r == home || (!prev.is_empty() && *r == prev) {
                *r = ps.clone();
            }
        }
        self.work_project_changed(p);
    }

    fn open_settings(&mut self, cat: prefs::Cat) {
        self.prefs.search.clear();
        self.prefs.cat = cat;
        self.set_page(Page::Settings);
    }

    fn debug_page(&mut self, ctx: &egui::Context) {
        self.use_slot(0);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.serial_debug_in(ui, false, false));
    }

    fn serial_debug_in(&mut self, ui: &mut egui::Ui, compact: bool, fixed_serial: bool) {
        let api_mode = std::mem::take(&mut self.s.api_mode);
        ui.push_id(("serial-content", self.session_slot), |ui| {
            if self.s.simple_serial || crate::preview::mode() == Some(crate::preview::Mode::Serial) {
                self.classic_serial_ui(ui, if compact { SerialTarget::Side } else { SerialTarget::Main }, fixed_serial);
            } else {
                self.debug_view(ui, compact, fixed_serial);
            }
        });
        self.s.api_mode = api_mode;
    }

    /// 调试页画进一块区域；compact = 副页面精简版：不要左侧栏和快捷命令栏
    pub(super) fn debug_in(&mut self, ui: &mut egui::Ui, compact: bool) {
        self.debug_view(ui, compact, false);
    }

    fn debug_view(&mut self, ui: &mut egui::Ui, compact: bool, fixed_serial: bool) {
        let salt = ui.id();
        let area = ui.available_rect_before_wrap();
        let narrow = compact || area.width() < 860.0;
        self.debug_narrow = narrow;
        self.compact_header = compact;
        if !narrow {
            self.debug_drawer = None;
        }
        if !compact && !narrow {
            let commands_min = if self.s.commands_open() && !self.s.api_mode { 220.0 } else { 0.0 };
            let max_width = (ui.available_width() - MIN_LOG_PANE_WIDTH - commands_min).clamp(240.0, 460.0);
            let id = if self.page == Page::Debug { "serial-devices-panel" } else { "tool-connection-panel" };
            egui::SidePanel::left(id)
                .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin {
                    left: 16,
                    right: 14,
                    top: 14,
                    bottom: 8,
                }))
                .default_width(276.0)
                .width_range(240.0..=max_width)
                .resizable(true)
                .show_separator_line(true)
                .show_animated_inside(ui, self.s.sidebar, |ui| bounded_sidebar(ui, |ui| self.sidebar(ui)));
        }
        if self.s.api_mode {
            if narrow {
                egui::TopBottomPanel::top(salt.with("api-header")).show_inside(ui, |ui| self.debug_panel_button(ui, DebugDrawer::Devices, true));
                self.show_debug_drawer(ui, salt, area);
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 14,
                    bottom: 10,
                }))
                .show_inside(ui, |ui| self.api_page(ui));
            return;
        }
        if !compact && !narrow {
            let commands_max = (ui.available_width() - MIN_LOG_PANE_WIDTH).max(220.0);
            let commands_id = if self.s.transport == Transport::Serial && !self.s.port.is_empty() {
                egui::Id::new(("serial-commands", &self.s.port))
            } else {
                salt.with("cmds")
            };
            let action = egui::SidePanel::right(commands_id)
                .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin {
                    left: 14,
                    right: 14,
                    top: 14,
                    bottom: 8,
                }))
                .default_width(272.0f32.min(commands_max))
                .width_range(220.0..=commands_max)
                .resizable(true)
                .show_animated_inside(ui, self.s.commands_open(), |ui| self.dock_ui(ui))
                .and_then(|r| r.inner);
            self.handle_dock_action(action);
        }
        egui::TopBottomPanel::top(salt.with("header"))
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin {
                left: 12,
                right: 14,
                top: 10,
                bottom: 8,
            }))
            .show_separator_line(true)
            .show_inside(ui, |ui| self.header(ui, narrow));
        if narrow {
            self.show_debug_drawer(ui, salt, area);
        }
        if !self.s.terminal || self.s.transport == Transport::Mqtt {
            let mut hint_area = ui.available_rect_before_wrap();
            egui::TopBottomPanel::bottom(salt.with("cmd"))
                .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin {
                    left: 12,
                    right: 14,
                    top: 8,
                    bottom: 10,
                }))
                .show_separator_line(false)
                .show_inside(ui, |ui| {
                    if self.s.transport == Transport::Mqtt {
                        self.mqtt_publish_bar(ui);
                    }
                    if !self.s.terminal {
                        hint_area.max.y = ui.max_rect().top() - 12.;
                        self.command_bar(ui, hint_area);
                    }
                });
        }
        let bottom = if self.s.terminal { 10 } else { 0 };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin { left: 12, right: 14, top: 0, bottom }))
            .show_inside(ui, |ui| {
                if self.s.terminal {
                    self.term_view(ui);
                    return;
                }
                if self.s.transport == Transport::Serial && !fixed_serial {
                    self.serial_tab_bar(ui);
                }
                if self.plot.lab.visible {
                    self.instrument_pane(ui);
                    return;
                }
                self.serial_notice(ui);
                let rest = if self.s.plot.on { self.plot_split(ui) } else { ui.available_rect_before_wrap() };
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rest).id_salt(("log", self.session_slot)));
                self.log_view(&mut child);
            });
    }

    fn show_debug_drawer(&mut self, ui: &egui::Ui, salt: egui::Id, area: Rect) {
        let Some(drawer) = self.debug_drawer else { return };
        let ctx = ui.ctx();
        let focused = self.work.detached || self.work.rect.is_none() || self.work.side_maximized || self.work.focus_side == self.compact_header;
        if focused && !ctx.memory(|m| m.any_popup_open() || m.top_modal_layer().is_some()) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.debug_drawer = None;
            return;
        }
        let width = (area.width() - 30.).clamp(160., 320.);
        let height = (area.height() - 118.).clamp(100., 560.);
        let (title, x) = match drawer {
            DebugDrawer::Devices => (if self.s.transport == Transport::Serial { t("设备") } else { t("配置") }, area.left() + 6.),
            DebugDrawer::Commands => (t("快捷命令面板"), area.right() - width - 22.),
        };
        let mut open = true;
        let mut action = None;
        egui::Window::new(title)
            .id(salt.with(("drawer", self.session_slot, drawer)))
            .fixed_pos(pos2(x, area.top() + 48.))
            .constrain_to(area)
            .fixed_size(vec2(width, height))
            .collapsible(false)
            .open(&mut open)
            .show(ctx, |ui| match drawer {
                DebugDrawer::Devices if self.s.transport != Transport::Serial => {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.protocol_controls(ui));
                }
                DebugDrawer::Devices => self.sidebar(ui),
                DebugDrawer::Commands => action = self.dock_ui(ui),
            });
        if !open {
            self.debug_drawer = None;
        }
        self.handle_dock_action(action);
    }

    fn handle_dock_action(&mut self, action: Option<CmdAction>) {
        match action {
            Some(CmdAction::Send(cmd)) => self.send_quick(&cmd),
            Some(CmdAction::SendAll(group)) => self.send_group(group),
            None => return,
        }
        if self.s.terminal {
            self.tv.focus_req = true;
        }
    }

    /// 日志上方的波形图，和日志之间可以拖动分隔线调整高度
    fn plot_split(&mut self, ui: &mut egui::Ui) -> Rect {
        let full = ui.available_rect_before_wrap();
        let h = self.s.plot.height.clamp(90.0, (full.height() - 140.0).max(90.0));
        let r = Rect::from_min_size(full.min + vec2(0.0, 2.0), vec2(full.width(), h));
        self.plot_pane(ui, r);
        let split = Rect::from_min_size(pos2(full.left(), r.bottom()), vec2(full.width(), 8.0));
        let sr = ui.interact(split, ui.make_persistent_id("plot_split"), Sense::drag());
        if sr.hovered() || sr.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            ui.painter().hline(split.x_range().shrink(full.width() * 0.4), split.center().y, st(2.0, ACCENT().gamma_multiply(0.6)));
        }
        if sr.dragged() {
            self.s.plot.height = h + sr.drag_delta().y;
        }
        Rect::from_min_max(pos2(full.left(), split.bottom()), full.max)
    }
}

impl App {
    fn set_page(&mut self, p: Page) {
        self.tb.catalog_open = false;
        self.work.side_maximized = false;
        self.work.focus_side = false;
        if self.page == p {
            return;
        }
        if p == Page::Settings || p == Page::Community {
            self.prev_page = self.page;
        }
        self.page = p;
        crate::hub::count(match p {
            Page::Debug => "page.debug",
            Page::Code => "page.code",
            Page::Git => "page.git",
            Page::Compare => "page.compare",
            Page::Tools => "page.tools",
            Page::Settings => "page.settings",
            Page::Community => "page.community",
        });
        match p {
            Page::Code => self.code.activate(),
            Page::Git => {
                let root = self.code.root().map(|r| r.to_path_buf());
                self.gitv.activate(root.as_deref());
            }
            Page::Debug => self.tv.focus_req = self.s.terminal,
            Page::Tools | Page::Settings | Page::Compare | Page::Community => {}
        }
    }

    /// 系统右键菜单 / 命令行的请求
    fn handle_req(&mut self, r: crate::shellint::Req) {
        use crate::shellint::Req;
        match r {
            Req::Activate => return,
            Req::Open(p) => {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if matches!(ext.as_str(), "qcap" | "mf4" | "qrec") {
                    self.set_page(Page::Debug);
                    self.with_session(self.selected_serial, |app| {
                        app.open_lab();
                        app.plot.lab.open_path(p);
                    });
                } else if ext == "log" {
                    self.set_page(Page::Debug);
                    self.with_session(self.selected_serial, |app| app.load_log_path(&p, false));
                } else {
                    self.set_page(Page::Code);
                    self.code.open_file(&p, None);
                }
            }
            Req::Project(p) => {
                if p.is_dir() {
                    self.code.open_root(p);
                    self.set_page(Page::Code);
                } else {
                    self.toast(tf("无法打开文件夹：{}", &[&p.display()]), ERR());
                }
            }
            Req::Compare(p) => {
                let first = self.cmpv.pending_left().is_none();
                self.cmpv.drop_files(vec![p.clone()]);
                if first {
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.toast(tf("已选为左侧：{}，再选一个「用 QCCOM 比较」", &[&name]), ACCENT());
                }
                self.set_page(Page::Compare);
            }
            Req::Pair(a, b) => {
                self.cmpv.open(&a, &b, None);
                self.set_page(Page::Compare);
            }
        }
        self.compare_events();
    }

    /// 打开比较页比较两边；带名字的一边是只读的临时文件
    fn compare_sides(&mut self, a: PathBuf, la: Option<String>, b: PathBuf, lb: Option<String>) {
        use crate::compareview::Side;
        if la.is_none() && lb.is_none() {
            self.cmpv.open(&a, &b, None);
        } else {
            let mode = crate::compare::guess_mode(&a, &b);
            let side = |p: &PathBuf, l: Option<String>| match l {
                Some(l) => Side::labeled(p, &l),
                None => Side::file(p),
            };
            self.cmpv.open_sides(side(&a, la), side(&b, lb), mode);
        }
        self.reveal(Pane::Compare, "compare", work::Strength::Strong);
        self.compare_events();
    }

    fn compare_events(&mut self) {
        for e in std::mem::take(&mut self.cmpv.events) {
            match e {
                crate::compareview::CmpEvt::Toast(m, c) => self.toast(m, c),
                crate::compareview::CmpEvt::OpenFile(p, line) => {
                    self.code.open_file(&p, Some((line, None)));
                    self.reveal(Pane::Code, "cmp.open", work::Strength::Strong);
                }
            }
        }
    }

    /// 最左侧的活动栏（类似 VS Code）：调试 / 代码 / Git，底部是语言和更新
    /// 新开 shell 的工作目录：代码页打开的工程，否则用户主目录
    fn shell_cwd(&self) -> PathBuf {
        self.code
            .root()
            .map(|p| p.to_path_buf())
            .or_else(|| Some(PathBuf::from(&self.code.s.root)).filter(|p| !p.as_os_str().is_empty() && p.is_dir()))
            .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn activity_status(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::new().fill(BG0()).inner_margin(egui::Margin::symmetric(14, 4)))
            .show_separator_line(true)
            .show(ctx, |ui| self.status_bar(ui));
        self.ai_ui(ctx);
        if self.tour.is_none() {
            self.shell_menu_notice(ctx);
            self.telemetry_notice(ctx);
        }
        self.send_button_dialog(ctx);
        self.diagnostics.banner(ctx);
        let previous = (self.page, self.s.tb.tool, self.tb.catalog_open);
        self.activity_bar(ctx);
        if self.studio_full() && previous != (self.page, self.s.tb.tool, self.tb.catalog_open) {
            self.studio_reveal_project();
        }
        self.studio_ui(ctx);
        self.shells.poll(ctx.input(|i| i.focused));
        let cwd = self.shell_cwd();
        let mcu_slot = self.serial_sidebar_slot();
        let mcu_port = self.serial_port_for(mcu_slot).to_owned();
        self.shells.ui(ctx, &cwd, &mcu_port, &self.ports, !self.tb.catalog_open && !self.studio_full());
        for e in std::mem::take(&mut self.shells.events) {
            match e {
                ShellEvt::Toast(m) => self.toast(m, WARN()),
                ShellEvt::Done(title, d) => {
                    self.toast(tf("「{}」的命令跑完了（用时 {} 秒）", &[&title, &d.as_secs()]), OK());
                    if !ctx.input(|i| i.focused) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
                    }
                }
                ShellEvt::Open(p, line) => {
                    self.code.open_file(&p, Some((line, None)));
                    self.reveal(Pane::Code, "shell.open", work::Strength::Strong);
                }
                ShellEvt::Task(name, cmd) => self.flash_checkpoint(&name, &cmd),
                ShellEvt::Command(command) => {
                    let crate::shell::ShellCommand {
                        id,
                        line,
                        row,
                        data,
                        monitor,
                        build_workspace,
                    } = command;
                    if let Some(workspace) = build_workspace {
                        if let Err(error) = self.code.save_for_mcu_build(&workspace) {
                            self.toast(error, ERR());
                            self.reveal(Pane::Code, "mcu.save", work::Strength::Strong);
                            continue;
                        }
                    }
                    let monitor = monitor.as_deref().and_then(|name| {
                        if name == mcu_port {
                            Some(mcu_slot)
                        } else {
                            self.serial_tabs.iter().copied().find(|&slot| self.serial_port_for(slot) == name)
                        }
                    });
                    if let Some(releases) = self.lend_port(id, &line, row, monitor) {
                        self.shells.submit(id, data, releases);
                        if let Some(slot) = monitor {
                            self.show_mcu_serial(slot);
                        }
                    }
                }
                ShellEvt::SelectSerial(port) => {
                    if self.work.serial_devices_side && self.serial_split_active() {
                        self.choose_serial_port_in(&port, false, work::SerialTarget::Side);
                    } else {
                        self.choose_serial_port(&port, false);
                    }
                }
                ShellEvt::ShowSerialDevices => self.show_mcu_serial(mcu_slot),
                ShellEvt::MonitorSerial => self.monitor_mcu_serial(mcu_slot),
            }
        }
    }

    // The code and Git panes may be hidden, split or detached. Consume these
    // signals once per main window update, independent of which pane has focus.
    fn sync_workspace(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused && i.viewport().minimized != Some(true));
        let was_focused = std::mem::replace(&mut self.workspace_focused, focused);
        if self.shells.take_workspace_change(ctx) || (focused && !was_focused) {
            self.code.request_refresh();
            self.gitv.request_refresh();
        }
        self.gitv.poll_pending_operation();
        self.code.poll_workspace(ctx);
    }

    fn activity_bar(&mut self, ctx: &egui::Context) {
        let bar = egui::SidePanel::left("activity")
            .frame(egui::Frame::new().fill(BG0()).inner_margin(egui::Margin { left: 0, right: 0, top: 8, bottom: 8 }))
            .exact_width(density().rail_width())
            .resizable(false)
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                rail_wash(ui);
                let footer_rows = if matches!(self.upd, Upd::Idle) { 4.0 } else { 5.0 };
                let nav_height = (ui.available_height() - footer_rows * (density().rail_height() + ui.spacing().item_spacing.y)).max(1.0);
                let arrow_height = ui.spacing().interact_size.y.max(24.);
                let arrow_row = arrow_height + ui.spacing().item_spacing.y;
                let hint_id = ui.make_persistent_id("navigation-overflow");
                let overflow = ui.data(|d| d.get_temp::<bool>(hint_id)).unwrap_or(false);
                let mut nav = egui::ScrollArea::vertical()
                    .id_salt("workspace-navigation")
                    .min_scrolled_height(1.)
                    .max_height((nav_height - if overflow { arrow_row } else { 0. }).max(1.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let logo = activity_item(ui, &format!("QCCOM  ·  {}", t("独立运行")), false, None, |p, center, _| {
                            p.image(
                                self.logo.id(),
                                Rect::from_center_size(center, vec2(28.0, 28.0)),
                                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                                logo_tint(),
                            );
                        });
                        logo.context_menu(|ui| self.independent_items(ui));
                        let menu = logo.id.with("launch");
                        if logo.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(menu));
                        }
                        egui::popup::popup_below_widget(ui, menu, &logo, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| self.independent_items(ui));
                        self.activity_page(ui, Pane::Debug, Icon::Pulse, t("串口"), t("串口调试"));
                        for tool in toolbox::MAIN_TOOLS {
                            self.activity_tool(ui, tool, true);
                        }
                        ui.separator();
                        for (pane, icon, name, tip) in [
                            (Pane::Code, Icon::Code, t("代码"), t("代码查看：打开工程、跳转定义、宏展开")),
                            (Pane::Git, Icon::Branch, "Git", t("版本管理（Git / SVN）")),
                            (Pane::Compare, Icon::Compare, t("比较"), t("比较与合并：文件夹、文本、十六进制、三方合并")),
                        ] {
                            self.activity_page(ui, pane, icon, name, tip);
                        }
                        let catalog = self.tb.catalog_open;
                        let entry = activity_label(ui, Icon::Toolbox, t("工具箱"), &self.tools_tip(), catalog, None);
                        if catalog && self.tb.catalog_focus {
                            entry.scroll_to_me(None);
                            ui.data_mut(|d| d.remove::<Pane>(egui::Id::new("active-rail-pane")));
                        }
                        if entry.clicked() {
                            self.tb.catalog_open = !self.tb.catalog_open;
                            self.tb.catalog_focus = self.tb.catalog_open;
                        }
                        let layout = activity_label(ui, Icon::Split, t("布局"), t("格局和布局方案"), false, None);
                        let id = ui.make_persistent_id("rail-layout");
                        if layout.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(id));
                        }
                        egui::popup::popup_above_or_below_widget(ui, id, &layout, egui::AboveOrBelow::Above, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                            egui::ScrollArea::vertical().max_height((nav_height - 12.0).max(150.0)).show(ui, |ui| self.layout_menu(ui));
                        });
                        let mut icons = self.s.tb.activity_pins.clone();
                        for &tool in &self.s.tb.opened {
                            if !icons.contains(&tool) {
                                icons.push(tool);
                            }
                        }
                        for tool in icons {
                            if !toolbox::MAIN_TOOLS.contains(&tool) {
                                self.activity_tool(ui, tool, false);
                            }
                        }
                    });
                let needs_scroll = nav.content_size.y > nav_height + 0.5;
                if needs_scroll != overflow {
                    ui.data_mut(|d| d.insert_temp(hint_id, needs_scroll));
                    ui.ctx().request_repaint();
                }
                if overflow && needs_scroll {
                    let max = (nav.content_size.y - nav.inner_rect.height()).max(0.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.;
                        ui.spacing_mut().button_padding = vec2(2., 2.);
                        let size = vec2((density().rail_width() - 6.) / 2., arrow_height);
                        ui.add_space(2.);
                        for (arrow, tip, dir, enabled) in [("↑", t("上移"), -1., nav.state.offset.y > 0.5), ("↓", t("下移"), 1., nav.state.offset.y + 0.5 < max)] {
                            let button = egui::Button::new(RichText::new(arrow).size(14.)).min_size(size);
                            if ui.add_enabled(enabled, button).on_hover_text(tip).clicked() {
                                nav.state.offset.y = (nav.state.offset.y + dir * nav.inner_rect.height() * 0.85).clamp(0., max);
                                nav.state.store(ui.ctx(), nav.id);
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                }
                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    // 齿轮：设置、命令面板、主题、语言等不常用入口都收在这里
                    let r = activity_button(ui, Icon::Gear, t("管理"), self.page == Page::Settings, None);
                    let tip = format!("{}  {}", t("终端"), self.km.label(Act::ToggleShell));
                    if activity_button(ui, Icon::Terminal, &tip, self.shells.s.open && !self.tb.catalog_open, None).clicked() {
                        self.pending_acts.push(Act::ToggleShell);
                    }
                    let tip = self.community_tip();
                    let dot = self.comm.has_news().then_some(ACCENT());
                    if activity_button(ui, Icon::Chat, &tip, self.page == Page::Community, dot).clicked() {
                        self.toggle_community();
                    }
                    let help = format!("{}  {}", t("显示 / 隐藏 AI 对话"), self.km.label(Act::ToggleStudio));
                    let assistant = activity_label(ui, Icon::Relations, "AI", &help, self.studio.open, None);
                    if assistant.clicked() {
                        self.toggle_studio();
                    }
                    assistant.context_menu(|ui| self.studio_launch_menu(ui));
                    let id = egui::Id::new("gear-menu");
                    if r.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(id));
                    }
                    let mut pick: Option<Act> = None;
                    let mut theme: Option<&'static str> = None;
                    egui::popup::popup_above_or_below_widget(ui, id, &r, egui::AboveOrBelow::Above, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                        ui.set_min_width(230.0);
                        for a in [Act::Palette, Act::Settings, Act::Keymap] {
                            let keys = self.km.label(a);
                            if menu_item(ui, &keymap::act_label(a), &keys) {
                                pick = Some(a);
                            }
                        }
                        if crate::preview::is_workbench() {
                            self.preview_independent_menu(ui);
                        }
                        ui.separator();
                        ui.menu_button(t("界面主题"), |ui| {
                            ui.set_width(188.);
                            let height = (ui.ctx().screen_rect().height() - 48.).max(80.);
                            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                for (m, name) in crate::theme::choices() {
                                    if theme_item(ui, m, name, self.s.theme == m) {
                                        theme = Some(m);
                                    }
                                }
                            });
                        });
                        ui.menu_button(t("界面密度"), |ui| {
                            for mode in Density::ALL {
                                if ui.selectable_label(self.s.density == mode, mode.label()).on_hover_text(mode.hint()).clicked() {
                                    self.s.density = mode;
                                    self.refresh_density(ui.ctx());
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button(format!("{}  ·  Language", t("界面语言")), |ui| {
                            ui.set_min_width(180.0);
                            let cur = i18n::current();
                            let auto = self.s.lang == "auto";
                            let det = i18n::LANGS[i18n::detect()].1;
                            if lang_item(ui, &format!("{}  ({det})", t("跟随系统")), auto) {
                                self.s.lang = "auto".into();
                                i18n::apply("auto");
                                ui.close_menu();
                            }
                            ui.separator();
                            for (i, (code, name)) in i18n::LANGS.iter().enumerate() {
                                if lang_item(ui, name, !auto && cur == i) {
                                    self.s.lang = code.to_string();
                                    i18n::apply(code);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        if menu_item(ui, t("功能导览"), "") {
                            self.open_tour();
                            ui.close_menu();
                        }
                        if menu_item(ui, t("社区与反馈"), "") {
                            self.set_page(Page::Community);
                            ui.memory_mut(|m| m.close_popup());
                        }
                        if menu_item(ui, t("检查更新"), "") {
                            pick = Some(Act::CheckUpdate);
                        }
                        if menu_item(ui, t("关于"), "") {
                            self.open_settings(prefs::Cat::About);
                            ui.memory_mut(|m| m.close_popup());
                        }
                    });
                    if pick.is_some() || theme.is_some() {
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if let Some(m) = theme {
                        self.set_theme(ui.ctx(), m);
                    }
                    if let Some(a) = pick {
                        self.pending_acts.push(a);
                    }
                    // 更新：只有在有事要处理时才出现
                    let tip = match &self.upd {
                        Upd::Idle => None,
                        Upd::Checking { .. } => Some((t("正在检查更新…").to_string(), TEXT3())),
                        Upd::Available(r) => Some((tf("发现新版本 v{}", &[&r.version]), ACCENT())),
                        Upd::Downloading(..) => Some((t("正在下载更新…").to_string(), ACCENT())),
                        Upd::Ready(..) => Some((t("更新已下载，点击安装").to_string(), OK())),
                        Upd::Failed(..) => Some((t("更新失败").to_string(), ERR())),
                    };
                    if let Some((tip, dot)) = tip {
                        if activity_button(ui, Icon::Download, &tip, false, Some(dot)).clicked() && !matches!(self.upd, Upd::Checking { .. }) {
                            self.upd_card = true;
                        }
                    }
                });
            });
        if let Some(tool) = toolbox::activity_drop(ctx, bar.response.rect) {
            if self.s.tb.pin_activity(tool) {
                self.work.layout_changed_at = Some(Instant::now());
                ctx.request_repaint();
            }
        }
    }

    fn active_rail_pane(&self) -> Option<Pane> {
        if self.tb.catalog_open {
            return None;
        }
        if self.work.side_maximized || (self.work.tabbed && self.work.focus_side) {
            return self.side_pane().map(|pane| match pane {
                Pane::Serial(_) => Pane::Debug,
                other => other,
            });
        }
        self.main_pane()
    }

    fn activity_page(&mut self, ui: &mut egui::Ui, pane: Pane, icon: Icon, name: &str, tip: &str) {
        let dot = (pane == Pane::Debug && self.slot_online(0)).then_some(OK());
        let r = activity_label(ui, icon, name, tip, self.active_rail_pane() == Some(pane), dot);
        self.activity_route(ui, &r, pane);
        r.context_menu(|ui| {
            match pane {
                Pane::Debug => self.independent_action(ui, crate::preview::Mode::Serial),
                Pane::Compare => self.independent_action(ui, crate::preview::Mode::Compare),
                _ => {}
            }
            self.side_menu(ui, pane);
        });
    }

    fn activity_tool(&mut self, ui: &mut egui::Ui, tool: toolbox::Tool, built_in: bool) {
        let pane = Pane::Tool(tool);
        let dot = match self.tool_state(tool) {
            1 => Some(OK()),
            2 => Some(ACCENT()),
            _ => None,
        };
        let (name, desc) = toolbox::tool_text(tool);
        let mark = toolbox::tool_mark(tool);
        let tip = format!("{name}\n{desc}");
        let r = activity_item(ui, &tip, self.active_rail_pane() == Some(pane), dot, |p, center, color| {
            if built_in && density() == Density::Immersive {
                protocol_icon(p, center, tool, color);
            } else if built_in {
                protocol_icon(p, center - vec2(0., 7.), tool, color);
                p.text(center + vec2(0., 9.), Align2::CENTER_CENTER, mark, FontId::new(10.5, bold()), color);
            } else {
                p.text(center, Align2::CENTER_CENTER, mark, FontId::new(11.5, mono_bold()), color);
            }
        });
        self.activity_route(ui, &r, pane);
        r.context_menu(|ui| {
            self.independent_action(ui, crate::preview::Mode::Tool(tool));
            self.side_menu(ui, pane);
            let pinned = self.s.tb.activity_pins.contains(&tool);
            if !built_in && !pinned && ui.button(t("固定到活动栏")).clicked() {
                self.s.tb.pin_activity(tool);
                self.work.layout_changed_at = Some(Instant::now());
                ui.close_menu();
            }
            if !built_in && ui.button(if pinned { t("从活动栏取消固定") } else { t("隐藏图标") }).clicked() {
                self.s.tb.opened.retain(|&opened| opened != tool);
                self.s.tb.activity_pins.retain(|&pin| pin != tool);
                self.work.layout_changed_at = Some(Instant::now());
                ui.close_menu();
            }
        });
    }

    fn activity_route(&mut self, ui: &mut egui::Ui, r: &egui::Response, pane: Pane) {
        if self.active_rail_pane() == Some(pane) {
            let key = egui::Id::new("active-rail-pane");
            if ui.data(|d| d.get_temp::<Pane>(key)) != Some(pane) {
                r.scroll_to_me(None);
                ui.data_mut(|d| d.insert_temp(key, pane));
            }
        }
        if self.side_pane() == Some(pane) {
            ui.painter().vline(r.rect.right() - 3.0, r.rect.y_range().shrink(10.0), st(2.0, ACCENT()));
        }
        if r.clicked() {
            self.tb.catalog_open = false;
            self.nav_manual();
            // Selecting a docked tab from the rail must not swap the workspace.
            if let Some(i) = self.work.tabs.iter().position(|&tab| tab == pane).filter(|_| self.work.tabbed && !self.work.detached) {
                self.select_side_tab(i);
                self.work.focus_side = true;
                self.work.serial_devices_side = self.serial_split_active();
            } else {
                self.goto_pane(pane);
            }
        }
        if r.middle_clicked() && self.main_pane() != Some(pane) {
            self.open_side(pane, self.fit_pos(None).or(Some(work::DockPos::Bottom)), true);
        }
        self.drag_source(r, pane, None);
    }

    fn check_update(&mut self, manual: bool) {
        if matches!(self.upd, Upd::Downloading(..) | Upd::Ready(..)) {
            self.upd_card = true;
            return;
        }
        if matches!(self.upd, Upd::Checking { .. }) {
            return;
        }
        self.upd = Upd::Checking { manual };
        if manual {
            self.toast(t("正在检查更新…"), ACCENT());
        }
        update::check(self.upd_tx.clone(), self.ctx.clone());
    }

    fn poll_update(&mut self, ctx: &egui::Context) {
        if let Some(at) = self.upd_check_at {
            let now = Instant::now();
            if now >= at {
                self.upd_check_at = None;
                self.check_update(false);
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
        while let Ok(e) = self.upd_rx.try_recv() {
            match e {
                UpdEvt::Checked(r) => {
                    let manual = matches!(self.upd, Upd::Checking { manual: true });
                    self.upd = Upd::Idle;
                    match r {
                        Ok(Some(rel)) => {
                            if manual || rel.force || rel.version != self.s.skip_version {
                                self.upd = Upd::Available(rel);
                                self.upd_card = true;
                            }
                        }
                        Ok(None) if manual => self.toast(tf("已是最新版本 v{}", &[&env!("CARGO_PKG_VERSION")]), OK()),
                        Err(e) if manual => {
                            // 顺手放进剪贴板，方便发给服务器管理员或贴到问题反馈里
                            ctx.copy_text(format!("QCCOM v{} {}: {e}", env!("CARGO_PKG_VERSION"), update::version_url()));
                            self.toast(tf("检查更新失败（错误信息已复制）：{}", &[&e]), ERR())
                        }
                        _ => {}
                    }
                }
                UpdEvt::Progress(a, b) => {
                    if let Upd::Downloading(_, x, y) = &mut self.upd {
                        *x = a;
                        *y = b;
                    }
                }
                UpdEvt::Ready(p) => {
                    if let Upd::Downloading(r, ..) = std::mem::replace(&mut self.upd, Upd::Idle) {
                        self.upd = Upd::Ready(r, p);
                        self.upd_card = true;
                    }
                }
                UpdEvt::Failed(e) => {
                    if let Upd::Downloading(r, ..) = std::mem::replace(&mut self.upd, Upd::Idle) {
                        self.upd = Upd::Failed(r, e);
                        self.upd_card = true;
                    }
                }
            }
        }
    }

    fn start_download(&mut self) {
        let r = match std::mem::replace(&mut self.upd, Upd::Idle) {
            Upd::Available(r) | Upd::Failed(r, _) => r,
            other => {
                self.upd = other;
                return;
            }
        };
        update::download(r.clone(), self.upd_tx.clone(), self.ctx.clone());
        self.upd = Upd::Downloading(r, 0, 0);
    }

    /// 右下角的更新卡片
    fn update_card(&mut self, ctx: &egui::Context) {
        if !self.upd_card {
            return;
        }
        let rel = match &self.upd {
            Upd::Available(r) | Upd::Downloading(r, ..) | Upd::Ready(r, _) | Upd::Failed(r, _) => r.clone(),
            _ => return,
        };
        enum Act {
            Later,
            Skip,
            Download,
            Install,
            Home,
        }
        let mut act = None;
        egui::Area::new(egui::Id::new("upd-card"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -44.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(BG2())
                    .stroke(st(1.0, LINE_HI()))
                    .corner_radius(R_CARD)
                    .shadow(epaint::Shadow {
                        offset: [0, 10],
                        blur: 30,
                        spread: 0,
                        color: shade(190),
                    })
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        let top = ui.max_rect().top();
                        hgrad_line(ui.painter(), top - 16.0 + 0.5, ui.max_rect().expand(16.0).x_range(), ACCENT().gamma_multiply(0.7));
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                            ui.painter()
                                .rect(r, CornerRadius::same(9), ACCENT().gamma_multiply(0.12), st(1.0, ACCENT().gamma_multiply(0.4)), egui::StrokeKind::Inside);
                            draw_icon(ui.painter(), r.shrink(9.0), Icon::Download, ACCENT());
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(t("发现新版本")).font(FontId::new(14.5, bold())).color(TEXT()));
                                let mut v = format!("v{}  →  v{}", env!("CARGO_PKG_VERSION"), rel.version.trim_start_matches(['v', 'V']));
                                if !rel.date.is_empty() {
                                    v = format!("{v}   ·   {}", rel.date);
                                }
                                ui.label(RichText::new(v).font(FontId::new(11.5, FontFamily::Monospace)).color(ACCENT()));
                            });
                            if !rel.force && !matches!(self.upd, Upd::Downloading(..)) {
                                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                    if ui.add(egui::Button::new(RichText::new("×").size(16.0).color(TEXT3())).frame(false)).on_hover_text(t("稍后")).clicked() {
                                        act = Some(Act::Later);
                                    }
                                });
                            }
                        });
                        if !rel.notes.trim().is_empty() {
                            ui.add_space(10.0);
                            egui::Frame::new().fill(BG1()).corner_radius(R_WIDGET).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                                    ui.label(RichText::new(rel.notes.trim()).size(12.5).color(TEXT2()));
                                });
                            });
                        }
                        ui.add_space(12.0);
                        match &self.upd {
                            Upd::Available(_) if rel.url.trim().is_empty() => {
                                ui.label(RichText::new(t("当前平台没有自动更新包，请到项目主页下载新版本。")).size(12.0).color(TEXT3()));
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if primary_button(ui, t("打开下载页")).clicked() {
                                        act = Some(Act::Home);
                                    }
                                    if !rel.force && ui.add(egui::Button::new(t("跳过此版本")).frame(false)).clicked() {
                                        act = Some(Act::Skip);
                                    }
                                });
                            }
                            Upd::Available(_) => {
                                ui.horizontal(|ui| {
                                    if primary_button(ui, t("立即更新")).clicked() {
                                        act = Some(Act::Download);
                                    }
                                    if !rel.force {
                                        if ui.add(egui::Button::new(t("稍后")).min_size(vec2(70.0, 30.0))).clicked() {
                                            act = Some(Act::Later);
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui.add(egui::Button::new(RichText::new(t("跳过此版本")).size(12.0).color(TEXT3())).frame(false)).clicked() {
                                                act = Some(Act::Skip);
                                            }
                                        });
                                    }
                                });
                            }
                            Upd::Downloading(_, got, total) => {
                                let f = if *total > 0 { *got as f32 / *total as f32 } else { 0.0 };
                                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                                ui.painter().rect_filled(r, 3.0, BG3());
                                let mut fr = r;
                                fr.set_width(r.width() * f.clamp(0.0, 1.0));
                                ui.painter().rect_filled(fr, 3.0, ACCENT());
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(t("正在下载…")).size(12.0).color(TEXT2()));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let s = if *total > 0 {
                                            format!("{} / {}  ·  {:.0}%", human_bytes(*got), human_bytes(*total), f * 100.0)
                                        } else {
                                            human_bytes(*got)
                                        };
                                        ui.label(RichText::new(s).font(FontId::new(11.5, FontFamily::Monospace)).color(TEXT3()));
                                    });
                                });
                            }
                            Upd::Ready(..) => {
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    ui.painter().circle_filled(r.center(), 4.0, OK());
                                    ui.label(
                                        RichText::new(if rel.sha256.trim().is_empty() {
                                            t("下载完成")
                                        } else {
                                            t("下载完成，SHA-256 校验通过")
                                        })
                                        .size(12.0)
                                        .color(OK()),
                                    );
                                });
                                ui.add_space(8.0);
                                if primary_button(ui, t("重启并更新")).clicked() {
                                    act = Some(Act::Install);
                                }
                            }
                            Upd::Failed(_, e) => {
                                ui.label(RichText::new(e).size(12.0).color(ERR()));
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if primary_button(ui, t("重试")).clicked() {
                                        act = Some(Act::Download);
                                    }
                                    if ui.add(egui::Button::new(t("关闭")).min_size(vec2(70.0, 30.0))).clicked() {
                                        act = Some(Act::Later);
                                    }
                                });
                            }
                            _ => {}
                        }
                        ui.add_space(10.0);
                        ui.separator();
                        switch_row(ui, &mut self.s.auto_update, t("启动时自动检查更新"), "");
                    });
            });
        match act {
            Some(Act::Download) => self.start_download(),
            Some(Act::Later) => {
                self.upd_card = false;
                if matches!(self.upd, Upd::Failed(..)) {
                    self.upd = Upd::Idle;
                }
            }
            Some(Act::Skip) => {
                self.s.skip_version = rel.version.clone();
                self.upd_card = false;
                self.upd = Upd::Idle;
            }
            Some(Act::Home) => open_url("https://github.com/zenghi/QCCOM/releases"),
            Some(Act::Install) => {
                if self.cmpv.has_unsaved() {
                    self.upd_card = false;
                    self.set_page(Page::Compare);
                    self.toast(t("比较页有未保存的修改，请保存后再更新。"), WARN());
                    return;
                }
                if let Upd::Ready(_, p) = &self.upd {
                    match update::install(p) {
                        Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.upd = Upd::Failed(rel, e),
                    }
                }
            }
            None => {}
        }
    }
}

fn protocol_icon(p: &egui::Painter, c: egui::Pos2, tool: toolbox::Tool, color: Color32) {
    use toolbox::Tool;
    let pen = st(1.4, color);
    let pt = |x, y| c + vec2(x, y);
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|&(x, y)| pt(x, y)).collect(), pen));
    };
    match tool {
        Tool::Mqtt => {
            for (x, y) in [(0., -6.), (-6., 4.), (6., 4.)] {
                p.line_segment([c, pt(x, y)], pen);
                p.circle(pt(x, y), 2., BG1(), pen);
            }
            p.circle_filled(c, 2., color);
        }
        Tool::Ble => line(&[(-5., -4.), (4., 4.), (-0.5, 8.), (-0.5, -8.), (4., -4.), (-5., 4.)]),
        Tool::Tcp => {
            line(&[(-7., -3.), (7., -3.), (3., -7.)]);
            line(&[(7., 3.), (-7., 3.), (-3., 7.)]);
        }
        Tool::Ssh => draw_icon(p, Rect::from_center_size(c, vec2(17., 17.)), Icon::Terminal, color),
        _ => {}
    }
}

fn activity_label(ui: &mut egui::Ui, icon: Icon, name: &str, tip: &str, active: bool, dot: Option<Color32>) -> egui::Response {
    activity_item(ui, tip, active, dot, |p, center, color| {
        if density() == Density::Immersive {
            draw_icon(p, Rect::from_center_size(center, vec2(19., 19.)), icon, color);
            return;
        }
        draw_icon(p, Rect::from_center_size(center - vec2(0.0, 7.0), vec2(15.0, 15.0)), icon, color);
        p.text(center + vec2(0.0, 8.0), Align2::CENTER_CENTER, name, FontId::proportional(10.5), color);
    })
}

fn activity_button(ui: &mut egui::Ui, icon: Icon, tip: &str, active: bool, dot: Option<Color32>) -> egui::Response {
    activity_item(ui, tip, active, dot, |p, center, color| {
        draw_icon(p, Rect::from_center_size(center, vec2(20.0, 20.0)), icon, color);
    })
}

fn activity_item(ui: &mut egui::Ui, tip: &str, active: bool, dot: Option<Color32>, draw: impl FnOnce(&egui::Painter, egui::Pos2, Color32)) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(density().rail_width(), density().rail_height()), Sense::click_and_drag());
    let p = ui.painter();
    let hot = transition(ui.ctx(), resp.id.with("nav-hover"), resp.hovered());
    let down = resp.is_pointer_button_down_on();
    if active {
        p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 6.0), vec2(3.0, rect.height() - 12.0)), 1.5, ACCENT());
        if glass_enabled() {
            glass_surface(p, rect.shrink2(vec2(6., 0.)), 9., BG1().lerp_to_gamma(ACCENT(), 0.04 + 0.04 * hot), true);
        } else {
            p.rect(
                rect.shrink2(vec2(6., 0.)),
                CornerRadius::same(7),
                ACCENT().gamma_multiply(0.12 + 0.06 * hot),
                st(1., ACCENT().gamma_multiply(0.24 + 0.12 * hot)),
                egui::StrokeKind::Inside,
            );
        }
    } else if hot > 0.0 {
        p.rect_filled(rect.shrink2(vec2(6.0, 0.5)), CornerRadius::same(7), BG3().gamma_multiply(hot));
    }
    let c = if active { ACCENT() } else { TEXT3().lerp_to_gamma(TEXT(), hot) };
    if resp.has_focus() {
        focus_ring(ui, rect.shrink2(vec2(5., 1.)), 9., ACCENT());
    }
    draw(p, rect.center() + vec2(0., if down && !reduced_motion() { 1. } else { 0. }), c);
    if let Some(d) = dot {
        let at = pos2(rect.right() - 9.0, rect.top() + 6.0);
        p.circle(at, 3.5, d, st(2.0, BG0()));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, tip));
    resp.on_hover_text(tip)
}

fn theme_item(ui: &mut egui::Ui, mode: &str, name: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    let p = ui.painter();
    if on || r.hovered() || r.has_focus() {
        p.rect_filled(rect, R_WIDGET, if on { ACCENT().gamma_multiply(0.12) } else { BG3() });
    }
    let colors = crate::theme::sample(mode).map_or([DARK.bg0, LIGHT.bg0, ACCENT()], |pal| [pal.bg0, pal.accent, pal.violet]);
    for (i, c) in colors.into_iter().enumerate() {
        p.circle(rect.left_center() + vec2(12. + 10. * i as f32, 0.), 5.5, c, st(1., LINE()));
    }
    p.text(
        rect.left_center() + vec2(46., 0.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.),
        if on { ACCENT() } else { TEXT() },
    );
    if on {
        p.circle_filled(rect.right_center() - vec2(11., 0.), 3., ACCENT());
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, name));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn lang_item(ui: &mut egui::Ui, name: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, R_WIDGET, BG3());
    }
    if on {
        p.circle_filled(pos2(r.left() + 12.0, r.center().y), 3.0, ACCENT());
    }
    p.text(
        pos2(r.left() + 24.0, r.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.0),
        if on { ACCENT() } else { TEXT() },
    );
    resp.clicked()
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(ON_ACCENT()).strong())
            .fill(ACCENT())
            .corner_radius(R_WIDGET)
            .min_size(vec2(110.0, 30.0)),
    )
}

pub(crate) fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd").args(["/c", "start", "", url]).creation_flags(0x0800_0000).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

impl App {
    /// 活动栏社区图标的提示：有新回复 / 新公告时直接说是什么
    fn community_tip(&self) -> String {
        match (&self.comm.notice, self.comm.unread) {
            (_, n) if n > 0 => tf("社区与反馈：{} 条新提醒", &[&n]),
            (Some(nt), _) if nt.id > self.comm.seen_notice => tf("社区与反馈 · 新公告：{}", &[&nt.title]),
            _ => t("社区与反馈：提需求、投票、求助").to_string(),
        }
    }

    /// 点社区图标：已经在社区就回到原来的页面；有新提醒 / 新公告时直接打开它
    fn toggle_community(&mut self) {
        if self.page == Page::Community {
            self.set_page(self.prev_page_or_debug());
            return;
        }
        if self.comm.unread > 0 {
            self.comm.go(crate::community::Nav::Notifs);
        } else if let Some(nt) = self.comm.notice.clone().filter(|n| n.id > self.comm.seen_notice) {
            self.comm.seen_notice = nt.id;
            self.comm.go(crate::community::Nav::Board(crate::community::Board::Notice));
            self.comm.open_post(nt.id);
        }
        self.set_page(Page::Community);
    }

    fn prev_page_or_debug(&self) -> Page {
        if self.prev_page == Page::Community || self.prev_page == Page::Settings {
            Page::Debug
        } else {
            self.prev_page
        }
    }
}

impl eframe::App for App {
    /// Windows 输入法处理过的按键（拼音上屏的回车、组字时的退格……）不交给界面
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        crate::ime::drop_ime_keys(&mut raw.events);
    }

    /// 面板之间没盖住的缝隙露出的是清屏色，要跟着主题走，否则浅色下会露出黑边
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        BG1().to_normalized_gamma_f32()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.snapshot_work_layout();
        self.persist_window_layout(storage);
        self.work.layout_changed_at = None;
        self.code.snapshot();
        self.s.code = self.code.s.clone();
        self.s.git = self.gitv.s.clone();
        self.s.cmp = self.cmpv.s.clone();
        self.s.shell = self.shells.s.clone();
        let current = self.session_slot;
        self.quiet_session(self.selected_serial);
        eframe::set_value(storage, eframe::APP_KEY, &self.s);
        self.quiet_session(current);
    }

    fn auto_save_interval(&self) -> Duration {
        if self.work.layout_changed_at.is_some_and(|at| at.elapsed() >= work::LAYOUT_SAVE_DELAY) {
            Duration::ZERO
        } else {
            Duration::from_secs(30)
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::hub::final_beat();
        self.disconnect();
        if let Err(e) = self.buf.stop_recording(self.s.encoding) {
            eprintln!("Recording write failed on exit: {e}");
        }
        self.close_all_sessions();
        self.drain_raw_capture();
        self.studio.capture.shutdown();
        self.studio.capture.finish_gap();
        self.finish_recordings();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let _watch = crate::diagnostics::ui_frame(ctx.input(|i| i.focused && i.viewport().minimized != Some(true)));
        let started = self.frame_times.begin(ctx, frame, crate::preview::is_workbench() && self.page != Page::Settings);
        if crate::diagnostics::recovered_stall() {
            self.tv.cancel_preedit();
            self.toast(t("检测到界面长时间未响应，已尝试保存本地故障诊断。"), WARN());
        }
        if let Some((message, is_error)) = self.diagnostics.tick(ctx) {
            self.toast(message, if is_error { ERR() } else { OK() });
        }
        crate::titlebar::apply(frame, !crate::theme::is_light(), BG0(), TEXT(), LINE());
        crate::bgimg::set(&self.s.bg);
        self.restore_startup_window(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && self.cmpv.has_unsaved() && !self.close_anyway {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_anyway = true;
            self.set_page(Page::Compare);
            self.toast(t("比较页有未保存的修改；再关一次会直接退出"), WARN());
        }
        let reqs: Vec<crate::shellint::Req> = self.fwd.as_ref().map(|q| std::mem::take(&mut *q.lock().unwrap())).unwrap_or_default();
        if !reqs.is_empty() {
            crate::shellint::show_forwarded_window(ctx);
            for r in reqs {
                self.handle_req(r);
            }
        }
        if crate::preview::mode() == Some(crate::preview::Mode::Serial) {
            self.update_preview_serial(ctx);
            return;
        }
        if crate::preview::mode() == Some(crate::preview::Mode::Catalog) {
            self.follow_system_theme(ctx);
            self.toolbox_catalog(ctx);
            self.paint_toast(ctx);
            return;
        }
        let guiding = self.tour.is_some();
        if guiding {
            self.show_tour(ctx);
        } else {
            self.nav_tick(ctx);
        }
        self.work_tick(ctx);
        // 调试页显示串口；工具箱里选了网络工具就显示那个连接；主页面不用连接时看副页面
        let side = self.side_pane();
        let want = match self.page {
            Page::Debug => Some(0),
            Page::Tools => toolbox::comm_slot(self.s.tb.tool),
            _ => None,
        }
        .or_else(|| side.and_then(|p| p.slot()));
        if let Some(k) = want {
            self.use_slot(k);
        }
        if matches!(self.page, Page::Debug | Page::Tools) {
            self.s.api_mode = self.page == Page::Tools && self.s.tb.tool == toolbox::Tool::Api;
        }
        self.update_connections();

        self.poll_update(ctx);
        self.follow_system_theme(ctx);
        // 键盘归哪一边：在哪边点过就是哪边
        let focus_side = (self.work.side_maximized || self.work.focus_side) && side.is_some() && !self.work.detached;
        let focus_pane = if self.tb.catalog_open {
            None
        } else if focus_side {
            side
        } else {
            self.main_pane()
        };
        let acts = if guiding || self.gitv.inspecting() {
            Vec::new()
        } else if self.studio.editing(ctx) {
            self.studio_keyboard(ctx);
            Vec::new()
        } else {
            self.route_command_recording(ctx);
            let queued = std::mem::take(&mut self.pending_acts);
            self.pane_shortcuts(ctx, focus_pane, queued)
        };
        let (acts, side_acts) = if focus_side { (vec![], acts) } else { (acts, vec![]) };
        self.update_view();

        if crate::preview::is_workbench() {
            self.activity_status(ctx);
        } else {
            self.studio_ui(ctx);
            self.send_button_dialog(ctx);
        }
        self.ssh_poll();
        self.tick_lent();
        // 换了工程：不管在哪一页都要同步（命令行打开文件夹时代码页还没显示）
        let mut projs = vec![];
        self.code.events.retain(|e| match e {
            CodeEvt::Project(p) => {
                projs.push(p.clone());
                false
            }
            _ => true,
        });
        for p in projs {
            self.project_changed(&p);
        }
        self.sync_workspace(ctx);
        // 设置里记着 SVD 路径时，启动后代码页的寄存器悬停不用先打开工具也能用（路径没变就只是比较一下字符串）
        self.svd_sync();
        self.code.reg_window(ctx);
        // 电路仿真在后台照常运行（切到调试页看仿真串口时也要跑）
        if let Some(cv) = &mut self.circ {
            cv.tick(ctx);
        }
        // 社区：收后台结果、定时拉提醒；提示语走统一的 toast
        self.comm.tick(ctx, self.page == Page::Community);
        for (m, err) in std::mem::take(&mut self.comm.toasts) {
            self.toast(m, if err { ERR() } else { OK() });
        }
        self.s.seen_notice = self.comm.seen_notice;
        // 副页面先占位置，主页面填剩下的
        self.work.serial_tab_rect = None;
        self.work.serial_device_rect = None;

        if self.studio_full() {
            self.work.rect = None;
            self.work.main_rect = None;
            if self.work.detached {
                self.dock_panel(ctx, &side_acts);
            }
        } else if self.tb.catalog_open {
            self.work.rect = None;
            self.work.main_rect = None;
            self.toolbox_catalog(ctx);
        } else {
            let side_full = self.dock_panel(ctx, &side_acts);
            self.work.main_rect = (!side_full).then(|| ctx.available_rect());
            if !side_full {
                match self.page {
                    Page::Code => self.code.ui(ctx, &acts, &self.km),
                    Page::Git => {
                        self.refresh_git_unsaved();
                        self.gitv.sensitive.clone_from(&self.code.s.sensitive);
                        self.gitv.ui(ctx, &acts);
                    }
                    Page::Debug => self.debug_page(ctx),
                    Page::Tools => self.toolbox_page(ctx),
                    Page::Compare => {
                        self.compare_tree(ctx);
                        self.cmpv.ui(ctx);
                    }
                    Page::Settings => self.settings_page(ctx),
                    Page::Community => self.comm.ui(ctx),
                }
            }
        }
        self.choose_source(ctx);
        self.code_events();
        if self.gitv.inspecting() {
            self.refresh_git_unsaved();
            self.gitv.inspector_ui(ctx, self.code.svd.as_deref());
        }
        self.git_events();
        self.compare_events();
        self.circuit_events();
        self.sim_opened_tick();
        if let Some((f, h)) = self.code.tab_out.take() {
            self.work.drag = Some(work::DragPane {
                pane: Pane::Code,
                from: h,
                live: false,
                file: Some(f),
                own: false,
            });
        }
        if let Some((p, replay)) = self.open_log.take() {
            self.load_log_path(&p, replay);
        }
        // 拖进窗口的文件：调试页当日志打开，代码页在编辑器里打开
        let mut dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        // 测试用：环境变量 QCCOM_DROP 指向一个文件，里面每行一个路径，当作拖进来的文件（xdotool 模拟不了拖放）
        if let Some(f) = std::env::var_os("QCCOM_DROP") {
            if let Ok(s) = std::fs::read_to_string(&f) {
                let _ = std::fs::remove_file(&f);
                dropped.extend(s.lines().filter(|l| !l.trim().is_empty()).map(|l| PathBuf::from(l.trim())));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        // 拖放位置：Windows 拖动过程中收不到鼠标移动，直接问系统光标位置
        let drop_pos = drop_pointer(ctx);
        // 拖到底部终端面板上：把路径插进命令行
        if self.tb.catalog_open && !dropped.is_empty() {
            self.tb.catalog_open = false;
        }
        if !dropped.is_empty() && self.shells.s.open {
            if drop_pos.is_some_and(|h| self.shells.rect.is_some_and(|r| r.contains(h))) {
                self.shells.insert_paths(&std::mem::take(&mut dropped));
            }
        }
        // 拖到代码页的资源管理器上：复制进指针下面的文件夹（按住 Shift 移动）
        if !dropped.is_empty() && self.page == Page::Code && self.work.main_rect.is_some() {
            if let Some(dir) = drop_pos.and_then(|p| self.code.drop_dir_at(p)) {
                let mv = ctx.input(|i| i.modifiers.shift);
                let v = std::mem::take(&mut dropped);
                // 拖进一个文件夹（而工程还没打开）当工程打开
                self.code.drop_into(&v, &dir, mv);
            }
        }
        if !dropped.is_empty() && self.page == Page::Code && self.code.root().is_none() && dropped.len() == 1 && dropped[0].is_dir() {
            let d = dropped.remove(0);
            self.code.open_root(d);
        }
        // 拖到副页面上：按副页面处理
        let on_side = drop_pos.is_some_and(|h| self.work.rect.is_some_and(|r| r.contains(h)));
        let drop_pane = if on_side { self.side_pane() } else { self.main_pane() };
        let drop_serial = drop_pane.and_then(|pane| pane.serial_slot(self.selected_serial));
        let drop_page = match (on_side, drop_pane) {
            (true, Some(Pane::Tool(tool))) => {
                for p in std::mem::take(&mut dropped) {
                    let keep = self.s.tb.tool;
                    self.s.tb.tool = tool;
                    self.tool_drop(p);
                    self.s.tb.tool = keep;
                }
                self.page
            }
            (true, Some(Pane::Code | Pane::Files)) => Page::Code,
            (true, Some(Pane::Compare)) => Page::Compare,
            (true, Some(Pane::Debug | Pane::Serial(_))) => Page::Debug,
            _ => self.page,
        };
        for p in dropped {
            match drop_page {
                Page::Code => {
                    if p.is_dir() {
                        self.code.open_root(p.clone());
                    } else if !self.code.drop_on_viewer(&p) {
                        self.code.open_file(&p, None)
                    }
                }
                Page::Compare => self.cmpv.drop_files(vec![p]),
                Page::Tools => self.tool_drop(p),
                _ => {
                    if let Some(slot) = drop_serial {
                        self.with_session(slot, |app| app.load_log_path(&p, false));
                    } else {
                        self.load_log_path(&p, false);
                    }
                }
            }
        }
        self.drop_hint(ctx, drop_pos);
        let code = &self.code;
        self.bitcalc.ui(ctx, &|s| code.eval_expr(s));
        self.log_windows(ctx);
        self.mini_windows(ctx);
        self.tool_windows(ctx);
        self.alias_window(ctx);
        self.api_windows(ctx);
        self.palette_ui(ctx);
        self.back_chip(ctx);
        self.switcher_ui(ctx);
        self.pair_toast(ctx);
        self.drag_overlay(ctx);
        self.diagnostics.window(ctx);

        // 提示气泡
        self.update_card(ctx);
        self.paint_toast(ctx);
        if frame.storage().is_some() {
            self.track_work_layout(ctx);
        }
        self.frame_times.end(started);
    }
}

// ---------------------------------------------------------------- 小部件

fn bounded_sidebar(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let rect = ui.available_rect_before_wrap();
    ui.set_min_width(rect.width());
    // SidePanel persists the measured width of its contents. Keep its reservation
    // independent of widgets that report a minimum width larger than the viewport.
    let mut content = ui.new_child(egui::UiBuilder::new().id_salt("sidebar-content").max_rect(rect));
    content.set_clip_rect(ui.clip_rect().intersect(rect));
    contents(&mut content);
}

pub(crate) fn brand(ui: &mut egui::Ui, logo: &egui::TextureHandle, extra: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (rect, logo_response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
        let p = ui.painter();
        p.add(
            epaint::Shadow {
                offset: [0, 0],
                blur: 16,
                spread: 0,
                color: ACCENT().gamma_multiply(0.18),
            }
            .as_shape(rect.shrink(8.0), 6.0),
        );
        p.image(logo.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), logo_tint());
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.x = 0.0;
        let f = FontId::new(16.0, mono_bold());
        let qc = ui.add(egui::Label::new(RichText::new("QC").font(f.clone()).color(ACCENT())).sense(Sense::click()));
        let com = ui.add(egui::Label::new(RichText::new("COM").font(f).color(TEXT())).sense(Sense::click()));
        (logo_response | qc | com).context_menu(|ui| {
            if let Some(mode) = preview_ui::launch_menu(ui) {
                if let Err(error) = crate::preview::spawn(mode) {
                    eprintln!("{error}");
                }
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // 版本号点开是“关于”：作者、仓库、协议（开源协议要求保留这些署名）
            let r = egui::Frame::new()
                .fill(TEXT3().gamma_multiply(0.12))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).font(FontId::new(10.5, FontFamily::Monospace)).color(TEXT3()));
                })
                .response
                .interact(Sense::click())
                .on_hover_text(t("关于 QCCOM"));
            if r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let id = egui::Id::new("about");
            if r.clicked() {
                ui.memory_mut(|m| m.toggle_popup(id));
            }
            egui::popup::popup_below_widget(ui, id, &r, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.set_min_width(260.0);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                    ui.painter().image(logo.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), logo_tint());
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new(format!("QCCOM  v{}", env!("CARGO_PKG_VERSION"))).font(FontId::new(14.0, mono_bold())).color(TEXT()));
                        ui.label(RichText::new(t("串口 / 网络调试助手")).small().color(TEXT3()));
                    });
                });
                ui.add_space(8.0);
                ui.label(RichText::new("© 2026 zenghi").color(TEXT2()));
                if ui.link(RichText::new("github.com/zenghi/QCCOM").color(ACCENT())).clicked() {
                    open_url("https://github.com/zenghi/QCCOM");
                }
                ui.label(RichText::new("Apache License 2.0").small().color(TEXT3()));
                ui.add_space(2.0);
            });
            ui.add_space(4.0);
            extra(ui);
        });
    });
}

/// 分区小标题：大写等宽小字 + 右侧附注
pub(crate) fn eyebrow(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(FontId::new(11.0, bold())).color(TEXT3()).extra_letter_spacing(1.5));
        if !note.is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(note).font(FontId::new(10.5, FontFamily::Monospace)).color(TEXT3()));
            });
        }
    });
    ui.add_space(2.0);
}

pub(crate) fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(BG2())
        .stroke(st(1.0, LINE()))
        .corner_radius(R_CARD)
        .shadow(epaint::Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: shade(28),
        })
        .inner_margin(egui::Margin::same(12))
        .surface(ui, false, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn serial_port_row(ui: &mut egui::Ui, port: &PortEntry, alias: Option<&str>, selected: bool, side_b: bool, status: Option<(&str, Color32)>, missing: bool, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &port.name));
    let fill = if selected {
        BG3()
    } else if response.hovered() {
        BG2()
    } else {
        BG1()
    };
    let edge = if selected { LINE_HI() } else { Color32::TRANSPARENT };
    let painter = ui.painter_at(rect);
    painter.rect(rect, R_WIDGET, fill, st(1.0, edge), egui::StrokeKind::Inside);
    let dot = pos2(rect.left() + 12.0, rect.center().y);
    let color = status.map_or(if selected { ACCENT() } else { TEXT3() }, |(_, color)| color);
    painter.circle_filled(dot, 3.0, color);

    let suffix_font = FontId::new(10.5, FontFamily::Proportional);
    let mut right = rect.right() - 9.0;
    if side_b {
        painter.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, "B", suffix_font.clone(), WARN());
        right -= 15.0;
    }
    if let Some((label, color)) = status {
        let clipped = Rect::from_min_max(pos2(rect.center().x, rect.top()), pos2(right, rect.bottom()));
        let bounds = painter.with_clip_rect(clipped).text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, label, suffix_font, color);
        right -= bounds.width().min(rect.width() * 0.42) + 8.0;
    }
    let short = port.name.rsplit(['/', '\\']).next().unwrap_or(&port.name);
    let short = port.name.strip_prefix("/dev/").unwrap_or(short);
    let name = match alias {
        Some(alias) => format!("{short} · {alias}"),
        None if !port.desc.is_empty() => format!("{short} · {}", port.desc),
        None => short.to_owned(),
    };
    let x = rect.left() + 23.0;
    let color = if missing { TEXT3() } else { TEXT() };
    let mut label = egui::text::LayoutJob::simple(name, FontId::new(12.0, if selected { mono_bold() } else { FontFamily::Proportional }), color, (right - x).max(8.0));
    label.wrap.max_rows = 1;
    label.wrap.break_anywhere = true;
    let text = ui.fonts(|fonts| fonts.layout_job(label));
    painter.galley(pos2(x, rect.center().y - text.size().y * 0.5), text, TEXT());

    let mut details = port.name.clone();
    for detail in alias.into_iter().chain(std::iter::once(port.desc.as_str())).filter(|detail| !detail.is_empty()) {
        details.push('\n');
        details.push_str(detail);
    }
    if let Some((status, _)) = status {
        details.push('\n');
        details.push_str(status);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(details)
}

fn stat(ui: &mut egui::Ui, w: f32, k: &str, v: &str, c: Color32) {
    ui.vertical(|ui| {
        ui.set_width(w);
        ui.label(RichText::new(k).font(FontId::new(10.0, bold())).color(TEXT3()).extra_letter_spacing(1.2));
        ui.label(RichText::new(v).font(FontId::new(15.0, mono_bold())).color(c));
    });
}

/// 速率曲线：折线 + 渐隐填充
fn sparkline(p: &egui::Painter, rect: Rect, data: &VecDeque<f32>, color: Color32) {
    // 背景刻度线
    for k in 1..3 {
        let y = rect.top() + rect.height() * k as f32 / 3.0;
        p.extend(Shape::dashed_line(&[pos2(rect.left(), y), pos2(rect.right(), y)], st(1.0, LINE()), 2.0, 4.0));
    }
    if data.len() < 2 {
        return;
    }
    let max = data.iter().cloned().fold(1.0f32, f32::max) * 1.15;
    let n = data.len();
    let pts: Vec<_> = data
        .iter()
        .enumerate()
        .map(|(i, v)| pos2(rect.left() + rect.width() * i as f32 / (n - 1) as f32, rect.bottom() - rect.height() * (v / max)))
        .collect();
    let mut mesh = epaint::Mesh::default();
    let top = color.gamma_multiply(0.28);
    let bot = color.gamma_multiply(0.0);
    for w in pts.windows(2) {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(w[0], top);
        mesh.colored_vertex(w[1], top);
        mesh.colored_vertex(pos2(w[1].x, rect.bottom()), bot);
        mesh.colored_vertex(pos2(w[0].x, rect.bottom()), bot);
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(pts.clone(), st(1.5, color)));
    if let Some(last) = pts.last() {
        p.circle_filled(*last, 5.0, color.gamma_multiply(0.25));
        p.circle_filled(*last, 2.5, color);
    }
}

/// 一道两端渐隐的水平细线
pub(crate) fn hgrad_line(p: &egui::Painter, y: f32, x: egui::Rangef, color: Color32) {
    let mut mesh = epaint::Mesh::default();
    let mid = (x.min + x.max) / 2.0;
    let segs = [(x.min + 20.0, Color32::TRANSPARENT), (mid, color), (x.max - 20.0, Color32::TRANSPARENT)];
    for w in segs.windows(2) {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(w[0].0, y - 0.5), w[0].1);
        mesh.colored_vertex(pos2(w[1].0, y - 0.5), w[1].1);
        mesh.colored_vertex(pos2(w[1].0, y + 0.5), w[1].1);
        mesh.colored_vertex(pos2(w[0].0, y + 0.5), w[0].1);
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    }
    p.add(Shape::mesh(mesh));
}

fn protocol_badge(p: &egui::Painter, c: egui::Pos2, tool: toolbox::Tool) {
    let base = Rect::from_center_size(c, vec2(52., 52.));
    p.add(
        epaint::Shadow {
            offset: [0, 5],
            blur: 15,
            spread: 0,
            color: shade(66),
        }
        .as_shape(base, 14.),
    );
    p.rect(base, 14., BG2(), st(1., LINE_HI()), egui::StrokeKind::Inside);
    p.rect(base.shrink(4.), 11., ACCENT().gamma_multiply(0.07), st(1., ACCENT().gamma_multiply(0.22)), egui::StrokeKind::Inside);
    protocol_icon(p, c, tool, ACCENT());
}

fn empty_state(ui: &egui::Ui, rect: Rect, title: &str, sub: &str, tool: Option<toolbox::Tool>, logo: &egui::TextureHandle, km: &Keymap) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let compact_height = rect.height() < 180.0;
    let show_logo = !compact_height;
    let sub_font = FontId::new(13.0, FontFamily::Proportional);
    let g = ui.fonts(|f| {
        let mut job = egui::text::LayoutJob::simple(sub.to_owned(), sub_font, TEXT2(), (rect.width() - 28.0).max(1.0));
        job.halign = Align::Center;
        f.layout_job(job)
    });
    let show_sub = rect.height() >= g.size().y + 38.0;
    let keys = [(Act::Connect, t("连接")), (Act::LogFind, t("搜索")), (Act::LogClear, t("清屏")), (Act::LogSave, t("保存"))];
    let font = FontId::new(11.0, FontFamily::Monospace);
    let keys: Vec<_> = keys
        .into_iter()
        .filter_map(|(action, label)| {
            let key = km.label(action);
            if key.is_empty() {
                return None;
            }
            let width = ui.fonts(|f| f.layout_no_wrap(format!("{key}  {label}"), font.clone(), TEXT()).size().x) + 20.0;
            Some((key, label, width))
        })
        .collect();
    let total = keys.iter().map(|(_, _, width)| width).sum::<f32>() + 8.0 * keys.len().saturating_sub(1) as f32;
    let content_height = if show_logo { 82.0 } else { 0.0 } + 22.0 + if show_sub { 6.0 + g.size().y } else { 0.0 };
    let show_keys = tool != Some(toolbox::Tool::Ble) && !keys.is_empty() && total <= rect.width() - 24.0 && content_height + 68.0 <= rect.height();
    let c = rect.center();
    let top = c.y - (content_height + if show_keys { 44.0 } else { 0.0 }) * 0.5;
    let title_y = top + if show_logo { 82.0 } else { 0.0 };
    if show_logo {
        let center = pos2(c.x, top + 36.0);
        if let Some(tool) = tool {
            if rect.width() >= 240. && tool == toolbox::Tool::Ble {
                for side in [-1., 1.] {
                    for (i, radius) in [44., 56., 68.].into_iter().enumerate() {
                        let points = (0..=16)
                            .map(|step| {
                                let rad = (step as f32 - 8.) * 0.066;
                                center + vec2(side * radius * rad.cos(), radius * rad.sin())
                            })
                            .collect();
                        p.add(Shape::line(points, st(1.6, ACCENT().gamma_multiply(0.68 - 0.19 * i as f32))));
                    }
                }
            }
            protocol_badge(&p, center, tool);
        } else {
            p.add(
                epaint::Shadow {
                    offset: [0, 0],
                    blur: 60,
                    spread: 0,
                    color: ACCENT().gamma_multiply(0.12),
                }
                .as_shape(Rect::from_center_size(center, vec2(40.0, 40.0)), 20.0),
            );
            p.image(
                logo.id(),
                Rect::from_center_size(center, vec2(72.0, 72.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                logo_tint(),
            );
        }
    }
    p.text(pos2(c.x, title_y), Align2::CENTER_TOP, title, FontId::new(17.0, bold()), TEXT());
    if show_sub {
        p.galley(pos2(c.x, title_y + 28.0), g, TEXT2());
    }
    if !show_keys {
        return;
    }
    let mut x = c.x - total / 2.0;
    let y = top + content_height + 32.0;
    for (k, v, w) in keys {
        let r = Rect::from_min_size(pos2(x, y - 12.0), vec2(w, 24.0));
        p.rect(r, CornerRadius::same(5), BG2(), st(1.0, LINE()), egui::StrokeKind::Inside);
        let g = ui.fonts(|f| f.layout_no_wrap(k.to_string(), font.clone(), TEXT()));
        let kx = r.left() + 10.0;
        p.text(pos2(kx, r.center().y), Align2::LEFT_CENTER, k, font.clone(), TEXT());
        p.text(pos2(kx + g.size().x + 8.0, r.center().y), Align2::LEFT_CENTER, v, font.clone(), TEXT3());
        x += w + 8.0;
    }
}

/// iOS 风格开关；返回是否被切换
pub(crate) fn switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = vec2(30.0, 17.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = transition(ui.ctx(), resp.id, *on);
    let p = ui.painter();
    let bg = lerp_color(BG0(), ACCENT(), t);
    if resp.has_focus() || resp.hovered() {
        p.rect_stroke(
            rect.expand(2.),
            11.,
            st(1., ACCENT().gamma_multiply(if resp.has_focus() { 0.9 } else { 0.35 })),
            egui::StrokeKind::Outside,
        );
    }
    p.rect(rect, CornerRadius::same(9), bg, st(1.0, if *on { Color32::TRANSPARENT } else { LINE_HI() }), egui::StrokeKind::Inside);
    let x = egui::lerp(rect.left() + 8.5..=rect.right() - 8.5, t);
    let center = pos2(x, rect.center().y);
    let radius = if resp.is_pointer_button_down_on() { 5.25 } else { 6. };
    p.circle_filled(center + vec2(0., 1.), radius + 0.4, shade(60));
    p.circle(center, radius, lerp_color(TEXT2(), ON_ACCENT(), t), st(0.7, Color32::from_white_alpha(45)));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, resp.enabled(), *on, ""));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn switch_row(ui: &mut egui::Ui, v: &mut bool, label: &str, tip: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        let width = (ui.available_width() - 40.).max(24.);
        let label = egui::Label::new(RichText::new(label).color(if *v { TEXT() } else { TEXT2() })).truncate().sense(Sense::click());
        let r = ui.allocate_ui_with_layout(vec2(width, 24.), Layout::left_to_right(Align::Center), |ui| ui.add(label)).inner;
        if r.on_hover_text(tip).clicked() {
            *v = !*v;
            changed = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed |= switch(ui, v).on_hover_text(tip).changed();
        });
    });
    changed
}

pub(crate) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Icon {
    Sidebar,
    Search,
    Pause,
    Play,
    Trash,
    Copy,
    Save,
    Record,
    Close,
    Commands,
    Pulse,
    Code,
    Branch,
    Folder,
    Refresh,
    Collapse,
    Download,
    Back,
    Forward,
    Edit,
    Files,
    Outline,
    Commit,
    Gear,
    Palette,
    Lines,
    Plug,
    Keyboard,
    Info,
    Plus,
    Relations,
    Context,
    Bookmark,
    Terminal,
    Replace,
    Split,
    Maximize,
    Restore,
    Todo,
    Chart,
    Filter,
    More,
    Toolbox,
    Compare,
    Swap,
    History,
    Chat,
    /// 副页面在右边 / 下方、弹出成独立窗口
    DockRight,
    DockBottom,
    PopOut,
    Pin,
}

/// 统一线宽的矢量小图标，不依赖字体里有没有这个符号
pub(crate) fn draw_icon(p: &egui::Painter, r: Rect, icon: Icon, c: Color32) {
    let s = st(1.4, c);
    let c0 = r.center();
    let u = r.width() / 16.0;
    let pt = |x: f32, y: f32| c0 + vec2(x * u, y * u);
    match icon {
        Icon::Pin => {
            p.add(Shape::line(
                vec![
                    pt(-4., -6.),
                    pt(4., -6.),
                    pt(3., -5.),
                    pt(3., -1.),
                    pt(5., 1.),
                    pt(5., 2.),
                    pt(-5., 2.),
                    pt(-5., 1.),
                    pt(-3., -1.),
                    pt(-3., -5.),
                    pt(-4., -6.),
                ],
                s,
            ));
            p.line_segment([pt(0., 2.), pt(0., 7.)], s);
        }
        Icon::Sidebar => {
            p.rect_stroke(Rect::from_center_size(c0, vec2(14.0 * u, 12.0 * u)), 2.0, s, egui::StrokeKind::Middle);
            p.line_segment([pt(-2.0, -6.0), pt(-2.0, 6.0)], s);
        }
        Icon::Search => {
            p.circle_stroke(pt(-1.5, -1.5), 4.8 * u, s);
            p.line_segment([pt(2.2, 2.2), pt(6.0, 6.0)], s);
        }
        Icon::Pause => {
            p.rect_filled(Rect::from_min_max(pt(-4.5, -5.5), pt(-1.5, 5.5)), 1.0, c);
            p.rect_filled(Rect::from_min_max(pt(1.5, -5.5), pt(4.5, 5.5)), 1.0, c);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pt(-4.0, -6.0), pt(6.0, 0.0), pt(-4.0, 6.0)], c, egui::Stroke::NONE));
        }
        Icon::Trash => {
            p.line_segment([pt(-6.0, -4.0), pt(6.0, -4.0)], s);
            p.line_segment([pt(-2.0, -6.5), pt(2.0, -6.5)], s);
            p.add(Shape::line(vec![pt(-4.5, -4.0), pt(-3.5, 6.5), pt(3.5, 6.5), pt(4.5, -4.0)], s));
        }
        Icon::Copy => {
            p.rect_stroke(Rect::from_min_max(pt(-2.5, -2.5), pt(6.0, 6.5)), 2.0, s, egui::StrokeKind::Middle);
            p.add(Shape::line(vec![pt(-6.0, 3.0), pt(-6.0, -6.0), pt(3.0, -6.0)], s));
        }
        Icon::Save => {
            p.line_segment([pt(0.0, -6.5), pt(0.0, 3.0)], s);
            p.add(Shape::line(vec![pt(-3.8, -0.5), pt(0.0, 3.3), pt(3.8, -0.5)], s));
            p.add(Shape::line(vec![pt(-6.0, 2.5), pt(-6.0, 6.5), pt(6.0, 6.5), pt(6.0, 2.5)], s));
        }
        Icon::Record => {
            p.circle_stroke(c0, 6.0 * u, s);
            p.circle_filled(c0, 3.2 * u, c);
        }
        Icon::Commands => {
            // 面板 + 三条命令
            p.rect_stroke(Rect::from_center_size(c0, vec2(14.0 * u, 12.0 * u)), 2.0, s, egui::StrokeKind::Middle);
            p.line_segment([pt(2.5, -6.0), pt(2.5, 6.0)], s);
            for y in [-2.5, 0.5, 3.5] {
                p.line_segment([pt(4.5, y), pt(5.5, y)], s);
            }
            p.add(Shape::line(vec![pt(-4.5, -2.0), pt(-2.0, 0.0), pt(-4.5, 2.0)], s));
        }
        Icon::Close => {
            p.line_segment([pt(-4.5, -4.5), pt(4.5, 4.5)], s);
            p.line_segment([pt(4.5, -4.5), pt(-4.5, 4.5)], s);
        }
        Icon::Pulse => {
            // 示波器波形：串口调试
            p.add(Shape::line(
                vec![pt(-7.0, 1.0), pt(-4.0, 1.0), pt(-2.0, -5.0), pt(1.0, 6.0), pt(3.0, -1.0), pt(4.5, 1.0), pt(7.0, 1.0)],
                s,
            ));
        }
        Icon::Code => {
            p.add(Shape::line(vec![pt(-3.0, -5.0), pt(-7.0, 0.0), pt(-3.0, 5.0)], s));
            p.add(Shape::line(vec![pt(3.0, -5.0), pt(7.0, 0.0), pt(3.0, 5.0)], s));
            p.line_segment([pt(1.2, -6.5), pt(-1.2, 6.5)], s);
        }
        Icon::Compare => {
            // 比较：左右两页，中间一对箭头
            p.rect_stroke(Rect::from_min_max(pt(-7.0, -6.0), pt(-1.5, 6.0)), 1.2 * u, s, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(pt(1.5, -6.0), pt(7.0, 6.0)), 1.2 * u, s, egui::StrokeKind::Middle);
            p.line_segment([pt(-5.0, -2.5), pt(-3.5, -2.5)], s);
            p.line_segment([pt(-5.0, 0.5), pt(-3.5, 0.5)], s);
            p.line_segment([pt(3.5, -2.5), pt(5.0, -2.5)], s);
            p.line_segment([pt(3.5, 3.0), pt(5.0, 3.0)], s);
        }
        Icon::Swap => {
            p.line_segment([pt(-6.0, -3.0), pt(6.0, -3.0)], s);
            p.add(Shape::line(vec![pt(3.0, -6.0), pt(6.0, -3.0), pt(3.0, 0.0)], s));
            p.line_segment([pt(-6.0, 3.5), pt(6.0, 3.5)], s);
            p.add(Shape::line(vec![pt(-3.0, 0.5), pt(-6.0, 3.5), pt(-3.0, 6.5)], s));
        }
        Icon::Chat => crate::community::chat_icon(p, Rect::from_center_size(c0, vec2(15.0 * u, 15.0 * u)), c),
        Icon::History => {
            // 钟面 + 逆时针箭头
            let mut pts = vec![];
            for k in 0..=20 {
                let a = (-200.0f32 + k as f32 * 13.0).to_radians();
                pts.push(pt(6.0 * a.cos(), 6.0 * a.sin()));
            }
            p.add(Shape::line(pts, s));
            p.add(Shape::line(vec![pt(-7.6, -4.6), pt(-5.6, -2.0), pt(-3.0, -3.8)], s));
            p.add(Shape::line(vec![pt(0.0, -3.5), pt(0.0, 0.0), pt(2.6, 1.8)], s));
        }
        Icon::Toolbox => {
            // 工具箱：箱体 + 提手 + 中间的扣
            p.rect_stroke(Rect::from_min_max(pt(-7.0, -2.5), pt(7.0, 6.0)), 1.5 * u, s, egui::StrokeKind::Middle);
            p.add(Shape::line(vec![pt(-3.0, -2.5), pt(-3.0, -5.5), pt(3.0, -5.5), pt(3.0, -2.5)], s));
            p.line_segment([pt(-7.0, 1.5), pt(7.0, 1.5)], s);
            p.rect_filled(Rect::from_center_size(pt(0.0, 1.5), vec2(3.0 * u, 2.4 * u)), 0.6 * u, c);
        }
        Icon::Branch => {
            p.circle_stroke(pt(-3.5, -5.0), 1.8 * u, s);
            p.circle_stroke(pt(-3.5, 5.5), 1.8 * u, s);
            p.circle_stroke(pt(4.5, -3.0), 1.8 * u, s);
            p.line_segment([pt(-3.5, -3.2), pt(-3.5, 3.7)], s);
            p.add(Shape::line(vec![pt(4.5, -1.2), pt(4.5, 0.5), pt(-3.5, 3.0)], s));
        }
        Icon::Folder => {
            p.add(Shape::line(
                vec![pt(-7.0, 5.5), pt(-7.0, -5.5), pt(-2.5, -5.5), pt(-0.5, -3.5), pt(7.0, -3.5), pt(7.0, 5.5), pt(-7.0, 5.5)],
                s,
            ));
        }
        Icon::Refresh => {
            let pts: Vec<_> = (0..=20)
                .map(|k| {
                    let a = 0.6 + k as f32 / 20.0 * 4.9;
                    c0 + vec2(a.cos(), a.sin()) * 5.5 * u
                })
                .collect();
            let end = *pts.last().unwrap();
            p.add(Shape::line(pts, s));
            p.add(Shape::line(vec![end + vec2(-3.5, -0.5) * u, end, end + vec2(0.5, 3.5) * u], s));
        }
        Icon::Collapse => {
            p.rect_stroke(Rect::from_center_size(c0, vec2(12.0 * u, 12.0 * u)), 2.0, s, egui::StrokeKind::Middle);
            p.line_segment([pt(-3.0, 0.0), pt(3.0, 0.0)], s);
        }
        Icon::Download => {
            p.line_segment([pt(0.0, -6.5), pt(0.0, 3.0)], s);
            p.add(Shape::line(vec![pt(-3.8, -0.5), pt(0.0, 3.3), pt(3.8, -0.5)], s));
            p.line_segment([pt(-6.0, 6.5), pt(6.0, 6.5)], s);
        }
        Icon::Back => {
            p.add(Shape::line(vec![pt(2.0, -5.0), pt(-3.0, 0.0), pt(2.0, 5.0)], s));
        }
        Icon::Forward => {
            p.add(Shape::line(vec![pt(-2.0, -5.0), pt(3.0, 0.0), pt(-2.0, 5.0)], s));
        }
        Icon::Edit => {
            p.add(Shape::line(vec![pt(-5.5, 5.5), pt(-5.5, 2.5), pt(3.0, -6.0), pt(6.0, -3.0), pt(-2.5, 5.5), pt(-5.5, 5.5)], s));
        }
        Icon::Files => {
            p.add(Shape::line(vec![pt(-4.0, -7.0), pt(2.0, -7.0), pt(5.5, -3.5), pt(5.5, 5.0), pt(-4.0, 5.0), pt(-4.0, -7.0)], s));
            p.add(Shape::line(vec![pt(-6.5, -4.0), pt(-6.5, 7.5), pt(2.5, 7.5)], s));
        }
        Icon::Chart => {
            p.add(Shape::line(vec![pt(-6.5, -6.5), pt(-6.5, 6.5), pt(6.5, 6.5)], s));
            p.add(Shape::line(vec![pt(-4.5, 2.5), pt(-1.5, -1.5), pt(1.5, 1.5), pt(5.5, -4.5)], s));
        }
        Icon::Filter => {
            p.add(Shape::closed_line(vec![pt(-6.5, -5.5), pt(6.5, -5.5), pt(1.5, 0.5), pt(1.5, 5.5), pt(-1.5, 6.5), pt(-1.5, 0.5)], s));
        }
        Icon::More => {
            for x in [-5.0, 0.0, 5.0] {
                p.circle_filled(pt(x, 0.0), 1.3 * u, c);
            }
        }
        Icon::Todo => {
            p.rect_stroke(Rect::from_min_max(pt(-6.5, -6.0), pt(-1.5, -1.0)), 1.0, s, egui::StrokeKind::Middle);
            p.add(Shape::line(vec![pt(-5.6, -3.6), pt(-4.2, -2.3), pt(-2.0, -5.0)], s));
            p.line_segment([pt(1.0, -3.5), pt(7.0, -3.5)], s);
            p.rect_stroke(Rect::from_min_max(pt(-6.5, 1.5), pt(-1.5, 6.5)), 1.0, s, egui::StrokeKind::Middle);
            p.line_segment([pt(1.0, 4.0), pt(7.0, 4.0)], s);
        }
        Icon::Outline => {
            for (x, y) in [(-6.0, -4.5), (-3.0, 0.0), (-3.0, 4.5)] {
                p.circle_filled(pt(x, y), 1.1 * u, c);
                p.line_segment([pt(x + 2.5, y), pt(6.5, y)], s);
            }
        }
        Icon::Commit => {
            p.circle_stroke(c0, 3.2 * u, s);
            p.line_segment([pt(-7.5, 0.0), pt(-3.2, 0.0)], s);
            p.line_segment([pt(3.2, 0.0), pt(7.5, 0.0)], s);
        }
        Icon::Gear => {
            p.circle_stroke(c0, 2.4 * u, s);
            let teeth: Vec<egui::Pos2> = (0..16)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 16.0 - 0.1;
                    let rr = if (i / 2) % 2 == 0 { 7.0 } else { 5.2 };
                    pt(a.cos() * rr, a.sin() * rr)
                })
                .collect();
            p.add(Shape::closed_line(teeth, s));
        }
        Icon::Palette => {
            p.circle_stroke(c0, 6.5 * u, s);
            for (x, y) in [(-3.0, -2.0), (0.5, -3.8), (3.6, -1.4)] {
                p.circle_filled(pt(x, y), 1.2 * u, c);
            }
            p.circle_stroke(pt(1.5, 3.2), 1.6 * u, s);
        }
        Icon::Lines => {
            for (y, w) in [(-4.5, 6.0), (-1.5, 3.0), (1.5, 6.0), (4.5, 1.5)] {
                p.line_segment([pt(-6.0, y), pt(w, y)], s);
            }
        }
        Icon::Plug => {
            p.line_segment([pt(-2.5, -7.0), pt(-2.5, -3.5)], s);
            p.line_segment([pt(2.5, -7.0), pt(2.5, -3.5)], s);
            p.add(Shape::line(
                vec![pt(-5.0, -3.5), pt(5.0, -3.5), pt(5.0, 0.0), pt(2.0, 3.5), pt(-2.0, 3.5), pt(-5.0, 0.0), pt(-5.0, -3.5)],
                s,
            ));
            p.line_segment([pt(0.0, 3.5), pt(0.0, 7.0)], s);
        }
        Icon::Keyboard => {
            p.rect_stroke(Rect::from_center_size(c0, vec2(15.0 * u, 10.0 * u)), 2.0, s, egui::StrokeKind::Middle);
            for x in [-4.0, -1.3, 1.3, 4.0] {
                p.circle_filled(pt(x, -1.8), 0.8 * u, c);
            }
            p.line_segment([pt(-3.5, 2.0), pt(3.5, 2.0)], s);
        }
        Icon::Info => {
            p.circle_stroke(c0, 6.5 * u, s);
            p.circle_filled(pt(0.0, -3.0), 0.9 * u, c);
            p.line_segment([pt(0.0, -0.5), pt(0.0, 4.0)], s);
        }
        Icon::Plus => {
            p.line_segment([pt(-5.0, 0.0), pt(5.0, 0.0)], s);
            p.line_segment([pt(0.0, -5.0), pt(0.0, 5.0)], s);
        }
        Icon::Relations => {
            // 一个节点分出两个子节点：调用树
            p.rect_stroke(Rect::from_center_size(pt(-4.0, -4.5), vec2(5.0 * u, 4.0 * u)), 1.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(pt(3.5, 0.5), vec2(5.0 * u, 4.0 * u)), 1.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(pt(3.5, 5.5), vec2(5.0 * u, 4.0 * u)), 1.0, s, egui::StrokeKind::Middle);
            p.add(Shape::line(vec![pt(-4.0, -2.5), pt(-4.0, 5.5), pt(1.0, 5.5)], s));
            p.line_segment([pt(-4.0, 0.5), pt(1.0, 0.5)], s);
        }
        Icon::Context => {
            p.rect_stroke(Rect::from_center_size(c0, vec2(14.0 * u, 12.0 * u)), 2.0, s, egui::StrokeKind::Middle);
            p.line_segment([pt(-7.0, 1.5), pt(7.0, 1.5)], s);
            p.line_segment([pt(-4.5, 4.0), pt(2.0, 4.0)], s);
        }
        Icon::Bookmark => {
            p.add(Shape::closed_line(vec![pt(-4.5, -6.5), pt(4.5, -6.5), pt(4.5, 6.5), pt(0.0, 3.0), pt(-4.5, 6.5)], s));
        }
        Icon::Terminal => {
            p.rect_stroke(Rect::from_center_size(c0, vec2(15.0 * u, 12.0 * u)), 2.0, s, egui::StrokeKind::Middle);
            p.add(Shape::line(vec![pt(-4.5, -2.5), pt(-1.5, 0.0), pt(-4.5, 2.5)], s));
            p.line_segment([pt(0.5, 3.0), pt(4.5, 3.0)], s);
        }
        Icon::Replace => {
            p.add(Shape::line(vec![pt(-6.0, -1.0), pt(-6.0, -5.0), pt(3.0, -5.0)], s));
            p.add(Shape::line(vec![pt(1.0, -7.0), pt(3.0, -5.0), pt(1.0, -3.0)], s));
            p.add(Shape::line(vec![pt(6.0, 1.0), pt(6.0, 5.0), pt(-3.0, 5.0)], s));
            p.add(Shape::line(vec![pt(-1.0, 3.0), pt(-3.0, 5.0), pt(-1.0, 7.0)], s));
        }
        Icon::Split => {
            p.rect_stroke(Rect::from_center_size(c0, vec2(14.0 * u, 12.0 * u)), 2.0, s, egui::StrokeKind::Middle);
            p.line_segment([pt(0.0, -6.0), pt(0.0, 6.0)], s);
        }
        Icon::Maximize => {
            p.add(Shape::line(vec![pt(-5.0, 2.0), pt(0.0, -3.0), pt(5.0, 2.0)], s));
        }
        Icon::DockRight | Icon::DockBottom => {
            let b = Rect::from_center_size(c0, vec2(14.0 * u, 12.0 * u));
            p.rect_stroke(b, 2.0, s, egui::StrokeKind::Middle);
            let fill = if icon == Icon::DockRight {
                Rect::from_min_max(pt(1.5, -6.0), b.max)
            } else {
                Rect::from_min_max(pt(-7.0, 1.0), b.max)
            };
            p.rect_filled(fill.shrink(1.5 * u), 1.0, c.gamma_multiply(0.55));
        }
        Icon::PopOut => {
            p.add(Shape::line(vec![pt(-1.0, -6.0), pt(-6.0, -6.0), pt(-6.0, 6.0), pt(6.0, 6.0), pt(6.0, 1.0)], s));
            p.line_segment([pt(-0.5, 0.5), pt(6.5, -6.5)], s);
            p.add(Shape::line(vec![pt(2.0, -6.5), pt(6.5, -6.5), pt(6.5, -2.0)], s));
        }
        Icon::Restore => {
            p.add(Shape::line(vec![pt(-5.0, -2.0), pt(0.0, 3.0), pt(5.0, -2.0)], s));
        }
    }
}

/// 无边框图标按钮，悬停时出底色；active 时青色（录制时红色）
/// 右键菜单的一项：左边文字，右边淡色快捷键
/// 拖放时的指针位置（逻辑坐标）。Windows 在系统拖放过程中不发鼠标移动，egui 的位置是旧的，改问系统
fn drop_pointer(ctx: &egui::Context) -> Option<egui::Pos2> {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Point {
            x: i32,
            y: i32,
        }
        #[link(name = "user32")]
        extern "system" {
            fn GetCursorPos(p: *mut Point) -> i32;
        }
        let mut p = Point { x: 0, y: 0 };
        // SAFETY: 只写入本地结构体
        if unsafe { GetCursorPos(&mut p) } != 0 {
            let (inner, ppp) = ctx.input(|i| (i.viewport().inner_rect, i.pixels_per_point));
            if let Some(r) = inner {
                return Some(pos2(p.x as f32 / ppp, p.y as f32 / ppp) - r.min.to_vec2());
            }
        }
    }
    ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos()))
}

pub(crate) fn menu_item(ui: &mut egui::Ui, text: &str, keys: &str) -> bool {
    let w = ui.available_width().max(200.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, density().row_height()), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        if glass_enabled() {
            glass_surface(p, rect, 6., BG2(), true);
        } else {
            p.rect(rect, 5., BG3().lerp_to_gamma(ACCENT(), 0.06), st(1., ACCENT().gamma_multiply(0.15)), egui::StrokeKind::Inside);
        }
    }
    if resp.has_focus() {
        focus_ring(ui, rect, 6., ACCENT());
    }
    let shortcut = p.layout_no_wrap(keys.into(), FontId::new(11.5, FontFamily::Monospace), TEXT3());
    let mut title = LayoutJob::simple_singleline(text.into(), FontId::proportional(13.), TEXT());
    title.wrap = egui::text::TextWrapping::truncate_at_width((w - shortcut.size().x - 24.).max(20.));
    let title = p.layout_job(title);
    if title.elided {
        resp.clone().on_hover_text(text);
    }
    p.galley(rect.left_center() + vec2(8., -title.size().y / 2.), title, TEXT());
    if !keys.is_empty() {
        p.galley(rect.right_center() - vec2(shortcut.size().x + 8., shortcut.size().y / 2.), shortcut, TEXT3());
    }
    resp.clicked()
}

pub(crate) fn icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(density().icon_size(), Sense::click());
    let p = ui.painter();
    let on = if icon == Icon::Record { ERR() } else { ACCENT() };
    let hot = transition(ui.ctx(), resp.id.with("hover"), resp.hovered());
    if hot > 0. || active {
        let down = resp.is_pointer_button_down_on();
        let fill = if active {
            on.gamma_multiply(0.12 + 0.08 * hot)
        } else if down {
            on.gamma_multiply(0.16)
        } else {
            BG3().gamma_multiply(hot)
        };
        let border = if active { on.gamma_multiply(0.28) } else { LINE_HI().gamma_multiply(hot * 0.65) };
        if active && glass_enabled() && icon != Icon::Record {
            glass_surface(p, rect, 6., BG2().lerp_to_gamma(on, if down { 0.12 } else { 0.04 * hot }), true);
        } else {
            p.rect(rect, 6., fill, st(1., border), egui::StrokeKind::Inside);
        }
    }
    if resp.has_focus() {
        focus_ring(ui, rect, 6., ACCENT());
    }
    let c = if active {
        on
    } else if resp.hovered() {
        TEXT()
    } else {
        TEXT2()
    };
    let offset = if resp.is_pointer_button_down_on() && !reduced_motion() { vec2(0., 1.) } else { vec2(0., 0.) };
    draw_icon(p, Rect::from_center_size(rect.center() + offset, vec2(16.0, 16.0)), icon, c);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, resp.enabled(), active, tip));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip)
}

/// 小开关标签：开时青色描边
pub(crate) fn toggle_chip(ui: &mut egui::Ui, v: &mut bool, text: &str, tip: &str) -> bool {
    let b = egui::Button::new(RichText::new(text).size(12.0).color(if *v { ACCENT() } else { TEXT2() }))
        .fill(if *v { ACCENT().gamma_multiply(0.10) } else { BG2() })
        .stroke(st(1.0, if *v { ACCENT().gamma_multiply(0.45) } else { LINE() }))
        .corner_radius(CornerRadius::same(5))
        .min_size(vec2(0.0, 26.0));
    let r = ui.add(b);
    let clicked = r.clicked();
    if r.has_focus() {
        focus_ring(ui, r.rect, 5., ACCENT());
    } else if r.hovered() {
        ui.painter().rect_stroke(
            snap_rect(ui.painter(), r.rect),
            5.,
            st(pixel_width(ui.painter(), 1.), ACCENT().gamma_multiply(0.65)),
            egui::StrokeKind::Inside,
        );
    }
    r.on_hover_text(tip);
    if clicked {
        *v = !*v;
    }
    clicked
}

pub(crate) fn pill(ui: &mut egui::Ui, text: &str, col: Color32) {
    egui::Frame::new()
        .fill(col.gamma_multiply(0.12))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(FontId::new(10.5, FontFamily::Monospace)).color(col));
        });
}

fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, v: &mut T, opts: &[(T, &str)]) {
    // 注意：在 right_to_left 布局里调用，所以反向添加
    egui::Frame::new()
        .fill(BG0())
        .stroke(st(1.0, LINE()))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (o, name) in opts.iter().rev() {
                let on = *v == *o;
                let b = egui::Button::new(RichText::new(*name).size(12.0).color(if on { TEXT() } else { TEXT3() }))
                    .selected(on)
                    .fill(if on { BG2().lerp_to_gamma(ACCENT(), 0.11) } else { Color32::TRANSPARENT })
                    .stroke(st(1., if on { LINE_HI().lerp_to_gamma(ACCENT(), 0.32) } else { Color32::TRANSPARENT }))
                    .corner_radius(CornerRadius::same(4))
                    .min_size(vec2(44.0, 22.0));
                if ui.add(b).clicked() {
                    *v = *o;
                }
            }
        });
}

fn combo_u8(ui: &mut egui::Ui, id: &str, v: &mut u8, opts: &[(u8, &str)]) {
    let cur = opts.iter().find(|o| o.0 == *v).map(|o| o.1).unwrap_or("?");
    egui::ComboBox::from_id_salt(id).width(130.0).selected_text(cur).show_ui(ui, |ui| {
        for (k, name) in opts {
            ui.selectable_value(v, *k, *name);
        }
    });
}

fn shortcuts_help(ui: &mut egui::Ui, km: &Keymap) {
    egui::Grid::new("keys").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
        let mut rows: Vec<(String, String)> = [
            Act::Palette,
            Act::Connect,
            Act::LogFind,
            Act::LogClear,
            Act::LogSave,
            Act::LogPause,
            Act::FocusCmdBar,
            Act::ToggleSidebar,
            Act::ToggleCmdPanel,
            Act::ToggleTerminal,
            Act::LogMarker,
            Act::LogNextMark,
            Act::TogglePlot,
        ]
        .iter()
        .map(|a| (km.label(*a), keymap::act_label(*a)))
        .collect();
        for (k, v) in [
            ("Alt+1…9", t("发送第 1–9 条快捷命令")),
            (t("拖动 / 双击 / 三击"), t("选择文字 / 单词 / 整行")),
            (t("点击行号"), t("选中整行，Shift 多选")),
            ("Ctrl+C", t("复制选中内容")),
            ("↑ / ↓", t("发送历史")),
            (t("终端里"), t("按键直接发给设备，Ctrl+C 中断")),
        ] {
            rows.push((k.to_string(), v.to_string()));
        }
        for (k, v) in rows {
            ui.label(RichText::new(k).font(FontId::new(12.0, FontFamily::Monospace)).color(ACCENT()));
            ui.label(RichText::new(v).color(TEXT2()));
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    ui.label(RichText::new(t("点击可自定义快捷键")).small().color(TEXT3()));
}

/// 等宽分段选择条（侧边栏用），选中项有青色底线
pub(crate) fn tab_strip<T: PartialEq + Copy>(ui: &mut egui::Ui, v: &mut T, opts: &[(T, &str)], h: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    p.rect(rect, R_WIDGET, BG2(), st(1.0, LINE()), egui::StrokeKind::Inside);
    let seg = (w - 4.0) / opts.len() as f32;
    let enabled = ui.is_enabled();
    for (i, (o, name)) in opts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 2.0 + i as f32 * seg, rect.top() + 2.0), vec2(seg, h - 4.0));
        let resp = ui.interact(r, ui.id().with(("tab", i, name)), Sense::click());
        let on = *v == *o;
        let p = ui.painter();
        let hot = transition(ui.ctx(), resp.id.with("tab-hover"), resp.hovered() && enabled);
        if on {
            let base = BG2().lerp_to_gamma(ACCENT(), 0.07 + 0.035 * hot);
            glass_surface(p, r, 5., base, true);
        } else if hot > 0. {
            p.rect_filled(snap_rect(p, r), CornerRadius::same(5), tint(16).gamma_multiply(hot));
        }
        if resp.has_focus() {
            focus_ring(ui, r, 5., ACCENT());
        }
        let c = if on {
            TEXT()
        } else if resp.hovered() {
            TEXT2()
        } else {
            TEXT3()
        };
        p.text(
            r.center() - vec2(0.0, if on { 1.0 } else { 0.0 }),
            Align2::CENTER_CENTER,
            *name,
            FontId::new(if seg < 44.0 { 11.5 } else { 12.5 }, if on { bold() } else { FontFamily::Proportional }),
            c,
        );
        if resp.clicked() && enabled {
            *v = *o;
        }
        if resp.hovered() && enabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
}

fn form_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(62.0, 26.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(12.5), TEXT2());
        add(ui);
    });
}

pub(crate) fn text_field(ui: &mut egui::Ui, v: &mut String, hint: &str) {
    ui.add_sized(
        vec2(ui.available_width(), 26.0),
        egui::TextEdit::singleline(v).hint_text(hint).font(FontId::new(13.0, FontFamily::Monospace)).margin(vec2(6.0, 4.0)),
    );
}

/// 数字输入框：编辑过程中允许临时为空，失焦后再规范化
fn num_field(ui: &mut egui::Ui, id: &str, v: &mut u16) {
    let id = ui.make_persistent_id(("num", id));
    let mut s = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| v.to_string());
    let r = ui.add_sized(
        vec2(ui.available_width(), 26.0),
        egui::TextEdit::singleline(&mut s).font(FontId::new(13.0, FontFamily::Monospace)).margin(vec2(6.0, 4.0)),
    );
    if r.changed() {
        if let Ok(n) = s.trim().parse::<u16>() {
            *v = n;
        }
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, s));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
}

fn local_ip(ctx: &egui::Context) -> String {
    let id = egui::Id::new("network-local-ip");
    if let Some((at, ip)) = ctx.data(|d| d.get_temp::<(Instant, String)>(id)) {
        if at.elapsed() < Duration::from_secs(10) {
            return ip;
        }
    }
    let ip = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("8.8.8.8:80")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());
    ctx.data_mut(|d| d.insert_temp(id, (Instant::now(), ip.clone())));
    ip
}

fn level_color(l: Level) -> Option<Color32> {
    match l {
        Level::Error => Some(ERR()),
        Level::Warn => Some(WARN()),
        Level::Info => Some(INFO()),
        Level::Debug => Some(DEBUG()),
        Level::Trace => Some(TRACE()),
        Level::None => None,
    }
}

pub(crate) fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

pub(crate) fn human_bytes(b: u64) -> String {
    match b {
        0..=1023 => format!("{b} B"),
        1024..=1_048_575 => format!("{:.1} KB", b as f64 / 1024.0),
        _ => format!("{:.2} MB", b as f64 / 1_048_576.0),
    }
}

fn compact(n: u64) -> String {
    match n {
        0..=9_999 => n.to_string(),
        10_000..=999_999 => format!("{:.1}k", n as f64 / 1000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// ASCII 大小写不敏感查找（不分配内存，返回的位置总在字符边界上）
pub fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

pub(crate) fn find_all_ci(hay: &str, needle: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = find_ci(&hay[from..], needle) {
        out.push((from + i, from + i + needle.len()));
        from += i + needle.len();
    }
    out
}

pub fn parse_hex(s: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = s
        .replace("0x", " ")
        .replace("0X", " ")
        .chars()
        .map(|c| if c == ',' || c == ';' || c == '-' { ' ' } else { c })
        .collect();
    let mut out = vec![];
    for tok in cleaned.split_whitespace() {
        if tok.len() % 2 != 0 && tok.len() > 2 {
            return Err(tf("HEX 格式错误：“{}” 长度不是偶数", &[&tok]));
        }
        if tok.len() <= 2 {
            out.push(u8::from_str_radix(tok, 16).map_err(|_| tf("HEX 格式错误：“{}”", &[&tok]))?);
        } else {
            for i in (0..tok.len()).step_by(2) {
                out.push(u8::from_str_radix(&tok[i..i + 2], 16).map_err(|_| tf("HEX 格式错误：“{}”", &[&tok]))?);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_open_is_cancellable_and_failed_retries_stay_pending() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = App::with_settings(
            &cc,
            Settings {
                telemetry: false,
                auto_update: false,
                ..Default::default()
            },
            vec![],
            vec![],
        );
        let name = "QCCOM-test-device".to_owned();
        app.s.port = name.clone();
        app.ports.push(PortEntry {
            name: name.clone(),
            desc: String::new(),
        });
        let (cmd, commands) = std::sync::mpsc::channel();
        app.conn = Some(Connection { cmd });
        let gen = app.conn_gen;
        assert!(!app.can_send() && !app.command_online(None));
        app.send_raw(vec![8]);
        assert!(commands.try_recv().is_err());
        app.toggle_connect();
        assert!(matches!(commands.try_recv(), Ok(Cmd::Close)));
        app.evt_tx.send(Evt::Opened(gen, name.clone())).unwrap();
        app.evt_tx.send(Evt::Data(gen, b"stale".to_vec())).unwrap();
        app.handle_events();
        assert!(app.conn.is_none() && app.connected.is_none() && app.rx_bytes == 0);
        for quiet in [false, true] {
            let (cmd, _commands) = std::sync::mpsc::channel();
            app.conn = Some(Connection { cmd });
            app.quiet_open = quiet;
            app.last_error = None;
            app.evt_tx.send(Evt::Closed(app.conn_gen, Some("busy".into()))).unwrap();
            app.handle_events();
            assert!(app.conn.is_none() && app.connected.is_none());
            assert_eq!(app.reconnect.is_some(), quiet);
            assert_eq!(app.last_error.is_some(), !quiet);
        }
    }

    #[test]
    fn serial_log_does_not_reply_to_terminal_queries() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let settings = Settings {
            telemetry: false,
            auto_update: false,
            ..Default::default()
        };
        let mut app = App::with_settings(&cc, settings, vec![], vec![]);
        let (cmd, commands) = mpsc::channel();
        app.connected = Some("COM3".into());
        app.conn = Some(Connection { cmd });
        app.s.terminal = false;
        for view in [ViewMode::Text, ViewMode::Hex, ViewMode::Mixed] {
            app.s.view = view;
            app.on_rx(b"serial log\x1b[c\x1b[6n\r\n".to_vec());
            assert!(commands.try_recv().is_err());
        }
        assert_eq!(app.tx_bytes, 0);
        assert!(app.tv.screen_text().contains("serial log"));
        app.s.terminal = true;
        app.on_rx(b"\x1b[c".to_vec());
        assert!(matches!(commands.try_recv(), Ok(Cmd::Send(d)) if d == b"\x1b[?1;2c"));
        assert_eq!(app.tx_bytes, 7);
    }

    #[test]
    fn serial_backspace_is_per_port_and_survives_restart() {
        use crate::termview::SerialBackspace::{Bs, Del};
        let mut s: Settings = serde_json::from_str(r#"{"port":"COM3"}"#).unwrap();
        assert_eq!(s.serial_backspace(), Some(Bs));
        s.toggle_serial_backspace();
        let mut s: Settings = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        assert_eq!(s.serial_backspace(), Some(Del));
        s.port = "COM4".into();
        assert_eq!(s.serial_backspace(), Some(Bs));
        s.port = if cfg!(windows) { r"\\.\com3" } else { "COM3" }.into();
        s.transport = Transport::TcpClient;
        assert_eq!(s.serial_backspace(), None);
        s.transport = Transport::Serial;
        assert_eq!(s.serial_backspace(), Some(Del));
        s.toggle_serial_backspace();
        assert_eq!(s.serial_backspace(), Some(Bs));
        assert!(s.serial_del_ports.is_empty());
    }

    fn protocol_frame(ctx: &egui::Context, events: Vec<egui::Event>, draw: impl FnMut(&mut egui::Ui)) -> Vec<(String, Rect)> {
        let mut draw = draw;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300.0, 620.0))),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, &mut draw);
        });
        output
            .shapes
            .into_iter()
            .filter_map(|item| {
                let rect = item.clip_rect.intersect(item.shape.visual_bounding_rect());
                if let Shape::Text(text) = item.shape {
                    if rect.is_positive() {
                        return Some((text.galley.text().to_owned(), rect));
                    }
                }
                None
            })
            .collect()
    }

    fn left_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn command_panel_preferences_are_independent_after_upgrade() {
        let mut settings: Settings = serde_json::from_str(r#"{"cmd_panel":true,"tb":{"ssh_commands_open":true}}"#).unwrap();
        assert!(settings.commands_open());
        assert!(!*settings.tb.ssh_commands_visible());
        *settings.tb.ssh_commands_visible() = true;
        for transport in [Transport::Mqtt, Transport::Ble, Transport::TcpClient, Transport::Udp, Transport::Ws] {
            settings.transport = transport;
            assert!(!settings.commands_open());
        }
        settings.transport = Transport::TcpServer;
        settings.show_commands(true);
        let mut restored: Settings = serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        assert!(*restored.tb.ssh_commands_visible());
        restored.transport = Transport::TcpClient;
        assert!(restored.commands_open());
        restored.transport = Transport::Mqtt;
        assert!(!restored.commands_open());
        restored.transport = Transport::Serial;
        assert!(restored.commands_open());
    }

    #[test]
    fn legacy_sidebar_details_stay_hidden_until_more_is_opened() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let settings = serde_json::from_str(r#"{"folded":[],"serial_link_open":true,"advanced_open":true,"telemetry":false,"auto_update":false}"#).unwrap();
        let mut app = App::with_settings(&cc, settings, vec![], vec![]);
        for transport in [Transport::Serial, Transport::TcpClient, Transport::Udp, Transport::Mqtt, Transport::Ble, Transport::Ws] {
            app.s.transport = transport;
            let labels = protocol_frame(&ctx, vec![], |ui| app.sidebar_more(ui));
            assert!(labels.iter().any(|(text, _)| text == t("更多")));
            assert!(!labels.iter().any(|(text, _)| text == t("链路") || text == t("显示")));
        }
        let mut frame = |events| protocol_frame(&ctx, events, |ui| app.sidebar_more(ui));
        let pos = frame(vec![]).iter().find(|(v, _)| v == t("更多")).unwrap().1.center();
        frame(vec![egui::Event::PointerMoved(pos), left_button(pos, true)]);
        frame(vec![left_button(pos, false)]);
        for _ in 0..16 {
            frame(vec![]);
        }
        assert!(frame(vec![]).iter().any(|(text, _)| text == t("链路")));
    }

    #[test]
    fn compact_mqtt_exposes_broker_settings_and_publish_topic() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::with_settings(
            &cc,
            Settings {
                telemetry: false,
                auto_update: false,
                ..Default::default()
            },
            vec![],
            vec![],
        );
        app.s.tb.tool = toolbox::Tool::Mqtt;
        app.use_slot(3);
        let topic = app.s.net.mqtt.pub_topic.clone();
        let mut frame = |events| protocol_frame(&ctx, events, |ui| app.debug_in(ui, true));
        let labels = frame(vec![]);
        assert!(labels.iter().any(|(text, _)| text == &topic));
        let pos = labels.iter().find(|(text, _)| text == t("配置")).unwrap().1.center();
        frame(vec![egui::Event::PointerMoved(pos), left_button(pos, true)]);
        frame(vec![left_button(pos, false)]);
        for _ in 0..8 {
            frame(vec![]);
        }
        let labels = frame(vec![]);
        assert!(labels.iter().any(|(text, _)| text == t("服务器")));
        assert!(labels.iter().any(|(text, _)| text == t("订阅")));
    }

    #[test]
    fn sidebar_width_does_not_follow_overflowing_contents() {
        let ctx = egui::Context::default();
        for _ in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let panel = egui::SidePanel::left("bounded-sidebar-test").default_width(210.0).width_range(170.0..=340.0).show(ctx, |ui| {
                    bounded_sidebar(ui, |ui| {
                        ui.allocate_exact_size(vec2(ui.available_width() + 12.0, 22.0), Sense::hover());
                    });
                });
                assert_eq!(panel.response.rect.width(), 210.0);
            });
        }
    }

    #[test]
    fn legacy_desktop_shortcuts_load_for_local_migration() {
        let old = r#"{"desktop_keys":{"right_paste":true,"commands":[{"keys":"Ctrl+Alt+J","text":"legacy","enter":true}]}}"#;
        let settings: Settings = serde_json::from_str(old).unwrap();
        assert!(settings.desktop_keys.right_paste);
        assert_eq!(settings.desktop_keys.commands[0].text, "legacy");
        assert!(!settings.shell.right_click_paste);
        let saved = serde_json::to_value(&settings).unwrap();
        assert!(saved.get("desktop_keys").is_none());
    }

    #[test]
    fn old_fixed_send_buttons_become_a_resizable_list() {
        #[derive(Default)]
        struct Storage(String);
        impl eframe::Storage for Storage {
            fn get_string(&self, _: &str) -> Option<String> {
                Some(self.0.clone())
            }
            fn set_string(&mut self, _: &str, value: String) {
                self.0 = value;
            }
            fn flush(&mut self) {}
        }
        let mut store = Storage(r#"(port:"COM7",send_buttons:((name:"Ping",payload:"AT",ending:Some(CrLf)),(name:"Test",payload:"FE",hex:true)))"#.into());
        let mut s: Settings = eframe::get_value(&store, "app").unwrap();
        assert_eq!(s.port, "COM7");
        assert!(s.send_buttons[0].ending == Some(LineEnding::CrLf));
        s.send_buttons.push(QuickCmd {
            payload: "third".into(),
            ..Default::default()
        });
        s.wrap_log = true;
        eframe::set_value(&mut store, "app", &s);
        let mut s: Settings = eframe::get_value(&store, "app").unwrap();
        assert_eq!(s.send_buttons.len(), 3);
        assert!(s.wrap_log && s.send_buttons[1].hex);
        s.send_buttons.clear();
        eframe::set_value(&mut store, "app", &s);
        assert!(eframe::get_value::<Settings>(&store, "app").unwrap().send_buttons.is_empty());
    }

    #[test]
    fn two_busy_serial_logs_keep_independent_scroll_anchors() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let settings = Settings {
            port: "COM8".into(),
            telemetry: false,
            auto_update: false,
            max_lines: 400,
            ..Default::default()
        };
        let mut app = App::with_settings(&cc, settings, vec![], vec![]);
        let reading = app.session_slot;
        app.serial_opened = true;
        app.choose_serial_port("COM19", false);
        let following = app.session_slot;
        assert_ne!(reading, following);
        for slot in [reading, following] {
            app.with_session(slot, |app| app.buf.push_rx(&b"temperature=24.05 pressure=101.328\n".repeat(400), Encoding::Utf8));
        }
        app.with_session(reading, |app| app.scroll_to = Some(180));

        let mut anchor = None;
        for round in 0..6 {
            if round > 0 {
                let line: &[u8] = if round % 2 == 0 {
                    b"temperature=24.05 pressure=101.328\n"
                } else {
                    b"temperature=24.051 pressure=101.328    calibrated\n"
                };
                for slot in [reading, following] {
                    app.with_session(slot, |app| app.buf.push_rx(&line.repeat(20), Encoding::Utf8));
                }
            }
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(646.0, 372.0));
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::SidePanel::left("read-serial")
                        .exact_width(310.0)
                        .show(ctx, |ui| app.with_session(reading, |app| app.log_view(ui)));
                    egui::CentralPanel::default().show(ctx, |ui| app.with_session(following, |app| app.log_view(ui)));
                },
            );
            app.with_session(reading, |app| {
                let (id, fraction) = app.log_top.unwrap();
                let first = *anchor.get_or_insert(id);
                assert_eq!(id, first);
                assert!(fraction.is_finite() && !app.at_bottom);
            });
            app.with_session(following, |app| {
                assert!(app.at_bottom);
                let (id, _) = app.log_top.unwrap();
                assert!((1..40).contains(&(app.buf.total() - id)));
            });
        }
    }

    #[test]
    fn hex_parse() {
        assert_eq!(parse_hex("AA 55 0x01,0d0A").unwrap(), vec![0xaa, 0x55, 0x01, 0x0d, 0x0a]);
        assert_eq!(parse_hex("f").unwrap(), vec![0x0f]);
        assert!(parse_hex("zz").is_err());
        assert!(parse_hex("abc").is_err());
    }

    #[test]
    fn ci_find() {
        assert_eq!(find_ci("Hello WiFi", "wifi"), Some(6));
        assert_eq!(find_all_ci("温度 err ERR", "err"), vec![(7, 10), (11, 14)]);
    }

    #[test]
    fn digits() {
        assert_eq!(group_digits(1234567), "1,234,567");
        assert_eq!(compact(12345), "12.3k");
    }
}

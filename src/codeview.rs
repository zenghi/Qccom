//! 代码查看器（类 VS Code）：打开文件夹、文件树、多标签、语法高亮、跳转定义、宏展开悬浮、
//! 大纲、Ctrl+P 快速打开、全局搜索、文件内查找、前进后退、小地图、Git 状态标记。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Modifiers, Rect, RichText, Sense, Shape, Ui};
use serde::{Deserialize, Serialize};

use crate::app::{draw_icon, hgrad_line, icon_button, truncate, Icon};
use crate::binview::{BinEvt, Special};
use crate::cindex::{self, Hit, Index, Kind, Progress, Sym};
use crate::editor::{Buf, Editor, View};

mod assistant;
mod c_indent;
mod changes;
mod editx;
mod evolution;
mod fileops;
mod finder;
pub(crate) use finder::Lookup;
mod format;
mod gen;
mod insight;
mod locals;
mod preprocess;
mod regs;
mod rename;
mod semantic;
mod source;
mod watch;
use crate::git;
use crate::highlight::{self, is_ident, Lang};
use crate::i18n::{t, tf};
use crate::keymap::Act;
use crate::lsp;
use crate::pattern::Pat;
use crate::snippets;
use crate::theme::*;
pub use gen::{KeyMacro, ProjState};

/// 搜索结果列表的一行：文件头（第一条结果的下标, 条数）或一条结果
#[derive(Clone, Copy)]
enum RRow {
    File(usize, usize),
    Hit(usize),
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct CodeSettings {
    pub colors: highlight::pal::CodeColors,
    pub root: String,
    pub recent: Vec<String>,
    pub font_size: f32,
    pub tabs: Vec<String>,
    pub side_width: f32,
    pub minimap: bool,
    pub context_win: bool,
    pub ctx_height: f32,
    pub split_ratio: f32,
    /// 改完停一秒自动保存
    pub autosave: bool,
    /// 当前行末尾显示最后修改它的提交
    pub inline_blame: bool,
    /// Vim 键位
    #[serde(default)]
    pub vim: bool,
    /// 有 clangd 和 compile_commands.json 时用 clangd 跳转定义
    pub clangd: bool,
    /// 空 = 自动查找
    pub clangd_path: String,
    /// 自动换行（Alt+Z）
    pub wrap: bool,
    /// 显示行尾空格、Tab
    pub show_ws: bool,
    /// 保存时用 clang-format 格式化（工程里有 .clang-format 才生效）
    pub fmt_on_save: bool,
    /// 代码生成动作（模板）
    pub macros: Vec<crate::codegen::MacroDef>,
    /// 文件头、TODO 里的作者和版权声明
    pub author: String,
    pub copyright: String,
    /// 插入 printf 用的打印函数
    pub print_fn: String,
    /// 新建 .c / .h 文件时自动加文件头（.h 再加头文件保护）
    pub auto_header: bool,
    /// 额外当作已定义的宏（判断 #ifdef 用），如 DEBUG, USE_HAL=1
    pub defines: String,
    /// 灰显不生效的 #if 分支
    pub dim_inactive: bool,
    /// 光标所在函数体、#if 块画淡色底
    pub scope_bg: bool,
    /// 代码生成输入框里最近输入过的值
    pub macro_recent: std::collections::BTreeMap<String, Vec<String>>,
    /// 保存的按键宏
    pub recordings: Vec<KeyMacro>,
    /// 每个工程打开的文件、光标、书签
    pub projects: std::collections::BTreeMap<String, ProjState>,
    /// 本地历史：开关、保留天数、总容量（GB）、单个文件上限（MB）
    pub hist_on: bool,
    pub hist_days: u32,
    pub hist_gb: u32,
    pub hist_max_mb: u32,
    /// 这些程序运行时的修改不进审阅清单（逗号分隔，如 UV4.exe）
    pub hist_quiet: String,
    /// 敏感文件规则（.gitignore 语法）：被外部修改时醒目标出
    pub sensitive: String,
    /// 审阅清单里隐藏只改了格式的文件
    pub hide_format: bool,
    /// 不再提示 .gitignore 缺编译产物规则的工程
    pub ig_hint_off: Vec<String>,
}

impl Default for CodeSettings {
    fn default() -> Self {
        Self {
            root: String::new(),
            recent: vec![],
            font_size: 13.5,
            colors: Default::default(),
            tabs: vec![],
            side_width: 260.0,
            minimap: true,
            context_win: true,
            ctx_height: 168.0,
            split_ratio: 0.5,
            autosave: false,
            inline_blame: true,
            vim: false,
            clangd: true,
            clangd_path: String::new(),
            wrap: false,
            show_ws: false,
            fmt_on_save: false,
            macros: crate::codegen::builtins(),
            author: String::new(),
            copyright: String::new(),
            print_fn: "printf".into(),
            auto_header: true,
            defines: String::new(),
            dim_inactive: true,
            scope_bg: true,
            macro_recent: Default::default(),
            recordings: vec![],
            projects: Default::default(),
            hist_on: true,
            hist_days: 30,
            hist_gb: 10,
            hist_max_mb: 20,
            hist_quiet: String::new(),
            sensitive: crate::history::review::SENSITIVE_DEFAULT.into(),
            hide_format: false,
            ig_hint_off: vec![],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Files,
    Search,
    Outline,
    Todo,
    /// 外部修改审阅和时间线（有待审阅的修改时才显示图标）
    Changes,
}

struct Node {
    path: PathBuf,
    name: String,
    dir: bool,
}

struct Doc {
    path: PathBuf,
    rel: String,
    buf: Buf,
    ed: Editor,
    gbk: bool,
    crlf: bool,
    lang: Lang,
    syms: Vec<Sym>,
    locals: locals::Locals,
    /// 改过文字后，符号表等一会儿再重新解析（连续打字时不用每个字都解析）
    syms_stale: Option<f64>,
    json_keys: Vec<String>,
    defined_words: Arc<[String]>,
    /// 待跳转：(行, 选中的字节范围)
    goto: Option<(usize, Option<(usize, usize)>)>,
    cursor: (usize, usize),
    bom: bool,
    /// 磁盘上文件的修改时间（发现外部修改用）
    mtime: Option<std::time::SystemTime>,
    /// 原始字节，避免把保留时间戳的替换、纯编码变更当成未修改。
    saved_hash: crate::history::Hash,
    missing: bool,
    /// 外部改了文件，而编辑器里也有没保存的修改：等用户选
    ext_changed: bool,
    /// 上次读盘或保存时的内容（外部修改冲突时做三方合并的基准）
    saved: String,
    /// 最后一次编辑的时间（自动保存、崩溃恢复用）
    edited_at: Option<f64>,
    format_job: Option<format::Pending>,
    /// 和 Git HEAD 比的行改动：(起始行, 结束行, 'A' / 'M' / 'D')
    git_lines: Vec<(usize, usize, char)>,
    git_ver: Option<u64>,
    /// 磁盘版本的逐行 blame；None = 还没取
    blame: Option<Vec<Option<Arc<git::BlameLine>>>>,
    blame_req: bool,
    /// 已写进崩溃恢复备份的版本
    backup_ver: Option<u64>,
    /// ELF / map / HEX / 比较等特殊查看器；show_special = 当前显示它而不是文本
    special: Option<Special>,
    show_special: bool,
    /// Markdown 左边原文、右边预览
    md_split: bool,
    /// 不是磁盘上的文件（比较视图）
    virt: bool,
    /// 当前文件的后台条件编译分析与头文件缓存
    inactive: preprocess::Shading,
    /// 光标所在函数体、#if 块缓存：(文本版本, 光标行, 函数体, #if 块)
    scope: (u64, usize, Option<(usize, usize)>, Option<(usize, usize)>),
}

impl Doc {
    fn read_bytes(path: &Path, meta: &std::fs::Metadata) -> Result<Vec<u8>, String> {
        use std::io::Read;
        if !meta.is_file() {
            return Err(tf("无法读取文件：{}", &[&path.display()]));
        }
        let big_ok = is_firmware(path) || path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "csv" | "tsv"));
        let limit = if big_ok { 64 } else { 8 };
        let max = limit * 1024 * 1024;
        let too_large = || tf("文件太大（{}），超过 {} MB 不打开", &[&crate::app::human_bytes(meta.len()), &limit]);
        if meta.len() > max {
            return Err(too_large());
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        std::fs::File::open(path).and_then(|f| f.take(max + 1).read_to_end(&mut bytes)).map_err(crate::history::io_msg)?;
        if bytes.len() as u64 > max {
            return Err(too_large());
        }
        Ok(bytes)
    }

    fn load(path: &Path, root: &Path) -> Result<Doc, String> {
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let bytes = Self::read_bytes(path, &meta)?;
        let decoded = if bytes.len() > 8 * 1024 * 1024 { None } else { cindex::decode(&bytes) };
        let special = Special::detect(path, &bytes, decoded.as_ref().map(|(t, _)| t.as_str()));
        let (text, gbk) = match (decoded, &special) {
            (Some(d), _) => d,
            (None, Some(_)) => (String::new(), false),
            (None, None) => return Err(t("这是二进制文件，无法以文本方式查看").to_string()),
        };
        let bom = bytes.starts_with(b"\xef\xbb\xbf");
        let crlf = text.contains("\r\n");
        let text = if crlf { text.replace("\r\n", "\n") } else { text };
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let buf = Buf::new(text);
        let ed = Editor::new(egui::Id::new(("code-ed", path)), &buf);
        let mut d = Doc {
            path: path.to_path_buf(),
            rel,
            buf,
            ed,
            gbk,
            crlf,
            lang: Lang::from_path(path),
            syms: vec![],
            locals: Default::default(),
            syms_stale: None,
            json_keys: vec![],
            defined_words: Arc::default(),
            goto: None,
            cursor: (0, 0),
            bom,
            mtime: meta.modified().ok(),
            saved_hash: Self::content_hash(&bytes),
            missing: false,
            ext_changed: false,
            saved: String::new(),
            edited_at: None,
            format_job: None,
            git_lines: vec![],
            git_ver: None,
            blame: None,
            blame_req: false,
            backup_ver: None,
            show_special: special.as_ref().is_some_and(|s| s.default_on()),
            md_split: false,
            special,
            virt: false,
            inactive: Default::default(),
            scope: (u64::MAX, 0, None, None),
        };
        d.saved = d.buf.text.clone();
        d.reparse();
        Ok(d)
    }

    /// 有文本内容可以编辑（不是纯二进制、不是比较视图）
    fn textual(&self) -> bool {
        !self.virt && !(self.special.is_some() && self.buf.text.is_empty() && self.lang != Lang::Json)
    }

    fn reparse(&mut self) {
        self.syms.clear();
        if self.lang == Lang::Json && self.buf.text.len() <= 1_500_000 {
            self.json_keys = crate::editor::json_keys(&self.buf.text);
        }
        if self.lang == Lang::C || self.lang == Lang::Asm {
            cindex::parse_c(&self.buf.text, 0, &mut self.syms);
        } else if self.lang.is_code() {
            cindex::parse_generic(&self.buf.text, 0, &mut self.syms);
        }
        if matches!(self.lang, Lang::C | Lang::Asm | Lang::Rust) {
            let mut names: Vec<_> = self.syms.iter().map(|s| s.name.clone()).collect();
            names.sort_unstable();
            names.dedup();
            self.defined_words = names.into();
        }
        self.syms_stale = None;
    }

    fn dirty(&self) -> bool {
        self.ed.dirty()
    }

    // A background tab restored from a session may still have a pending jump.
    fn tab_location(&self) -> (usize, usize) {
        let head = match self.goto {
            Some((_, Some((_, end)))) => end,
            Some((line, None)) => self.buf.start(line),
            None => self.ed.head(),
        };
        let head = self.buf.floor(head.min(self.buf.text.len()));
        let line = self.buf.line_of(head);
        (line, self.buf.text[self.buf.start(line)..head].chars().count())
    }

    fn tab_reference(&self, root: Option<&Path>, with_line: bool) -> String {
        let path = root.and_then(|r| self.path.strip_prefix(r).ok()).or_else(|| self.path.file_name().map(Path::new)).unwrap_or(&self.path);
        let relative = path.to_string_lossy().replace('\\', "/");
        if with_line {
            format!("{relative}:{}", self.tab_location().0 + 1)
        } else {
            relative
        }
    }

    fn line_text(&self, l: usize) -> &str {
        self.buf.line(l)
    }

    /// 字节位置所在的标识符
    fn word_at(&self, b: usize) -> Option<(usize, usize, &str)> {
        self.buf.word_at(b).map(|(s, e)| (s, e, &self.buf.text[s..e]))
    }

    fn disk_meta(&mut self) -> Result<std::fs::Metadata, String> {
        match std::fs::metadata(&self.path) {
            Ok(m) => Ok(m),
            Err(e) => {
                if e.kind() == std::io::ErrorKind::NotFound {
                    self.missing = true;
                    self.ext_changed = true;
                    self.mtime = None;
                }
                Err(crate::history::io_msg(e))
            }
        }
    }

    /// 快速轮询只看修改时间。文件通知或显式同步时也校验文本内容。
    fn check_disk(&mut self, now: f64, force: bool) -> Result<bool, String> {
        let meta = self.disk_meta()?;
        let mtime = meta.modified().ok();
        let same_stamp = mtime.is_some() && self.mtime == mtime;
        let verify_bytes = force && meta.len() <= 8 << 20;
        if !self.missing && same_stamp && !verify_bytes && (!self.ext_changed || self.dirty()) {
            return Ok(false);
        }
        let bytes = Self::read_bytes(&self.path, &meta)?;
        let hash = Self::content_hash(&bytes);
        if !hash.is_empty() && hash == self.saved_hash {
            self.mtime = mtime;
            self.ext_changed = false;
            self.missing = false;
            return Ok(false);
        }
        if self.dirty() {
            // A format tool may have written exactly the version we are editing.
            if self.textual() && encoded_bytes(self.buf.text.clone(), self.crlf, self.gbk, self.bom) == bytes {
                self.mark_saved(hash, mtime);
                return Ok(true);
            }
            self.mtime = mtime;
            self.ext_changed = true;
            self.missing = false;
            return Ok(false);
        }
        self.apply_disk(now, &bytes, mtime, hash)?;
        Ok(true)
    }

    // 大型固件和数据表只用查看器打开，不在每次切回窗口时重新读取。
    fn content_hash(bytes: &[u8]) -> crate::history::Hash {
        if bytes.len() <= 8 << 20 {
            crate::history::store::hash_of(bytes)
        } else {
            String::new()
        }
    }

    fn reload(&mut self, now: f64) -> Result<(), String> {
        if self.virt {
            return Ok(());
        }
        let meta = self.disk_meta()?;
        let bytes = Self::read_bytes(&self.path, &meta)?;
        self.apply_disk(now, &bytes, meta.modified().ok(), Self::content_hash(&bytes))
    }

    /// 只替换变了的那一段，保留光标和撤销历史。
    fn apply_disk(&mut self, now: f64, bytes: &[u8], mtime: Option<std::time::SystemTime>, hash: crate::history::Hash) -> Result<(), String> {
        let decoded = if bytes.len() > 8 << 20 { None } else { cindex::decode(bytes) };
        let special = if self.special.is_some() {
            Special::detect(&self.path, bytes, decoded.as_ref().map(|(t, _)| t.as_str()))
        } else {
            None
        };
        if let Some((text, gbk)) = decoded {
            self.bom = bytes.starts_with(b"\xef\xbb\xbf");
            self.crlf = text.contains("\r\n");
            self.gbk = gbk;
            let new = if self.crlf { text.replace("\r\n", "\n") } else { text };
            if let Some(edit) = editx::middle_diff(&self.buf.text, &new) {
                self.ed.replace_keep(&mut self.buf, vec![edit], now);
                self.ed.clamp(&self.buf);
                self.goto = None;
                self.cursor = self.tab_location();
                self.reparse();
            }
        } else if special.is_none() || self.textual() {
            return Err(t("这是二进制文件，无法以文本方式查看").to_string());
        }
        self.special = special;
        self.show_special &= self.special.is_some();
        self.mark_saved(hash, mtime);
        Ok(())
    }

    /// 把新磁盘版本设为合并基准，再撤销这一步，保留本地编辑和原选区。
    /// 直到下次手动保存或继续编辑前都不主动写入磁盘。
    fn keep_local(&mut self, now: f64) -> Result<(), String> {
        let version = self.buf.ver;
        let encoding = (self.gbk, self.crlf, self.bom);
        self.reload(now)?;
        if self.buf.ver != version && self.ed.undo(&mut self.buf) {
            (self.gbk, self.crlf, self.bom) = encoding;
            self.cursor = self.tab_location();
            self.reparse();
        }
        Ok(())
    }

    fn mark_saved(&mut self, hash: crate::history::Hash, mtime: Option<std::time::SystemTime>) {
        self.ed.mark_clean();
        self.saved.clone_from(&self.buf.text);
        self.saved_hash = hash;
        self.mtime = mtime;
        self.missing = false;
        self.ext_changed = false;
        self.edited_at = None;
        self.git_ver = None;
        self.blame = None;
        self.blame_req = false;
    }

    /// 所有保存入口都在写入前复核一次，避免在监听去抖期间覆盖外部修改。
    fn verify_saved(&mut self) -> Result<(), String> {
        let meta = self.disk_meta()?;
        let bytes = Self::read_bytes(&self.path, &meta)?;
        self.missing = false;
        self.ext_changed = self.saved_hash.is_empty() || Self::content_hash(&bytes) != self.saved_hash;
        if self.ext_changed {
            Err(tf("{} 已在外部更改，已暂停保存", &[&self.rel]))
        } else {
            Ok(())
        }
    }

    fn save(&mut self) -> Result<(), String> {
        if !self.textual() {
            return Ok(());
        }
        let bytes = encoded_bytes(self.buf.text.clone(), self.crlf, self.gbk, self.bom);
        self.verify_saved()?;
        crate::history::save_tracked(&self.path, &bytes)?;
        self.mark_saved(Self::content_hash(&bytes), std::fs::metadata(&self.path).and_then(|m| m.modified()).ok());
        Ok(())
    }

    fn restore_missing(&mut self) -> Result<(), String> {
        use std::io::Write;
        if !self.missing || !self.textual() {
            return Err(t("保存失败").to_string());
        }
        let bytes = encoded_bytes(self.buf.text.clone(), self.crlf, self.gbk, self.bom);
        let dir = self.path.parent().unwrap_or(Path::new("."));
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(crate::history::io_msg)?;
        tmp.write_all(&bytes).and_then(|_| tmp.as_file().sync_all()).map_err(crate::history::io_msg)?;
        // 如果 Git 切换分支或外部程序在用户点击前已重新创建文件，就不能覆盖它。
        tmp.persist_noclobber(&self.path).map_err(|e| crate::history::io_msg(e.error))?;
        crate::history::saved(&self.path, &bytes);
        self.mark_saved(Self::content_hash(&bytes), std::fs::metadata(&self.path).and_then(|m| m.modified()).ok());
        Ok(())
    }
}

fn encoded_bytes(text: String, crlf: bool, gbk: bool, bom: bool) -> Vec<u8> {
    let text = if crlf { text.replace('\n', "\r\n") } else { text };
    let mut bytes = if gbk { encoding_rs::GBK.encode(&text).0.into_owned() } else { text.into_bytes() };
    if bom {
        bytes.splice(0..0, *b"\xef\xbb\xbf");
    }
    bytes
}

#[derive(Clone, Copy, PartialEq)]
enum TreeOp {
    NewFile,
    NewDir,
    Rename,
}

struct TreeEdit {
    op: TreeOp,
    /// 新建：所在目录；重命名：被改名的文件
    at: PathBuf,
    text: String,
    focus: bool,
}

struct PendingBlame {
    path: PathBuf,
    line: usize,
    version: u64,
    rx: Receiver<Result<git::BlameTarget, String>>,
}

enum GitJob {
    Marks(PathBuf, u64, String),
    Blame(PathBuf),
    /// HEAD 可能变了（提交、切分支），丢掉缓存的 HEAD 内容
    Reset,
}

enum GitRes {
    Marks(PathBuf, u64, Vec<(usize, usize, char)>),
    Blame(PathBuf, Vec<Option<Arc<git::BlameLine>>>),
}

fn git_worker(ctx: egui::Context) -> (mpsc::Sender<GitJob>, Receiver<GitRes>) {
    let (jtx, jrx) = mpsc::channel::<GitJob>();
    let (rtx, rrx) = mpsc::channel();
    std::thread::Builder::new()
        .name("git-lines".into())
        .spawn(move || {
            let mut heads: HashMap<PathBuf, Option<String>> = HashMap::new();
            while let Ok(job) = jrx.recv() {
                // 积压的同一文件的标记请求只算最新的
                let mut jobs = vec![job];
                jobs.extend(jrx.try_iter());
                let mut latest: HashMap<PathBuf, usize> = HashMap::new();
                for (i, j) in jobs.iter().enumerate() {
                    if let GitJob::Marks(p, ..) = j {
                        latest.insert(p.clone(), i);
                    }
                }
                for (i, j) in jobs.into_iter().enumerate() {
                    let r = match j {
                        GitJob::Reset => {
                            heads.clear();
                            continue;
                        }
                        GitJob::Marks(p, ver, text) => {
                            if latest.get(&p) != Some(&i) {
                                continue;
                            }
                            let head = heads.entry(p.clone()).or_insert_with(|| git::head_text(&p));
                            let marks = head.as_deref().map(|h| git::line_marks(h, &text)).unwrap_or_default();
                            GitRes::Marks(p, ver, marks)
                        }
                        GitJob::Blame(p) => GitRes::Blame(p.clone(), git::blame(&p).unwrap_or_default()),
                    };
                    if rtx.send(r).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        })
        .ok();
    (jtx, rrx)
}

struct Split {
    other: PathBuf,
    /// 当前（有焦点的）一侧在左边
    active_left: bool,
    /// 上一帧的当前文件，用来发现“激活了另一侧的文件”
    last: PathBuf,
}

#[derive(Clone, Copy, PartialEq)]
enum QuickMode {
    Files,
    Symbols,
    FileSymbols,
    Line,
    Snippets,
    History,
}

struct Quick {
    q: String,
    sel: usize,
    focus: bool,
}

struct Find {
    pat: Pat,
    repl: String,
    /// 显示替换行
    replace: bool,
    hits: Vec<(usize, usize)>,
    cur: usize,
    focus: bool,
    focus_repl: bool,
    /// 正则写错时的提示
    err: Option<String>,
}

struct Hover {
    word: String,
    at: usize,
    since: f64,
    rect: Rect,
}

pub enum CodeEvt {
    Studio(String),
    Inline {
        path: String,
        text: String,
    },
    Trace(String),
    GitBlame(git::BlameTarget),
    GitEvolution(PathBuf, usize, usize, String),
    Toast(String, Color32),
    /// 打开了另一个工程（Git 页、终端跟着换）
    Project(PathBuf),
    /// 打开设置页的代码部分
    OpenSettings,
    /// Ctrl+点击代码里的数字：在位域计算器里打开
    BitCalc(String, Option<i128>),
    /// 在比较页比较两个文件或文件夹；带名字的一边是只读的临时文件（已保存版本、Git HEAD、未保存的内容）
    Compare(PathBuf, Option<String>, PathBuf, Option<String>),
    /// 右键「解析结构体」：结构体定义的源码
    Struct(String),
    /// 三方合并：(上次保存的版本, 我的修改, 写回的文件)
    Merge(PathBuf, PathBuf, PathBuf),
    /// 右键「发到社区求助」：(选中的代码, 语言)
    Ask(String, String),
    /// 右键「用工具打开」：("convert" / "crc", 选中的内容)
    Tool(&'static str, String),
}

// Store positions only. Reopening always reads the current file from disk.
struct ClosedTab {
    path: PathBuf,
    index: usize,
    cursor: (usize, usize),
    scroll: egui::Vec2,
    show_special: bool,
}

pub struct CodeView {
    pub s: CodeSettings,
    root: Option<PathBuf>,
    tree: HashMap<PathBuf, Vec<Node>>,
    expanded: HashSet<PathBuf>,
    tabs: Vec<Doc>,
    closed_tabs: Vec<ClosedTab>,
    active: usize,
    side: Side,
    navigator: bool,
    compact_relations: bool,
    filter: String,

    index: Option<Arc<Index>>,
    index_rx: Option<Receiver<Index>>,
    disk_watch: Option<watch::ProjectWatch>,
    refresh_requested: bool,
    git_pending: bool,
    index_dirty_at: Option<Instant>,
    index_prog: Option<Arc<Progress>>,
    index_t: Option<Instant>,

    git_marks: HashMap<String, char>,
    git_rx: Option<Receiver<HashMap<String, char>>>,
    git_branch: String,

    quick: Option<Quick>,
    finder: Option<finder::Finder>,
    rename: Option<rename::Preview>,
    finder_restore: Option<egui::Id>,
    find: Option<Find>,
    search_q: String,
    search_case: bool,
    search_word: bool,
    search_regex: bool,
    /// 全工程替换：显示替换框、替换内容、“确认替换”的截止时间
    search_replace: bool,
    search_repl: String,
    replace_confirm: Option<f64>,
    search_err: Option<String>,
    search_rx: Option<Receiver<(usize, Vec<Hit>)>>,
    search_cancel: Option<Arc<Progress>>,
    /// 这次搜索要搜的文件数、已搜完的文件数、开始时间、用时（秒）
    search_total: usize,
    search_done: Arc<std::sync::atomic::AtomicUsize>,
    search_t0: Option<std::time::Instant>,
    search_total_rx: Option<Arc<std::sync::atomic::AtomicUsize>>,
    search_secs: f32,
    /// 结果条数上限（「再显示 5000 条」会加大）
    search_limit: usize,
    /// 停止输入后自动搜索的时间点
    search_due: Option<f64>,
    /// 搜索范围（包含 / 排除），按工程记住
    pub(crate) scope: cindex::Scope,
    scope_open: bool,
    /// 结果按文件分组后的行（虚拟滚动用），和每批结果对应的文件序号
    result_rows: Vec<RRow>,
    result_order: Vec<usize>,
    results: Vec<Hit>,
    results_for: String,
    collapsed_results: HashSet<PathBuf>,
    focus_search: bool,

    back: Vec<(PathBuf, usize)>,
    fwd: Vec<(PathBuf, usize)>,
    pick: Option<(String, Vec<(PathBuf, u32, &'static str, String)>, egui::Pos2)>,
    hover: Option<Hover>,
    /// 工具箱里载入的 SVD：悬停 USART1->CR1 时显示寄存器
    pub svd: Option<Arc<crate::toolbox::svd::Device>>,
    outline_filter: String,
    pub events: Vec<CodeEvt>,
    sem: Option<Arc<HashMap<String, Kind>>>,
    /// Source Insight 式的上下文窗口和调用关系窗口
    pub relations: bool,
    ins: insight::Insight,
    // The compact pane can temporarily hide the inspector without changing saved preferences.
    short_context: bool,
    context_shown: bool,
    /// 分屏：另一侧显示的文件（用路径记，标签增删、拖动都不受影响）
    split: Option<Split>,
    /// 资源管理器画在别处（比较页左边）时：点文件只记下来
    pick_mode: bool,
    picked: Vec<PathBuf>,
    /// 正在拖动的标签
    tab_drag: Option<usize>,
    /// 开始拖文件标签：(文件, 按下的位置)，工作台取走
    pub tab_out: Option<(PathBuf, egui::Pos2)>,
    /// 文件树里正在输入的新建 / 重命名
    tree_edit: Option<TreeEdit>,
    /// 右键菜单里“删除”点了一次，等确认
    delete_armed: Option<PathBuf>,
    /// 资源管理器多选、剪贴板、拖动
    ts: fileops::TreeSel,
    /// 后台算 Git 行标记和 blame
    pending_blame: Option<PendingBlame>,
    git_jobs: Option<(mpsc::Sender<GitJob>, Receiver<GitRes>)>,
    /// clangd（可选）；lsp_for 记录它是为哪个工程、哪个设置启动的，变了就重启
    lsp: Option<lsp::Lsp>,
    lsp_for: Option<(PathBuf, lsp::Server, bool, String)>,
    semantic: semantic::State,
    lsp_def: Option<(mpsc::Receiver<serde_json::Value>, PathBuf, u64, String, egui::Pos2, f64)>,
    /// 设置页显示用：按 clangd_path 缓存的查找结果
    clangd_found: Option<(String, Option<PathBuf>)>,
    /// 上次检查磁盘修改时间的时刻
    last_stat: f64,
    snippets: Vec<snippets::Snippet>,
    /// 文件树里“选择以进行比较”选中的第一个文件
    cmp_pick: Option<PathBuf>,
    /// 工程里的 TODO / FIXME；todo_for 记录是基于哪一版索引扫的
    todos: Vec<Hit>,
    todo_rx: Option<Receiver<Vec<Hit>>>,
    todo_for: Option<usize>,
    todo_filter: String,
    /// 启动时发现的崩溃恢复备份：(备份文件, 原文件)
    pub recovery: Vec<(PathBuf, PathBuf)>,
    gen: gen::GenState,
    /// 右键菜单里显示的快捷键
    key_labels: HashMap<Act, String>,
    /// 本地历史、外部修改审阅
    hist: changes::HistUi,
    /// 换了工程，下一帧（拿到 ctx 时）重启本地历史
    hist_restart: bool,
    ex: editx::EditX,
    regs: regs::RegUi,
}

impl CodeView {
    pub fn new(s: CodeSettings) -> Self {
        let mut v = CodeView {
            s,
            root: None,
            tree: HashMap::new(),
            expanded: HashSet::new(),
            tabs: vec![],
            closed_tabs: vec![],
            active: 0,
            side: Side::Files,
            navigator: false,
            compact_relations: false,
            filter: String::new(),
            index: None,
            index_rx: None,
            disk_watch: None,
            refresh_requested: false,
            git_pending: false,
            index_dirty_at: None,
            index_prog: None,
            index_t: None,
            git_marks: HashMap::new(),
            git_rx: None,
            git_branch: String::new(),
            quick: None,
            finder: None,
            rename: None,
            finder_restore: None,
            find: None,
            search_q: String::new(),
            search_case: false,
            search_word: false,
            search_regex: false,
            search_replace: false,
            search_repl: String::new(),
            replace_confirm: None,
            search_err: None,
            search_rx: None,
            search_cancel: None,
            search_total: 0,
            search_done: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            search_t0: None,
            search_total_rx: None,
            search_secs: 0.0,
            search_limit: 5000,
            search_due: None,
            scope: Default::default(),
            scope_open: false,
            result_rows: vec![],
            result_order: vec![],
            results: vec![],
            results_for: String::new(),
            collapsed_results: HashSet::new(),
            focus_search: false,
            back: vec![],
            fwd: vec![],
            pick: None,
            hover: None,
            svd: None,
            outline_filter: String::new(),
            events: vec![],
            sem: None,
            relations: false,
            ins: insight::Insight::default(),
            short_context: false,
            context_shown: false,
            split: None,
            pick_mode: false,
            picked: vec![],
            tab_drag: None,
            tab_out: None,
            pending_blame: None,
            git_jobs: None,
            tree_edit: None,
            delete_armed: None,
            ts: Default::default(),
            lsp: None,
            lsp_for: None,
            semantic: Default::default(),
            lsp_def: None,
            clangd_found: None,
            last_stat: 0.0,
            snippets: snippets::load(),
            cmp_pick: None,
            todos: vec![],
            todo_rx: None,
            todo_for: None,
            todo_filter: String::new(),
            recovery: scan_recovery(),
            gen: Default::default(),
            key_labels: HashMap::new(),
            hist: Default::default(),
            hist_restart: false,
            ex: Default::default(),
            regs: Default::default(),
        };
        v.s.font_size = v.s.font_size.clamp(9.0, 28.0);
        crate::codegen::merge(&mut v.s.macros);
        v.publish_macro_names();
        v
    }

    /// 让命令面板、快捷键设置显示动作的名字
    pub fn publish_macro_names(&self) {
        crate::keymap::set_macro_names(self.s.macros.iter().map(|m| m.name.clone()).collect());
    }

    /// 第一次进入代码页时才真正打开上次的文件夹（不进入就不占资源）
    pub fn activate(&mut self) {
        if self.root.is_none() && !self.s.root.is_empty() {
            let p = PathBuf::from(&self.s.root);
            if p.is_dir() {
                let tabs = self.s.tabs.clone();
                let known = self.s.projects.contains_key(&self.s.root);
                self.open_root(p);
                if !known {
                    for t in tabs {
                        let p = PathBuf::from(t);
                        if p.is_file() {
                            self.open_file(&p, None);
                        }
                    }
                    self.active = 0;
                }
            }
        }
    }

    fn open_completion_words(&self, i: usize) -> Vec<Arc<[String]>> {
        let lang = self.tabs[i].lang;
        self.tabs
            .iter()
            .filter(|d| !d.defined_words.is_empty() && (d.lang == lang || matches!((d.lang, lang), (Lang::Asm, Lang::C) | (Lang::C, Lang::Asm))))
            .map(|d| d.defined_words.clone())
            .collect()
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub(crate) fn save_for_mcu_build(&mut self, workspace: &Path) -> Result<(), String> {
        let pending: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, doc)| doc.textual() && doc.dirty() && doc.path.starts_with(workspace))
            .map(|(index, _)| index)
            .collect();
        // Check every dirty file before writing any of them. Disk polling may
        // not have noticed a conflicting external edit when Build is clicked.
        for &index in &pending {
            let doc = &mut self.tabs[index];
            if doc.verify_saved().is_err() {
                self.active = index;
                return Err(tf("编译已暂停：{} 在磁盘上的内容已更改，请处理冲突后重试", &[&doc.rel]));
            }
        }
        let mut saved = Vec::new();
        let mut result = Ok(());
        for index in pending {
            let doc = &mut self.tabs[index];
            match doc.save() {
                Ok(()) => saved.push(doc.path.clone()),
                Err(error) => {
                    self.active = index;
                    result = Err(tf("编译已暂停：无法保存 {}（{}）", &[&doc.rel, &error]));
                    break;
                }
            }
        }
        for path in &saved {
            self.after_save(path);
        }
        if !saved.is_empty() {
            self.refresh_git();
        }
        result
    }

    fn toast(&mut self, m: impl Into<String>, c: Color32) {
        self.events.push(CodeEvt::Toast(m.into(), c));
    }

    pub fn open_root(&mut self, p: PathBuf) {
        let p = std::fs::canonicalize(&p).map(strip_unc).unwrap_or(p);
        if self.root.as_deref() == Some(p.as_path()) {
            return;
        }
        // 先记下当前工程的状态，换回来时恢复
        self.snapshot();
        for i in (0..self.tabs.len()).rev() {
            if self.tabs[i].dirty() && !self.tabs[i].virt {
                if let Err(e) = self.tabs[i].save() {
                    self.active = i;
                    self.toast(tf("保存失败：{}", &[&e]), ERR());
                    return;
                }
                drop_backup(&mut self.tabs[i]);
            }
        }
        // Only retire the previous workspace once it can actually be left.
        // An empty new workspace has no active language to trigger a restart.
        self.close_finder();
        self.semantic = Default::default();
        self.lsp = None;
        self.lsp_for = None;
        self.lsp_def = None;
        self.rename = None;
        self.split = None;
        self.tree.clear();
        self.expanded.clear();
        self.pending_blame = None;
        self.tabs.clear();
        self.closed_tabs.clear();
        self.results.clear();
        self.result_rows.clear();
        self.results_for.clear();
        self.scope = Default::default();
        self.back.clear();
        self.fwd.clear();
        self.load_dir(&p);
        self.expanded.insert(p.clone());
        let ps = p.to_string_lossy().to_string();
        self.s.recent.retain(|r| r != &ps);
        self.s.recent.insert(0, ps.clone());
        self.s.recent.truncate(10);
        self.s.root = ps;
        self.index = None;
        self.sem = None;
        self.root = Some(p.clone());
        self.disk_watch = None;
        self.refresh_requested = false;
        self.git_pending = false;
        self.git_rx = None;
        self.git_marks.clear();
        self.git_branch.clear();
        self.index_dirty_at = None;
        self.hist_restart = true;
        self.reindex();
        self.refresh_git();
        self.restore_project(&p);
        self.sync_tabs();
        self.events.push(CodeEvt::Project(p));
    }

    fn reindex(&mut self) {
        self.lsp_for = None; // 顺便重新检测 clangd / compile_commands.json
        self.reindex_symbols();
    }

    fn reindex_symbols(&mut self) {
        let Some(root) = self.root.clone() else { return };
        self.index_dirty_at = None;
        if let Some(p) = &self.index_prog {
            p.cancel.store(true, Ordering::Relaxed);
        }
        let prog = cindex::shared_progress();
        let (tx, rx) = mpsc::channel();
        let pr = prog.clone();
        std::thread::Builder::new()
            .name("code-index".into())
            .spawn(move || {
                let idx = cindex::build(&root, &pr);
                let _ = tx.send(idx);
            })
            .ok();
        self.index_rx = Some(rx);
        self.index_prog = Some(prog);
        self.index_t = Some(Instant::now());
    }

    fn refresh_git(&mut self) {
        self.invalidate_git_lines();
        self.queue_git_refresh();
    }

    fn invalidate_git_lines(&mut self) {
        if let Some((tx, _)) = &self.git_jobs {
            let _ = tx.send(GitJob::Reset);
        }
        for d in &mut self.tabs {
            d.git_ver = None;
            if !d.dirty() {
                d.blame_req = false;
            }
        }
    }

    fn queue_git_refresh(&mut self) {
        let Some(root) = self.root.clone() else { return };
        if self.git_rx.is_some() {
            self.git_pending = true;
            return;
        }
        self.git_pending = false;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut m = HashMap::new();
            if let Ok(repo) = git::find_root(&root) {
                if let Ok(st) = git::status(&repo) {
                    m.insert(String::new(), '\0');
                    m.insert("\u{1}branch".into(), '\0');
                    for f in st.files {
                        let full = repo.join(&f.path);
                        let Ok(rel) = full.strip_prefix(&root) else { continue };
                        let rel = rel.to_string_lossy().replace('\\', "/");
                        let c = if f.x == '?' {
                            'U'
                        } else if f.y == 'D' || f.x == 'D' {
                            'D'
                        } else if f.x == 'A' {
                            'A'
                        } else {
                            'M'
                        };
                        // 上级目录也标一下
                        let mut parent = rel.as_str();
                        while let Some(i) = parent.rfind('/') {
                            parent = &parent[..i];
                            m.entry(parent.to_string()).or_insert('•');
                        }
                        m.insert(rel, c);
                    }
                    m.insert(format!("\u{2}{}", branch_label(&st.branch)), '\0');
                }
            }
            let _ = tx.send(m);
        });
        self.git_rx = Some(rx);
    }

    fn load_dir(&mut self, dir: &Path) {
        let mut v: Vec<Node> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        let dir = e.file_type().ok()?.is_dir();
                        (!(dir && (name == ".git" || name == ".svn"))).then_some(Node { path: e.path(), name, dir })
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        self.tree.insert(dir.to_path_buf(), v);
    }

    /// 选一个文件夹作为工程（代码页、Git 页、终端共用）
    pub fn pick_project(&mut self) {
        self.pick_folder();
    }

    fn pick_folder(&mut self) {
        if let Some(p) = crate::diagnostics::file_dialog().set_title(t("打开文件夹")).pick_folder() {
            self.open_root(p);
        }
    }

    // A file opened from Explorer should use its firmware project for symbol lookup too.
    fn enclosing_project(file: &Path) -> Option<&Path> {
        let dirs: Vec<_> = file.parent()?.ancestors().take(8).take_while(|p| p.parent().is_some()).collect();
        let markers = [
            "Cargo.toml",
            "compile_commands.json",
            "build/compile_commands.json",
            "platformio.ini",
            "CMakePresets.json",
            "sdkconfig",
            ".project",
            ".git",
        ];
        dirs.iter()
            .copied()
            .find(|dir| markers.iter().any(|m| dir.join(m).exists()))
            .or_else(|| dirs.into_iter().find(|dir| ["Makefile", "CMakeLists.txt"].iter().any(|m| dir.join(m).is_file())))
    }

    fn pick_file(&mut self) {
        if let Some(p) = crate::diagnostics::file_dialog().set_title(t("打开文件")).pick_file() {
            if self.root.is_none() {
                if let Some(d) = Self::enclosing_project(&p).or_else(|| p.parent()) {
                    self.open_root(d.to_path_buf());
                }
            }
            self.open_file(&p, None);
        }
    }

    pub fn open_file(&mut self, p: &Path, goto: Option<(usize, Option<(usize, usize)>)>) {
        if self.pick_mode {
            self.picked.push(p.to_path_buf());
            return;
        }
        if self.root.is_none() && self.tabs.is_empty() && p.is_file() {
            if let Some(root) = Self::enclosing_project(p) {
                self.open_root(root.to_path_buf());
            }
        }
        // 记录跳转前的位置，给"后退"用
        if let Some(d) = self.tabs.get(self.active) {
            let cur = (d.path.clone(), d.cursor.0);
            if self.back.last() != Some(&cur) {
                self.back.push(cur);
                if self.back.len() > 100 {
                    self.back.remove(0);
                }
            }
            self.fwd.clear();
        }
        self.open_file_nohist(p, goto);
    }

    fn open_file_nohist(&mut self, p: &Path, goto: Option<(usize, Option<(usize, usize)>)>) {
        if let Some(i) = self.tabs.iter().position(|d| d.path == p) {
            self.active = i;
        } else {
            let root = self.root.clone().unwrap_or_default();
            match Doc::load(p, &root) {
                Ok(d) => {
                    self.tabs.insert((self.active + 1).min(self.tabs.len()), d);
                    self.active = (self.active + 1).min(self.tabs.len() - 1);
                    if self.tabs.len() == 1 {
                        self.active = 0;
                    }
                }
                Err(e) => {
                    self.toast(e, ERR());
                    return;
                }
            }
        }
        self.navigator = false;
        self.focus_search = false;
        self.compact_relations = false;
        self.closed_tabs.retain(|tab| tab.path != p);
        if let Some(g) = goto {
            self.tabs[self.active].goto = Some(g);
        }
        self.sync_tabs();
        self.hover = None;
        self.pick = None;
    }

    /// 当前位置（全局「后退 / 前进」和 Ctrl+Tab 切换器用）：(文件, 光标行)
    pub fn here(&self) -> Option<(PathBuf, usize)> {
        let d = self.tabs.get(self.active).filter(|d| !d.virt)?;
        Some((d.path.clone(), d.cursor.0))
    }

    /// 编辑器自己的后退 / 前进栈长度
    pub fn nav_lens(&self) -> (usize, usize) {
        (self.back.len(), self.fwd.len())
    }

    /// 编辑器内后退 / 前进一步（全局导航判断由 App 做）
    pub fn nav_step(&mut self, back: bool) {
        self.nav(back);
    }

    /// 打开文件并跳到某行，不记进编辑器的后退栈
    pub fn goto_loc(&mut self, p: &Path, line: usize) {
        self.open_file_nohist(p, None);
        self.goto_line(line);
    }

    /// 已打开的文件（不含虚拟标签）
    pub fn open_files(&self) -> Vec<PathBuf> {
        self.tabs.iter().filter(|d| !d.virt).map(|d| d.path.clone()).collect()
    }

    fn goto_line(&mut self, line: usize) {
        if let Some(d) = self.tabs.get_mut(self.active) {
            let l = line.min(d.buf.lines().saturating_sub(1));
            let s = d.buf.start(l);
            d.goto = Some((l, Some((s, s))));
        }
    }

    fn reopen_tab(&mut self) {
        while let Some(tab) = self.closed_tabs.pop() {
            if self.tabs.iter().any(|doc| doc.path == tab.path) || !tab.path.is_file() {
                continue;
            }
            let root = self.root.as_deref().unwrap_or_else(|| Path::new(""));
            let mut doc = match Doc::load(&tab.path, root) {
                Ok(doc) => doc,
                Err(err) => {
                    self.toast(err, ERR());
                    return;
                }
            };
            // A different version on disk can be shorter or contain different UTF-8 characters.
            let line = tab.cursor.0.min(doc.buf.lines().saturating_sub(1));
            let text = doc.buf.line(line);
            let col = text.char_indices().nth(tab.cursor.1).map_or(text.len(), |(i, _)| i);
            let head = doc.buf.start(line) + col;
            doc.ed.scroll = tab.scroll;
            doc.ed.select(head, head);
            doc.ed.focus_req = true;
            doc.cursor = (line, text[..col].chars().count());
            doc.show_special = tab.show_special && doc.special.is_some();
            self.active = tab.index.min(self.tabs.len());
            self.tabs.insert(self.active, doc);
            self.hover = None;
            self.pick = None;
            self.sync_tabs();
            self.sync_split();
            self.update_find();
            return;
        }
        self.toast(t("没有可重新打开的文件"), TEXT2());
    }

    fn close_tab(&mut self, i: usize) {
        if i < self.tabs.len() {
            let doc = &self.tabs[i];
            if self.pending_blame.as_ref().is_some_and(|b| b.path == doc.path) {
                self.pending_blame = None;
            }
            if !doc.virt {
                self.closed_tabs.retain(|tab| tab.path != doc.path);
                self.closed_tabs.push(ClosedTab {
                    path: doc.path.clone(),
                    index: i,
                    cursor: doc.tab_location(),
                    scroll: doc.ed.scroll,
                    show_special: doc.show_special,
                });
                if self.closed_tabs.len() > 32 {
                    self.closed_tabs.remove(0);
                }
            }
            drop_backup(&mut self.tabs[i]);
            if self.tabs[i].dirty() {
                let name = self.tabs[i].rel.clone();
                self.toast(tf("{} 有未保存的修改，已丢弃", &[&name]), WARN());
            }
            self.semantic.invalidate(&self.tabs[i].path);
            self.lsp_def = None;
            if let Some(l) = self.lsp.as_mut() {
                l.close(&self.tabs[i].path);
            }
            self.tabs.remove(i);
            self.hover = None;
            self.tab_drag = None;
            self.tab_out = None;
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len().saturating_sub(1);
            } else if i < self.active {
                self.active -= 1;
            }
            if self.tabs.is_empty() {
                self.find = None;
            } else {
                self.update_find();
            }
            self.sync_split();
            self.sync_tabs();
        }
    }

    fn sync_tabs(&mut self) {
        self.s.tabs = self.tabs.iter().filter(|d| !d.virt).map(|d| d.path.to_string_lossy().to_string()).collect();
    }

    fn nav(&mut self, back: bool) {
        self.gen.quiet = 3;
        let (from, to) = if back { (&mut self.back, &mut self.fwd) } else { (&mut self.fwd, &mut self.back) };
        let Some((p, l)) = from.pop() else { return };
        if let Some(d) = self.tabs.get(self.active) {
            to.push((d.path.clone(), d.cursor.0));
        }
        self.open_file_nohist(&p, None);
        self.goto_line(l);
    }

    // ------------------------------------------------------------ 跳转定义

    fn symbol_sites(&self, word: &str) -> Vec<(&Path, &Sym)> {
        let mut sites = Vec::new();
        for d in self.tabs.iter().filter(|d| !d.virt) {
            sites.extend(d.syms.iter().filter(|s| s.name == word).map(|s| (d.path.as_path(), s)));
        }
        if let Some(idx) = &self.index {
            for s in idx.lookup(word) {
                let path = idx.path_of(s);
                if !self.tabs.iter().any(|d| !d.virt && d.path == path) && idx.current_site(s) {
                    sites.push((path, s));
                }
            }
        }
        sites.sort_by_key(|(p, s)| (s.kind == Kind::Proto, self.tabs.get(self.active).is_none_or(|d| d.path != *p)));
        sites
    }

    fn definitions(&self, word: &str) -> Vec<(PathBuf, u32, &'static str, String)> {
        self.symbol_sites(word).into_iter().map(|(p, s)| (p.to_owned(), s.line, s.kind.label(), s.sig.clone())).collect()
    }

    /// 跳转定义：clangd 就绪时先问它（知道光标所在的字节位置才能问），否则用内置索引
    fn goto_definition(&mut self, word: &str, at: egui::Pos2, byte: Option<usize>, now: f64) {
        if let Some((d, local)) = self.tabs.get_mut(self.active).and_then(|d| {
            let (start, _, _) = d.word_at(byte?)?;
            let local = d.locals.find(d, word, start)?;
            Some((d, local))
        }) {
            self.lsp_def = None;
            d.goto = Some((local.line as usize, Some((local.span.start, local.span.end))));
            return;
        }

        if let (Some(lsp), Some(b), Some(d)) = (self.lsp.as_mut(), byte, self.tabs.get(self.active)) {
            if lsp.ready() && self.root.as_ref().is_some_and(|root| d.path.starts_with(root)) && semantic::server_for(d) == Some(lsp.server) {
                let b = d.word_at(b).filter(|(_, _, w)| *w == word).map_or(b, |(s, _, _)| s);
                let l = d.buf.line_of(b);
                let col = lsp::utf16_col(d.buf.line(l), b - d.buf.start(l));
                lsp.sync(&d.path, d.buf.ver, &d.buf.text);
                self.lsp_def = Some((lsp.definition(&d.path, l, col), d.path.clone(), d.buf.ver, word.to_string(), at, now));
                return;
            }
        }
        self.goto_definition_index(word, at);
    }

    /// 设置页里 clangd 一项的状态说明
    pub fn clangd_status(&mut self) -> (String, bool) {
        if let Some(l) = self.lsp.as_ref().filter(|l| l.server == lsp::Server::Clang) {
            return if l.ready() {
                (tf("正在使用 {}", &[&l.exe.display()]), true)
            } else if l.dead() {
                (t("clangd 意外退出，已改用内置索引").into(), false)
            } else {
                (t("clangd 启动中…").into(), true)
            };
        }
        if !self.s.clangd {
            return (t("已关闭，使用内置索引").into(), false);
        }
        if self.clangd_found.as_ref().map_or(true, |c| c.0 != self.s.clangd_path) {
            self.clangd_found = Some((self.s.clangd_path.clone(), lsp::find_clangd(&self.s.clangd_path)));
        }
        match self.clangd_found.as_ref().and_then(|c| c.1.as_ref()) {
            None => (t("没找到 clangd，使用内置索引").into(), false),
            Some(p) if self.root.is_none() => (tf("找到 {}，打开工程后启用", &[&p.display()]), false),
            Some(p) => (tf("找到 {}，但工程里没有 compile_commands.json，使用内置索引", &[&p.display()]), false),
        }
    }

    fn poll_lsp(&mut self, ctx: &egui::Context) {
        self.semantic_poll(ctx);
        let Some((rx, path, version, word, at, since)) = &self.lsp_def else { return };
        if self.tabs.get(self.active).is_none_or(|d| d.path != *path || d.buf.ver != *version) {
            self.lsp_def = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let res = match rx.try_recv() {
            Ok(v) => Some(lsp::locations(&v)),
            Err(mpsc::TryRecvError::Empty) if now - since < 4.0 => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                return;
            }
            _ => None,
        };
        let (word, at) = (word.clone(), *at);
        self.lsp_def = None;
        let mut locs = res.unwrap_or_default();
        locs.retain(|(p, line, _)| {
            if let Some(d) = self.tabs.iter().find(|d| d.path == *p) {
                return *line < d.buf.lines() && find_word(d.buf.line(*line), &word).is_some();
            }
            cindex::read_text(p).and_then(|text| text.lines().nth(*line).map(|l| find_word(l, &word).is_some())).unwrap_or(false)
        });
        // clangd 的后台索引还没建好时，别的 .c 里的定义它不知道，只会给头文件里的声明；
        // 这时内置索引如果知道真正的定义，就用内置索引
        let is_header = |p: &Path| matches!(p.extension().and_then(|e| e.to_str()), Some("h" | "hh" | "hpp" | "hxx"));
        let only_decl = !locs.is_empty() && locs.iter().all(|l| is_header(&l.0)) && self.definitions(&word).iter().any(|d| !is_header(&d.0));
        match if only_decl { &[][..] } else { locs.as_slice() } {
            [] => self.goto_definition_index(&word, at),
            [(p, l, c)] => {
                let (p, l, c) = (p.clone(), *l, *c);
                self.open_file(&p, None);
                if let Some(d) = self.tabs.get_mut(self.active).filter(|d| d.path == p) {
                    let l = l.min(d.buf.lines().saturating_sub(1));
                    let b = d.buf.start(l) + lsp::byte_col(d.buf.line(l), c);
                    let e = d.buf.word_at(b).map_or(b, |w| w.1);
                    d.goto = Some((l, Some((b, e))));
                }
            }
            many => {
                let defs = many
                    .iter()
                    .map(|(p, l, _)| {
                        let sig = std::fs::read_to_string(p).ok().and_then(|t| t.lines().nth(*l).map(|s| s.trim().to_string())).unwrap_or_default();
                        (p.clone(), *l as u32, "clangd", sig)
                    })
                    .collect();
                self.pick = Some((word, defs, at));
            }
        }
    }

    fn goto_definition_index(&mut self, word: &str, at: egui::Pos2) {
        let mut defs = self.definitions(word);
        if defs.iter().any(|d| d.2 == Kind::Func.label()) {
            defs.retain(|d| d.2 != Kind::Proto.label());
        }
        match defs.len() {
            0 if self.index_rx.is_some() || self.index_dirty_at.is_some() => {
                self.toast(t("工程索引正在构建，请稍后再跳转"), WARN());
            }
            0 => {
                // 没找到定义：直接做一次全局搜索
                self.toast(tf("没找到 {} 的定义，已在全工作区搜索", &[&word]), WARN());
                self.find_references(word);
            }
            1 => {
                let (p, l, _, _) = defs[0].clone();
                self.open_at_word(&p, l as usize, word);
            }
            _ => self.pick = Some((word.to_string(), defs, at)),
        }
    }

    fn open_at_word(&mut self, p: &Path, line: usize, word: &str) {
        self.open_file(p, None);
        if let Some(d) = self.tabs.get_mut(self.active).filter(|d| d.path == p) {
            let l = line.min(d.buf.lines().saturating_sub(1));
            let lt = d.line_text(l);
            let col = find_word(lt, word).unwrap_or(0);
            let s = d.buf.start(l) + col;
            d.goto = Some((l, Some((s, s + if col > 0 || lt.starts_with(word) { word.len() } else { 0 }))));
        }
    }

    fn find_references(&mut self, word: &str) {
        self.navigator = true;
        self.side = Side::Search;
        self.search_q = word.to_string();
        self.search_word = true;
        self.search_case = true;
        self.search_regex = false;
        self.run_search();
    }

    fn run_search(&mut self) {
        self.search_limit = 5000;
        self.start_search();
    }

    fn start_search(&mut self) {
        self.search_due = None;
        let (Some(root), Some(idx)) = (self.root.clone(), self.index.clone()) else {
            self.toast(t("正在建立索引，稍等片刻再搜索"), WARN());
            return;
        };
        if let Some(c) = &self.search_cancel {
            c.cancel.store(true, Ordering::Relaxed);
        }
        self.search_rx = None;
        self.replace_confirm = None;
        self.search_err = None;
        self.results.clear();
        self.result_order.clear();
        self.result_rows.clear();
        if self.search_q.is_empty() {
            self.results_for.clear();
            return;
        }
        let pat = self.search_pat();
        let re = match pat.compile() {
            Ok(re) => re,
            Err(e) => {
                self.search_err = Some(e);
                return;
            }
        };
        let rel_of = |p: &Path| p.strip_prefix(&root).ok().map(|r| r.to_path_buf());
        let open: Vec<PathBuf> = self.tabs.iter().filter(|d| !d.virt).filter_map(|d| rel_of(&d.path)).collect();
        // 已打开但没保存的文件：搜编辑器里的内容
        let overrides: HashMap<PathBuf, Arc<str>> = self
            .tabs
            .iter()
            .filter(|d| !d.virt && d.dirty())
            .filter_map(|d| Some((rel_of(&d.path)?, Arc::<str>::from(d.buf.text.as_str()))))
            .collect();
        let scope = self.scope.clone();
        let cancel = cindex::shared_progress();
        let c2 = cancel.clone();
        let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let d2 = done.clone();
        let limit = self.search_limit;
        // 文件列表的过滤也在后台做（.gitignore 要读盘）
        let (tx, rx) = mpsc::channel();
        let total = Arc::new(std::sync::atomic::AtomicUsize::new(usize::MAX));
        let t2 = total.clone();
        std::thread::spawn(move || {
            let files = scope.filter(&root, &idx.files, &open);
            t2.store(files.len(), Ordering::Relaxed);
            let job = cindex::SearchJob {
                root,
                files,
                re,
                lit: cindex::Lit::of(&pat),
                overrides,
                limit,
            };
            job.run(&c2.cancel, &d2, &tx);
        });
        self.search_total_rx = Some(total);
        self.search_total = 0;
        self.search_done = done;
        self.search_t0 = Some(std::time::Instant::now());
        self.search_rx = Some(rx);
        self.search_cancel = Some(cancel);
        self.results_for = self.search_q.clone();
        self.collapsed_results.clear();
    }

    /// 结果按文件分组排成行（文件头 + 每条结果），折叠的文件只留文件头
    fn rebuild_rows(&mut self) {
        self.result_rows.clear();
        let mut i = 0;
        while i < self.results.len() {
            let p = &self.results[i].path;
            let mut j = i + 1;
            while j < self.results.len() && &self.results[j].path == p {
                j += 1;
            }
            self.result_rows.push(RRow::File(i, j - i));
            if !self.collapsed_results.contains(p) {
                self.result_rows.extend((i..j).map(RRow::Hit));
            }
            i = j;
        }
    }

    /// 后台搜索的结果分批收进来；搜完后按文件顺序排好
    fn poll_search(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.search_rx else { return };
        if let Some(t) = &self.search_total_rx {
            let n = t.load(Ordering::Relaxed);
            if n != usize::MAX {
                self.search_total = n;
            }
        }
        let mut got = false;
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok((i, hits)) => {
                    self.result_order.extend(std::iter::repeat_n(i, hits.len()));
                    self.results.extend(hits);
                    got = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            // 多线程搜出来顺序是乱的，最后按文件列表顺序排一次
            let mut v: Vec<(usize, Hit)> = std::mem::take(&mut self.result_order).into_iter().zip(std::mem::take(&mut self.results)).collect();
            v.sort_by_key(|(i, h)| (*i, h.line));
            v.truncate(self.search_limit);
            self.results = v.into_iter().map(|(_, h)| h).collect();
            self.search_rx = None;
            self.search_total_rx = None;
            self.search_secs = self.search_t0.map_or(0.0, |t| t.elapsed().as_secs_f32());
            got = true;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        if got {
            self.rebuild_rows();
        }
    }

    fn search_pat(&self) -> Pat {
        Pat {
            q: self.search_q.clone(),
            case: self.search_case,
            word: self.search_word,
            regex: self.search_regex,
        }
    }

    /// 把全工程的匹配全部替换：已打开的文件在编辑器里改（可撤销、需保存），其他文件直接写回磁盘
    fn replace_in_files(&mut self, now: f64) {
        let Some(root) = self.root.clone() else { return };
        let pat = self.search_pat();
        let Ok(re) = pat.compile() else { return };
        let repl = self.search_repl.clone();
        let mut files: Vec<PathBuf> = vec![];
        for h in &self.results {
            if files.last() != Some(&h.path) && !files.contains(&h.path) {
                files.push(h.path.clone());
            }
        }
        if let Some(h) = &self.hist.h {
            h.checkpoint(&tf("全工程替换“{}”之前", &[&pat.q]), false);
        }
        let (mut n_files, mut n_hits, mut failed) = (0, 0, vec![]);
        for rel in files {
            let p = root.join(&rel);
            if let Some(d) = self.tabs.iter_mut().find(|d| d.path == p) {
                let hits = Pat::find_all(&re, &d.buf.text, 100_000);
                if hits.is_empty() {
                    continue;
                }
                let items: Vec<(std::ops::Range<usize>, String)> = hits.iter().map(|&(a, b)| (a..b, pat.replacement(&re, &d.buf.text, (a, b), &repl))).collect();
                n_hits += items.len();
                n_files += 1;
                d.ed.replace_ranges(&mut d.buf, items, now);
                d.syms_stale = Some(now);
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else {
                failed.push(rel);
                continue;
            };
            let bom = bytes.starts_with(b"\xef\xbb\xbf");
            let Some((text, gbk)) = cindex::decode(&bytes) else { continue };
            let hits = Pat::find_all(&re, &text, 100_000);
            if hits.is_empty() {
                continue;
            }
            let mut out = String::with_capacity(text.len());
            let mut last = 0;
            for &(a, b) in &hits {
                out.push_str(&text[last..a]);
                out.push_str(&pat.replacement(&re, &text, (a, b), &repl));
                last = b;
            }
            out.push_str(&text[last..]);
            let mut data = if gbk { encoding_rs::GBK.encode(&out).0.into_owned() } else { out.into_bytes() };
            if bom {
                data.splice(0..0, *b"\xef\xbb\xbf");
            }
            match crate::history::save_tracked(&p, &data) {
                Ok(()) => {
                    n_hits += hits.len();
                    n_files += 1;
                }
                Err(_) => failed.push(rel),
            }
        }
        if failed.is_empty() {
            self.toast(tf("已替换 {} 处，{} 个文件", &[&n_hits, &n_files]), OK());
        } else {
            self.toast(tf("已替换 {} 处；{} 个文件写入失败", &[&n_hits, &failed.len()]), WARN());
        }
        self.run_search();
        self.refresh_git();
    }

    /// 编辑停下来 0.6 秒后重新算 Git 行标记；打开 / 保存后取 blame；顺便做自动保存
    fn poll_git_lines(&mut self, ctx: &egui::Context) {
        self.poll_blame();
        if self.root.is_none() || self.tabs.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let (tx, _) = self.git_jobs.get_or_insert_with(|| git_worker(ctx.clone()));
        let tx = tx.clone();
        let blame_on = self.s.inline_blame;
        let mut saved = vec![];
        for d in self.tabs.iter_mut().filter(|d| d.textual()) {
            let idle = d.edited_at.map_or(true, |t| now - t > 0.6);
            if d.git_ver != Some(d.buf.ver) && idle {
                d.git_ver = Some(d.buf.ver);
                let _ = tx.send(GitJob::Marks(d.path.clone(), d.buf.ver, d.buf.text.clone()));
            } else if !idle {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
            if blame_on && !d.blame_req {
                d.blame_req = true;
                let _ = tx.send(GitJob::Blame(d.path.clone()));
            }
            if self.s.autosave && d.dirty() && !d.ext_changed && d.edited_at.is_some_and(|t| now - t > 1.0) {
                match d.save() {
                    Ok(()) => saved.push(d.rel.clone()),
                    Err(e) => {
                        d.edited_at = None;
                        self.events.push(CodeEvt::Toast(e, ERR()));
                    }
                }
            } else if self.s.autosave && d.dirty() && !d.ext_changed && d.edited_at.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
        if !saved.is_empty() {
            self.refresh_git();
        }
        let Some((_, rx)) = &self.git_jobs else { return };
        for r in rx.try_iter() {
            match r {
                GitRes::Marks(p, ver, m) => {
                    if let Some(d) = self.tabs.iter_mut().find(|d| d.path == p && d.buf.ver == ver) {
                        d.git_lines = m;
                    }
                }
                GitRes::Blame(p, b) => {
                    if let Some(d) = self.tabs.iter_mut().find(|d| d.path == p) {
                        d.blame = Some(b);
                    }
                }
            }
        }
    }

    /// 没保存的文件停手 2 秒后备份一份（崩溃 / 断电后能找回）；每隔 1.5 秒看一眼打开的文件有没有被外部改过
    fn poll_disk(&mut self, ctx: &egui::Context, force: bool, touched: &HashSet<PathBuf>) {
        let now = ctx.input(|i| i.time);
        for d in &mut self.tabs {
            if d.dirty() {
                if d.backup_ver != Some(d.buf.ver) {
                    if d.edited_at.is_none_or(|t| now - t > 2.0) {
                        d.backup_ver = Some(d.buf.ver);
                        write_backup(&d.path, &d.buf.text);
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_millis(600));
                    }
                }
            } else {
                drop_backup(d);
            }
        }
        if !self.tabs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(1500));
        }
        let periodic = now - self.last_stat >= 1.5;
        if !force && !periodic && touched.is_empty() {
            return;
        }
        if periodic || force {
            self.last_stat = now;
        }
        let mut reloaded = false;
        for d in self.tabs.iter_mut().filter(|d| !d.virt) {
            let verify = force || touched.contains(&d.path);
            if !verify && !periodic {
                continue;
            }
            let missing = d.missing;
            let changed = d.check_disk(now, verify);
            if matches!(changed, Ok(true)) || missing != d.missing {
                reloaded = true;
                self.semantic.invalidate(&d.path);
                self.lsp_def = None;
                if let Some(lsp) = &mut self.lsp {
                    lsp.close(&d.path);
                }
            }
            if let Err(e) = changed {
                if !d.ext_changed {
                    self.events.push(CodeEvt::Toast(tf("无法读取文件：{}", &[&e]), WARN()));
                    d.ext_changed = true;
                }
            }
        }
        if reloaded {
            self.update_find();
            self.insight_reset();
            if self.index_dirty_at.is_none() {
                self.index_dirty_at = Some(Instant::now());
            }
            // Forced refreshes already schedule Git in the workspace or toolbar.
            if !force && touched.is_empty() {
                self.queue_git_refresh();
            }
        }
    }

    /// 把备份恢复进编辑器（文件会处于“未保存”状态，用户自己决定存不存）
    pub fn restore_recovery(&mut self) {
        let items = std::mem::take(&mut self.recovery);
        let mut n = 0;
        for (bak, path) in items {
            let Some(text) = read_backup(&bak) else { continue };
            let _ = std::fs::remove_file(&bak);
            if !path.exists() {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&path, "");
            }
            self.open_file(&path, None);
            if let Some(d) = self.tabs.iter_mut().find(|d| d.path == path) {
                if d.buf.text != text {
                    let len = d.buf.text.len();
                    d.ed.replace_ranges(&mut d.buf, vec![(0..len, text)], 0.0);
                    d.ed.select(0, 0);
                    d.reparse();
                }
                n += 1;
            }
        }
        if n > 0 {
            self.toast(tf("已恢复 {} 个文件，记得保存", &[&n]), OK());
        }
    }

    pub fn discard_recovery(&mut self) {
        for (bak, _) in std::mem::take(&mut self.recovery) {
            let _ = std::fs::remove_file(bak);
        }
    }

    /// 编辑区上方的提示条：崩溃恢复、外部修改
    fn notice_bars(&mut self, ui: &mut Ui) {
        if !self.recovery.is_empty() {
            let msg = tf("上次有 {} 个文件的修改没保存就退出了", &[&self.recovery.len()]);
            match notice_bar(ui, &msg, &[t("恢复"), t("丢弃")]) {
                Some(0) => self.restore_recovery(),
                Some(1) => self.discard_recovery(),
                _ => {}
            }
        }
        self.hist_notice(ui);
        self.editx_notice(ui);
        let Some(d) = self.tabs.get_mut(self.active) else { return };
        if !d.ext_changed {
            return;
        }
        let now = ui.input(|i| i.time);
        let result = if d.missing {
            let msg = tf("{} 已被移走或删除，编辑器仍保留内容", &[&d.rel]);
            let buttons = [t("重试"), t("在原路径恢复")];
            match notice_bar(ui, &msg, &buttons[..if d.textual() { 2 } else { 1 }]) {
                Some(0) => d.check_disk(now, true).map(|_| ()),
                Some(1) => d.restore_missing(),
                _ => return,
            }
        } else if d.dirty() {
            let msg = tf("{} 已在外部修改，你这里也有没保存的修改", &[&d.rel]);
            match notice_bar(ui, &msg, &[t("比较"), t("合并…"), t("重新加载"), t("保留我的修改")]) {
                Some(0) => {
                    self.compare_saved(self.active);
                    return;
                }
                Some(1) => {
                    self.merge_external(now);
                    self.update_find();
                    return;
                }
                Some(2) => d.reload(now),
                Some(3) => d.keep_local(now),
                _ => return,
            }
        } else {
            let msg = tf("{} 已在外部修改", &[&d.rel]);
            if notice_bar(ui, &msg, &[t("重新加载")]).is_none() {
                return;
            }
            d.reload(now)
        };
        match result {
            Ok(()) => {
                self.semantic.invalidate(&d.path);
                self.lsp_def = None;
                if let Some(lsp) = &mut self.lsp {
                    lsp.close(&d.path);
                }
                self.update_find();
                self.insight_reset();
                self.queue_git_refresh();
            }
            Err(e) => self.toast(e, ERR()),
        }
    }

    /// 比较两个文件或文件夹：交给比较页
    fn compare(&mut self, a: &Path, b: &Path) {
        self.events.push(CodeEvt::Compare(a.to_path_buf(), None, b.to_path_buf(), None));
    }

    /// 编辑器里的内容和磁盘上已保存的版本比较
    fn compare_saved(&mut self, i: usize) {
        let Some(d) = self.tabs.get(i) else { return };
        let name = d.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let buf = crate::compareview::temp_file(&name, d.buf.text.as_bytes());
        self.events.push(CodeEvt::Compare(
            d.path.clone(),
            Some(format!("{name} ({})", t("已保存"))),
            buf,
            Some(format!("{name} ({})", t("编辑中"))),
        ));
    }

    /// 和 Git 里最后一次提交的版本比较
    fn compare_head(&mut self, i: usize) {
        let Some(d) = self.tabs.get(i) else { return };
        let name = d.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let dir = d.path.parent().unwrap_or(Path::new("."));
        match crate::compareview::git_blob(dir, &format!("HEAD:./{name}")) {
            Some(bytes) => {
                let head = crate::compareview::temp_file(&name, &bytes);
                self.events.push(CodeEvt::Compare(head, Some(format!("{name} (HEAD)")), d.path.clone(), None));
            }
            None => self.toast(t("这个文件不在 Git 仓库里，或者还没提交过"), WARN()),
        }
    }

    /// 拖进来的文件：正在看图片时拿来对比，返回 true 表示已处理
    pub fn drop_on_viewer(&mut self, p: &Path) -> bool {
        let Some(d) = self.tabs.get_mut(self.active).filter(|d| d.show_special) else { return false };
        match d.special.as_mut().and_then(|s| s.drop_image(p)) {
            Some(Ok(())) => true,
            Some(Err(e)) => {
                self.toast(e, ERR());
                true
            }
            None => false,
        }
    }

    fn handle_bin_evt(&mut self, e: Option<BinEvt>, at: egui::Pos2, now: f64) {
        match e {
            Some(BinEvt::Symbol(name)) => {
                if self.index.as_ref().is_some_and(|i| !i.lookup(&name).is_empty()) {
                    self.goto_definition_index(&name, at);
                } else {
                    self.toast(tf("工程里没有找到 {} 的定义", &[&name]), WARN());
                }
                let _ = now;
            }
            Some(BinEvt::Toast(m, c)) => self.toast(m, c),
            Some(BinEvt::Line(l)) => {
                if let Some(d) = self.tabs.get_mut(self.active) {
                    d.show_special = false;
                }
                self.goto_line(l);
            }
            Some(BinEvt::Open(p)) => self.open_file(&p, None),
            Some(BinEvt::AsPixels) | None => {}
        }
    }

    /// Vim 的 : 命令、/ 搜索、n / N
    fn vim_command(&mut self, c: &str, now: f64) {
        match c {
            "/" | "?" => {
                let old = self.find.take();
                self.find = Some(Find {
                    // 和 Vim 一样从空白开始输入，大小写 / 正则等选项保留
                    pat: crate::pattern::Pat {
                        q: String::new(),
                        ..old.as_ref().map(|f| f.pat.clone()).unwrap_or_default()
                    },
                    repl: old.as_ref().map(|f| f.repl.clone()).unwrap_or_default(),
                    replace: false,
                    hits: vec![],
                    cur: 0,
                    focus: true,
                    focus_repl: false,
                    err: None,
                });
                self.update_find();
            }
            "n" | "N" => {
                // 从光标位置找下一个 / 上一个匹配，到头了绕回去；光标停在匹配开头
                let (Some(f), Some(d)) = (self.find.as_mut(), self.tabs.get_mut(self.active)) else { return };
                if f.hits.is_empty() {
                    return;
                }
                let at = d.ed.primary_sel().min();
                let i = if c == "N" {
                    f.hits.iter().rposition(|&(h, _)| h < at).unwrap_or(f.hits.len() - 1)
                } else {
                    f.hits.iter().position(|&(h, _)| h > at).unwrap_or(0)
                };
                f.cur = i;
                let h = f.hits[i].0;
                d.ed.select(h, h);
                d.ed.focus_req = true;
            }
            _ => {
                let cmd = c.trim_start_matches(':').trim();
                if let Ok(n) = cmd.parse::<usize>() {
                    self.goto_line(n.saturating_sub(1));
                    return;
                }
                match cmd {
                    "w" | "wa" | "wq" | "x" | "wqa" | "xa" => {
                        let all = cmd.ends_with('a');
                        let mut saved = vec![];
                        let mut failed = None;
                        for (i, d) in self.tabs.iter_mut().enumerate() {
                            if (all || i == self.active) && d.dirty() {
                                match d.save() {
                                    Ok(()) => saved.push(d.path.clone()),
                                    Err(e) => {
                                        failed = Some((i, e));
                                        break;
                                    }
                                }
                            }
                        }
                        for p in &saved {
                            self.after_save(p);
                        }
                        if !saved.is_empty() {
                            self.toast(t("已保存"), OK());
                            self.refresh_git();
                        }
                        if let Some((i, error)) = failed {
                            self.active = i;
                            self.toast(error, ERR());
                            return;
                        }
                        if cmd.starts_with("wq") || cmd.starts_with('x') {
                            self.close_tab(self.active);
                        }
                    }
                    "q" | "q!" | "bd" => self.close_tab(self.active),
                    "noh" | "nohl" | "nohlsearch" => self.find = None,
                    "vs" | "vsp" | "vsplit" | "sp" | "split" => self.toggle_split(),
                    "bn" | "bnext" => {
                        if !self.tabs.is_empty() {
                            self.active = (self.active + 1) % self.tabs.len();
                        }
                    }
                    "bp" | "bprev" => {
                        if !self.tabs.is_empty() {
                            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
                        }
                    }
                    _ => self.toast(tf("不支持的命令：{}", &[&cmd]), WARN()),
                }
                let _ = now;
            }
        }
    }

    /// 保存后的处理：改的是代码片段文件就重新读
    fn after_save(&mut self, p: &Path) {
        if p == snippets::path() {
            match std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
                Ok(v) => {
                    self.snippets = v;
                    self.toast(tf("已载入 {} 个代码片段", &[&self.snippets.len()]), OK());
                }
                Err(e) => self.toast(tf("代码片段文件格式有误：{}", &[&e]), ERR()),
            }
        }
    }

    /// 打开代码片段文件编辑（第一次会写入默认片段）
    pub fn edit_snippets(&mut self) {
        match snippets::ensure_file() {
            Ok(p) => self.open_file(&p, None),
            Err(e) => self.toast(e.to_string(), ERR()),
        }
    }

    /// 表达式求值，先展开工程里的宏（位域计算器用）
    pub fn eval_expr(&self, s: &str) -> Option<i128> {
        cindex::eval(s).or_else(|| self.index.as_ref().and_then(|i| cindex::eval(&i.expand(s))))
    }

    fn request_blame(&mut self, ctx: &egui::Context) {
        let Some(d) = self.tabs.get(self.active).filter(|d| d.textual()) else { return };
        let line = d.cursor.0;
        if d.buf.start(line) == d.buf.text.len() {
            self.toast(t("此行尚未提交，暂无可追溯的提交"), WARN());
            return;
        }
        let path = d.path.clone();
        let version = d.buf.ver;
        if self.pending_blame.as_ref().is_some_and(|b| b.path == path && b.line == line && b.version == version) {
            return;
        }
        // Explicit requests should not queue behind background whole-file blame.
        let (tx, rx) = mpsc::channel();
        let file = path.clone();
        let (text, crlf, gbk, bom) = (d.buf.text.clone(), d.crlf, d.gbk, d.bom);
        let ctx = ctx.clone();
        match std::thread::Builder::new().name("git-blame-line".into()).spawn(move || {
            let bytes = encoded_bytes(text, crlf, gbk, bom);
            let _ = tx.send(git::trace_blame(&file, line, &bytes));
            ctx.request_repaint();
        }) {
            Ok(_) => self.pending_blame = Some(PendingBlame { path, line, version, rx }),
            Err(e) => self.toast(e.to_string(), WARN()),
        }
    }

    fn poll_blame(&mut self) {
        let Some(b) = &self.pending_blame else { return };
        if self.tabs.get(self.active).is_none_or(|d| d.path != b.path || d.cursor.0 != b.line || d.buf.ver != b.version) {
            self.pending_blame = None;
            return;
        }
        match b.rx.try_recv() {
            Ok(Ok(target)) => self.events.push(CodeEvt::GitBlame(target)),
            Ok(Err(e)) => self.toast(e, WARN()),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => self.toast(t("无法定位此行的 Git 提交"), WARN()),
        }
        self.pending_blame = None;
    }

    /// 当前行的行内 blame 文字
    fn blame_text(d: &Doc) -> Option<(String, bool)> {
        let l = d.cursor.0;
        if d.dirty() {
            return d.git_lines.iter().any(|&(a, b, k)| k != 'D' && a <= l && l <= b).then(|| (t("未提交的修改").to_string(), false));
        }
        let b = d.blame.as_ref()?.get(l)?;
        let Some(b) = b else { return Some((t("未提交的修改").to_string(), false)) };
        let when = crate::gitview::relative(crate::gitview::now_secs(), b.time);
        let mut summary = b.summary.clone();
        if summary.chars().count() > 60 {
            summary = summary.chars().take(60).collect::<String>() + "…";
        }
        Some((format!("{} · {}, {} · {}", b.hash, b.author, when, summary), true))
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        for d in &mut self.tabs {
            if let Some(t) = d.syms_stale {
                if now - t >= 0.4 {
                    d.reparse();
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64((t + 0.4 - now).max(0.0)));
                }
            }
        }
        self.poll_formats(ctx);
        if let Some(dirty) = self.index_dirty_at {
            if self.index_rx.is_none() && dirty.elapsed() >= std::time::Duration::from_millis(220) {
                self.reindex_symbols();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(220));
            }
        }
        self.poll_lsp(ctx);
        self.poll_git_lines(ctx);
        if self.hist_restart {
            self.hist_restart = false;
            self.hist_start(ctx);
            self.editx_start();
            self.regs_start();
        }
        self.hist_poll();
        self.editx_poll();
        self.regs_poll();
        if let Some(rx) = &self.index_rx {
            match rx.try_recv() {
                Ok(idx) => {
                    let n = idx.syms.len();
                    let ms = self.index_t.map_or(0, |t| t.elapsed().as_millis());
                    // 给编辑器上色用：名字 → 符号种类（同名的取第一个定义）
                    let mut sem = HashMap::with_capacity(idx.by_name.len());
                    for (name, ids) in &idx.by_name {
                        if let Some(&i) = ids.first() {
                            sem.insert(name.clone(), idx.syms[i as usize].kind);
                        }
                    }
                    self.sem = Some(Arc::new(sem));
                    self.insight_reset();
                    let changed = self.index.is_some();
                    self.index = Some(Arc::new(idx));
                    self.index_rx = None;
                    if changed {
                        self.refresh_search_results(ctx);
                    }
                    self.index_prog = None;
                    log_index(n, ms);
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
                Err(_) => self.index_rx = None,
            }
        }
        self.poll_search(ctx);
        if let Some(due) = self.search_due {
            let now = ctx.input(|i| i.time);
            if now >= due {
                self.run_search();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
            }
        }
    }

    fn toggle_context_window(&mut self) {
        self.s.context_win = !self.context_shown;
        self.short_context = self.s.context_win;
    }

    fn context_limit(&self, height: f32, requested: bool) -> Option<f32> {
        // Leave room for status, search and several lines even at 200% scale.
        let reserve = 36. + (self.s.font_size * 1.5).round() * if requested { 4. } else { 9. };
        let room = height - reserve;
        (room >= 90.).then(|| (height * 0.42).max(90.).min(room))
    }

    // ------------------------------------------------------------ 主界面

    pub fn ui(&mut self, ctx: &egui::Context, acts: &[Act], km: &crate::keymap::Keymap) {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.ui_in(ui, acts, km, false));
    }

    /// 只画资源管理器（比较页左边、副页面「文件」）
    /// pick = 点文件不在编辑器里打开，而是返回给调用方（比较页拿来选左右两边）
    pub fn files_ui(&mut self, ui: &mut egui::Ui, pick: bool) -> Vec<PathBuf> {
        let keep = self.side;
        self.side = Side::Files;
        self.pick_mode = pick;
        self.side_panel(ui);
        self.pick_mode = false;
        self.side = keep;
        std::mem::take(&mut self.picked)
    }

    /// Both workspace panes use the actual remaining editor area.
    pub fn ui_in(&mut self, ui: &mut egui::Ui, acts: &[Act], km: &crate::keymap::Keymap, compact: bool) {
        let ctx = &ui.ctx().clone();
        self.poll(ctx);
        let acts = if self.rename.is_some() || self.semantic.modal() { &[] as &[Act] } else { acts };
        if acts.contains(&Act::SearchFilesAndText) {
            self.open_finder(ctx);
        } else if acts.contains(&Act::SearchAll) || acts.contains(&Act::QuickOpen) {
            self.close_finder();
        }
        if let Some(id) = self.finder_restore {
            if ctx.memory(|m| m.top_modal_layer().is_none()) {
                ctx.memory_mut(|m| m.request_focus(id));
                self.finder_restore = None;
            } else {
                ctx.request_repaint();
            }
        }
        let finding = self.finder.is_some();
        let width = ui.available_width();
        let wide = width >= if compact { 800. } else { 710. };
        let dock_relations = width >= 1020.;
        let had_relations = self.relations;
        if !finding && (wide || self.navigator) {
            self.tree_keys(ctx);
        }
        if self.key_labels.is_empty() || ctx.input(|i| i.pointer.secondary_pressed()) {
            self.key_labels = crate::keymap::ACTIONS.iter().map(|d| (d.act, km.label(d.act))).collect();
        }
        if finding {
            self.finder_ui(ctx);
        } else {
            let mut all = self.gen_frame(ctx, acts);
            all.extend_from_slice(acts);
            self.shortcuts(ctx, &all);
        }

        let requesting_side = acts.iter().any(|a| matches!(a, Act::SearchAll | Act::PageCode | Act::Timeline | Act::ReviewChanges));
        self.focus_search &= self.side == Side::Search;
        if requesting_side || self.focus_search {
            self.navigator = true;
            self.compact_relations = false;
        }
        if wide {
            self.navigator = false;
            let max = (width - if dock_relations && self.relations { 620. } else { 400. }).clamp(246., 520.);
            let dragging = ui.input(|i| i.pointer.primary_down());
            let want = self.s.side_width.clamp(246., max);
            egui::SidePanel::left("code-side")
                .frame(egui::Frame::new().fill(BG1()))
                .default_width(want)
                .width_range(if dragging { 246. } else { want }..=max)
                .resizable(true)
                .show_inside(ui, |ui| {
                    if dragging && (ui.available_width() - want).abs() > 0.5 {
                        self.s.side_width = ui.available_width();
                    }
                    self.side_panel(ui);
                });
        }
        self.poll_insight();
        if self.relations && !self.tabs.is_empty() && dock_relations {
            egui::SidePanel::right("code-rel")
                .frame(egui::Frame::new().fill(BG1()))
                .default_width(300.0)
                .width_range(220.0..=(ui.available_width() - 400.).clamp(220., 560.))
                .resizable(true)
                .show_inside(ui, |ui| self.relations_ui(ui));
        }
        if !had_relations && self.relations && !dock_relations {
            self.compact_relations = true;
            self.navigator = false;
        }
        self.compact_relations &= self.relations && !dock_relations && !self.tabs.is_empty();
        if !wide || self.compact_relations || (!dock_relations && self.relations && !self.tabs.is_empty()) {
            self.compact_controls(ui, wide);
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0())).show_inside(ui, |ui| {
            if self.navigator && !wide {
                self.side_panel(ui);
                return;
            }
            if self.compact_relations {
                self.relations_ui(ui);
                return;
            }
            if !self.tabs.is_empty() {
                self.tab_bar(ui);
            }
            // The tab bar can close the last document in this same frame.
            if self.tabs.is_empty() {
                self.notice_bars(ui);
                self.welcome(ui);
            } else {
                self.breadcrumbs(ui);
                self.notice_bars(ui);
                let available = ui.available_height();
                if self.context_limit(available, false).is_some() {
                    self.short_context = false;
                }
                let limit = self.context_limit(available, self.short_context || self.ins.ctx_pinned).filter(|_| self.s.context_win);
                self.context_shown = limit.is_some();
                if let Some(limit) = limit {
                    // egui 会把面板高度夹到当时可用空间并记住；这里自己记住想要的高度，
                    // 窗口变大后能恢复，拖动时才放开下限
                    let want = self.s.ctx_height.clamp(90.0, limit);
                    let dragging = ui.input(|i| i.pointer.any_down());
                    let r = egui::TopBottomPanel::bottom("code-ctx")
                        .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin { left: 0, right: 0, top: 6, bottom: 0 }))
                        .default_height(want)
                        .height_range(if dragging { 90.0 } else { want }..=limit)
                        .resizable(true)
                        .show_inside(ui, |ui| self.context_ui(ui));
                    if dragging && (r.response.rect.height() - want).abs() > 0.5 {
                        self.s.ctx_height = r.response.rect.height();
                    }
                }
                self.sync_split();
                match self.split.as_ref().map(|sp| sp.other.clone()) {
                    Some(other) => self.split_editors(ui, &other),
                    None => self.editor(ui),
                }
            }
        });
        self.quick_open(ctx);
        self.pick_popup(ctx);
        self.rename_ui(ctx);
        self.semantic_ui(ctx);
        self.prompt_ui(ctx);
        self.hist_windows(ctx);
        self.conv_window(ctx);
    }

    fn shortcuts(&mut self, ctx: &egui::Context, acts: &[Act]) {
        self.semantic_keys(ctx, acts);
        let has = |a: Act| acts.contains(&a);
        if has(Act::SearchAll) {
            self.side = Side::Search;
            self.focus_search = true;
        }
        if has(Act::GotoSymbol) {
            self.quick = Some(Quick { q: "@".into(), sel: 0, focus: true });
        }
        if has(Act::PageCode) {
            self.side = Side::Files;
        }
        self.hist_acts(&has);
        self.editx_acts(&has, ctx);
        if has(Act::QuickOpen) {
            self.quick = Some(Quick {
                q: String::new(),
                sel: 0,
                focus: true,
            });
        }
        if has(Act::GotoSymbolWs) {
            self.quick = Some(Quick { q: "#".into(), sel: 0, focus: true });
        }
        if has(Act::GotoLine) {
            self.quick = Some(Quick { q: ":".into(), sel: 0, focus: true });
        }
        if has(Act::OpenFile) {
            self.pick_file();
        }
        if has(Act::ReopenTab) {
            self.reopen_tab();
        }
        if !self.tabs.is_empty() {
            if has(Act::FindInFile) || has(Act::ReplaceInFile) {
                let replace = has(Act::ReplaceInFile);
                let sel = self.selected_text(ctx).filter(|s| !s.contains('\n') && s.len() < 200);
                let old = self.find.take();
                let mut pat = old.as_ref().map(|f| f.pat.clone()).unwrap_or_default();
                if let Some(q) = sel {
                    pat.q = if pat.regex { regex_lite::escape(&q) } else { q };
                }
                self.find = Some(Find {
                    pat,
                    repl: old.as_ref().map(|f| f.repl.clone()).unwrap_or_default(),
                    replace: replace || old.as_ref().is_some_and(|f| f.replace),
                    hits: vec![],
                    cur: 0,
                    focus: true,
                    focus_repl: false,
                    err: None,
                });
                self.update_find();
            }
            if has(Act::CloseTab) {
                self.close_tab(self.active);
            }
            if has(Act::NextTab) && !self.tabs.is_empty() {
                self.active = (self.active + 1) % self.tabs.len();
            }
            if has(Act::SaveFile) {
                if let Some(d) = self.tabs.get_mut(self.active) {
                    if d.dirty() {
                        match d.save() {
                            Ok(()) => {
                                let p = d.path.clone();
                                self.toast(t("已保存"), OK());
                                self.after_save(&p);
                                if self.s.fmt_on_save {
                                    self.start_format(ctx, format::Mode::OnSave);
                                }
                            }
                            Err(e) => self.toast(e, ERR()),
                        }
                    }
                }
            }
            if has(Act::ZoomIn) {
                self.s.font_size = (self.s.font_size + 1.0).min(28.0);
            }
            if has(Act::ZoomOut) {
                self.s.font_size = (self.s.font_size - 1.0).max(9.0);
            }
            if has(Act::GotoDef) {
                if let Some(w) = self.cursor_word() {
                    let at = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(pos2(400.0, 200.0));
                    let b = self.tabs.get(self.active).map(|d| d.ed.head());
                    self.goto_definition(&w, at, b, ctx.input(|i| i.time));
                }
            }
        }
        if has(Act::SplitEditor) {
            self.toggle_split();
        }
        if has(Act::ToggleBlame) {
            self.s.inline_blame = !self.s.inline_blame;
        }
        if has(Act::ToggleVim) {
            self.s.vim = !self.s.vim;
            self.toast(if self.s.vim { t("已打开 Vim 键位") } else { t("已关闭 Vim 键位") }, OK());
        }
        if has(Act::InsertSnippet) && !self.tabs.is_empty() {
            self.quick = Some(Quick { q: "!".into(), sel: 0, focus: true });
        }
        if has(Act::ToggleContext) {
            self.toggle_context_window();
        }
        if has(Act::ToggleRelations) {
            self.relations = !self.relations;
        }
        if let Some(d) = self.tabs.get_mut(self.active) {
            let now = ctx.input(|i| i.time);
            let before = d.buf.ver;
            let (ed, buf) = (&mut d.ed, &mut d.buf);
            for a in acts {
                match a {
                    Act::ToggleComment => ed.toggle_comment(buf, d.lang, now),
                    Act::MoveLineUp => ed.move_lines(buf, true, false, now),
                    Act::MoveLineDown => ed.move_lines(buf, false, false, now),
                    Act::CopyLineUp => ed.move_lines(buf, true, true, now),
                    Act::CopyLineDown => ed.move_lines(buf, false, true, now),
                    Act::DeleteLine => ed.delete_lines(buf, now),
                    Act::InsertLineBelow => ed.insert_line(buf, false, now),
                    Act::InsertLineAbove => ed.insert_line(buf, true, now),
                    Act::SelectLine => ed.select_line(buf),
                    Act::AddNextOcc => ed.add_next_occurrence(buf),
                    Act::SelectAllOcc => ed.select_all_occurrences(buf),
                    Act::CursorAbove => ed.add_cursor_vert(buf, true),
                    Act::CursorBelow => ed.add_cursor_vert(buf, false),
                    Act::GotoBracket => ed.goto_bracket(buf),
                    Act::Fold => ed.fold_cursor(buf, true),
                    Act::Unfold => ed.fold_cursor(buf, false),
                    Act::FoldAll => ed.fold_all(true),
                    Act::UnfoldAll => ed.fold_all(false),
                    Act::ToggleBookmark => ed.toggle_bookmark(buf),
                    Act::NextBookmark => {
                        ed.next_bookmark(buf, false);
                    }
                    Act::PrevBookmark => {
                        ed.next_bookmark(buf, true);
                    }
                    _ => continue,
                }
                ed.focus_req = true;
            }
            if d.buf.ver != before {
                d.syms_stale = Some(now);
            }
        }
        for a in acts {
            if !self.tabs.is_empty() || matches!(a, Act::NavHistory) {
                self.gen_act(ctx, *a);
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.pick = None;
            self.hover = None;
            if self.quick.is_some() {
                self.quick = None;
            } else if self.find.is_some() {
                self.find = None;
            }
        }
    }

    fn selected_text(&self, _ctx: &egui::Context) -> Option<String> {
        let d = self.tabs.get(self.active)?;
        let t = d.ed.selected_text(&d.buf);
        (!t.is_empty()).then_some(t)
    }

    /// 选中的一小段文字（printf 的格式串等）：日志里高亮匹配的行。去掉引号，截到第一个 % 或 \ 前
    pub fn link_term(&self) -> Option<String> {
        let d = self.tabs.get(self.active)?;
        let t = d.ed.selected_text(&d.buf);
        if t.contains('\n') || t.len() > 120 {
            return None;
        }
        let t = t.trim().trim_matches('"');
        let t = t.split(['%', '\\']).next().unwrap_or("").trim();
        (t.chars().count() >= 3).then(|| t.to_string())
    }

    fn cursor_word(&self) -> Option<String> {
        let d = self.tabs.get(self.active)?;
        d.word_at(d.ed.head()).map(|(_, _, w)| w.to_string())
    }

    fn update_find(&mut self) {
        let (Some(f), Some(d)) = (self.find.as_mut(), self.tabs.get(self.active)) else { return };
        f.hits.clear();
        f.err = None;
        if f.pat.q.is_empty() {
            return;
        }
        match f.pat.compile() {
            Ok(re) => f.hits = Pat::find_all(&re, &d.buf.text, 20_000),
            Err(e) => f.err = Some(e),
        }
        // 从光标附近开始
        let cur_b = d.ed.primary_sel().min();
        f.cur = f.hits.iter().position(|&(h, _)| h >= cur_b).unwrap_or(0);
    }

    fn find_step(&mut self, back: bool) {
        let Some(f) = self.find.as_mut() else { return };
        if f.hits.is_empty() {
            return;
        }
        let n = f.hits.len();
        // 光标正停在当前项上才前进，否则先跳到当前项
        let at_cur = self.tabs.get(self.active).is_some_and(|d| {
            let s = d.ed.primary_sel();
            (s.min(), s.max()) == f.hits[f.cur]
        });
        if at_cur || back {
            f.cur = if back { (f.cur + n - 1) % n } else { (f.cur + 1) % n };
        }
        let (h, e) = f.hits[f.cur];
        if let Some(d) = self.tabs.get_mut(self.active) {
            // 只选中并滚过去，键盘焦点留在查找框
            d.ed.select(h, e);
        }
    }

    /// 替换当前项（all = 全部替换）；返回替换了几处
    fn replace(&mut self, all: bool, now: f64) -> usize {
        let (Some(f), Some(d)) = (self.find.as_ref(), self.tabs.get_mut(self.active)) else { return 0 };
        let Ok(re) = f.pat.compile() else { return 0 };
        let targets: Vec<(usize, usize)> = if all { f.hits.clone() } else { f.hits.get(f.cur).copied().into_iter().collect() };
        if targets.is_empty() {
            return 0;
        }
        let items: Vec<(std::ops::Range<usize>, String)> = targets.iter().map(|&(a, b)| (a..b, f.pat.replacement(&re, &d.buf.text, (a, b), &f.repl))).collect();
        let n = items.len();
        d.ed.replace_ranges(&mut d.buf, items, now);
        d.syms_stale = Some(now);
        self.update_find();
        if !all {
            // 跳到下一处，方便连续按“替换”
            if let (Some(f), Some(d)) = (self.find.as_ref(), self.tabs.get_mut(self.active)) {
                if let Some(&(h, e)) = f.hits.get(f.cur) {
                    d.ed.select(h, e);
                }
            }
        }
        n
    }

    // ------------------------------------------------------------ 侧边栏

    fn side_panel(&mut self, ui: &mut Ui) {
        // 顶部：三个视图切换 + 文件夹操作
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.add_space(8.0);
            for (s, icon, tip) in [
                (Side::Files, Icon::Files, t("资源管理器  Ctrl+Shift+E")),
                (Side::Search, Icon::Search, t("全局搜索  Ctrl+Shift+F")),
                (Side::Outline, Icon::Outline, t("大纲（当前文件的函数、宏…）")),
                (Side::Todo, Icon::Todo, t("TODO / FIXME 列表")),
            ] {
                if self.navigator && matches!(s, Side::Files | Side::Search) {
                    continue;
                }
                if icon_button(ui, icon, tip, self.side == s).clicked() {
                    self.side = s;
                    if s == Side::Search {
                        self.focus_search = true;
                    }
                }
            }
            if self.hist_pending() || self.side == Side::Changes {
                let r = icon_button(ui, Icon::History, t("外部修改和本地历史"), self.side == Side::Changes);
                if self.hist_pending() {
                    ui.painter().circle_filled(r.rect.right_top() + vec2(-5.0, 5.0), 3.5, WARN());
                }
                if r.clicked() {
                    self.side = Side::Changes;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                let fb = icon_button(ui, Icon::Folder, t("打开文件夹（右键：最近的工程）"), false);
                if fb.clicked() {
                    self.pick_folder();
                }
                let mut open: Option<PathBuf> = None;
                fb.context_menu(|ui| {
                    ui.label(RichText::new(t("最近的工程")).size(11.5).color(TEXT3()));
                    for r in self.s.recent.iter().filter(|r| Some(Path::new(r.as_str())) != self.root.as_deref()) {
                        let name = Path::new(r).file_name().map_or(r.clone(), |n| n.to_string_lossy().to_string());
                        if ui.button(&name).on_hover_text(r).clicked() {
                            open = Some(PathBuf::from(r));
                            ui.close_menu();
                        }
                    }
                    if self.s.recent.len() > 1 {
                        ui.separator();
                        if ui.button(t("清空列表")).clicked() {
                            let cur = self.root.as_ref().map(|r| r.to_string_lossy().to_string());
                            self.s.recent.retain(|r| Some(r) == cur.as_ref());
                            ui.close_menu();
                        }
                    }
                });
                if let Some(p) = open {
                    self.open_root(p);
                }

                if self.root.is_some() && self.side == Side::Files {
                    if icon_button(ui, Icon::Collapse, t("全部折叠"), false).clicked() {
                        let r = self.root.clone();
                        self.expanded.retain(|p| Some(p) == r.as_ref());
                    }
                    if icon_button(ui, Icon::Refresh, t("刷新（重新读取文件和索引）"), false).clicked() {
                        self.tree.clear();
                        self.poll_disk(ui.ctx(), true, &HashSet::new());
                        self.reindex();
                        self.refresh_git();
                    }
                }
            });
        });
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top() + 3.0, st(1.0, LINE()));
        ui.add_space(8.0);
        match self.side {
            Side::Files => self.files_panel(ui),
            Side::Search => self.search_panel(ui),
            Side::Outline => self.outline_panel(ui),
            Side::Todo => self.todo_panel(ui),
            Side::Changes => self.changes_panel(ui),
        }
    }

    fn files_panel(&mut self, ui: &mut Ui) {
        let Some(root) = self.root.clone() else {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t("还没有打开文件夹")).color(TEXT2()));
                ui.add_space(8.0);
                if ui
                    .add(egui::Button::new(RichText::new(t("打开文件夹")).color(ON_ACCENT()).strong()).fill(ACCENT()).min_size(vec2(160.0, 32.0)))
                    .clicked()
                {
                    self.pick_folder();
                }
            });
            return;
        };
        // 工作区名 + 分支 + 索引状态
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| root.to_string_lossy().to_string());
            let width = ui.available_width();
            let with_branch = !self.git_branch.is_empty() && width >= 128.;
            let title = egui::Label::new(RichText::new(name.to_uppercase()).font(FontId::new(11.5, bold())).color(TEXT2())).truncate();
            let title_width = if with_branch { width * 0.48 } else { width };
            ui.add_sized(vec2(title_width, 20.), title.halign(egui::Align::Min)).on_hover_text(root.to_string_lossy());
            if with_branch {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                draw_icon(ui.painter(), r, Icon::Branch, VIOLET());
                ui.add(egui::Label::new(RichText::new(&self.git_branch).font(FontId::new(11.0, FontFamily::Monospace)).color(VIOLET())).truncate())
                    .on_hover_text(&self.git_branch);
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.add_sized(
                vec2(ui.available_width() - 10.0, 24.0),
                egui::TextEdit::singleline(&mut self.filter).hint_text(t("筛选文件名…")).margin(vec2(6.0, 3.0)),
            );
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if !self.filter.trim().is_empty() {
                // 筛选：用索引里的文件列表做模糊匹配
                let q = self.filter.trim().to_string();
                let mut hits: Vec<(i32, &PathBuf)> = self
                    .index
                    .as_ref()
                    .map(|i| i.files.iter().filter_map(|f| cindex::fuzzy(&f.to_string_lossy(), &q).map(|s| (s, f))).collect())
                    .unwrap_or_default();
                hits.sort_by(|a, b| b.0.cmp(&a.0));
                let mut open = None;
                for (_, f) in hits.into_iter().take(300) {
                    let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let parent = f.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                    if tree_row(ui, 0, &name, Some(&parent), false, None, false, self.mark(&f.to_string_lossy())).clicked() {
                        open = Some(root.join(f));
                    }
                }
                if let Some(p) = open {
                    self.open_file(&p, None);
                }
                return;
            }
            self.tree_rows(ui, &root, 0);
            // 空白处右键：在根目录新建
            let rest = ui.available_rect_before_wrap();
            let r = ui.allocate_rect(Rect::from_min_size(rest.min, vec2(rest.width(), rest.height().max(40.0))), Sense::click());
            if r.hovered() && self.ts.drag.is_some() {
                self.ts.hover_dir = Some(root.clone());
            }
            if r.clicked() {
                self.ts.sel.clear();
                self.ts.focus = true;
            }
            let mut op = None;
            let mut paste = false;
            r.context_menu(|ui| {
                if ui.button(t("粘贴")).clicked() {
                    paste = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(t("新建文件…")).clicked() {
                    op = Some(TreeOp::NewFile);
                    ui.close_menu();
                }
                if ui.button(t("新建文件夹…")).clicked() {
                    op = Some(TreeOp::NewDir);
                    ui.close_menu();
                }
            });
            if let Some(op) = op {
                self.tree_edit = Some(TreeEdit {
                    op,
                    at: root.clone(),
                    text: String::new(),
                    focus: true,
                });
            }
            if paste {
                self.tree_paste(&root);
            }
        });
        let area = ui.min_rect();
        // 点到树外面：Ctrl+C/V 不再归树
        if ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.contains(p))) {
            self.ts.focus = false;
        }
        self.tree_drag_end(ui, area);
    }

    fn mark(&self, rel: &str) -> Option<char> {
        let rel = rel.replace('\\', "/");
        if self.hist.set.contains(&rel) {
            return Some('◆');
        }
        self.git_marks.get(&rel).copied()
    }

    fn tree_rows(&mut self, ui: &mut Ui, dir: &Path, depth: usize) {
        if !self.tree.contains_key(dir) {
            self.load_dir(dir);
        }
        let root = self.root.clone().unwrap_or_default();
        let active = self.tabs.get(self.active).map(|d| d.path.clone());
        let nodes: Vec<(PathBuf, String, bool)> = self.tree[dir].iter().map(|n| (n.path.clone(), n.name.clone(), n.dir)).collect();
        if self.tree_edit.as_ref().is_some_and(|e| e.op != TreeOp::Rename && e.at == dir) {
            self.tree_edit_row(ui, depth);
        }
        for (path, name, is_dir) in nodes {
            if self.tree_edit.as_ref().is_some_and(|e| e.op == TreeOp::Rename && e.at == path) {
                self.tree_edit_row(ui, depth);
                continue;
            }
            let rel = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().to_string();
            let open = self.expanded.contains(&path);
            let r = tree_row(ui, depth, &name, None, is_dir, Some(open), active.as_ref() == Some(&path), self.mark(&rel));
            self.tree_row_after(ui, &r, &path, is_dir, dir);
            let mods = ui.input(|i| i.modifiers);
            if r.clicked() && self.tree_click(&path, mods) {
                if is_dir {
                    if open {
                        self.expanded.remove(&path);
                    } else {
                        self.expanded.insert(path.clone());
                    }
                } else {
                    self.open_file(&path, None);
                }
            }
            let mut op: Option<TreeOp> = None;
            let mut delete = false;
            let mut compare_with: Option<PathBuf> = None;
            let mut head_of: Option<PathBuf> = None;
            let mut hist_of: Option<PathBuf> = None;
            let mut clip_op: Option<u8> = None;
            let mut search_here = false;
            if r.secondary_clicked() && !self.tree_selected(&path) {
                self.ts.sel = vec![path.clone()];
                self.ts.anchor = Some(path.clone());
            }
            let n_sel = self.targets_for(&path).len();
            r.context_menu(|ui| {
                ui.set_min_width(190.0);
                let k = |c: &str| if cfg!(target_os = "macos") { format!("⌘{c}") } else { format!("Ctrl+{c}") };
                if crate::app::menu_item(ui, &if n_sel > 1 { tf("复制 {} 项", &[&n_sel]) } else { t("复制").to_string() }, &k("C")) {
                    clip_op = Some(0);
                    ui.close_menu();
                }
                if crate::app::menu_item(ui, &if n_sel > 1 { tf("剪切 {} 项", &[&n_sel]) } else { t("剪切").to_string() }, &k("X")) {
                    clip_op = Some(1);
                    ui.close_menu();
                }
                if crate::app::menu_item(ui, t("粘贴"), &k("V")) {
                    clip_op = Some(2);
                    ui.close_menu();
                }
                ui.separator();
                if is_dir && ui.button(t("在此文件夹中搜索…")).clicked() {
                    search_here = true;
                    ui.close_menu();
                }
                if ui.button(t("新建文件…")).clicked() {
                    op = Some(TreeOp::NewFile);
                    ui.close_menu();
                }
                if ui.button(t("新建文件夹…")).clicked() {
                    op = Some(TreeOp::NewDir);
                    ui.close_menu();
                }
                if ui.button(t("重命名…")).clicked() {
                    op = Some(TreeOp::Rename);
                    ui.close_menu();
                }
                // 删除要点两次
                let armed = self.delete_armed.as_ref() == Some(&path);
                let what = if n_sel > 1 { tf("{} 项", &[&n_sel]) } else { name.clone() };
                let label = if armed {
                    RichText::new(tf("确认删除 {}？", &[&what])).color(ERR())
                } else {
                    RichText::new(t("删除"))
                };
                if ui.button(label).clicked() {
                    if armed {
                        delete = true;
                        ui.close_menu();
                    } else {
                        self.delete_armed = Some(path.clone());
                    }
                }
                ui.separator();
                if ui.button(t("复制路径")).clicked() {
                    ui.ctx().copy_text(path.to_string_lossy().to_string());
                    ui.close_menu();
                }
                if ui.button(t("复制相对路径")).clicked() {
                    ui.ctx().copy_text(rel.replace('\\', "/"));
                    ui.close_menu();
                }
                if ui.button(t("在文件管理器中显示")).clicked() {
                    reveal(&path);
                    ui.close_menu();
                }
                ui.separator();
                if let Some(first) = self.cmp_pick.clone().filter(|p| *p != path && p.is_dir() == is_dir) {
                    let n = first.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if ui.button(tf("与“{}”比较", &[&n])).clicked() {
                        compare_with = Some(first);
                        ui.close_menu();
                    }
                }
                if ui.button(t("选为比较左侧")).clicked() {
                    self.cmp_pick = Some(path.clone());
                    self.toast(t("再在另一个文件上右键「与…比较」"), ACCENT());
                    ui.close_menu();
                }
                if !is_dir && ui.button(t("与 Git HEAD 比较")).clicked() {
                    head_of = Some(path.clone());
                    ui.close_menu();
                }
                if !is_dir && ui.button(t("本地历史…")).clicked() {
                    hist_of = Some(path.clone());
                    ui.close_menu();
                }
            });
            match clip_op {
                Some(0) | Some(1) => {
                    let v = self.targets_for(&path);
                    self.tree_copy(v, clip_op == Some(1));
                }
                Some(_) => {
                    let d = if is_dir { path.clone() } else { dir.to_path_buf() };
                    self.tree_paste(&d);
                }
                None => {}
            }
            if search_here {
                let root = self.root.clone().unwrap_or_default();
                let rel = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                self.scope.include = format!("/{rel}/");
                self.scope_open = true;
                self.side = Side::Search;
                self.focus_search = true;
                if !self.search_q.is_empty() {
                    self.run_search();
                }
            }
            if let Some(first) = compare_with.take() {
                self.compare(&first, &path);
            }
            if let Some(p) = hist_of.take() {
                self.show_file_history(&p);
            }
            if let Some(p) = head_of.take() {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                match crate::compareview::git_blob(p.parent().unwrap_or(Path::new(".")), &format!("HEAD:./{name}")) {
                    Some(bytes) => {
                        let head = crate::compareview::temp_file(&name, &bytes);
                        self.events.push(CodeEvt::Compare(head, Some(format!("{name} (HEAD)")), p, None));
                    }
                    None => self.toast(t("这个文件不在 Git 仓库里，或者还没提交过"), WARN()),
                }
            }
            if let Some(op) = op {
                // 在文件夹上新建就建在里面，在文件上新建就建在同一层
                let at = match op {
                    TreeOp::Rename => path.clone(),
                    _ if is_dir => path.clone(),
                    _ => dir.to_path_buf(),
                };
                if op != TreeOp::Rename {
                    self.expanded.insert(at.clone());
                }
                self.tree_edit = Some(TreeEdit {
                    op,
                    at,
                    text: if op == TreeOp::Rename { name.clone() } else { String::new() },
                    focus: true,
                });
            }
            if delete {
                for p in self.targets_for(&path) {
                    self.delete_path(&p);
                }
                self.ts.sel.clear();
            }
            if is_dir && open {
                self.tree_rows(ui, &path, depth + 1);
            }
        }
    }

    /// 文件树里的输入框（新建 / 重命名）。回车确认，Esc 或点别处取消
    fn tree_edit_row(&mut self, ui: &mut Ui, depth: usize) {
        let Some(e) = self.tree_edit.as_mut() else { return };
        let x = 12.0 + depth as f32 * 14.0 + 30.0;
        let mut done: Option<bool> = None;
        ui.horizontal(|ui| {
            ui.set_height(26.0);
            ui.add_space(x - 18.0);
            let icon = if e.op == TreeOp::NewDir { Icon::Folder } else { Icon::Files };
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            draw_icon(ui.painter(), r, icon, ACCENT());
            let hint = match e.op {
                TreeOp::NewFile => t("文件名（可以带子目录，如 src/a.c）"),
                TreeOp::NewDir => t("文件夹名"),
                TreeOp::Rename => t("新名字"),
            };
            let te = ui.add_sized(vec2(ui.available_width() - 10.0, 22.0), egui::TextEdit::singleline(&mut e.text).hint_text(hint).margin(vec2(4.0, 2.0)));
            if e.focus {
                te.request_focus();
                if e.op == TreeOp::Rename {
                    // 重命名时先选中不带扩展名的部分
                    let stem = e.text.rfind('.').filter(|&i| i > 0).unwrap_or(e.text.len());
                    let n = e.text[..stem].chars().count();
                    if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), te.id) {
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                        st.store(ui.ctx(), te.id);
                    }
                }
                e.focus = false;
            }
            if te.lost_focus() {
                done = Some(ui.input(|i| i.key_pressed(Key::Enter)));
            }
        });
        match done {
            Some(true) => self.commit_tree_edit(),
            Some(false) => self.tree_edit = None,
            None => {}
        }
    }

    fn commit_tree_edit(&mut self) {
        let Some(e) = self.tree_edit.take() else { return };
        let name = e.text.trim().trim_matches(['/', '\\']).to_string();
        if name.is_empty() || name.contains("..") {
            return;
        }
        let res: Result<PathBuf, String> = match e.op {
            TreeOp::NewFile => {
                let p = e.at.join(&name);
                if p.exists() {
                    Err(tf("{} 已经存在", &[&name]))
                } else {
                    p.parent()
                        .map_or(Ok(()), std::fs::create_dir_all)
                        .map_err(|e| e.to_string())
                        .and_then(|_| crate::history::save_tracked(&p, b""))
                        .map(|_| p)
                }
            }
            TreeOp::NewDir => {
                let p = e.at.join(&name);
                std::fs::create_dir_all(&p).map(|_| p).map_err(|e| e.to_string())
            }
            TreeOp::Rename => {
                let p = e.at.with_file_name(&name);
                if p == e.at {
                    return;
                }
                if p.exists() {
                    Err(tf("{} 已经存在", &[&name]))
                } else {
                    std::fs::rename(&e.at, &p).map(|_| p).map_err(|e| e.to_string())
                }
            }
        };
        match res {
            Ok(p) => {
                if e.op == TreeOp::Rename {
                    for tab in &mut self.closed_tabs {
                        if let Ok(rest) = tab.path.strip_prefix(&e.at) {
                            tab.path = if rest.as_os_str().is_empty() { p.clone() } else { p.join(rest) };
                        }
                    }
                    // 打开着的标签跟着改名（包括改名的文件夹下面的文件）
                    let root = self.root.clone().unwrap_or_default();
                    for d in &mut self.tabs {
                        if let Ok(rest) = d.path.strip_prefix(&e.at) {
                            d.path = if rest.as_os_str().is_empty() { p.clone() } else { p.join(rest) };
                            d.rel = d.path.strip_prefix(&root).unwrap_or(&d.path).to_string_lossy().replace('\\', "/");
                            d.lang = Lang::from_path(&d.path);
                        }
                    }
                    self.sync_tabs();
                }
                self.reload_tree_for(&p);
                // 展开到新建 / 改名后的位置，让它在树里看得见
                let mut dir = p.parent();
                while let Some(d) = dir.filter(|d| self.root.as_deref().is_some_and(|r| d.starts_with(r))) {
                    self.expanded.insert(d.to_path_buf());
                    dir = d.parent();
                }
                if e.op == TreeOp::NewFile {
                    self.open_file(&p, None);
                    self.auto_header_new_file();
                }
                self.reindex();
                self.refresh_git();
            }
            Err(msg) => self.toast(msg, ERR()),
        }
    }

    fn delete_path(&mut self, p: &Path) {
        self.delete_armed = None;
        let r = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        match r {
            Ok(()) => {
                crate::history::removed(p);
                self.closed_tabs.retain(|tab| !tab.path.starts_with(p));
                // 关掉已删除文件的标签（没保存的修改也一起丢弃，之前已经确认过）
                while let Some(i) = self.tabs.iter().position(|d| d.path.starts_with(p)) {
                    drop_backup(&mut self.tabs.remove(i));
                    if self.active >= self.tabs.len() {
                        self.active = self.tabs.len().saturating_sub(1);
                    }
                }
                self.sync_tabs();
                self.reload_tree_for(p);
                self.reindex();
                self.refresh_git();
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                self.toast(tf("已删除 {}", &[&name]), OK());
            }
            Err(e) => self.toast(e.to_string(), ERR()),
        }
    }

    /// 重新读取某个路径所在的目录（以及它自己，如果是目录）
    fn reload_tree_for(&mut self, p: &Path) {
        let dirs: Vec<PathBuf> = self.tree.keys().filter(|d| p.starts_with(d) || d.starts_with(p)).cloned().collect();
        for d in dirs {
            if d.is_dir() {
                self.load_dir(&d);
            } else {
                self.tree.remove(&d);
            }
        }
    }

    fn search_panel(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let query_id = ui
            .horizontal(|ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 26.0), Sense::click());
                chevron(ui.painter(), r.center(), self.search_replace, if resp.hovered() { TEXT() } else { TEXT3() });
                if resp.on_hover_text(t("切换替换")).clicked() {
                    self.search_replace = !self.search_replace;
                }
                let w = ui.available_width() - 6.0;
                let r = ui.add_sized(
                    vec2(w, 26.0),
                    egui::TextEdit::singleline(&mut self.search_q)
                        .hint_text(t("在工作区中搜索"))
                        .margin(vec2(6.0, 4.0))
                        .text_color(if self.search_err.is_some() { ERR() } else { TEXT() }),
                );
                if self.focus_search {
                    r.request_focus();
                    self.focus_search = false;
                }
                // 停止输入 0.25 秒自动搜，回车立即搜
                if r.changed() {
                    self.search_due = Some(now + 0.25);
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.run_search();
                }
                r.id
            })
            .inner;
        if self.search_replace {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                let w = ui.available_width() - 6.0;
                let hint = if self.search_regex { t("替换（$1 引用分组）") } else { t("替换") };
                if ui
                    .add_sized(vec2(w, 26.0), egui::TextEdit::singleline(&mut self.search_repl).hint_text(hint).margin(vec2(6.0, 4.0)))
                    .changed()
                {
                    self.replace_confirm = None;
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            if small_toggle(ui, &mut self.search_case, "Aa", t("区分大小写"))
                | small_toggle(ui, &mut self.search_word, "ab", t("全字匹配"))
                | small_toggle(ui, &mut self.search_regex, ".*", t("正则表达式"))
            {
                self.run_search();
            }
            if self.search_replace && !self.results.is_empty() && self.search_rx.is_none() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    // 改磁盘上的文件，要点两次：第一次变成“确认”
                    let confirming = self.replace_confirm.is_some_and(|t0| now - t0 < 4.0);
                    let files: HashSet<&PathBuf> = self.results.iter().map(|h| &h.path).collect();
                    let (label, fill, fg) = if confirming {
                        (tf("确认替换 {} 个文件", &[&files.len()]), WARN(), ON_ACCENT())
                    } else {
                        (t("全部替换").to_string(), BG3(), TEXT2())
                    };
                    let b = egui::Button::new(RichText::new(label).size(12.0).color(fg))
                        .fill(fill)
                        .corner_radius(R_WIDGET)
                        .min_size(vec2(0.0, 24.0));
                    if ui.add(b).on_hover_text(t("未打开的文件会直接写回磁盘；已打开的文件在编辑器里修改，可撤销")).clicked() {
                        if confirming {
                            self.replace_confirm = None;
                            self.replace_in_files(now);
                        } else {
                            self.replace_confirm = Some(now);
                        }
                    }
                    if confirming {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                    }
                });
            }
        });
        ui.add_space(2.0);
        self.scope_ui(ui, now);
        ui.add_space(4.0);
        if let Some(e) = &self.search_err {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(t("正则有误")).small().color(ERR())).on_hover_text(e.as_str());
            });
        }
        let n_files = self.result_rows.iter().filter(|r| matches!(r, RRow::File(..))).count();
        if self.search_rx.is_some() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.spinner();
                let done = self.search_done.load(Ordering::Relaxed).min(self.search_total);
                let msg = if self.search_total == 0 {
                    t("搜索中…").to_string()
                } else {
                    tf("已搜 {}/{} 个文件 · {} 个结果", &[&done, &self.search_total, &self.results.len()])
                };
                ui.label(RichText::new(msg).small().color(TEXT3()));
            });
        } else if !self.results_for.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let secs = if self.search_secs < 1.0 {
                    format!("{:.0} ms", self.search_secs * 1000.0)
                } else {
                    format!("{:.1} s", self.search_secs)
                };
                ui.label(RichText::new(tf("{} 个结果，{} 个文件", &[&self.results.len(), &n_files])).small().color(TEXT3()))
                    .on_hover_text(tf("搜了 {} 个文件，用时 {}", &[&self.search_total, &secs]));
                if self.results.len() >= self.search_limit {
                    ui.label(RichText::new(tf("· 只显示前 {} 条", &[&self.search_limit])).small().color(WARN()));
                    if ui.link(RichText::new(t("再显示 5000 条")).small()).clicked() {
                        self.search_limit += 5000;
                        self.start_search();
                    }
                }
            });
        }
        ui.add_space(4.0);
        let root = self.root.clone().unwrap_or_default();
        let mut open: Option<(PathBuf, usize)> = None;
        let q = self.results_for.clone();
        let preview = (self.search_replace && !self.search_repl.is_empty()).then(|| self.search_repl.clone());
        let pat = self.search_pat();
        let re = pat.compile().ok();
        let mut toggle: Option<PathBuf> = None;
        let mut exclude: Option<String> = None;
        let mut only_in: Option<String> = None;
        let rows = std::mem::take(&mut self.result_rows);
        // 只画看得见的行，结果再多也不卡
        search_result_list(ui, rows.len(), query_id, |ui, range| {
            for row in &rows[range] {
                let h = match *row {
                    RRow::File(i, n) => {
                        let h = &self.results[i];
                        let collapsed = self.collapsed_results.contains(&h.path);
                        let name = h.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let dir = h.path.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                        let p = ui.painter_at(r);
                        p.rect_filled(r.shrink2(vec2(4.0, 0.0)), 4.0, if resp.hovered() { BG3() } else { BG2() });
                        chevron(&p, pos2(r.left() + 14.0, r.center().y), !collapsed, TEXT3());
                        file_badge(&p, pos2(r.left() + 30.0, r.center().y), &name);
                        let cnt = p.layout_no_wrap(n.to_string(), FontId::new(10.5, mono_bold()), ACCENT());
                        let chip = Rect::from_min_size(pos2(r.right() - cnt.size().x - 21.0, r.center().y - 8.0), vec2(cnt.size().x + 12.0, 16.0));
                        p.rect_filled(chip, 5.0, ACCENT().gamma_multiply(0.12));
                        p.galley(chip.center() - cnt.size() * 0.5, cnt, ACCENT());
                        let mut job = egui::text::LayoutJob::simple_singleline(name, FontId::proportional(12.5), TEXT());
                        job.append(&dir, 7.0, egui::TextFormat::simple(FontId::proportional(11.0), TEXT3()));
                        job.wrap = egui::text::TextWrapping::truncate_at_width((chip.left() - r.left() - 48.0).max(0.0));
                        let g = ui.fonts(|f| f.layout_job(job));
                        p.galley(pos2(r.left() + 42.0, r.center().y - g.size().y / 2.0), g, TEXT());
                        let resp = resp.on_hover_text(h.path.to_string_lossy());
                        if resp.clicked() {
                            toggle = Some(h.path.clone());
                        }
                        let rel = h.path.to_string_lossy().replace('\\', "/");
                        let dir = dir.replace('\\', "/");
                        let ext = h.path.extension().map(|e| e.to_string_lossy().to_string());
                        resp.context_menu(|ui| {
                            ui.set_min_width(200.0);
                            if ui.button(t("从搜索中排除此文件")).clicked() {
                                exclude = Some(format!("/{rel}"));
                                ui.close_menu();
                            }
                            if !dir.is_empty() {
                                if ui.button(tf("从搜索中排除文件夹 {}/", &[&dir])).clicked() {
                                    exclude = Some(format!("/{dir}/"));
                                    ui.close_menu();
                                }
                            }
                            if let Some(e) = &ext {
                                if ui.button(tf("从搜索中排除 *.{} 文件", &[e])).clicked() {
                                    exclude = Some(format!("*.{e}"));
                                    ui.close_menu();
                                }
                            }
                            if !dir.is_empty() && ui.button(tf("只在 {}/ 中搜索", &[&dir])).clicked() {
                                only_in = Some(format!("/{dir}/"));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(t("复制相对路径")).clicked() {
                                ui.ctx().copy_text(rel.clone());
                                ui.close_menu();
                            }
                        });
                        continue;
                    }
                    RRow::Hit(i) => &self.results[i],
                };
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                let p = ui.painter_at(r);
                if resp.hovered() {
                    p.rect_filled(r, 0.0, tint(8));
                }
                let mut job = egui::text::LayoutJob::default();
                let font = FontId::new(12.0, FontFamily::Monospace);
                let txt = &h.text;
                let (a, e) = h.m;
                let plain = |c| egui::TextFormat::simple(font.clone(), c);
                job.append(&txt[..a], 0.0, plain(TEXT2()));
                if let Some(new) = &preview {
                    // 替换预览：旧的划掉，新的标绿
                    let nw = if self.search_regex {
                        re.as_ref().map(|re| pat.replacement(re, txt, (a, e), new)).unwrap_or_else(|| new.clone())
                    } else {
                        new.clone()
                    };
                    job.append(
                        &txt[a..e],
                        0.0,
                        egui::TextFormat {
                            font_id: font.clone(),
                            color: ERR(),
                            background: ERR().gamma_multiply(0.12),
                            strikethrough: st(1.0, ERR()),
                            ..Default::default()
                        },
                    );
                    job.append(
                        &nw,
                        0.0,
                        egui::TextFormat {
                            font_id: font.clone(),
                            color: OK(),
                            background: OK().gamma_multiply(0.14),
                            ..Default::default()
                        },
                    );
                } else {
                    job.append(
                        &txt[a..e],
                        0.0,
                        egui::TextFormat {
                            font_id: font.clone(),
                            color: FIND_FG(),
                            background: FIND_BG(),
                            ..Default::default()
                        },
                    );
                }
                job.append(&txt[e..], 0.0, plain(TEXT2()));
                let g = ui.fonts(|f| f.layout_job(job));
                p.text(
                    pos2(r.left() + 30.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    (h.line + 1).to_string(),
                    FontId::new(10.5, FontFamily::Monospace),
                    TEXT3(),
                );
                // A long prefix should not push the actual match off the right edge.
                let snippet = Rect::from_min_max(r.min + vec2(38.0, 0.0), r.max - vec2(8.0, 0.0));
                let shift = search_hit_offset(&g, txt, (a, e), snippet.width());
                p.with_clip_rect(snippet).galley(pos2(snippet.left() - shift, r.center().y - g.size().y / 2.0), g, TEXT());
                if resp.on_hover_text(txt).clicked() {
                    open = Some((root.join(&h.path), h.line as usize));
                }
            }
        });
        self.result_rows = rows;
        if let Some(p) = toggle {
            if !self.collapsed_results.remove(&p) {
                self.collapsed_results.insert(p);
            }
            self.rebuild_rows();
        }
        if let Some(x) = exclude {
            let e = &mut self.scope.exclude;
            if !cindex::split_globs(e).contains(&x) {
                if !e.trim().is_empty() {
                    e.push_str(", ");
                }
                e.push_str(&x);
            }
            self.run_search();
        }
        if let Some(d) = only_in {
            self.scope.include = d;
            self.run_search();
        }
        if let Some((p, l)) = open {
            let w = q.clone();
            self.open_at_word(&p, l, &w);
        }
    }

    /// 搜索范围：平时只有一行小字，点开才显示包含 / 排除规则和快捷开关
    fn scope_ui(&mut self, ui: &mut Ui, now: f64) {
        let sc = &self.scope;
        let mut parts: Vec<String> = vec![];
        if sc.open_only {
            parts.push(t("仅已打开的文件").into());
        }
        if sc.only_c {
            parts.push(t("仅 C/H").into());
        }
        if !sc.include.trim().is_empty() {
            parts.push(tf("包含 {}", &[&sc.include.trim()]));
        }
        if sc.no_vendor {
            parts.push(t("排除厂商库").into());
        }
        let nx = cindex::split_globs(&sc.exclude).len();
        if nx > 0 {
            parts.push(tf("{} 条排除规则", &[&nx]));
        }
        let narrowed = sc.narrowed();
        let summary = if narrowed {
            parts.join(" · ")
        } else if sc.gitignore {
            t("整个工程 · 已按 .gitignore 排除").into()
        } else {
            t("整个工程").into()
        };
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            let col = if narrowed { ACCENT() } else { TEXT3() };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 30.0, 20.0), Sense::click());
            let p = ui.painter_at(r);
            if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(4), tint(6));
            }
            if narrowed {
                p.rect_filled(r, CornerRadius::same(4), ACCENT().gamma_multiply(0.10));
            }
            chevron(&p, pos2(r.left() + 8.0, r.center().y), self.scope_open, col);
            // 一行放不下就省略号结尾
            let mut job = egui::text::LayoutJob::simple_singleline(tf("范围：{}", &[&summary]), FontId::proportional(11.5), col);
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 24.0);
            let g = ui.fonts(|f| f.layout_job(job));
            p.galley(pos2(r.left() + 18.0, r.center().y - g.size().y / 2.0), g, col);
            if resp.on_hover_text(t("设置要包含 / 排除的文件")).clicked() {
                self.scope_open = !self.scope_open;
            }
            // 缩小了范围时给一个 ×，一键恢复搜整个工程
            if narrowed {
                let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                let c = if resp.hovered() { TEXT() } else { TEXT3() };
                draw_icon(ui.painter(), r.shrink(4.0), Icon::Close, c);
                if resp.on_hover_text(t("恢复搜索整个工程")).clicked() {
                    let keep = (self.scope.gitignore, self.scope.no_build);
                    self.scope = cindex::Scope {
                        gitignore: keep.0,
                        no_build: keep.1,
                        ..Default::default()
                    };
                    changed = true;
                }
            }
        });
        if self.scope_open {
            ui.add_space(4.0);
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 22,
                    right: 6,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        let sc = &mut self.scope;
                        changed |= chip(ui, &mut sc.only_c, t("仅 C/H"), &cindex::C_FILES.join(", "));
                        changed |= chip(ui, &mut sc.no_vendor, t("排除厂商库"), &cindex::VENDOR_DIRS.join(", "));
                        changed |= chip(ui, &mut sc.no_build, t("排除编译产物"), t("build/、Objects/、*.o、*.map 等"));
                        changed |= chip(ui, &mut sc.gitignore, ".gitignore", t("按工程的 .gitignore 排除"));
                        changed |= chip(ui, &mut sc.open_only, t("仅已打开"), t("只搜编辑器里打开的文件"));
                    })
                });
            ui.add_space(4.0);
            for (label, hint, inc) in [(t("包含"), t("如 *.c, src/"), true), (t("排除"), t("如 Drivers/, *.txt, !main.c"), false)] {
                ui.horizontal(|ui| {
                    ui.add_space(22.0);
                    ui.add_sized(vec2(32.0, 24.0), egui::Label::new(RichText::new(label).small().color(TEXT3())));
                    let v = if inc { &mut self.scope.include } else { &mut self.scope.exclude };
                    let r = ui.add_sized(
                        vec2(ui.available_width() - 6.0, 24.0),
                        egui::TextEdit::singleline(v).hint_text(hint).margin(vec2(6.0, 3.0)).font(FontId::new(12.0, FontFamily::Monospace)),
                    );
                    if r.changed() {
                        self.search_due = Some(now + 0.4);
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        changed = true;
                    }
                });
            }
            ui.add_space(2.0);
        }
        if changed && !self.search_q.is_empty() {
            self.run_search();
        }
    }

    fn scan_todos(&mut self) {
        let (Some(root), Some(idx)) = (self.root.clone(), self.index.clone()) else { return };
        self.todo_for = Some(Arc::as_ptr(&idx) as usize);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let re = regex_lite::Regex::new(TODO_RE).expect("todo regex");
            let never = std::sync::atomic::AtomicBool::new(false);
            let _ = tx.send(cindex::search(&root, &idx.files, &re, &never, 3000));
        });
        self.todo_rx = Some(rx);
    }

    fn open_todo(&mut self, path: &Path, line: usize, tag: &str) {
        self.open_file(path, None);
        let Some(doc) = self.tabs.get_mut(self.active).filter(|doc| doc.path == path) else { return };
        // Search snippets can be trimmed, centered and prefixed with an ellipsis.
        // Resolve the tag against the original line, including unsaved edits.
        let line = line.min(doc.buf.lines().saturating_sub(1));
        let start = doc.buf.start(line);
        let re = regex_lite::Regex::new(TODO_RE).expect("todo regex");
        let selection = re.find_iter(doc.buf.line(line)).find(|m| m.as_str() == tag).map(|m| (start + m.start(), start + m.end()));
        doc.goto = Some((line, selection));
    }

    fn todo_panel(&mut self, ui: &mut Ui) {
        if let Some(rx) = &self.todo_rx {
            if let Ok(v) = rx.try_recv() {
                self.todos = v;
                self.todo_rx = None;
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // 索引重建过（打开工程、保存、刷新）就重新扫
        let cur = self.index.as_ref().map(|i| Arc::as_ptr(i) as usize);
        if cur.is_some() && cur != self.todo_for && self.todo_rx.is_none() {
            self.scan_todos();
        }
        if self.root.is_none() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(t("打开文件夹后列出代码里的 TODO、FIXME 等标记")).small().color(TEXT3()));
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.add_sized(
                vec2(ui.available_width() - 10.0, 24.0),
                egui::TextEdit::singleline(&mut self.todo_filter).hint_text(t("筛选…")).margin(vec2(6.0, 3.0)),
            );
        });
        ui.add_space(4.0);
        let fl = self.todo_filter.to_lowercase();
        let shown: Vec<&Hit> = self
            .todos
            .iter()
            .filter(|h| fl.is_empty() || h.text.to_lowercase().contains(&fl) || h.path.to_string_lossy().to_lowercase().contains(&fl))
            .collect();
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            let msg = if self.todo_rx.is_some() {
                t("正在扫描…").to_string()
            } else {
                tf("{} 条", &[&shown.len()])
            };
            ui.label(RichText::new(msg).small().color(TEXT3()));
        });
        ui.add_space(2.0);
        let root = self.root.clone().unwrap_or_default();
        let mut open: Option<(PathBuf, usize, String)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut last: Option<&PathBuf> = None;
            for h in shown {
                if last != Some(&h.path) {
                    last = Some(&h.path);
                    let name = h.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let dir = h.path.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                    let p = ui.painter();
                    file_badge(p, pos2(r.left() + 18.0, r.center().y), &name);
                    let g = p.layout_no_wrap(name, FontId::proportional(12.5), TEXT());
                    let w = g.size().x;
                    p.galley(pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0), g, TEXT());
                    p.text(pos2(r.left() + 36.0 + w, r.center().y), Align2::LEFT_CENTER, dir, FontId::proportional(11.0), TEXT3());
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                let p = ui.painter_at(r);
                if resp.hovered() {
                    p.rect_filled(r, 0.0, tint(8));
                }
                let tag = &h.text[h.m.0..h.m.1];
                let c = todo_color(tag);
                let pill = Rect::from_min_size(pos2(r.left() + 22.0, r.center().y - 8.0), vec2(42.0, 16.0));
                p.rect_filled(pill, 4.0, c.gamma_multiply(0.16));
                p.text(pill.center(), Align2::CENTER_CENTER, tag, FontId::new(10.0, bold()), c);
                let rest = h.text[h.m.1..].trim_start_matches([':', ' ', '(', ')']).trim_end_matches("*/").trim();
                let rest = if rest.is_empty() { h.text.as_str() } else { rest };
                p.text(pos2(pill.right() + 8.0, r.center().y), Align2::LEFT_CENTER, rest, FontId::proportional(12.0), TEXT2());
                if resp.on_hover_text(format!("{}:{}  {}", h.path.display(), h.line + 1, h.text)).clicked() {
                    open = Some((root.join(&h.path), h.line as usize, tag.to_owned()));
                }
            }
        });
        if let Some((path, line, tag)) = open {
            self.open_todo(&path, line, &tag);
        }
    }

    fn outline_panel(&mut self, ui: &mut Ui) {
        if self.tabs.get(self.active).is_none() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(t("打开一个文件后显示它的函数、宏和类型")).small().color(TEXT3()));
            });
            return;
        };
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.add_sized(
                vec2(ui.available_width() - 10.0, 24.0),
                egui::TextEdit::singleline(&mut self.outline_filter).hint_text(t("筛选符号…")).margin(vec2(6.0, 3.0)),
            );
        });
        ui.add_space(4.0);
        // 书签（所有打开的文件），没有书签时不占地方
        let marks: Vec<(usize, usize, String)> = self
            .tabs
            .iter()
            .enumerate()
            .flat_map(|(ti, d)| d.ed.bookmarks.iter().map(move |&l| (ti, l, d.buf.line(l.min(d.buf.lines() - 1)).trim().to_string())))
            .collect();
        let mut jump = None;
        if !marks.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(t("书签")).size(11.0).color(TEXT3()).strong());
                ui.label(RichText::new(marks.len().to_string()).size(10.5).color(TEXT3()));
            });
            ui.spacing_mut().item_spacing.y = 0.0;
            for (ti, l, text) in &marks {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                let p = ui.painter();
                if resp.hovered() {
                    p.rect_filled(r, 0.0, tint(6));
                }
                draw_icon(p, Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(12.0, 12.0)), Icon::Bookmark, VIOLET());
                let name = format!("{}:{}", self.tabs[*ti].path.file_name().unwrap_or_default().to_string_lossy(), l + 1);
                let g = p.layout_no_wrap(name, FontId::proportional(12.0), TEXT2());
                let nw = g.size().x;
                p.galley(pos2(r.left() + 34.0, r.center().y - g.size().y / 2.0), g, TEXT2());
                let room = r.right() - 10.0 - (r.left() + 44.0 + nw);
                if room > 20.0 {
                    let g = p.layout(text.clone(), FontId::new(11.5, FontFamily::Monospace), TEXT3(), f32::INFINITY);
                    let clip = Rect::from_min_max(pos2(r.left() + 44.0 + nw, r.top()), pos2(r.right() - 10.0, r.bottom()));
                    p.with_clip_rect(clip).galley(pos2(clip.left(), r.center().y - g.size().y / 2.0), g, TEXT3());
                }
                if resp.clicked() {
                    jump = Some((*ti, *l));
                }
            }
            ui.add_space(6.0);
            let r = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover()).0;
            ui.painter().hline(r.x_range().shrink(10.0), r.center().y, st(1.0, LINE()));
            ui.add_space(6.0);
        }
        if let Some((ti, l)) = jump {
            self.active = ti;
            self.tabs[ti].goto = Some((l, None));
            return;
        }
        let d = &self.tabs[self.active];
        let cur_line = d.cursor.0;
        let f = self.outline_filter.to_lowercase();
        let syms: Vec<(String, Kind, u32)> = d
            .syms
            .iter()
            .filter(|s| s.kind != Kind::EnumConst && (f.is_empty() || s.name.to_lowercase().contains(&f)))
            .map(|s| (s.name.clone(), s.kind, s.line))
            .collect();
        let current = syms.iter().rposition(|s| s.2 as usize <= cur_line);
        let mut go = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (name, kind, line)) in syms.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 23.0), Sense::click());
                let p = ui.painter();
                if Some(i) == current {
                    p.rect_filled(r, 0.0, ACCENT().gamma_multiply(0.08));
                    p.rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 0.0, ACCENT());
                } else if resp.hovered() {
                    p.rect_filled(r, 0.0, tint(6));
                }
                kind_badge(p, pos2(r.left() + 20.0, r.center().y), *kind);
                p.text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, name, FontId::new(12.5, FontFamily::Monospace), TEXT());
                p.text(
                    pos2(r.right() - 10.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    (line + 1).to_string(),
                    FontId::new(10.5, FontFamily::Monospace),
                    TEXT3(),
                );
                if resp.clicked() {
                    go = Some(name.clone());
                }
            }
        });
        if let Some(name) = go {
            if let Some(s) = self.tabs[self.active].syms.iter().find(|s| s.name == name).map(|s| s.line) {
                let p = self.tabs[self.active].path.clone();
                self.open_at_word(&p, s as usize, &name);
            }
        }
    }

    // ------------------------------------------------------------ 欢迎页

    fn compact_controls(&mut self, ui: &mut Ui, wide: bool) {
        let ctx = ui.ctx().clone();
        if !ctx.wants_keyboard_input() && !ctx.memory(|m| m.any_popup_open()) && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.navigator = false;
            self.compact_relations = false;
        }
        egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                let editor = !self.navigator && !self.compact_relations;
                if ui.selectable_label(editor, t("代码")).clicked() {
                    self.navigator = false;
                    self.compact_relations = false;
                }
                if !wide {
                    let files = self.navigator && self.side == Side::Files;
                    let find = self.navigator && self.side == Side::Search;
                    for (active, name, view) in [(files, t("文件"), Side::Files), (find, t("搜索"), Side::Search)] {
                        if ui.selectable_label(active, name).clicked() {
                            self.navigator = !active;
                            self.side = view;
                            self.focus_search = self.navigator && view == Side::Search;
                            self.compact_relations = false;
                        }
                    }
                }
                if !self.tabs.is_empty() && icon_button(ui, Icon::Relations, t("调用关系"), self.compact_relations).clicked() {
                    self.compact_relations = !self.compact_relations;
                    self.navigator = false;
                    self.relations = self.compact_relations;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let key = self.key_labels.get(&Act::SearchFilesAndText).map_or("F1", String::as_str);
                    if ui.small_button(key).on_hover_text(t("搜索文件和文本")).clicked() {
                        self.open_finder(&ctx);
                        ctx.request_repaint();
                    }
                    if !wide && self.hist_pending() && icon_button(ui, Icon::History, t("外部修改和本地历史"), self.navigator && self.side == Side::Changes).clicked() {
                        self.side = Side::Changes;
                        self.navigator = true;
                        self.compact_relations = false;
                    }
                });
            });
        });
    }

    fn welcome(&mut self, ui: &mut Ui) {
        if ui.available_width() < 526. || ui.available_height() < 540. {
            egui::ScrollArea::vertical().id_salt("compact-welcome").show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(32.);
                    let (r, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
                    draw_icon(ui.painter(), r, Icon::Code, ACCENT());
                    ui.heading(t("代码查看"));
                    ui.add_space(10.);
                    for (label, folder) in [(t("打开文件夹"), true), (t("打开文件"), false)] {
                        let btn = egui::Button::new(RichText::new(label).strong().color(if folder { ON_ACCENT() } else { TEXT() })).fill(if folder { ACCENT() } else { BG2() });
                        if ui.add_sized(vec2(ui.available_width().min(220.), 34.), btn).clicked() {
                            if folder {
                                self.pick_folder();
                            } else {
                                self.pick_file();
                            }
                        }
                    }
                    ui.add_space(6.);
                    if ui.link(t("搜索文件和文本")).clicked() {
                        self.open_finder(ui.ctx());
                    }
                    if !self.closed_tabs.is_empty() && ui.link(t("重新打开关闭的文件")).clicked() {
                        self.reopen_tab();
                    }
                    let mut pick = None;
                    for path in self.s.recent.iter().take(6) {
                        let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
                        if ui.add(egui::Button::new(name).truncate().frame(false)).on_hover_text(path).clicked() {
                            pick = Some(PathBuf::from(path));
                        }
                    }
                    if let Some(path) = pick {
                        self.open_root(path);
                    }
                });
            });
            return;
        }
        let r = ui.max_rect();
        let p = ui.painter();
        hgrad_line(p, r.top() + 0.5, r.x_range(), ACCENT().gamma_multiply(0.4));
        let c = r.center() - vec2(0.0, 110.0);
        let mut code_icon = Rect::from_center_size(c - vec2(0.0, 40.0), vec2(56.0, 56.0));
        p.rect(code_icon, CornerRadius::same(14), BG2(), st(1.0, ACCENT().gamma_multiply(0.4)), egui::StrokeKind::Inside);
        code_icon = code_icon.shrink(12.0);
        draw_icon(p, code_icon, Icon::Code, ACCENT());
        p.text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, t("代码查看"), FontId::new(22.0, bold()), TEXT());
        p.text(
            c + vec2(0.0, 42.0),
            Align2::CENTER_CENTER,
            t("打开固件工程，边看日志边查代码：跳转定义、宏展开、全局搜索"),
            FontId::proportional(13.0),
            TEXT3(),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(r.center() + vec2(0.0, 110.0), vec2(520.0, 300.0))));
        let ui = &mut child;
        ui.horizontal(|ui| {
            ui.add_space(70.0);
            if ui
                .add(
                    egui::Button::new(RichText::new(t("打开文件夹")).color(ON_ACCENT()).strong())
                        .fill(ACCENT())
                        .corner_radius(R_WIDGET)
                        .min_size(vec2(180.0, 36.0)),
                )
                .clicked()
            {
                self.pick_folder();
            }
            ui.add_space(8.0);
            if ui
                .add(
                    egui::Button::new(RichText::new(t("打开文件")).color(TEXT()))
                        .fill(BG2())
                        .stroke(st(1.0, LINE_HI()))
                        .corner_radius(R_WIDGET)
                        .min_size(vec2(180.0, 36.0)),
                )
                .clicked()
            {
                self.pick_file();
            }
        });
        if let Some(tab) = self.closed_tabs.last() {
            ui.add_space(6.0);
            let name = tab.path.file_name().unwrap_or_default().to_string_lossy();
            let shortcut = self.key_labels.get(&Act::ReopenTab).map_or("", String::as_str);
            let label = format!("{}  ·  {name}", t("重新打开关闭的文件"));
            if ui
                .add(egui::Button::new(label).shortcut_text(shortcut).truncate().frame(false))
                .on_hover_text(tab.path.display().to_string())
                .clicked()
            {
                self.reopen_tab();
            }
        }
        ui.add_space(18.0);
        if self.root.is_none() && !self.s.recent.is_empty() {
            ui.label(RichText::new(t("最近打开")).font(FontId::new(11.5, bold())).color(TEXT3()));
            ui.add_space(4.0);
            let mut go = None;
            for r in self.s.recent.iter().take(6) {
                let name = Path::new(r).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| r.clone());
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                let p = ui.painter();
                if resp.hovered() {
                    p.rect_filled(rect, R_WIDGET, BG2());
                }
                draw_icon(p, Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(14.0, 14.0)), Icon::Folder, ACCENT());
                p.text(pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, &name, FontId::proportional(13.0), ACCENT());
                p.text(
                    pos2(rect.left() + 40.0 + name.chars().count() as f32 * 8.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    r,
                    FontId::proportional(11.5),
                    TEXT3(),
                );
                if resp.clicked() {
                    go = Some(r.clone());
                }
            }
            if let Some(r) = go {
                self.open_root(PathBuf::from(r));
            }
        } else {
            egui::Grid::new("code-keys").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
                for (k, v) in [
                    (self.key_labels.get(&Act::SearchFilesAndText).map_or("F1", String::as_str), t("搜索文件和文本")),
                    ("Ctrl+P", t("按文件名快速打开")),
                    ("Ctrl+T", t("搜索整个工作区的函数 / 宏")),
                    ("Ctrl+Shift+O", t("跳到当前文件里的符号")),
                    (t("F12 / Ctrl+点击"), t("跳转到定义")),
                    ("Shift+F12", t("查找所有引用")),
                    ("Ctrl+Shift+F", t("全局搜索")),
                    ("Alt+← / Alt+→", t("后退 / 前进")),
                ] {
                    ui.label(RichText::new(k).font(FontId::new(12.0, FontFamily::Monospace)).color(ACCENT()));
                    ui.label(RichText::new(v).color(TEXT2()));
                    ui.end_row();
                }
            });
        }
    }

    // ------------------------------------------------------------ 标签栏、面包屑

    /// 把某个文件放到右边分屏（文件标签拖到右边）
    pub fn split_with(&mut self, f: &Path) {
        let Some(i) = self.tabs.iter().position(|d| d.path == f) else { return };
        if i == self.active {
            let last = self.back.iter().rev().map(|(p, _)| p.clone()).find(|p| p != f && self.tabs.iter().any(|d| &d.path == p));
            match last.and_then(|p| self.tabs.iter().position(|d| d.path == p)).or_else(|| self.tabs.iter().position(|d| d.path != f)) {
                Some(j) => self.active = j,
                None => {
                    self.toast(t("再打开一个文件才能分屏"), WARN());
                    return;
                }
            }
        }
        let cur = self.tabs[self.active].path.clone();
        self.split = Some(Split {
            other: f.to_path_buf(),
            active_left: true,
            last: cur,
        });
    }

    /// 分屏开 / 关。另一侧显示最近用过的另一个文件
    fn toggle_split(&mut self) {
        if self.split.take().is_some() {
            return;
        }
        let Some(cur) = self.tabs.get(self.active).map(|d| d.path.clone()) else { return };
        let other = self
            .back
            .iter()
            .rev()
            .map(|(p, _)| p)
            .find(|p| **p != cur && self.tabs.iter().any(|d| &d.path == *p))
            .cloned()
            .or_else(|| self.tabs.iter().map(|d| d.path.clone()).find(|p| *p != cur));
        match other {
            Some(other) => self.split = Some(Split { other, active_left: false, last: cur }),
            None => self.toast(t("再打开一个文件才能分屏"), WARN()),
        }
    }

    /// 每帧整理分屏状态：另一侧的文件被关了就退出分屏；激活了另一侧的文件就把焦点移过去
    fn sync_split(&mut self) {
        let Some(cur) = self.tabs.get(self.active).map(|d| d.path.clone()) else {
            self.split = None;
            return;
        };
        let Some(sp) = self.split.as_mut() else { return };
        if cur == sp.other {
            sp.other = std::mem::replace(&mut sp.last, cur.clone());
            sp.active_left = !sp.active_left;
        }
        if !self.tabs.iter().any(|d| d.path == sp.other) || sp.other == cur {
            self.split = None;
            return;
        }
        sp.last = cur;
    }

    fn split_editors(&mut self, ui: &mut Ui, other: &Path) {
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        let ratio = self.s.split_ratio.clamp(0.2, 0.8);
        let mid = (full.left() + full.width() * ratio).round();
        let left = Rect::from_min_max(full.min, pos2(mid, full.bottom()));
        let right = Rect::from_min_max(pos2(mid + 1.0, full.top()), full.max);
        let active_left = self.split.as_ref().is_some_and(|s| s.active_left);
        let (ar, or) = if active_left { (left, right) } else { (right, left) };
        let primary_id = self.tabs.get(self.active).map(|d| d.ed.id);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ar));
        self.editor(&mut c);
        // A Vim command can close or switch tabs while rendering the first pane.
        let Some(oi) = self.tabs.iter().position(|d| d.path == other).filter(|&i| i != self.active) else {
            return;
        };
        if self.split.is_none() {
            return;
        }
        let other_id = self.tabs[oi].ed.id;
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(or));
        if self.side_editor(&mut c, oi) {
            self.active = oi;
        }
        // Read focus after both panes have handled the pointer. A search
        // field or terminal can own the keyboard while a document stays active.
        if let Some(id) = crate::editor::visible_focus(ui) {
            if Some(id) == primary_id {
                focus_ring(ui, ar, 4., ACCENT());
            } else if id == other_id {
                focus_ring(ui, or, 4., ACCENT());
            }
        }
        // 中间的分隔线，可以拖动
        let handle = Rect::from_center_size(pos2(mid + 0.5, full.center().y), vec2(6.0, full.height()));
        let resp = ui.interact(handle, ui.id().with("split-handle"), Sense::drag());
        let hot = resp.hovered() || resp.dragged();
        ui.painter().vline(mid + 0.5, full.y_range(), st(1.0, if hot { ACCENT() } else { LINE() }));
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
            self.s.split_ratio = ((p.x - full.left()) / full.width()).clamp(0.2, 0.8);
        }
    }

    /// 分屏另一侧：只画编辑器（可以编辑），点进去就成为当前一侧。返回是否获得了焦点
    fn side_editor(&mut self, ui: &mut Ui, i: usize) -> bool {
        let rect = ui.available_rect_before_wrap();
        let status_h = 24.0;
        let area = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - status_h));
        let now = ui.input(|i| i.time);
        let sem = self.sem.clone();
        let (font_size, minimap) = (self.s.font_size, self.s.minimap && area.width() >= 520.);
        let vim_on = self.s.vim;
        let marks = self.mark_colors();
        let live_words = self.open_completion_words(i);
        let inactive = self.inactive_of(i, ui.ctx());
        let d = &mut self.tabs[i];
        let view = View {
            lang: d.lang,
            font_size,
            minimap,
            find: &[],
            find_cur: None,
            sem: sem.as_deref().filter(|_| d.lang == Lang::C || d.lang == Lang::Asm),
            live_words: &live_words,
            words: if d.lang == Lang::Json {
                &d.json_keys
            } else {
                self.index.as_ref().map_or(&[], |idx| idx.completion_words(d.lang))
            },
            git: &d.git_lines,
            big: d.buf.text.len() > 1_500_000,
            ghost: None,
            vim: vim_on,
            marks: &marks,
            inactive: &inactive,
            scope: None,
            if_block: None,
            wrap: self.s.wrap,
            show_ws: self.s.show_ws,
        };
        let out = d.ed.show(ui, area, &mut d.buf, &view);
        if out.changed {
            if self.lsp.is_some() {
                ui.ctx().request_repaint();
            }
            d.syms_stale = Some(now);
            d.edited_at = Some(now);
        }
        // 底部一条和主编辑器等高的文件名栏，两边状态栏对齐
        let sr = Rect::from_min_max(pos2(rect.left(), area.bottom()), rect.max);
        let p = ui.painter();
        p.rect_filled(sr, 0.0, BG1());
        p.hline(sr.x_range(), sr.top() + 0.5, st(1.0, LINE()));
        let name = format!("{}{}", d.rel, if d.dirty() { "  ●" } else { "" });
        p.text(pos2(sr.left() + 12.0, sr.center().y), Align2::LEFT_CENTER, name, FontId::proportional(11.5), TEXT3());
        if let Some((b, at)) = out.ctrl_click {
            if let Some((start, _, word)) = d.word_at(b) {
                let word = word.to_owned();
                self.active = i;
                self.goto_definition(&word, at, Some(start), now);
                return false;
            }
        }
        out.focused
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, BG1());
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, st(1.0, LINE()));
        let mut close = None;
        let mut activate = None;
        // Measure once so the list of open documents only takes space on overflow.
        let max_label = (bar.width() - 128.0).clamp(48.0, 210.0);
        let labels: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, doc)| {
                let name = if doc.virt {
                    doc.rel.clone()
                } else {
                    doc.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
                };
                let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(12.5), if i == self.active { TEXT() } else { TEXT2() });
                job.wrap = egui::text::TextWrapping::truncate_at_width(max_label);
                (name, ui.fonts(|f| f.layout_job(job)))
            })
            .collect();
        let overflow = self.tabs.len() > 1 && labels.iter().map(|(_, g)| g.size().x + 64.0).sum::<f32>() > bar.width();
        let mut viewport = bar;
        let reveal_id = ui.make_persistent_id("tab-reveal");
        if overflow {
            let menu_rect = Rect::from_min_max(pos2((bar.right() - 62.0).max(bar.left()), bar.top()), bar.max);
            viewport.max.x = menu_rect.left();
            let mut picker = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("tab-picker")
                    .max_rect(menu_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            picker.painter().vline(menu_rect.left(), menu_rect.y_range(), st(1.0, LINE()));
            picker.add_space(5.0);
            let button = picker.menu_button(format!("{} ▾", self.tabs.len()), |ui| {
                ui.set_width((ui.ctx().screen_rect().width() - 48.0).clamp(120.0, 380.0));
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (i, doc) in self.tabs.iter().enumerate() {
                        let text = if doc.ext_changed {
                            RichText::new(format!("!  {}", doc.rel)).color(WARN())
                        } else if doc.dirty() {
                            RichText::new(format!("●  {}", doc.rel)).color(WARN())
                        } else {
                            RichText::new(&doc.rel)
                        };
                        let row = egui::Button::new(text).truncate().selected(i == self.active).frame(false);
                        if ui.add_sized([ui.available_width(), 24.0], row).on_hover_text(&doc.rel).clicked() {
                            activate = Some(i);
                            ui.close_menu();
                        }
                    }
                });
            });
            button.response.on_hover_text(t("已打开的文件"));
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(viewport));
        child.shrink_clip_rect(viewport);
        // Keep keyboard/F1 navigation visible without fighting manual scrolling.
        let active_key = egui::Id::new((self.active, self.tabs.get(self.active).map(|d| &d.path), viewport.width().round() as i32));
        let reveal_active = ui.data_mut(|d| {
            let changed = d.get_temp::<egui::Id>(reveal_id) != Some(active_key);
            d.insert_temp(reveal_id, active_key);
            changed
        });
        let mut rects: Vec<Rect> = vec![];
        let mut drag_start = None;
        let mut menu: Option<(usize, u8)> = None;
        let mut cmp: Option<(usize, Option<usize>)> = None;
        let mut cmp_saved: Option<usize> = None;
        let mut cmp_head: Option<usize> = None;
        let split_other = self.split.as_ref().map(|s| s.other.clone());
        let focus = crate::editor::visible_focus(ui);
        egui::ScrollArea::horizontal()
            .id_salt("code-tabs")
            .min_scrolled_width(0.0)
            .animated(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut child, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (i, d) in self.tabs.iter().enumerate() {
                        let (name, g) = &labels[i];
                        let w = g.size().x + 64.0;
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click_and_drag());
                        rects.push(r);
                        if resp.drag_started() {
                            drag_start = Some(i);
                        }
                        let on = i == self.active;
                        if on && reveal_active && overflow {
                            resp.scroll_to_me(None);
                        }
                        let p = ui.painter();
                        let chip = r.shrink2(vec2(2., 3.));
                        let tab_focused = focus == Some(resp.id);
                        if on {
                            let editing = focus == Some(d.ed.id);
                            let mark = if editing { ACCENT() } else { LINE_HI().lerp_to_gamma(ACCENT(), 0.42) };
                            if glass_enabled() {
                                glass_surface(p, chip, 7., BG2(), editing);
                                if !tab_focused {
                                    p.hline(chip.x_range().shrink(9.), chip.bottom() - 0.5, st(1.5, mark));
                                }
                            } else {
                                p.rect_filled(r, 0.0, BG0());
                                p.rect_filled(r, 0.0, mark.gamma_multiply(0.075));
                                if !tab_focused {
                                    p.rect_filled(Rect::from_min_size(r.min + vec2(5.0, 0.0), vec2(w - 10.0, 2.5)), 1.0, mark);
                                }
                            }
                        } else if resp.hovered() {
                            p.rect_filled(r.shrink2(vec2(3.0, 4.0)), R_WIDGET, BG2());
                        }
                        if tab_focused {
                            focus_ring(ui, chip, 7., ACCENT());
                        }
                        p.vline(r.right() - 0.5, r.y_range().shrink(8.0), st(1.0, LINE()));
                        file_badge(p, pos2(r.left() + 16.0, r.center().y), name);
                        p.galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g.clone(), TEXT());
                        let xr = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(16.0, 16.0));
                        let xh = ui.rect_contains_pointer(xr);
                        if !tab_focused && split_other.as_ref() == Some(&d.path) {
                            // 分屏另一侧正在显示
                            p.hline(r.x_range().shrink(10.0), r.top() + 1.0, st(1.5, TEXT3()));
                        }
                        if d.ext_changed && !xh {
                            p.text(xr.center(), Align2::CENTER_CENTER, "!", FontId::proportional(14.0), WARN());
                        } else if d.dirty() && !xh {
                            p.circle_filled(xr.center(), 4.0, WARN());
                        } else if on || resp.hovered() {
                            if xh {
                                p.rect_filled(xr, 3.0, BG3());
                            }
                            draw_icon(p, xr.shrink(2.0), Icon::Close, if xh { TEXT() } else { TEXT3() });
                        }
                        if resp.clicked() {
                            if xh {
                                close = Some(i);
                            } else {
                                activate = Some(i);
                            }
                        }
                        if resp.middle_clicked() {
                            close = Some(i);
                        }
                        resp.on_hover_ui(|ui| {
                            ui.label(if xh { t("关闭标签页") } else { &d.rel });
                            if d.ext_changed {
                                ui.colored_label(WARN(), if d.missing { t("文件不存在") } else { t("外部修改") });
                            }
                            if d.dirty() {
                                ui.colored_label(WARN(), t("未保存"));
                            }
                        })
                        .context_menu(|ui| {
                            ui.set_min_width(180.0);
                            for (k, label) in [
                                (0u8, t("关闭")),
                                (1, t("关闭其他")),
                                (2, t("关闭右侧")),
                                (3, t("关闭已保存的")),
                                (7, t("重新打开关闭的文件")),
                                (4, t("向右拆分")),
                                (5, t("复制路径")),
                                (8, t("复制相对路径")),
                                (9, t("复制相对路径和行号")),
                                (6, t("在文件管理器中显示")),
                            ] {
                                if k == 7 {
                                    let keys = self.key_labels.get(&Act::ReopenTab).map_or("", String::as_str);
                                    if ui.add_enabled(!self.closed_tabs.is_empty(), egui::Button::new(label).shortcut_text(keys)).clicked() {
                                        menu = Some((i, k));
                                        ui.close_menu();
                                    }
                                    continue;
                                }
                                if d.virt && matches!(k, 8 | 9) {
                                    continue;
                                }
                                if k == 4 || k == 5 {
                                    ui.separator();
                                }
                                if ui.button(label).clicked() {
                                    menu = Some((i, k));
                                    ui.close_menu();
                                }
                                if k == 4 && !d.virt {
                                    ui.menu_button(t("与…比较"), |ui| {
                                        if d.dirty() && ui.button(t("已保存的版本")).clicked() {
                                            cmp_saved = Some(i);
                                            ui.close_menu();
                                        }
                                        if ui.button("Git HEAD").clicked() {
                                            cmp_head = Some(i);
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        for (j, o) in self.tabs.iter().enumerate() {
                                            if j != i && !o.virt {
                                                if ui.button(&o.rel).clicked() {
                                                    cmp = Some((i, Some(j)));
                                                    ui.close_menu();
                                                }
                                            }
                                        }
                                        if self.tabs.len() > 1 {
                                            ui.separator();
                                        }
                                        if ui.button(t("选择文件…")).clicked() {
                                            cmp = Some((i, None));
                                            ui.close_menu();
                                        }
                                    });
                                }
                            }
                        });
                    }
                });
            });
        // 拖动标签换位置：松手时按指针位置落到对应的空位
        if let Some(i) = drag_start {
            self.tab_drag = Some(i);
            // 拖出标签栏：交给工作台（拖到右边 = 拆分编辑器）
            if let (Some(d), Some(h)) = (self.tabs.get(i), ui.input(|i| i.pointer.press_origin())) {
                self.tab_out = Some((d.path.clone(), h));
            }
        }
        if let Some(from) = self.tab_drag {
            let ptr = ui.input(|i| i.pointer.interact_pos()).filter(|p| p.y < bar.bottom() + 30.0);
            if let (Some(p), Some(r)) = (ptr, rects.get(from)) {
                let to = rects.iter().position(|r| p.x < r.center().x).unwrap_or(rects.len()).min(rects.len());
                let to = if to > from { to - 1 } else { to };
                // 落点指示线
                let x = if to >= from { rects.get(to).map_or(r.right(), |r| r.right()) } else { rects[to].left() };
                ui.painter().vline(x, bar.y_range(), st(2.0, ACCENT()));
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if !ui.input(|i| i.pointer.any_down()) {
                    self.tab_drag = None;
                    if to != from {
                        let cur = self.tabs[self.active].path.clone();
                        let d = self.tabs.remove(from);
                        self.tabs.insert(to, d);
                        self.active = self.tabs.iter().position(|d| d.path == cur).unwrap_or(0);
                        self.sync_tabs();
                    }
                }
            } else if !ui.input(|i| i.pointer.any_down()) {
                self.tab_drag = None;
            }
        }
        if let Some(i) = activate {
            ui.data_mut(|d| d.remove::<egui::Id>(reveal_id));
            self.active = i;
            self.hover = None;
        }
        if let Some(i) = cmp_saved {
            self.compare_saved(i);
        }
        if let Some(i) = cmp_head {
            self.compare_head(i);
        }
        if let Some((i, j)) = cmp {
            let a = self.tabs[i].path.clone();
            let b = match j {
                Some(j) => Some(self.tabs[j].path.clone()),
                None => crate::diagnostics::file_dialog().set_title(t("选择要比较的文件")).pick_file(),
            };
            if let Some(b) = b {
                self.compare(&a, &b);
            }
        }
        if let Some((i, k)) = menu {
            match k {
                0 => close = Some(i),
                1 | 2 | 3 => {
                    let keep = self.tabs[i].path.clone();
                    let paths: Vec<(usize, PathBuf, bool)> = self.tabs.iter().enumerate().map(|(j, d)| (j, d.path.clone(), d.dirty())).collect();
                    for (j, p, dirty) in paths.into_iter().rev() {
                        let drop = match k {
                            1 => p != keep && !dirty,
                            2 => j > i && !dirty,
                            _ => !dirty,
                        };
                        if drop {
                            if let Some(pos) = self.tabs.iter().position(|d| d.path == p) {
                                self.close_tab(pos);
                            }
                        }
                    }
                }
                4 => {
                    // 当前文件放到右边
                    if i != self.active {
                        let other = self.tabs[self.active].path.clone();
                        self.active = i;
                        self.split = Some(Split {
                            other,
                            active_left: false,
                            last: self.tabs[i].path.clone(),
                        });
                    } else {
                        self.split = None;
                        self.toggle_split();
                    }
                }
                5 => ui.ctx().copy_text(self.tabs[i].path.to_string_lossy().to_string()),
                7 => self.reopen_tab(),
                8 | 9 => {
                    ui.ctx().copy_text(self.tabs[i].tab_reference(self.root.as_deref(), k == 9));
                    self.toast(t("已复制"), OK());
                }
                _ => reveal(&self.tabs[i].path),
            }
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
    }

    fn breadcrumbs(&mut self, ui: &mut Ui) {
        let Some(d) = self.tabs.get(self.active) else { return };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let path_bounds = Rect::from_min_max(r.min, pos2((r.right() - 228.0).max(r.left()), r.bottom()));
        let p = &ui.painter_at(path_bounds);
        ui.painter().rect_filled(r, 0.0, BG0());
        ui.interact(path_bounds, ui.id().with("full-path"), Sense::hover()).on_hover_text(&d.rel);
        let mut x = r.left() + 14.0;
        let font = FontId::proportional(12.0);
        let parts: Vec<&str> = if r.width() < 640.0 {
            vec![d.rel.rsplit('/').next().unwrap_or(&d.rel)]
        } else {
            d.rel.split('/').collect()
        };
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            if last {
                file_badge(p, pos2(x + 5.0, r.center().y), part);
                x += 14.0;
            }
            let g = p.layout_no_wrap(part.to_string(), font.clone(), if last { TEXT() } else { TEXT3() });
            let w = g.size().x;
            p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, TEXT());
            x += w + 6.0;
            if !last {
                chevron(p, pos2(x + 3.0, r.center().y), false, TEXT3());
                x += 14.0;
            }
        }
        // 当前所在的函数
        if let Some(s) = d
            .syms
            .iter()
            .filter(|s| matches!(s.kind, Kind::Func | Kind::Struct | Kind::Enum | Kind::Class))
            .rfind(|s| s.line as usize <= d.cursor.0)
        {
            chevron(p, pos2(x + 3.0, r.center().y), false, TEXT3());
            x += 14.0;
            kind_badge(p, pos2(x + 6.0, r.center().y), s.kind);
            p.text(pos2(x + 16.0, r.center().y), Align2::LEFT_CENTER, &s.name, FontId::new(12.0, FontFamily::Monospace), TEXT2());
        }
        // 右侧：后退前进、编辑开关
        let mut bx = r.right() - 10.0;
        let mut btn = |icon: Icon, tip: &str, active: bool, enabled: bool| -> bool {
            let br = Rect::from_center_size(pos2(bx - 14.0, r.center().y), vec2(28.0, 26.0));
            bx -= 30.0;
            let resp = ui.interact(br, ui.id().with(("bc", tip)), Sense::click());
            let p = ui.painter();
            if (resp.hovered() && enabled) || active {
                p.rect_filled(br, 4.0, if active { ACCENT().gamma_multiply(0.15) } else { BG3() });
            }
            draw_icon(
                p,
                br.shrink2(vec2(4.0, 3.0)),
                icon,
                if !enabled {
                    TEXT3().gamma_multiply(0.5)
                } else if active {
                    ACCENT()
                } else {
                    TEXT2()
                },
            );
            resp.on_hover_text(tip).clicked() && enabled
        };
        let (nb, nf) = (!self.back.is_empty(), !self.fwd.is_empty());
        let rel_on = self.relations;
        let ctx_on = self.context_shown;
        let fits = self.context_limit(ui.available_height(), true).is_some();
        let split_on = self.split.is_some();
        let sp = btn(Icon::Split, t("拆分编辑器"), split_on, true);
        let rel = btn(Icon::Relations, t("调用关系"), rel_on, true);
        let cx = btn(Icon::Context, if fits { t("上下文窗口") } else { t("增大代码区域后可显示上下文窗口") }, ctx_on, fits);
        let f = btn(Icon::Forward, t("前进  Alt+→"), false, nf);
        let b = btn(Icon::Back, t("后退  Alt+←"), false, nb);
        // 特殊查看器和原文之间切换
        let p = ui.painter();
        let toggle = match self.tabs.get(self.active).map(|d| (&d.special, d.buf.text.is_empty(), d.show_special, d.md_split)) {
            // Markdown 三种：预览 → 分屏 → 原文
            Some((Some(Special::Md(_)), false, show, split)) => Some(if show {
                t("分屏")
            } else if split {
                t("原文")
            } else {
                t("预览")
            }),
            Some((Some(sp), false, show, _)) => Some(if show { t("原文") } else { sp.label() }),
            _ => None,
        };
        if let Some(label) = toggle {
            let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(11.5), ACCENT());
            let br = Rect::from_min_max(pos2(bx - g.size().x - 20.0, r.center().y - 10.0), pos2(bx - 4.0, r.center().y + 10.0));
            let resp = ui.interact(br, ui.id().with("bc-special"), Sense::click());
            ui.painter()
                .rect_filled(br, 10.0, if resp.hovered() { ACCENT().gamma_multiply(0.22) } else { ACCENT().gamma_multiply(0.12) });
            ui.painter().galley(br.center() - g.size() / 2.0, g, ACCENT());
            if resp.on_hover_text(t("切换显示方式")).clicked() {
                if let Some(d) = self.tabs.get_mut(self.active) {
                    if matches!(d.special, Some(Special::Md(_))) {
                        (d.show_special, d.md_split) = match (d.show_special, d.md_split) {
                            (true, _) => (false, true),
                            (false, true) => (false, false),
                            _ => (true, false),
                        };
                    } else {
                        d.show_special = !d.show_special;
                    }
                }
            }
        }
        if sp {
            self.toggle_split();
        }
        if rel {
            self.relations = !self.relations;
            self.compact_relations = self.relations;
        }
        if cx {
            self.toggle_context_window();
        }
        if b {
            self.nav(true);
        }
        if f {
            self.nav(false);
        }
    }

    // ------------------------------------------------------------ 编辑器

    fn editor(&mut self, ui: &mut Ui) {
        let active = self.active;
        if self.tabs.get(active).is_none() {
            return;
        }
        let mut full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        let idx = self.index.clone();
        let sem = self.sem.clone();
        let now = ui.input(|i| i.time);
        if self.tabs[active].show_special {
            let d = &mut self.tabs[active];
            if let Some(sp) = d.special.as_mut() {
                sp.sync(&d.buf.text, d.buf.ver);
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink2(vec2(14.0, 0.0))));
                let evt = sp.ui(&mut c);
                self.handle_bin_evt(evt, ui.input(|i| i.pointer.hover_pos()).unwrap_or(full.center()), now);
                return;
            }
        }
        // Markdown 分屏：右半边预览，跟着编辑器滚动
        let d = &mut self.tabs[active];
        if d.md_split {
            if let Some(sp @ Special::Md(_)) = d.special.as_mut() {
                let pr = Rect::from_min_max(pos2(full.center().x, full.top()), full.max);
                sp.sync(&d.buf.text, d.buf.ver);
                sp.sync_line(d.ed.top_line);
                ui.painter().vline(pr.left(), pr.y_range(), st(1.0, LINE()));
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(pr.shrink2(vec2(12.0, 0.0))).id_salt("md-split"));
                c.set_clip_rect(pr);
                let evt = sp.ui(&mut c);
                full.max.x = pr.left() - 1.0;
                self.handle_bin_evt(evt, full.center(), now);
            } else {
                d.md_split = false;
            }
        }
        let status_h = 24.0;
        let area = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - status_h));
        let status_rect = Rect::from_min_max(pos2(full.left(), area.bottom()), full.max);
        let marks = self.mark_colors();
        let live_words = self.open_completion_words(active);
        let inactive = self.inactive_of(active, ui.ctx());
        let (scope, if_block) = self.scopes_of(active);
        let d = &mut self.tabs[active];
        d.ed.doc_hook = d.lang == Lang::C;

        // 待跳转：设置光标/选区，并滚到那一行
        if let Some((line, sel)) = d.goto.take() {
            let (a, b) = sel.unwrap_or_else(|| {
                let s = d.buf.start(line);
                (s, s)
            });
            d.ed.select(a, b);
            d.ed.focus_req = true;
        }
        // 输入片段前缀后按 Tab 展开
        if !d.ed.has_completion() && d.ed.sels.len() == 1 && d.ed.primary_sel().empty() && ui.memory(|m| m.has_focus(d.ed.id)) && ui.input(|i| i.key_pressed(Key::Tab) && i.modifiers.is_none()) {
            let h = d.ed.head();
            let ls = d.buf.start(d.buf.line_of(h));
            let n: usize = d.buf.text[ls..h].chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').map(char::len_utf8).sum();
            let w = &d.buf.text[h - n..h];
            if let Some(sn) = self.snippets.iter().find(|s| !w.is_empty() && s.prefix == w && snippets::applies(s, d.lang)).cloned() {
                ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
                insert_snippet(d, h - n..h, &sn, now);
            }
        }
        let ghost = if self.pending_blame.as_ref().is_some_and(|b| b.path == d.path && b.line == d.cursor.0 && b.version == d.buf.ver) {
            Some((t("正在读取提交…").to_string(), false))
        } else if self.s.inline_blame && d.ed.sels.len() == 1 && ui.memory(|m| m.has_focus(d.ed.id)) {
            Self::blame_text(d)
        } else {
            None
        };
        let (hits, find_cur) = match &self.find {
            Some(f) => (f.hits.clone(), Some(f.cur)),
            None => (vec![], None),
        };
        let view = View {
            lang: d.lang,
            font_size: self.s.font_size,
            minimap: self.s.minimap && area.width() >= 520.,
            find: &hits,
            find_cur,
            sem: sem.as_deref().filter(|_| d.lang == Lang::C || d.lang == Lang::Asm),
            live_words: &live_words,
            words: if d.lang == Lang::Json {
                &d.json_keys
            } else {
                self.index.as_ref().map_or(&[], |idx| idx.completion_words(d.lang))
            },
            git: &d.git_lines,
            big: d.buf.text.len() > 1_500_000,
            ghost: ghost.as_ref().map(|(g, clickable)| (d.cursor.0, g.as_str(), *clickable)),
            vim: self.s.vim,
            marks: &marks,
            inactive: &inactive,
            scope,
            if_block,
            wrap: self.s.wrap,
            show_ws: self.s.show_ws,
        };
        let out = d.ed.show(ui, area, &mut d.buf, &view);
        if out.changed {
            if self.lsp.is_some() {
                ui.ctx().request_repaint();
            }
            d.syms_stale = Some(now);
            d.edited_at = Some(now);
            self.find = self.find.take().map(|mut f| {
                f.focus = false;
                f
            });
        }
        let h = d.ed.head();
        let l = d.buf.line_of(h);
        d.cursor = (l, d.buf.line(l)[..h - d.buf.start(l)].chars().count());
        let lang = d.lang;
        if out.blame_clicked && !out.changed {
            self.request_blame(ui.ctx());
        }
        if out.changed && self.find.is_some() {
            self.update_find();
        }
        // Commands such as :q can invalidate the document used to render this frame.
        if let Some(c) = out.vim_cmd {
            self.vim_command(&c, now);
            ui.ctx().request_repaint();
            return;
        }
        // ---- 悬浮 / Ctrl+点击
        let mut want_def: Option<(String, egui::Pos2, Option<usize>)> = None;
        let d = &self.tabs[active];
        if let Some((b, at)) = out.ctrl_click {
            if let Some((start, _, w)) = d.word_at(b) {
                want_def = Some((w.to_string(), at, Some(start)));
            } else if let Some((s, e)) = d.buf.token_at(b).filter(|(s, _)| d.buf.text[*s..].starts_with(|c: char| c.is_ascii_digit())) {
                let lit = d.buf.text[s..e].to_string();
                let v = cindex::eval(&lit);
                self.events.push(CodeEvt::BitCalc(lit, v));
            }
        }
        if let Some((s, e, r)) = out.hover.filter(|_| !self.gen.menu_open) {
            let w = d.buf.text[s..e].to_string();
            match &self.hover {
                Some(h) if h.at == s && h.word == w => {}
                _ => self.hover = Some(Hover { word: w, at: s, since: now, rect: r }),
            }
        } else {
            self.hover = None;
        }
        let mut hover_def: Option<(String, egui::Pos2, Option<usize>)> = None;
        let num = self.hover.as_ref().filter(|h| h.word.starts_with(|c: char| c.is_ascii_digit()));
        if let Some(h) = num {
            if now - h.since > 0.35 && !ui.input(|i| i.pointer.any_down()) {
                if self.reg_hover(ui.ctx(), &self.tabs[active], h) {
                } else if let Some(v) = cindex::eval(&h.word) {
                    egui::show_tooltip_at(
                        ui.ctx(),
                        egui::LayerId::new(egui::Order::Foreground, egui::Id::new("hover-layer")),
                        egui::Id::new(("num-hover", h.at)),
                        h.rect.left_bottom() + vec2(0.0, 4.0),
                        |ui| {
                            crate::tools::number_card(ui, v);
                            ui.add_space(2.0);
                            ui.label(RichText::new(t("Ctrl+点击 在位域计算器中打开")).small().color(ACCENT().gamma_multiply(0.8)));
                        },
                    );
                }
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
            }
        } else if let Some(h) = &self.hover {
            let reg = self.svd.as_ref().filter(|_| lang.is_code()).and_then(|dev| {
                let before = &self.tabs[active].buf.text[..h.at];
                let b = before.trim_end();
                let b = b.strip_suffix("->").or_else(|| b.strip_suffix('.'))?.trim_end();
                let start = b.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |p| p + 1);
                let (p, r) = dev.find(&b[start..], &h.word)?;
                Some((p.clone(), r.clone()))
            });
            if let Some((p, r)) = reg {
                if now - h.since > 0.35 && !ui.input(|i| i.pointer.any_down()) {
                    egui::show_tooltip_at(
                        ui.ctx(),
                        egui::LayerId::new(egui::Order::Foreground, egui::Id::new("hover-layer")),
                        egui::Id::new(("svd-hover", h.at)),
                        h.rect.left_bottom() + vec2(0.0, 4.0),
                        |ui| svd_card(ui, &p, &r),
                    );
                } else {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
                }
            } else if lang.is_code() && now - h.since > 0.35 && !ui.input(|i| i.pointer.any_down() || i.modifiers.command) {
                if self.reg_hover(ui.ctx(), &self.tabs[active], h) {
                } else if let Some(go) = hover_card(ui.ctx(), &h.word, h.rect, idx.as_deref(), &self.tabs[active]) {
                    let b = (go == h.word).then_some(h.at);
                    hover_def = Some((go, h.rect.left_bottom(), b));
                }
            } else if lang.is_code() {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
            }
        }

        // ---- 查找浮层
        let mini_w = if self.s.minimap && area.width() >= 520. { 72.0 } else { 0.0 };
        self.find_bar(ui, Rect::from_min_max(area.min, pos2(area.right() - mini_w - 10.0, area.bottom())));

        // ---- 状态行
        let d = &self.tabs[active];
        let n_lines = d.buf.lines();
        let sp = ui.painter_at(status_rect);
        sp.rect_filled(status_rect, 0.0, BG1());
        sp.hline(status_rect.x_range(), status_rect.top() + 0.5, st(1.0, LINE()));
        let mut items: Vec<(String, Color32)> = vec![
            (tf("行 {}，列 {}", &[&(d.cursor.0 + 1), &(d.cursor.1 + 1)]), TEXT2()),
            (
                if d.gbk {
                    "GBK".into()
                } else if d.bom {
                    "UTF-8 BOM".into()
                } else {
                    "UTF-8".into()
                },
                TEXT3(),
            ),
            (if d.crlf { "CRLF".into() } else { "LF".into() }, TEXT3()),
            (t(d.lang.name()).to_string(), TEXT3()),
            (format!("{} {}", n_lines, t("行")), TEXT3()),
        ];
        let chip = self.chip_label();
        if let Some(c) = &chip {
            items.insert(0, (c.clone(), if self.svd.is_some() { TEXT2() } else { TEXT3() }));
        }
        let nsel = d.ed.sels.len();
        if nsel > 1 {
            items.insert(1, (tf("{} 个光标", &[&nsel]), ACCENT()));
        } else {
            let sel = d.ed.primary_sel();
            if !sel.empty() {
                let txt = &d.buf.text[sel.range()];
                items.insert(1, (tf("已选 {} 字", &[&txt.chars().count()]), TEXT2()));
            }
        }
        if d.dirty() {
            items.insert(0, (t("未保存").to_string(), WARN()));
        }
        if d.format_job.is_some() {
            items.insert(0, (t("正在整理…").to_string(), ACCENT()));
        }
        if let Some(vm) = &d.ed.vim {
            let insert = vm.mode == crate::vim::Mode::Insert;
            items.insert(0, (vm.status(), if insert { OK() } else { ACCENT() }));
        }
        let mut x = status_rect.right() - 12.0;
        let (mut enc_r, mut eol_r, mut chip_r) = (Rect::NOTHING, Rect::NOTHING, Rect::NOTHING);
        // Preserve in-progress edits and cursor information first. The index
        // summary and optional file metadata must not overlap on small panes.
        let gap = if status_rect.width() < 480. { 9. } else { 18. };
        let available = (status_rect.width() - 24.).max(0.);
        let mut used = 0.;
        let mut visible = vec![];
        for (s, c) in &items {
            let g = sp.layout_no_wrap(s.clone(), FontId::proportional(11.5), *c);
            if used + g.size().x > available {
                break;
            }
            used += g.size().x + gap;
            visible.push((s, c, g));
        }
        for (s, c, g) in visible.into_iter().rev() {
            x -= g.size().x;
            let r = Rect::from_min_size(pos2(x, status_rect.center().y - g.size().y / 2.0), g.size());
            if s == "GBK" || s.starts_with("UTF-8") {
                enc_r = r;
            } else if s == "LF" || s == "CRLF" {
                eol_r = r;
            } else if chip.as_ref() == Some(s) {
                chip_r = r;
            }
            sp.galley(r.min, g, *c);
            x -= gap;
        }
        if d.textual() && enc_r.is_positive() && eol_r.is_positive() {
            self.status_menus(ui, enc_r, eol_r);
        }
        if chip_r.is_positive() {
            let r = ui.interact(chip_r.expand(3.0), egui::Id::new("st-chip"), Sense::click()).on_hover_text(self.chip_hint());
            if r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if r.clicked() {
                self.open_regs();
            }
        }
        let idx_text = if let Some(status) = self.semantic_status() {
            status
        } else if let Some(pg) = &self.index_prog {
            (tf("正在建立索引… {} 个文件", &[&pg.files.load(Ordering::Relaxed)]), ACCENT())
        } else if let Some(i) = &self.index {
            let s = tf("索引：{} 个符号，{} 个文件", &[&i.syms.len(), &i.files.len()]);

            (s, TEXT3())
        } else {
            (String::new(), TEXT3())
        };
        let width = x - status_rect.left() - 12.;
        if width > 55. {
            let mut job = egui::text::LayoutJob::simple_singleline(idx_text.0.clone(), FontId::proportional(11.5), idx_text.1);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            let galley = sp.layout_job(job);
            let pos = pos2(status_rect.left() + 12., status_rect.center().y - galley.size().y * 0.5);
            if ui
                .interact(Rect::from_min_size(pos, galley.size()), ui.id().with("index-status"), Sense::click())
                .on_hover_text(idx_text.0)
                .clicked()
            {
                self.show_problems();
            }
            sp.galley(pos, galley, idx_text.1);
        }

        if let Some((w, at, b)) = want_def.or(hover_def) {
            self.hover = None;
            self.goto_definition(&w, at, b, now);
        }
        self.track_position(out.changed);
        if let Some(l) = out.doc_comment {
            self.doc_comment_at(l, now);
        }
        // 右键菜单
        if let Some(resp) = out.menu {
            let labels = std::mem::take(&mut self.key_labels);
            let lab = |a: Act| labels.get(&a).cloned().unwrap_or_default();
            let mut picked = None;
            let mut shown = false;
            resp.context_menu(|ui| {
                shown = true;
                picked = self.editor_menu(ui, &lab);
            });
            self.gen.menu_open = shown;
            self.key_labels = labels;
            if let Some(a) = picked {
                self.shortcuts(ui.ctx(), &[a]);
            }
        }
    }

    fn find_bar(&mut self, ui: &mut Ui, text_rect: Rect) {
        let now = ui.input(|i| i.time);
        let preview = self.find_preview();
        let Some(f) = self.find.as_mut() else { return };
        let w = 470.0;
        let pos = pos2(text_rect.right() - w - 20.0, text_rect.top() + 6.0);
        let mut changed = false;
        let mut step: Option<bool> = None;
        let mut close = false;
        let mut do_replace: Option<bool> = None;
        let mut to_editor = false;
        let vim = self.s.vim;
        egui::Area::new(egui::Id::new("code-find")).fixed_pos(pos).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(BG2())
                .stroke(st(1.0, LINE_HI()))
                .corner_radius(R_CARD)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 4],
                    blur: 16,
                    spread: 0,
                    color: shade(150),
                })
                .inner_margin(egui::Margin::symmetric(6, 5))
                .show(ui, |ui| {
                    ui.set_width(w);
                    ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
                    ui.horizontal(|ui| {
                        // 展开 / 收起替换行
                        let (r, resp) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::click());
                        let c = if resp.hovered() { TEXT() } else { TEXT3() };
                        let m = r.center();
                        let pts = if f.replace {
                            vec![m + vec2(-3.5, -1.5), m + vec2(0.0, 2.0), m + vec2(3.5, -1.5)]
                        } else {
                            vec![m + vec2(-1.5, -3.5), m + vec2(2.0, 0.0), m + vec2(-1.5, 3.5)]
                        };
                        ui.painter().add(Shape::line(pts, st(1.3, c)));
                        if resp.on_hover_text(t("切换替换  Ctrl+H")).clicked() {
                            f.replace = !f.replace;
                            f.focus_repl = f.replace;
                        }
                        ui.add_space(2.0);
                        let te = ui.add_sized(
                            vec2(200.0, 24.0),
                            egui::TextEdit::singleline(&mut f.pat.q)
                                .hint_text(t("查找"))
                                .margin(vec2(6.0, 3.0))
                                .text_color(if f.err.is_some() { ERR() } else { TEXT() }),
                        );
                        if f.focus {
                            te.request_focus();
                            f.focus = false;
                        }
                        changed |= te.changed();
                        if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            if vim {
                                // Vim 的 /：回车就停在当前匹配，回到编辑器，之后用 n / N 跳
                                to_editor = true;
                            } else {
                                step = Some(ui.input(|i| i.modifiers.shift));
                                te.request_focus();
                            }
                        }
                        ui.add_space(2.0);
                        changed |= small_toggle(ui, &mut f.pat.case, "Aa", t("区分大小写"));
                        changed |= small_toggle(ui, &mut f.pat.word, "ab", t("全字匹配"));
                        changed |= small_toggle(ui, &mut f.pat.regex, ".*", t("正则表达式"));
                        ui.add_space(4.0);
                        let n = f.hits.len();
                        let (label, col) = if let Some(e) = &f.err {
                            let _ = e;
                            (t("正则有误").to_string(), ERR())
                        } else if f.pat.q.is_empty() {
                            (String::new(), TEXT2())
                        } else if n == 0 {
                            (t("无结果").to_string(), ERR())
                        } else {
                            (format!("{}/{}", f.cur + 1, n), TEXT2())
                        };
                        let lr = ui.add_sized(vec2(64.0, 24.0), egui::Label::new(RichText::new(label).small().color(col)).truncate());
                        if let Some(e) = &f.err {
                            lr.on_hover_text(e.as_str());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, Icon::Close, t("关闭  Esc"), false).clicked() {
                                close = true;
                            }
                            if icon_button(ui, Icon::Forward, t("下一个  Enter"), false).clicked() {
                                step = Some(false);
                            }
                            if icon_button(ui, Icon::Back, t("上一个  Shift+Enter"), false).clicked() {
                                step = Some(true);
                            }
                        });
                    });
                    if f.replace {
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            let te = ui.add_sized(
                                vec2(200.0, 24.0),
                                egui::TextEdit::singleline(&mut f.repl)
                                    .hint_text(if f.pat.regex { t("替换（$1 引用分组）") } else { t("替换") })
                                    .margin(vec2(6.0, 3.0)),
                            );
                            if f.focus_repl {
                                te.request_focus();
                                f.focus_repl = false;
                            }
                            if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                do_replace = Some(ui.input(|i| i.modifiers.command));
                                te.request_focus();
                            }
                            ui.add_space(4.0);
                            let has = !f.hits.is_empty();
                            if ui.add_enabled_ui(has, |ui| icon_button(ui, Icon::Replace, t("替换当前  Enter"), false)).inner.clicked() {
                                do_replace = Some(false);
                            }
                            let b = egui::Button::new(RichText::new(t("全部替换")).size(12.0).color(TEXT2()))
                                .fill(BG3())
                                .corner_radius(R_WIDGET)
                                .min_size(vec2(0.0, 24.0));
                            if ui.add_enabled(has, b).on_hover_text(t("Ctrl+Enter；可以 Ctrl+Z 一次撤销")).clicked() {
                                do_replace = Some(true);
                            }
                        });
                        // 预览：当前项替换前后
                        if let Some((old, new)) = &preview {
                            ui.horizontal(|ui| {
                                ui.add_space(22.0);
                                let mono = FontId::new(11.5, FontFamily::Monospace);
                                ui.label(RichText::new(old).font(mono.clone()).color(ERR()).strikethrough());
                                ui.label(RichText::new("→").size(11.0).color(TEXT3()));
                                ui.label(RichText::new(new).font(mono).color(OK()));
                            });
                        }
                    }
                });
        });
        if close {
            self.find = None;
            return;
        }
        if changed {
            self.update_find();
            if let Some(f) = &self.find {
                if let Some(&(h, e)) = f.hits.get(f.cur) {
                    if let Some(d) = self.tabs.get_mut(self.active) {
                        d.ed.select(h, e);
                    }
                }
            }
        }
        if to_editor {
            if let Some(d) = self.tabs.get_mut(self.active) {
                let a = d.ed.primary_sel().min();
                d.ed.select(a, a);
                d.ed.focus_req = true;
            }
        }
        if let Some(b) = step {
            self.find_step(b);
            if let Some(f) = self.find.as_mut() {
                f.focus = true;
            }
        }
        if let Some(all) = do_replace {
            let n = self.replace(all, now);
            if all && n > 0 {
                self.toast(tf("已替换 {} 处", &[&n]), OK());
            }
        }
    }

    /// 当前匹配替换前后的文字（替换行打开、有替换内容时）
    fn find_preview(&self) -> Option<(String, String)> {
        let f = self.find.as_ref()?;
        let d = self.tabs.get(self.active)?;
        if !f.replace || f.repl.is_empty() {
            return None;
        }
        let &(a, b) = f.hits.get(f.cur)?;
        let re = f.pat.compile().ok()?;
        let new = f.pat.replacement(&re, &d.buf.text, (a, b), &f.repl);
        let clip = |s: &str| {
            let s = s.replace('\n', "⏎");
            if s.chars().count() > 40 {
                format!("{}…", s.chars().take(40).collect::<String>())
            } else {
                s
            }
        };
        Some((clip(&d.buf.text[a..b]), clip(&new)))
    }

    // ------------------------------------------------------------ 快速打开 / 定义选择

    fn quick_open(&mut self, ctx: &egui::Context) {
        let Some(qk) = self.quick.as_mut() else { return };
        let mode = match qk.q.chars().next() {
            Some('@') => QuickMode::FileSymbols,
            Some('#') => QuickMode::Symbols,
            Some(':') => QuickMode::Line,
            Some('!') => QuickMode::Snippets,
            Some('<') => QuickMode::History,
            _ => QuickMode::Files,
        };
        let q = qk.q.trim_start_matches(['@', '#', ':', '!', '<']).trim().to_string();
        // 候选项：(主文字, 副文字, 打开目标)
        let mut items: Vec<(String, String, Option<Kind>, PathBuf, Option<u32>)> = vec![];
        let root = self.root.clone().unwrap_or_default();
        match mode {
            QuickMode::Files => {
                if let Some(idx) = &self.index {
                    let mut v: Vec<(i32, &PathBuf)> = idx.files.iter().filter_map(|f| cindex::fuzzy(&f.to_string_lossy(), &q).map(|s| (s, f))).collect();
                    v.sort_by(|a, b| b.0.cmp(&a.0));
                    for (_, f) in v.into_iter().take(50) {
                        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        items.push((name, f.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(), None, root.join(f), None));
                    }
                }
            }
            QuickMode::Symbols => {
                if let Some(idx) = &self.index {
                    let ql = q.to_lowercase();
                    let mut v: Vec<(i32, &Sym)> = idx
                        .syms
                        .iter()
                        .filter(|_| !ql.is_empty())
                        .filter_map(|s| cindex::fuzzy(&s.name, &ql).map(|sc| (sc + if s.name.to_lowercase() == ql { 1000 } else { 0 }, s)))
                        .collect();
                    v.sort_by(|a, b| b.0.cmp(&a.0));
                    for (_, s) in v.into_iter().take(60) {
                        let p = idx.path_of(s);
                        let rel = p.strip_prefix(&root).unwrap_or(p).to_string_lossy().to_string();
                        items.push((s.name.clone(), format!("{}:{}", rel, s.line + 1), Some(s.kind), p.to_path_buf(), Some(s.line)));
                    }
                }
            }
            QuickMode::FileSymbols => {
                if let Some(d) = self.tabs.get(self.active) {
                    let ql = q.to_lowercase();
                    for s in d.syms.iter().filter(|s| s.kind != Kind::EnumConst && (ql.is_empty() || s.name.to_lowercase().contains(&ql))).take(200) {
                        items.push((s.name.clone(), format!("{} {}", t("行"), s.line + 1), Some(s.kind), d.path.clone(), Some(s.line)));
                    }
                }
            }
            QuickMode::Snippets => {
                if let Some(d) = self.tabs.get(self.active) {
                    let ql = q.to_lowercase();
                    for (i, s) in self.snippets.iter().enumerate() {
                        if snippets::applies(s, d.lang) && (ql.is_empty() || s.prefix.to_lowercase().contains(&ql) || s.name.to_lowercase().contains(&ql)) {
                            items.push((s.prefix.clone(), s.name.clone(), None, PathBuf::new(), Some(i as u32)));
                        }
                    }
                }
            }
            QuickMode::History => {
                // 后退栈（最近的在前）+ 前进栈
                let ql = q.to_lowercase();
                let mut seen = HashSet::new();
                for (p, l) in self.back.iter().rev().chain(self.fwd.iter().rev()) {
                    if !seen.insert((p.clone(), *l)) {
                        continue;
                    }
                    let rel = p.strip_prefix(&root).unwrap_or(p).to_string_lossy().replace('\\', "/");
                    let text = self
                        .tabs
                        .iter()
                        .find(|d| d.path == *p)
                        .map(|d| d.buf.line((*l).min(d.buf.lines().saturating_sub(1))).trim().to_string())
                        .unwrap_or_default();
                    let main = format!("{}:{}", rel, l + 1);
                    if !ql.is_empty() && !main.to_lowercase().contains(&ql) && !text.to_lowercase().contains(&ql) {
                        continue;
                    }
                    let text: String = text.chars().take(80).collect();
                    items.push((main, text, None, p.clone(), Some(*l as u32)));
                    if items.len() >= 60 {
                        break;
                    }
                }
            }
            QuickMode::Line => {
                if let (Some(d), Ok(n)) = (self.tabs.get(self.active), q.parse::<usize>()) {
                    items.push((tf("跳到第 {} 行", &[&n]), String::new(), None, d.path.clone(), Some(n.saturating_sub(1) as u32)));
                }
            }
        }
        let qk = self.quick.as_mut().unwrap();
        qk.sel = qk.sel.min(items.len().saturating_sub(1));
        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if up {
            qk.sel = qk.sel.saturating_sub(1);
        }
        if down && qk.sel + 1 < items.len() {
            qk.sel += 1;
        }
        let mut chosen = if enter { items.get(qk.sel).cloned() } else { None };
        let screen = ctx.screen_rect();
        let w = 620.0f32.min(screen.width() - 40.0);
        egui::Area::new(egui::Id::new("quick-open"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(screen.center().x - w / 2.0, screen.top() + 60.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(BG2())
                    .stroke(st(1.0, ACCENT().gamma_multiply(0.4)))
                    .corner_radius(CornerRadius::same(10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 40,
                        spread: 0,
                        color: shade(200),
                    })
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(w);
                        let hint = match mode {
                            QuickMode::Files => t("输入文件名（@ 当前文件符号，# 全部符号，: 行号）"),
                            QuickMode::Symbols => t("搜索整个工作区的函数、宏、类型"),
                            QuickMode::FileSymbols => t("当前文件里的符号"),
                            QuickMode::Line => t("输入行号"),
                            QuickMode::Snippets => t("搜索代码片段（输入前缀后按 Tab 也能展开）"),
                            QuickMode::History => t("导航历史：最近跳转过的位置"),
                        };
                        let te = ui.add_sized(
                            vec2(w, 32.0),
                            egui::TextEdit::singleline(&mut qk.q).hint_text(hint).font(FontId::proportional(15.0)).margin(vec2(10.0, 6.0)),
                        );
                        if qk.focus {
                            te.request_focus();
                            qk.focus = false;
                        }
                        if te.changed() {
                            qk.sel = 0;
                        }
                        ui.add_space(6.0);
                        if items.is_empty() {
                            let msg = if self.index.is_none() && !matches!(mode, QuickMode::Line | QuickMode::FileSymbols | QuickMode::History) {
                                t("正在建立索引…")
                            } else {
                                t("没有匹配项")
                            };
                            ui.label(RichText::new(msg).color(TEXT3()));
                        }
                        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (i, it) in items.iter().enumerate() {
                                let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                                let on = i == qk.sel;
                                let p = ui.painter();
                                if on {
                                    p.rect_filled(r, CornerRadius::same(6), ACCENT().gamma_multiply(0.14));
                                    if up || down {
                                        ui.scroll_to_rect(r, None);
                                    }
                                } else if resp.hovered() {
                                    p.rect_filled(r, CornerRadius::same(6), BG3());
                                }
                                match it.2 {
                                    Some(k) => kind_badge(p, pos2(r.left() + 16.0, r.center().y), k),
                                    None if mode == QuickMode::Snippets => {
                                        p.text(pos2(r.left() + 16.0, r.center().y), Align2::CENTER_CENTER, "{ }", FontId::monospace(11.0), VIOLET());
                                    }
                                    None => file_badge(p, pos2(r.left() + 16.0, r.center().y), &it.0),
                                }
                                let g = p.layout_no_wrap(it.0.clone(), FontId::new(13.5, if it.2.is_some() { FontFamily::Monospace } else { FontFamily::Proportional }), TEXT());
                                let gw = g.size().x;
                                p.galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, TEXT());
                                p.text(pos2(r.left() + 44.0 + gw, r.center().y), Align2::LEFT_CENTER, &it.1, FontId::proportional(12.0), TEXT3());
                                if resp.clicked() {
                                    chosen = Some(it.clone());
                                }
                            }
                        });
                    });
            });
        if let Some((name, _, kind, path, line)) = chosen {
            self.quick = None;
            if mode == QuickMode::Snippets {
                let now = ctx.input(|i| i.time);
                if let (Some(sn), Some(d)) = (line.and_then(|i| self.snippets.get(i as usize)).cloned(), self.tabs.get_mut(self.active)) {
                    let s = d.ed.primary_sel();
                    insert_snippet(d, s.min()..s.max(), &sn, now);
                    d.ed.focus_req = true;
                }
                return;
            }
            match (kind, line) {
                (Some(_), Some(l)) => self.open_at_word(&path, l as usize, &name),
                (None, Some(l)) => {
                    self.open_file(&path, None);
                    self.goto_line(l as usize);
                }
                _ => self.open_file(&path, None),
            }
        }
    }

    fn pick_popup(&mut self, ctx: &egui::Context) {
        let Some((word, defs, at)) = self.pick.clone() else { return };
        let root = self.root.clone().unwrap_or_default();
        let mut chosen = None;
        let r = egui::Area::new(egui::Id::new("def-pick"))
            .order(egui::Order::Foreground)
            .fixed_pos(at + vec2(0.0, 4.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(BG2())
                    .stroke(st(1.0, LINE_HI()))
                    .corner_radius(R_CARD)
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 24,
                        spread: 0,
                        color: shade(180),
                    })
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(tf("{} 有 {} 处定义", &[&word, &defs.len()])).font(FontId::new(12.0, bold())).color(TEXT2()));
                        ui.add_space(4.0);
                        for (i, (p, l, k, sig)) in defs.iter().enumerate() {
                            let rel = p.strip_prefix(&root).unwrap_or(p).to_string_lossy().to_string();
                            let resp = ui
                                .add(egui::Button::new(RichText::new(format!("{k}  {rel}:{}", l + 1)).color(ACCENT())).frame(false))
                                .on_hover_text(sig);
                            ui.label(RichText::new(sig.lines().next().unwrap_or("")).font(FontId::new(11.5, FontFamily::Monospace)).color(TEXT3()));
                            if resp.clicked() {
                                chosen = Some(i);
                            }
                            ui.add_space(2.0);
                        }
                    });
            });
        if r.response.clicked_elsewhere() {
            self.pick = None;
        }
        if let Some(i) = chosen {
            let (p, l, _, _) = defs[i].clone();
            self.pick = None;
            self.open_at_word(&p, l as usize, &word);
        }
    }
}

// ---------------------------------------------------------------- 悬浮卡片

/// 显示符号信息；宏会展开并尽量算出数值。返回 Some(word) 表示用户点了"跳转"
/// 悬停寄存器时的卡片：地址、复位值、说明和位域
fn svd_card(ui: &mut Ui, p: &crate::toolbox::svd::Periph, r: &crate::toolbox::svd::Reg) {
    ui.set_max_width(560.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}->{}", p.name, r.name)).font(FontId::new(13.0, FontFamily::Monospace)).color(TEXT()).strong());
        ui.label(RichText::new(format!("0x{:08X}", p.base + r.offset)).font(FontId::new(12.5, FontFamily::Monospace)).color(ACCENT()));
        ui.label(RichText::new(&r.access).small().color(TEXT3()));
    });
    if !r.desc.is_empty() {
        ui.label(RichText::new(&r.desc).small().color(TEXT2()));
    }
    ui.label(RichText::new(tf("复位值 0x{}", &[&format!("{:X}", r.reset)])).small().color(TEXT3()));
    if !r.fields.is_empty() {
        ui.add_space(4.0);
        egui::Grid::new("svd_hover_fields").num_columns(3).spacing([12.0, 1.0]).show(ui, |ui| {
            for f in r.fields.iter().take(24) {
                let bits = if f.width == 1 { f.lsb.to_string() } else { format!("{}:{}", f.lsb + f.width - 1, f.lsb) };
                ui.label(RichText::new(bits).font(FontId::new(11.0, FontFamily::Monospace)).color(TEXT3()));
                ui.label(RichText::new(&f.name).font(FontId::new(11.5, FontFamily::Monospace)).color(VIOLET()));
                ui.label(RichText::new(truncate(&f.desc, 60)).small().color(TEXT2()));
                ui.end_row();
            }
        });
        if r.fields.len() > 24 {
            ui.label(RichText::new(tf("等 {} 个位域", &[&r.fields.len()])).small().color(TEXT3()));
        }
    }
}

fn hover_card(ctx: &egui::Context, word: &str, at: Rect, idx: Option<&Index>, doc: &Doc) -> Option<String> {
    let mut syms: Vec<Sym> = idx.map(|i| i.lookup(word).into_iter().take(3).cloned().collect()).unwrap_or_default();
    if syms.is_empty() {
        syms = doc.syms.iter().filter(|s| s.name == word).take(3).cloned().collect();
    }
    let s = syms.first()?.clone();
    let file = idx
        .map(|i| i.path_of(&s).to_path_buf())
        .filter(|_| idx.is_some_and(|i| i.lookup(word).iter().any(|x| x.line == s.line)))
        .unwrap_or_else(|| doc.path.clone());
    let root = idx.map(|i| i.root.clone()).unwrap_or_default();
    let mut go = false;
    egui::show_tooltip_at(
        ctx,
        egui::LayerId::new(egui::Order::Foreground, egui::Id::new("hover-layer")),
        egui::Id::new(("hover", word, at.min.x as i32, at.min.y as i32)),
        at.left_bottom() + vec2(0.0, 4.0),
        |ui| {
            ui.set_max_width(640.0);
            ui.horizontal(|ui| {
                kind_pill(ui, s.kind);
                ui.label(RichText::new(&s.name).font(FontId::new(13.0, FontFamily::Monospace)).color(TEXT()).strong());
                if syms.len() > 1 {
                    ui.label(RichText::new(tf("等 {} 处", &[&syms.len()])).small().color(TEXT3()));
                }
            });
            ui.add_space(4.0);
            let lang = Lang::from_path(&file);
            let code_font = FontId::new(12.5, FontFamily::Monospace);
            let sig = if s.kind == Kind::Macro {
                s.sig.clone()
            } else {
                s.sig.lines().take(6).collect::<Vec<_>>().join("\n")
            };
            egui::Frame::new().fill(BG0()).corner_radius(CornerRadius::same(4)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                ui.label(highlight::layout(&sig, if lang == Lang::Plain { Lang::C } else { lang }, code_font.clone()));
            });
            if (s.kind == Kind::Macro && s.params.is_none()) || s.kind == Kind::EnumConst {
                if let (Some(i), Some(v)) = (idx, s.value.as_deref()) {
                    let ex = i.expand(v);
                    if ex.trim() != v.trim() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(t("展开")).small().color(TEXT3()));
                        ui.label(highlight::layout(&ex, Lang::C, code_font.clone()));
                    }
                    if let Some(n) = cindex::eval(&ex) {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t("值")).small().color(TEXT3()));
                            let txt = if n < 0 { format!("{n}") } else { format!("0x{:X}  ({n})", n) };
                            ui.label(RichText::new(txt).font(code_font.clone()).color(highlight::pal::NUM()));
                        });
                    }
                }
            }
            ui.add_space(4.0);
            let rel = file.strip_prefix(&root).unwrap_or(&file).to_string_lossy().to_string();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}:{}", rel, s.line + 1)).small().color(TEXT3()));
                ui.label(RichText::new(t("Ctrl+点击 或 F12 跳转")).small().color(ACCENT().gamma_multiply(0.8)));
            });
            go = false;
        },
    );
    go.then(|| word.to_string())
}

// ---------------------------------------------------------------- 小部件

pub(crate) fn tree_row(ui: &mut Ui, depth: usize, name: &str, note: Option<&str>, dir: bool, open: Option<bool>, active: bool, mark: Option<char>) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click_and_drag());
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let p = ui.painter();
    if active {
        p.rect_filled(r.shrink2(vec2(4.0, 0.0)), R_WIDGET, ACCENT().gamma_multiply(if resp.hovered() { 0.18 } else { 0.12 }));
        p.rect_filled(Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(2.5, r.height() - 8.0)), 1.0, ACCENT());
    } else if resp.hovered() {
        p.rect_filled(r.shrink2(vec2(4.0, 0.0)), R_WIDGET, BG2());
    }
    // 缩进参考线
    for k in 0..depth {
        let x = r.left() + 18.0 + k as f32 * 14.0;
        p.vline(x, r.y_range(), st(1.0, LINE().gamma_multiply(0.8)));
    }
    let x = r.left() + 12.0 + depth as f32 * 14.0;
    if dir {
        chevron(p, pos2(x + 6.0, r.center().y), open == Some(true), TEXT3());
        draw_icon(
            p,
            Rect::from_center_size(pos2(x + 22.0, r.center().y), vec2(14.0, 14.0)),
            Icon::Folder,
            if open == Some(true) { ACCENT().gamma_multiply(0.85) } else { TEXT3() },
        );
    } else {
        file_badge(p, pos2(x + 20.0, r.center().y), name);
    }
    let mc = match mark {
        Some('M') => Some(WARN()),
        Some('U') | Some('A') => Some(OK()),
        Some('D') => Some(ERR()),
        Some('•') => Some(WARN().gamma_multiply(0.7)),
        Some('◆') => Some(ACCENT()),
        _ => None,
    };
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), FontId::proportional(12.5), mc.unwrap_or(if active { TEXT() } else { TEXT2() }));
    if let Some(n) = note {
        job.append(n, 7.0, egui::TextFormat::simple(FontId::proportional(11.0), TEXT3()));
    }
    let label_right = r.right() - if mc.is_some() { 28.0 } else { 8.0 };
    job.wrap = egui::text::TextWrapping::truncate_at_width((label_right - x - 33.0).max(0.0));
    let g = ui.fonts(|f| f.layout_job(job));
    let truncated = g.elided;
    p.galley(pos2(x + 33.0, r.center().y - g.size().y / 2.0), g, TEXT());
    if let (Some(c), Some(m)) = (mc, mark) {
        if m == '•' {
            p.circle_filled(pos2(r.right() - 14.0, r.center().y), 3.0, c);
        } else if m == '◆' {
            // 外部修改待审阅
            let o = pos2(r.right() - 14.0, r.center().y);
            p.add(Shape::convex_polygon(
                vec![o + vec2(0.0, -4.0), o + vec2(4.0, 0.0), o + vec2(0.0, 4.0), o + vec2(-4.0, 0.0)],
                c,
                egui::Stroke::NONE,
            ));
        } else {
            p.text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, m.to_string(), FontId::new(11.0, mono_bold()), c);
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if truncated {
        resp.on_hover_ui(|ui| {
            ui.label(name);
            if let Some(n) = note {
                ui.weak(n);
            }
        })
    } else {
        resp
    }
}

fn search_hit_offset(g: &egui::Galley, text: &str, (a, b): (usize, usize), width: f32) -> f32 {
    if g.size().x <= width || width <= 0.0 {
        return 0.0;
    }
    let x = |i| g.pos_from_ccursor(egui::text::CCursor::new(i)).left();
    let chars = text[..a].chars().count();
    let start = x(chars);
    let end = x(chars + text[a..b].chars().count());
    // Show the complete hit when it fits and its beginning when it does not.
    let context = (width - (end - start)).clamp(0.0, width / 3.0);
    (start - context).clamp(0.0, g.size().x - width)
}

fn search_result_list(ui: &mut Ui, count: usize, query_id: egui::Id, render: impl FnOnce(&mut Ui, std::ops::Range<usize>)) {
    const ROW: f32 = 22.0;
    ui.scope(|ui| {
        // show_rows measures its stride before calling render.
        ui.spacing_mut().item_spacing.y = 0.0;
        let height = (ui.available_rect_before_wrap().bottom().min(ui.clip_rect().bottom()) - ui.cursor().top()).max(0.0);
        let footer = ui.spacing().interact_size.y.max(24.0);
        let show_footer = count as f32 * ROW > height && height >= ROW + footer;
        let max_height = if show_footer { height - footer } else { height };
        let mut list = egui::ScrollArea::vertical()
            .id_salt("workspace-search-results")
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .max_height(max_height)
            .show_rows(ui, ROW, count, render);
        let bottom = list.content_size.y - list.inner_rect.height();
        if show_footer && bottom - list.state.offset.y > 0.5 / ui.ctx().pixels_per_point() {
            let more = egui::Button::new(RichText::new(t("↓ 更多结果")).color(ACCENT())).truncate();
            if ui.add_sized(vec2(ui.available_width(), footer), more).clicked() {
                list.state.offset.y = (list.state.offset.y + (list.inner_rect.height() - ROW).max(ROW)).min(bottom);
                list.state.store(ui.ctx(), list.id);
                ui.memory_mut(|m| m.request_focus(query_id));
                ui.ctx().request_repaint();
            }
        }
    });
}

pub(crate) fn chevron(p: &egui::Painter, c: egui::Pos2, open: bool, col: Color32) {
    let pts = if open {
        vec![c + vec2(-3.5, -1.5), c + vec2(0.0, 2.0), c + vec2(3.5, -1.5)]
    } else {
        vec![c + vec2(-1.5, -3.5), c + vec2(2.0, 0.0), c + vec2(-1.5, 3.5)]
    };
    p.add(Shape::line(pts, st(1.3, col)));
}

/// 文件类型小标：C 蓝、H 紫、Rust 橙……一眼区分
pub fn file_badge(p: &egui::Painter, c: egui::Pos2, name: &str) {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let (label, col) = match ext.as_str() {
        "c" => ("C", ink(Color32::from_rgb(0x55, 0x9c, 0xf5))),
        "h" | "hpp" | "hh" => ("H", ink(Color32::from_rgb(0xa0, 0x7c, 0xf0))),
        "cpp" | "cc" | "cxx" => ("C+", ink(Color32::from_rgb(0x4f, 0x8c, 0xd6))),
        "rs" => ("RS", ink(Color32::from_rgb(0xf0, 0x8a, 0x4b))),
        "py" => ("PY", ink(Color32::from_rgb(0xf2, 0xc9, 0x4c))),
        "js" | "mjs" | "ts" | "tsx" | "jsx" => ("JS", ink(Color32::from_rgb(0xe8, 0xd4, 0x4d))),
        "go" => ("GO", ink(Color32::from_rgb(0x4d, 0xc6, 0xe6))),
        "java" | "kt" => ("JV", ink(Color32::from_rgb(0xe0, 0x6c, 0x5a))),
        "json" => ("{}", ink(Color32::from_rgb(0xe8, 0xc0, 0x4d))),
        "md" => ("M↓", ink(Color32::from_rgb(0x4e, 0xc9, 0xb0))),
        "s" | "asm" => ("AS", ink(Color32::from_rgb(0x9a, 0xa5, 0xb4))),
        "sh" | "bat" | "cmd" | "ps1" => ("$", ink(Color32::from_rgb(0x8b, 0xd3, 0x6a))),
        "ld" | "lds" => ("LD", ink(Color32::from_rgb(0xc0, 0x8b, 0x6a))),
        "txt" | "log" => ("≡", ink(Color32::from_rgb(0x8a, 0x93, 0xa3))),
        "yml" | "yaml" | "toml" | "ini" | "cfg" | "conf" => ("⚙", ink(Color32::from_rgb(0x9a, 0xa5, 0xb4))),
        _ if name.eq_ignore_ascii_case("makefile") || ext == "mk" || ext == "cmake" => ("MK", ink(Color32::from_rgb(0x6c, 0xc0, 0x6a))),
        _ => ("", ink(Color32::from_rgb(0x6b, 0x74, 0x84))),
    };
    let r = Rect::from_center_size(c, vec2(14.0, 14.0));
    if label.is_empty() || label == "⚙" || label == "≡" {
        // 普通文件：画个文档轮廓
        let s = st(1.2, col);
        p.add(Shape::line(
            vec![
                r.left_top() + vec2(2.5, 0.5),
                r.right_top() + vec2(-5.0, 0.5),
                r.right_top() + vec2(-2.0, 3.5),
                r.right_bottom() + vec2(-2.0, -0.5),
                r.left_bottom() + vec2(2.5, -0.5),
                r.left_top() + vec2(2.5, 0.5),
            ],
            s,
        ));
        if label == "≡" || label == "⚙" {
            for y in [5.5, 8.0, 10.5] {
                p.hline(egui::Rangef::new(r.left() + 4.5, r.right() - 4.0), r.top() + y, st(1.0, col));
            }
        }
        return;
    }
    p.rect_filled(r, CornerRadius::same(3), col.gamma_multiply(0.18));
    p.text(c, Align2::CENTER_CENTER, label, FontId::new(if label.chars().count() > 1 { 8.0 } else { 9.5 }, mono_bold()), col);
}

fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Func | Kind::Proto => highlight::pal::FUNC(),
        Kind::Macro => highlight::pal::MACRO(),
        Kind::Struct | Kind::Typedef | Kind::Class => highlight::pal::TY(),
        Kind::Enum | Kind::EnumConst => WARN(),
        Kind::Var => highlight::pal::CONST(),
    }
}

fn kind_letter(k: Kind) -> &'static str {
    match k {
        Kind::Func => "ƒ",
        Kind::Proto => "ƒ",
        Kind::Macro => "#",
        Kind::Struct => "S",
        Kind::Enum => "E",
        Kind::EnumConst => "e",
        Kind::Typedef => "T",
        Kind::Var => "v",
        Kind::Class => "C",
    }
}

fn kind_badge(p: &egui::Painter, c: egui::Pos2, k: Kind) {
    let col = kind_color(k);
    let r = Rect::from_center_size(c, vec2(15.0, 15.0));
    p.rect(r, CornerRadius::same(3), col.gamma_multiply(0.14), st(1.0, col.gamma_multiply(0.4)), egui::StrokeKind::Inside);
    p.text(c, Align2::CENTER_CENTER, kind_letter(k), FontId::new(10.0, mono_bold()), col);
}

fn kind_pill(ui: &mut Ui, k: Kind) {
    let col = kind_color(k);
    egui::Frame::new()
        .fill(col.gamma_multiply(0.14))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(t(k.label())).size(11.0).color(col));
        });
}

/// 可开关的小标签（搜索范围的快捷选项）
fn chip(ui: &mut Ui, v: &mut bool, label: &str, tip: &str) -> bool {
    let font = FontId::proportional(11.5);
    let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), TEXT2());
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 22.0), Sense::click());
    let p = ui.painter();
    let (fill, line, fg) = if *v {
        (ACCENT().gamma_multiply(0.16), ACCENT().gamma_multiply(0.6), ACCENT())
    } else if resp.hovered() {
        (BG3(), LINE(), TEXT())
    } else {
        (Color32::TRANSPARENT, LINE(), TEXT2())
    };
    p.rect(r, CornerRadius::same(11), fill, st(1.0, line), egui::StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, label, font, fg);
    let clicked = resp.on_hover_text(tip).clicked();
    if clicked {
        *v = !*v;
    }
    clicked
}

fn small_toggle(ui: &mut Ui, v: &mut bool, label: &str, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    let p = ui.painter();
    if *v {
        p.rect(r, CornerRadius::same(4), ACCENT().gamma_multiply(0.15), st(1.0, ACCENT().gamma_multiply(0.5)), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(4), BG3());
    }
    let font = if label == "ab" { FontId::new(11.0, mono_bold()) } else { FontId::new(11.5, bold()) };
    p.text(r.center(), Align2::CENTER_CENTER, label, font, if *v { ACCENT() } else { TEXT2() });
    if label == "ab" {
        p.hline(egui::Rangef::new(r.left() + 6.0, r.right() - 6.0), r.bottom() - 6.0, st(1.0, if *v { ACCENT() } else { TEXT3() }));
    }
    let clicked = resp.on_hover_text(tip).clicked();
    if clicked {
        *v = !*v;
    }
    clicked
}

fn find_word(line: &str, w: &str) -> Option<usize> {
    if w.is_empty() {
        return None;
    }
    let mut from = 0;
    while let Some(k) = line[from..].find(w) {
        let a = from + k;
        let e = a + w.len();
        if !line[..a].chars().next_back().is_some_and(is_ident) && !line[e..].chars().next().is_some_and(is_ident) {
            return Some(a);
        }
        from = e;
    }
    None
}

/// Windows 的 canonicalize 会加 \\?\ 前缀，显示和传给其他程序都不方便
fn strip_unc(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(r) if !r.starts_with("UNC") => PathBuf::from(r),
        _ => p,
    }
}

pub fn reveal(p: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
    }
    #[cfg(not(windows))]
    {
        let dir = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

fn log_index(_n: usize, _ms: u128) {
    #[cfg(debug_assertions)]
    eprintln!("index: {_n} symbols in {_ms} ms");
}

// ---------------------------------------------------------------- 崩溃恢复

fn recovery_dir() -> PathBuf {
    match crate::instance() {
        1 => crate::data_dir().join("recovery"),
        n => crate::data_dir().join(format!("recovery-{n}")),
    }
}

fn backup_file(path: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    recovery_dir().join(format!("{:016x}.txt", h.finish()))
}

/// 备份格式：第一行是原文件路径，后面是内容
fn write_backup(path: &Path, text: &str) {
    let _ = std::fs::create_dir_all(recovery_dir());
    let _ = std::fs::write(backup_file(path), format!("{}\n{}", path.display(), text));
}

fn read_backup(bak: &Path) -> Option<String> {
    let s = std::fs::read_to_string(bak).ok()?;
    s.split_once('\n').map(|(_, t)| t.to_string())
}

fn drop_backup(d: &mut Doc) {
    if d.backup_ver.take().is_some() {
        let _ = std::fs::remove_file(backup_file(&d.path));
    }
}

fn scan_recovery() -> Vec<(PathBuf, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(recovery_dir()) else { return vec![] };
    rd.flatten()
        .filter_map(|e| {
            let s = std::fs::read_to_string(e.path()).ok()?;
            let (p, _) = s.split_once('\n')?;
            Some((e.path(), PathBuf::from(p)))
        })
        .collect()
}

/// 一条横跨编辑区的提示条，返回点了第几个按钮
fn notice_bar(ui: &mut Ui, msg: &str, buttons: &[&str]) -> Option<usize> {
    let mut hit = None;
    egui::Frame::new().fill(BG2()).inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let width = |s: &str, font| ui.fonts(|f| f.layout_no_wrap(s.to_owned(), font, TEXT()).size().x);
        let button_font = egui::TextStyle::Button.resolve(ui.style());
        let buttons_width: f32 = buttons
            .iter()
            .map(|s| width(s, button_font.clone()) + 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x)
            .sum();
        let stacked = width(msg, FontId::proportional(12.5)) + buttons_width + 32.0 > ui.available_width();
        ui.horizontal(|ui| {
            ui.label(RichText::new("●").size(10.0).color(WARN()));
            ui.add(egui::Label::new(RichText::new(msg).size(12.5).color(TEXT())).truncate()).on_hover_text(msg);
            if !stacked {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (i, b) in buttons.iter().enumerate().rev() {
                        if ui.button(*b).clicked() {
                            hit = Some(i);
                        }
                    }
                });
            }
        });
        if stacked {
            ui.horizontal_wrapped(|ui| {
                for (i, b) in buttons.iter().enumerate() {
                    if ui.button(*b).clicked() {
                        hit = Some(i);
                    }
                }
            });
        }
    });
    let r = ui.min_rect();
    ui.painter().hline(r.x_range(), ui.cursor().top() - 0.5, st(1.0, LINE()));
    hit
}

/// 把片段展开到 r 这一段（通常是刚输入的前缀），选中第一个占位符
fn insert_snippet(d: &mut Doc, r: std::ops::Range<usize>, sn: &snippets::Snippet, now: f64) {
    let ls = d.buf.start(d.buf.line_of(r.start));
    let indent: String = d.buf.text[ls..r.start].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let unit = d.buf.indent_unit();
    let file = d.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (text, (a, b)) = snippets::expand(&sn.body, &indent, &unit, &file);
    let start = r.start;
    d.ed.replace_ranges(&mut d.buf, vec![(r, text)], now);
    d.ed.select(start + a, start + b);
    d.edited_at = Some(now);
    d.syms_stale = Some(now);
}

const TODO_RE: &str = r"\b(TODO|FIXME|XXX|HACK|BUG|NOTE)\b";

fn todo_color(tag: &str) -> Color32 {
    match tag {
        "FIXME" | "BUG" | "XXX" => ERR(),
        "HACK" => VIOLET(),
        "NOTE" => ACCENT(),
        _ => WARN(),
    }
}

/// 固件 / 映像文件（按扩展名），这些文件允许更大，且默认用十六进制查看
fn is_firmware(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "bin" | "hex" | "ihex" | "ihx" | "s19" | "s28" | "s37" | "srec" | "mot" | "sx" | "img" | "dfu" | "fw" | "elf" | "axf" | "out"
    )
}

/// 「main...origin/main [ahead 1, behind 2]」→「main ↑1 ↓2」
fn branch_label(b: &str) -> String {
    let b = b.strip_prefix("No commits yet on ").unwrap_or(b);
    let name = b.split("...").next().unwrap_or("").split(' ').next().unwrap_or("");
    let num = |key: &str| b.split(key).nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse::<u32>().ok());
    let mut out = name.to_string();
    if let Some(n) = num("ahead ") {
        out += &format!(" ↑{n}");
    }
    if let Some(n) = num("behind ") {
        out += &format!(" ↓{n}");
    }
    out
}

#[cfg(test)]
mod blame_tests {
    use super::*;

    #[test]
    fn only_navigate_if_the_requested_document_version_and_line_are_still_active() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("main.c");
        std::fs::write(&path, "first\nsecond\n").unwrap();
        let mut view = CodeView::new(CodeSettings::default());
        view.tabs.push(Doc::load(&path, tmp.path()).unwrap());
        let version = view.tabs[0].buf.ver;
        let pending = |line, version| {
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(git::BlameTarget {
                root: tmp.path().to_owned(),
                commit: Default::default(),
                path: "main.c".into(),
                line: 1,
                current_path: path.clone(),
                current_line: line,
            }))
            .unwrap();
            PendingBlame {
                path: path.clone(),
                line,
                version,
                rx,
            }
        };
        for stale in [pending(1, version), pending(0, version + 1)] {
            view.pending_blame = Some(stale);
            view.poll_blame();
            assert!(view.events.is_empty() && view.pending_blame.is_none());
        }
        view.pending_blame = Some(pending(0, version));
        view.poll_blame();
        assert!(matches!(view.events.as_slice(), [CodeEvt::GitBlame(_)]));
    }
}

#[cfg(test)]
mod external_edit_tests {
    use super::*;

    fn setup(text: &str) -> (tempfile::TempDir, Doc) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device.c");
        std::fs::write(&path, text).unwrap();
        let doc = Doc::load(&path, dir.path()).unwrap();
        (dir, doc)
    }

    fn local_edit(d: &mut Doc) {
        d.ed.replace_ranges(&mut d.buf, vec![(0..0, "// local\n".into())], 0.0);
        d.edited_at = Some(0.0);
    }

    #[test]
    fn forced_check_catches_same_length_same_mtime_replacement_and_updates_find() {
        let (_dir, mut d) = setup("int foo;\n");
        let original_time = d.mtime.unwrap();
        d.ed.select(4, 7);
        let path = d.path.clone();
        let mut view = CodeView::new(CodeSettings::default());
        view.tabs.push(d);
        view.vim_command("/", 0.);
        view.find.as_mut().unwrap().pat.q = "foo".into();
        view.update_find();
        assert_eq!(view.find.as_ref().unwrap().hits.len(), 1);

        std::fs::write(&path, "int bar;\n").unwrap();
        std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(original_time).unwrap();
        let ctx = egui::Context::default();
        view.last_stat = ctx.input(|i| i.time);
        view.poll_disk(&ctx, true, &HashSet::new());
        assert!(view.find.as_ref().unwrap().hits.is_empty());
        let d = &mut view.tabs[0];
        assert_eq!(d.buf.text, "int bar;\n");
        assert_eq!(d.ed.selected_text(&d.buf), "bar");
        assert!(!d.dirty());
        let version = d.buf.ver;
        assert!(!d.check_disk(1.0, true).unwrap());
        assert_eq!(d.buf.ver, version);
        assert!(d.ed.undo(&mut d.buf));
        assert_eq!(d.buf.text, "int foo;\n");
        assert!(d.dirty());
    }

    #[test]
    fn clean_deleted_file_stays_open_until_recreated_by_a_branch_switch() {
        let (_dir, mut d) = setup("int before;\n");
        std::fs::remove_file(&d.path).unwrap();
        assert!(d.check_disk(1.0, true).is_err());
        assert!(d.missing && d.ext_changed && !d.dirty());
        assert_eq!(d.buf.text, "int before;\n");
        std::fs::write(&d.path, "int after;\n").unwrap();
        assert!(d.check_disk(2., false).unwrap());
        assert_eq!(d.buf.text, "int after;\n");
        assert!(!d.ext_changed && !d.missing && !d.dirty());
    }

    #[test]
    fn missing_file_requires_explicit_restore_and_never_overwrites_a_returning_file() {
        let (_dir, mut d) = setup("\u{feff}int value;\r\n");
        local_edit(&mut d);
        std::fs::remove_file(&d.path).unwrap();
        assert!(d.save().is_err());
        assert!(!d.path.exists() && d.missing && d.dirty());
        std::fs::write(&d.path, "from another branch").unwrap();
        assert!(d.restore_missing().is_err());
        assert_eq!(std::fs::read_to_string(&d.path).unwrap(), "from another branch");
        assert!(!d.check_disk(1., false).unwrap());
        assert!(d.ext_changed && !d.missing && d.dirty());
        assert!(d.save().is_err());
        std::fs::remove_file(&d.path).unwrap();
        assert!(d.check_disk(2., false).is_err());
        d.restore_missing().unwrap();
        assert_eq!(std::fs::read_to_string(&d.path).unwrap(), "\u{feff}// local\r\nint value;\r\n");
        assert!(!d.missing && !d.ext_changed && !d.dirty());
    }

    #[test]
    fn keep_local_acknowledges_only_one_disk_version_without_writing_it() {
        let (_dir, mut d) = setup("int first;\n");
        local_edit(&mut d);
        let local = d.buf.text.clone();
        std::fs::write(&d.path, "int first;\n").unwrap();
        assert!(!d.check_disk(1.0, true).unwrap());
        assert!(!d.ext_changed);
        std::fs::write(&d.path, "int second;\n").unwrap();
        assert!(!d.check_disk(2.0, true).unwrap());
        assert!(d.ext_changed && d.dirty());
        assert_eq!(d.saved, "int first;\n");
        d.keep_local(3.).unwrap();
        assert!(d.dirty() && !d.ext_changed && d.edited_at.is_none());
        assert_eq!(d.buf.text, local);
        assert_eq!(d.saved, "int second;\n");
        assert_eq!(std::fs::read_to_string(&d.path).unwrap(), "int second;\n");
        std::fs::write(&d.path, "int third;\n").unwrap();
        assert!(d.save().is_err());
        assert_eq!(std::fs::read_to_string(&d.path).unwrap(), "int third;\n");
        d.keep_local(4.).unwrap();
        d.save().unwrap();
        assert_eq!(std::fs::read_to_string(&d.path).unwrap(), local);
        assert!(!d.dirty());
    }

    #[test]
    fn early_save_vim_write_quit_and_project_switch_preserve_conflicts() {
        let (dir, mut d) = setup("int value;\n");
        local_edit(&mut d);
        let path = d.path.clone();
        let local = d.buf.text.clone();
        let mut view = CodeView::new(CodeSettings::default());
        view.root = Some(dir.path().to_path_buf());
        view.tabs.push(d);
        std::fs::write(&path, "int value;\r\n").unwrap();
        view.shortcuts(&egui::Context::default(), &[Act::SaveFile]);
        assert!(view.tabs[0].ext_changed);
        view.vim_command(":wq", 1.);
        let other = tempfile::tempdir().unwrap();
        view.open_root(other.path().to_path_buf());
        assert_eq!(view.root(), Some(dir.path()));
        assert_eq!(view.tabs.len(), 1);
        assert!(view.tabs[0].dirty());
        assert_eq!(view.tabs[0].buf.text, local);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "int value;\r\n");
    }
}

#[cfg(test)]
mod close_tests {
    use super::*;

    #[test]
    fn compact_context_protects_source_lines_and_remembers_preferred_size() {
        let mut view = CodeView::new(CodeSettings::default());
        let initial = view.s.ctx_height;
        assert!(view.context_limit(160., true).is_none());
        assert!(view.context_limit(245., false).is_none());
        view.toggle_context_window();
        assert!(view.s.context_win && view.short_context);
        assert!(view.context_limit(245., true).is_some());
        assert!(view.context_limit(580., false).unwrap() >= initial);
        view.s.font_size = 26.;
        assert!(view.context_limit(360., false).is_none());
        assert_eq!(view.s.ctx_height, initial);
    }

    #[test]
    fn mcu_build_saves_dirty_project_buffers_and_stops_on_external_conflict() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("firmware");
        std::fs::create_dir(&project).unwrap();
        let source = project.join("main.c");
        let other = tmp.path().join("other.c");
        let original = "int original;\n";
        std::fs::write(&source, original).unwrap();
        std::fs::write(&other, original).unwrap();

        let mut view = CodeView::new(CodeSettings::default());
        for path in [&source, &other] {
            let mut doc = Doc::load(path, &project).unwrap();
            doc.ed.replace_ranges(&mut doc.buf, vec![(0..0, "#error unsaved change\n".into())], 0.0);
            view.tabs.push(doc);
        }
        view.save_for_mcu_build(&project).unwrap();
        assert_eq!(std::fs::read_to_string(&source).unwrap(), format!("#error unsaved change\n{original}"));
        assert_eq!(std::fs::read_to_string(&other).unwrap(), original);
        assert!(!view.tabs[0].dirty());
        assert!(view.tabs[1].dirty());

        let doc = &mut view.tabs[0];
        doc.ed.replace_ranges(&mut doc.buf, vec![(0..0, "// local change\n".into())], 1.0);
        let external = "int external;\n";
        std::fs::write(&source, external).unwrap();
        assert!(view.save_for_mcu_build(&project).is_err());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), external);
        assert!(view.tabs[0].dirty());
        assert!(view.tabs[0].ext_changed);
    }

    #[test]
    fn todo_navigation_resolves_the_tag_in_the_live_untrimmed_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("main.c");
        let text = format!("\t  // TODO: short\n  // {} FIXME: long\n", "驱动".repeat(120));
        std::fs::write(&path, &text).unwrap();
        let mut view = CodeView::new(CodeSettings::default());
        view.open_todo(&path, 0, "TODO");
        let start = text.find("TODO").unwrap();
        assert_eq!(view.tabs[0].goto, Some((0, Some((start, start + 4)))));
        let doc = &mut view.tabs[0];
        let line_start = doc.buf.start(1);
        doc.ed.replace_ranges(&mut doc.buf, vec![(line_start..line_start, "   ".into())], 0.0);
        view.open_todo(&path, 1, "FIXME");
        let start = text.find("FIXME").unwrap() + 3;
        assert_eq!(view.tabs[0].goto, Some((1, Some((start, start + 5)))));
        view.open_todo(&path, 1, "NOTE");
        assert_eq!(view.tabs[0].goto, Some((1, None)));
        assert_eq!(find_word("abc", ""), None);
    }

    #[test]
    fn reopen_tabs_restores_order_scroll_and_utf8_caret_from_an_empty_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.c");
        let b = dir.path().join("b.c");
        std::fs::write(&a, "first\nabcde").unwrap();
        std::fs::write(&b, "second").unwrap();
        let mut view = CodeView::new(CodeSettings::default());
        let ctx = egui::Context::default();
        view.open_file_nohist(&a, None);
        view.tabs[0].ed.select(8, 8);
        view.tabs[0].ed.scroll = vec2(2.0, 5.0);
        view.open_file_nohist(&b, None);
        view.close_tab(0);
        view.close_tab(0);
        assert!(view.tabs.is_empty());
        std::fs::write(&a, "new\n串口数据").unwrap();
        view.shortcuts(&ctx, &[Act::ReopenTab]);
        assert_eq!(view.open_files(), [b.clone()]);
        view.shortcuts(&ctx, &[Act::ReopenTab]);
        assert_eq!(view.open_files(), [a, b]);
        assert_eq!(view.active, 0);
        let d = &view.tabs[0];
        assert_eq!(d.ed.head(), "new\n串口".len());
        assert_eq!(d.ed.scroll, vec2(2.0, 5.0));
        assert_eq!(d.cursor, (1, 2));
        assert!(d.ed.focus_req && !d.dirty());
        assert_eq!(view.s.tabs.len(), 2);
    }

    #[test]
    fn reopen_skips_missing_virtual_and_manually_opened_files_and_resets_per_project() {
        let dir = tempfile::tempdir().unwrap();
        let mut view = CodeView::new(CodeSettings::default());
        let paths = ["a.c", "b.c", "c.c", "diff"].map(|name| dir.path().join(name));
        for (i, path) in paths.iter().enumerate() {
            std::fs::write(path, "abc").unwrap();
            view.open_file_nohist(path, None);
            view.tabs[0].virt = i == 3;
            view.close_tab(0);
        }
        assert_eq!(view.closed_tabs.len(), 3);
        std::fs::remove_file(&paths[2]).unwrap();
        view.open_file_nohist(&paths[1], None);
        view.reopen_tab();
        assert_eq!(view.open_files(), [paths[0].clone(), paths[1].clone()]);
        assert!(view.closed_tabs.is_empty());
        view.close_tab(0);
        assert_eq!(view.closed_tabs.len(), 1);
        let other = tempfile::tempdir().unwrap();
        view.open_root(other.path().to_owned());
        assert!(view.closed_tabs.is_empty());
    }

    #[test]
    fn tab_references_use_the_target_document_and_one_based_line() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir(&src).unwrap();
        let path = src.join("串口.c");
        std::fs::write(&path, "one\ntwo\nthree").unwrap();
        let mut doc = Doc::load(&path, dir.path()).unwrap();
        assert_eq!(doc.tab_reference(Some(dir.path()), false), "src/串口.c");
        assert_eq!(doc.tab_reference(Some(dir.path()), true), "src/串口.c:1");
        doc.ed.select(5, 5);
        assert_eq!(doc.tab_reference(Some(dir.path()), true), "src/串口.c:2");
        doc.goto = Some((2, None));
        assert_eq!(doc.tab_reference(None, true), "串口.c:3");
    }

    #[test]
    fn overflow_tabs_follow_the_active_document_in_both_directions() {
        let dir = tempfile::tempdir().unwrap();
        let mut code = CodeView::new(CodeSettings::default());
        for i in 0..6 {
            let path = dir.path().join(format!("driver_{i}.c"));
            std::fs::write(&path, "int i;").unwrap();
            code.tabs.push(Doc::load(&path, dir.path()).unwrap());
        }
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let draw = |code: &mut CodeView| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(288.0, 120.0))),
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| code.tab_bar(ui));
            })
        };
        for i in [0, 5, 0] {
            code.active = i;
            let _ = draw(&mut code);
            let output = draw(&mut code);
            let name = format!("driver_{i}.c");
            assert!(
                output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(text) if text.galley.job.text == name
                && s.clip_rect.contains(text.pos + text.galley.size()*0.5))),
                "{name} should be visible"
            );
        }
    }

    #[test]
    fn narrow_search_and_file_selection_keep_the_editor_reachable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("compact.c");
        std::fs::write(&file, "int main(void) { return 0; }").unwrap();
        let mut code = CodeView::new(CodeSettings::default());
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let km = crate::keymap::Keymap::with_scheme(&Default::default(), Default::default());
        let frame = |code: &mut CodeView, width, acts: &[Act]| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 430.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| code.ui_in(ui, acts, &km, false));
            });
        };
        code.s.side_width = 390.;
        frame(&mut code, 410., &[Act::SearchAll]);
        assert!(code.navigator && code.side == Side::Search);
        code.open_file(&file, None);
        frame(&mut code, 410., &[]);
        assert!(!code.navigator && !code.compact_relations);
        assert_eq!(code.tabs[code.active].path, file);
        frame(&mut code, 735., &[]);
        assert_eq!(code.s.side_width, 390.);
        frame(&mut code, 410., &[Act::PageCode]);
        assert!(code.navigator && code.side == Side::Files);
        code.open_file(&file, None);
        assert!(!code.navigator);
    }

    #[test]
    fn closing_the_last_c_tab_during_paint_leaves_the_viewer_usable() {
        let path = std::env::temp_dir().join(format!("qccom-last-tab-{}.c", std::process::id()));
        std::fs::write(&path, "int main(void) { return 0; }\n").unwrap();
        let mut code = CodeView::new(CodeSettings::default());
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let km = crate::keymap::Keymap::with_scheme(&Default::default(), Default::default());
        code.open_file(&path, None);
        assert_eq!(code.tabs.len(), 1);

        // A middle click on the tab closes it from tab_bar, in the same pass
        // that used to render the now-nonexistent active editor.
        // Use the rendered label, since the explorer and narrow toolbar can
        // move the tab on either axis.
        let mut pos = egui::Pos2::ZERO;
        for pressed in [None, Some(true), Some(false), None] {
            let events = pressed.map_or_else(Vec::new, |pressed| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Middle,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            });
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 650.0))),
                events,
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| code.ui_in(ui, &[], &km, true));
            });
            if pressed.is_none() && !code.tabs.is_empty() {
                pos = frame
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        Shape::Text(text) if text.galley.job.text == path.file_name().unwrap().to_string_lossy() => Some(text.pos + text.galley.size() * 0.5),
                        _ => None,
                    })
                    .expect("visible document tab");
            }
        }
        assert!(code.tabs.is_empty());
        assert!(code.s.tabs.is_empty());

        code.open_file(&path, None);
        assert_eq!(code.tabs.len(), 1);
        code.shortcuts(&ctx, &[Act::CloseTab, Act::NextTab]);
        assert!(code.tabs.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod search_scroll_tests {
    use super::*;

    fn frame(view: &mut CodeView, ctx: &egui::Context, events: Vec<egui::Event>) -> (Option<egui::Pos2>, Vec<String>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(290.0, 360.0))),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| view.search_panel(ui));
        });
        let mut more = None;
        let mut hits = Vec::new();
        for shape in output.shapes {
            if let Shape::Text(text) = shape.shape {
                let label = &text.galley.job.text;
                if label == t("↓ 更多结果") {
                    more = Some(text.pos + text.galley.size() * 0.5);
                }
                if label.starts_with("hit ") {
                    hits.push(label.clone());
                }
            }
        }
        (more, hits)
    }

    #[test]
    fn long_search_lines_keep_the_match_visible_after_a_utf8_prefix() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            let prefix = "信号 UART ".repeat(40);
            for (hit, suffix) in [("baud", ""), ("serial_config", " long trailing text"), ("012345678901234567890123456789", "")] {
                let text = format!("{prefix}{hit}{suffix}");
                let g = ctx.fonts(|f| f.layout_no_wrap(text.clone(), FontId::monospace(12.0), TEXT()));
                let shift = search_hit_offset(&g, &text, (prefix.len(), prefix.len() + hit.len()), 110.0);
                let x = |i| g.pos_from_ccursor(egui::text::CCursor::new(i)).left();
                let left = x(prefix.chars().count());
                let right = x(prefix.chars().count() + hit.chars().count());
                assert!(shift > 0.0 && shift <= left + 0.1);
                assert!(right - shift <= 110.1 || (left - shift).abs() < 0.1);
                assert_eq!(search_hit_offset(&g, &text, (0, "信号".len()), 110.0), 0.0);
            }
        });
    }

    #[test]
    fn workspace_search_footer_respects_exact_fit_clipping_and_short_windows() {
        for (count, clipped_height, expected) in [(0, 132.0, false), (6, 132.0, false), (7, 132.0, true), (6, 88.0, true), (6, 18.0, false)] {
            let ctx = egui::Context::default();
            let mut first_row_visible = false;
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let bounds = Rect::from_min_size(ui.cursor().min, vec2(190.0, clipped_height));
                    ui.set_clip_rect(bounds);
                    search_result_list(ui, count, egui::Id::new("query"), |ui, range| {
                        for row in range {
                            let (rect, _) = ui.allocate_exact_size(vec2(140.0, 22.0), Sense::hover());
                            if row == 0 {
                                first_row_visible = rect.intersect(ui.clip_rect()).height() >= 17.0;
                            }
                        }
                    });
                });
            });
            let more = output.shapes.iter().any(|shape| matches!(&shape.shape, Shape::Text(text) if text.galley.job.text == t("↓ 更多结果")));
            assert_eq!(more, expected, "{count} rows at height {clipped_height}");
            assert_eq!(first_row_visible, count > 0);
        }
    }

    #[test]
    fn workspace_search_more_results_pages_to_bottom_and_keeps_query_focus() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut view = CodeView::new(CodeSettings::default());
        view.focus_search = true;
        assert!(frame(&mut view, &ctx, vec![]).0.is_none());
        let query = ctx.memory(|m| m.focused()).unwrap();
        view.results_for = "hit".into();
        view.search_q = "hit".into();
        view.results = (0..32)
            .map(|line| Hit {
                path: "main.c".into(),
                line,
                text: format!("hit {line}"),
                m: (0, 3),
            })
            .collect();
        view.rebuild_rows();
        let (mut more, initial) = frame(&mut view, &ctx, vec![]);
        assert!(more.is_some());
        let mut hits = initial.clone();
        for _ in 0..16 {
            let Some(pos) = more else { break };
            for pressed in [true, false] {
                let click = egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                frame(&mut view, &ctx, vec![egui::Event::PointerMoved(pos), click]);
            }
            (more, hits) = frame(&mut view, &ctx, vec![]);
            assert_eq!(ctx.memory(|m| m.focused()), Some(query));
        }
        assert_ne!(hits, initial);
        assert!(hits.iter().any(|line| line == "hit 31"));
        assert!(more.is_none());
        view.results.truncate(1);
        view.rebuild_rows();
        let (more, hits) = frame(&mut view, &ctx, vec![]);
        assert!(more.is_none());
        // ScrollArea clamps its persisted offset as the result set shrinks.
        let (_, settled) = frame(&mut view, &ctx, vec![]);
        assert!(hits.contains(&"hit 0".to_owned()) || settled.contains(&"hit 0".to_owned()));
    }
}

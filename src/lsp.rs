//! Optional local language services with bounded asynchronous RPC.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

type Pending = Arc<Mutex<HashMap<i64, Sender<Value>>>>;

pub struct Lsp {
    child: Child,
    writer: Writer,
    diagnostics: Diagnostics,
    pub server: Server,
    sequence: i64,
    next: AtomicI64,
    pending: Pending,
    ready: Arc<AtomicBool>,
    dead: Arc<AtomicBool>,
    /// 已经告诉 clangd 的文件 → 发过去的内容版本
    open: HashMap<PathBuf, (u64, i64)>,
    pub exe: PathBuf,
}

/// 找 clangd：用户指定的路径 → PATH 里的 clangd → clangd-NN（Debian/Ubuntu）→ Windows 下 LLVM 默认安装目录
pub fn find_clangd(custom: &str) -> Option<PathBuf> {
    let custom = custom.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        return p.is_file().then_some(p);
    }
    let exe = if cfg!(windows) { "clangd.exe" } else { "clangd" };
    let dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(p) = dirs.iter().map(|d| d.join(exe)).find(|p| p.is_file()) {
        return Some(p);
    }
    if cfg!(windows) {
        ["C:\\Program Files\\LLVM\\bin", "C:\\Program Files (x86)\\LLVM\\bin"]
            .iter()
            .map(|b| Path::new(b).join(exe))
            .find(|p| p.is_file())
    } else {
        (10..=30).rev().flat_map(|v| dirs.iter().map(move |d| d.join(format!("clangd-{v}")))).find(|p| p.is_file())
    }
}

pub(crate) const DB_DIRS: &[&str] = &["", "build", "out", "cmake-build-debug", "cmake-build-release", ".build", "builddir"];

/// compile_commands.json 所在目录（工程根或常见的构建目录）
pub fn compile_db(root: &Path) -> Option<PathBuf> {
    DB_DIRS.iter().map(|d| root.join(d)).find(|d| d.join("compile_commands.json").is_file())
}

pub fn to_uri(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if s.starts_with('/') { "file://" } else { "file:///" });
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn from_uri(u: &str) -> Option<PathBuf> {
    let rest = u.strip_prefix("file://")?;
    if !rest.starts_with('/') || rest.starts_with("//") {
        return None;
    }
    let b = rest.as_bytes();
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let digits = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            if let Ok(x) = u8::from_str_radix(digits, 16) {
                v.push(x);
                i += 3;
                continue;
            }
            return None;
        }
        v.push(b[i]);
        i += 1;
    }
    let s = String::from_utf8(v).ok()?;
    // Windows：/C:/x → C:/x
    let s = if s.len() > 2 && s.as_bytes()[0] == b'/' && s.as_bytes()[2] == b':' {
        s[1..].to_string()
    } else {
        s
    };
    Some(PathBuf::from(s))
}

/// 一行里的字节偏移 ↔ LSP 的 UTF-16 列号
pub fn utf16_col(line: &str, byte: usize) -> usize {
    line[..line.floor_char_boundary(byte.min(line.len()))].encode_utf16().count()
}

pub fn byte_col(line: &str, col16: usize) -> usize {
    let mut n = 0;
    for (i, c) in line.char_indices() {
        if n >= col16 {
            return i;
        }
        n += c.len_utf16();
    }
    line.len()
}

fn lang_id(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("rs") => "rust",
        Some("py" | "pyw" | "pyi") => "python",
        Some("c") => "c",
        Some("h") => "c",
        _ => "cpp",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Server {
    Clang,
    Rust,
    Python,
}
impl Server {
    pub fn name(self) -> &'static str {
        match self {
            Self::Clang => "clangd",
            Self::Rust => "rust-analyzer",
            Self::Python => "pyright-langserver",
        }
    }
    pub fn find(self, custom: &str) -> Option<PathBuf> {
        if self == Self::Clang {
            return find_clangd(custom);
        }
        let path = std::env::var_os("PATH")?;
        let names: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
        for dir in std::env::split_paths(&path).filter(|p| p.is_absolute()) {
            for suffix in names {
                let candidate = dir.join(format!("{}{suffix}", self.name()));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

type Writer = mpsc::SyncSender<Value>;
type Diagnostics = Arc<Mutex<HashMap<PathBuf, (i64, Option<Value>)>>>;

fn publish(store: &Diagnostics, params: &Value) -> bool {
    let Some(path) = params["uri"].as_str().and_then(from_uri) else { return false };
    let mut docs = store.lock().unwrap();
    let Some((current, out)) = docs.get_mut(&path) else { return false };
    if params["version"].as_i64().is_some_and(|v| v != *current) {
        return false;
    }
    let Some(list) = params["diagnostics"].as_array() else { return false };
    *out = Some(Value::Array(list.iter().take(250).cloned().collect()));
    true
}

impl Lsp {
    pub fn start(server: Server, exe: &Path, root: &Path, db: Option<&Path>, ctx: eframe::egui::Context) -> std::io::Result<Lsp> {
        let mut c = Command::new(exe);
        match server {
            Server::Clang => {
                c.args(["--background-index", "--log=error", "--header-insertion=never", "--pch-storage=memory"]);
                if let Some(d) = db {
                    c.arg(format!("--compile-commands-dir={}", d.display()));
                }
            }
            Server::Python => {
                c.arg("--stdio");
            }
            Server::Rust => {}
        }
        c.current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let mut child = c.spawn()?;
        let mut pipe = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (writer, queue) = mpsc::sync_channel::<Value>(16);
        let pending: Pending = Arc::default();
        let diagnostics: Diagnostics = Arc::default();
        let dead = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let lost = dead.clone();
        // Keep serialization, backpressure and pipe IO off the UI thread.
        std::thread::spawn(move || {
            for msg in queue {
                let Ok(bytes) = serde_json::to_vec(&msg) else { break };
                if write!(pipe, "Content-Length: {}\r\n\r\n", bytes.len())
                    .and_then(|_| pipe.write_all(&bytes))
                    .and_then(|_| pipe.flush())
                    .is_err()
                {
                    break;
                }
            }
            lost.store(true, Ordering::Relaxed);
        });
        let root_uri = to_uri(root);
        let folders = json!([{"uri":root_uri,"name":root.file_name().unwrap_or_default().to_string_lossy()}]);
        {
            let (pending, dead, diagnostics, writer, ctx, folders) = (pending.clone(), dead.clone(), diagnostics.clone(), writer.clone(), ctx.clone(), folders.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(stdout);
                while let Some(mut msg) = read_msg(&mut r) {
                    if let Some(method) = msg["method"].as_str() {
                        if method == "textDocument/publishDiagnostics" && publish(&diagnostics, &msg["params"]) {
                            ctx.request_repaint();
                        }
                        if let Some(id) = msg.get("id") {
                            let response = match method {
                                "workspace/configuration" => json!({"result":vec![json!({});msg["params"]["items"].as_array().map_or(0,|a|a.len().min(100))]}),
                                "workspace/workspaceFolders" => json!({"result":folders}),
                                "workspace/applyEdit" => json!({"result":{"applied":false}}),
                                "window/workDoneProgress/create" | "client/registerCapability" | "client/unregisterCapability" => json!({"result":Value::Null}),
                                _ => json!({"error":{"code":-32601,"message":"Unsupported client request"}}),
                            };
                            let mut response = response;
                            response["id"] = id.clone();
                            response["jsonrpc"] = json!("2.0");
                            if writer.try_send(response).is_err() {
                                break;
                            }
                        }
                    } else if let Some(id) = msg["id"].as_i64() {
                        if let Some(tx) = pending.lock().unwrap().remove(&id) {
                            let _ = tx.send(if msg.get("result").is_some() { msg["result"].take() } else { msg });
                            ctx.request_repaint();
                        }
                    }
                }
                dead.store(true, Ordering::Relaxed);
                pending.lock().unwrap().clear();
                ctx.request_repaint();
            });
        }
        let lsp = Lsp {
            server,
            child,
            writer: writer.clone(),
            next: AtomicI64::new(1),
            pending,
            ready: ready.clone(),
            dead: dead.clone(),
            open: HashMap::new(),
            diagnostics,
            exe: exe.to_path_buf(),
            sequence: 0,
        };
        let rx = lsp.request(
            "initialize",
            json!({
                // Advertise the single fixed workspace explicitly. Pyright
                // otherwise has no workspace index for workspace/symbol.
                "processId":std::process::id(),"rootUri":root_uri,"workspaceFolders":folders,
                "capabilities":{
                    "textDocument":{
                        "definition":{"linkSupport":false},"synchronization":{"didSave":false},
                        "completion":{"completionItem":{"snippetSupport":false}},
                        "signatureHelp":{"signatureInformation":{"parameterInformation":{"labelOffsetSupport":true}}},
                        "publishDiagnostics":{"versionSupport":true,"dataSupport":true},
                        "codeAction":{"codeActionLiteralSupport":{"codeActionKind":{"valueSet":["quickfix"]}}}
                    },
                    "general":{"positionEncodings":["utf-16"]},
                    "workspace":{"configuration":true,"workspaceEdit":{"documentChanges":true},"workspaceFolders":false}
                },
                "initializationOptions": if server==Server::Rust {json!({"cargo":{"buildScripts":{"enable":false}},"procMacro":{"enable":false},"checkOnSave":false})}else{Value::Null},
                "clientInfo":{"name":"QCCOM","version":env!("CARGO_PKG_VERSION")}
            }),
        );
        std::thread::spawn(move || {
            let initialized = rx
                .recv_timeout(std::time::Duration::from_secs(20))
                .is_ok_and(|reply| reply["capabilities"].is_object() && reply["capabilities"]["positionEncoding"].as_str().is_none_or(|x| x == "utf-16"));
            if initialized && writer.try_send(json!({"jsonrpc":"2.0","method":"initialized","params":{}})).is_ok() {
                ready.store(true, Ordering::Relaxed);
            } else {
                dead.store(true, Ordering::Relaxed)
            }
            ctx.request_repaint();
        });
        Ok(lsp)
    }
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed) && !self.dead()
    }
    pub fn dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }
    fn send(&self, v: Value) {
        if self.writer.try_send(v).is_err() {
            self.dead.store(true, Ordering::Relaxed);
            self.pending.lock().unwrap().clear();
        }
    }
    fn notify(&self, method: &str, params: Value) {
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params}));
    }
    pub fn request(&self, method: &str, params: Value) -> Receiver<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        let mut queue = self.pending.lock().unwrap();
        queue.retain(|&k, _| id - k <= 64);
        queue.insert(id, tx);
        drop(queue);
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
        rx
    }
    pub fn revision(&self, path: &Path) -> Option<i64> {
        self.open.get(path).map(|x| x.1)
    }
    pub fn synced(&self, path: &Path, version: u64) -> bool {
        self.open.get(path).is_some_and(|x| x.0 == version)
    }
    pub fn take_diagnostics(&self, path: &Path) -> Option<Value> {
        self.diagnostics.lock().unwrap().get_mut(path)?.1.take()
    }
    pub fn sync(&mut self, path: &Path, ver: u64, text: &str) {
        if self.synced(path, ver) {
            return;
        }
        self.sequence += 1;
        let n = self.sequence;
        let uri = to_uri(path);
        self.diagnostics.lock().unwrap().insert(path.to_owned(), (n, None));
        if self.open.insert(path.to_owned(), (ver, n)).is_none() {
            self.notify("textDocument/didOpen", json!({"textDocument":{"uri":uri,"languageId":lang_id(path),"version":n,"text":text}}))
        } else {
            self.notify("textDocument/didChange", json!({"textDocument":{"uri":uri,"version":n},"contentChanges":[{"text":text}]}))
        }
    }
    pub fn close(&mut self, path: &Path) {
        self.diagnostics.lock().unwrap().remove(path);
        if self.open.remove(path).is_some() {
            self.notify("textDocument/didClose", json!({"textDocument":{"uri":to_uri(path)}}));
        }
    }
    pub fn definition(&self, path: &Path, line: usize, col16: usize) -> Receiver<Value> {
        self.request("textDocument/definition", json!({"textDocument":{"uri":to_uri(path)},"position":{"line":line,"character":col16}}))
    }
}

impl Drop for Lsp {
    fn drop(&mut self) {
        if !self.dead() {
            let _ = self.request("shutdown", Value::Null);
            self.notify("exit", Value::Null);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// definition 的回复（Location / Location[] / LocationLink[]）→ (文件, 行, UTF-16 列)
pub fn locations(v: &Value) -> Vec<(PathBuf, usize, usize)> {
    let items: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![v],
        _ => vec![],
    };
    items
        .into_iter()
        .filter_map(|it| {
            let uri = it.get("uri").or_else(|| it.get("targetUri"))?.as_str()?;
            let range = it.get("range").or_else(|| it.get("targetSelectionRange"))?;
            let start = range.get("start")?;
            Some((from_uri(uri)?, start.get("line")?.as_u64()? as usize, start.get("character")?.as_u64()? as usize))
        })
        .collect()
}

fn read_msg(r: &mut impl BufRead) -> Option<Value> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse::<usize>().ok();
        }
    }
    let mut buf = vec![0; len.filter(|n| *n <= 16 * 1024 * 1024)?];
    r.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_roundtrip() {
        let p = Path::new("/tmp/固件 工程/src/main.c");
        let u = to_uri(p);
        assert!(u.starts_with("file:///tmp/"));
        assert!(!u.contains(' '));
        assert_eq!(from_uri(&u).unwrap(), p);
        assert_eq!(from_uri("file:///C:/fw/main.c").unwrap(), PathBuf::from("C:/fw/main.c"));
    }

    #[test]
    fn cols() {
        let l = "a中😀b";
        assert_eq!(utf16_col(l, l.find('b').unwrap()), 4);
        assert_eq!(byte_col(l, 4), l.find('b').unwrap());
    }

    #[test]
    fn parse_locations() {
        let v = json!([{"uri": "file:///x/a.c", "range": {"start": {"line": 3, "character": 5}, "end": {"line": 3, "character": 9}}}]);
        assert_eq!(locations(&v), vec![(PathBuf::from("/x/a.c"), 3, 5)]);
    }
}

#[cfg(test)]
mod integration {
    use super::*;

    #[test]
    fn reject_stale_diagnostics_and_malformed_uris() {
        let store: Diagnostics = Arc::default();
        let path = PathBuf::from("/tmp/pin.c");
        let uri = to_uri(&path);
        store.lock().unwrap().insert(path, (2, None));
        assert!(!publish(&store, &json!({"uri":uri,"version":1,"diagnostics":[]})));
        assert!(publish(&store, &json!({"uri":uri,"version":2,"diagnostics":[]})));
        assert!(from_uri("file:///tmp/%中").is_none());
        assert!(from_uri("file://example.com/foo").is_none());
        assert!(from_uri("file:///bad%").is_none());
    }

    #[test]
    fn pyright_member_completion_with_local_server_if_configured() {
        let Some(exe) = std::env::var_os("QCCOM_TEST_PYRIGHT") else { return };
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("main.py");
        let text = "class Client:\n    retries: int = 3\n\nclient = Client()\nclient.\n";
        std::fs::write(&path, text).unwrap();
        let mut server = Lsp::start(Server::Python, Path::new(&exe), tmp.path(), None, Default::default()).unwrap();
        for _ in 0..200 {
            if server.ready() || server.dead() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(server.ready());
        server.sync(&path, 0, text);
        let v = server
            .request("textDocument/completion", json!({"textDocument":{"uri":to_uri(&path)},"position":{"line":4,"character":7}}))
            .recv_timeout(std::time::Duration::from_secs(12))
            .unwrap();
        assert!(v["items"].as_array().unwrap().iter().any(|i| i["label"] == "retries"));
    }
}

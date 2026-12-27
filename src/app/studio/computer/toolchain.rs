//! Inspect only known developer tool names. No executable is started, no
//! path is printed and the list never authorizes a subsequent build.
use std::{
    collections::HashSet,
    fmt::Write,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

struct Tool {
    binary: &'static str,
    group: &'static str,
}

const TOOLS: &[Tool] = &[
    Tool { binary: "git", group: "git" },
    Tool { binary: "cmake", group: "cmake" },
    Tool { binary: "ninja", group: "ninja" },
    Tool { binary: "make", group: "make" },
    Tool { binary: "gcc", group: "gcc" },
    Tool { binary: "clang", group: "clang" },
    Tool {
        binary: "arm-none-eabi-gcc",
        group: "arm",
    },
    Tool {
        binary: "arm-none-eabi-gdb",
        group: "arm",
    },
    Tool { binary: "openocd", group: "openocd" },
    Tool {
        binary: "probe-rs",
        group: "probe-rs",
    },
    Tool { binary: "cargo", group: "rust" },
    Tool { binary: "rustc", group: "rust" },
    Tool { binary: "rustup", group: "rust" },
    Tool { binary: "python", group: "python" },
    Tool { binary: "python3", group: "python" },
    Tool { binary: "node", group: "node" },
    Tool { binary: "go", group: "go" },
];

#[derive(Clone, Debug, PartialEq, Default)]
enum View {
    #[default]
    All,
    Missing,
    Multiple,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tools {
    // Indices are built from the static table, never OS or model output.
    items: Vec<usize>,
    view: View,
}

fn selected(text: &str) -> Vec<usize> {
    let tokens = text.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_')).collect::<HashSet<_>>();
    TOOLS
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (tokens.contains(t.binary) || tokens.contains(t.group) || (t.group == "node" && tokens.contains("nodejs")) || (t.group == "go" && tokens.contains("golang"))).then_some(i))
        .collect()
}

impl Tools {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
        if has(&[
            "怎么",
            "如何",
            "教程",
            "版本号",
            "升级",
            "卸载",
            "脚本",
            "写个",
            "代码",
            "项目",
            "工程",
            "仓库",
            "repo",
            "分支",
            "提交",
            "状态",
            "git diff",
            "git status",
            "修复",
            "优化",
            "文件",
            "打开",
            "运行",
            "执行",
            "配置一下",
            "which version",
            "update ",
            "how ",
            "project",
            "build my",
            "install the ",
            "set up ",
            "configure ",
            "run ",
            "/",
            "\\",
            "`",
        ]) {
            return None;
        }
        let inventory = has(&["开发工具", "工具链", "开发环境", "工具是否齐全", "toolchain", "development tools", "developer tools"]);
        let inspect = has(&[
            "检查",
            "查看",
            "查一下",
            "列出",
            "看看",
            "检测",
            "排查",
            "有哪些",
            "齐全",
            "有没有",
            "装了",
            "安装了",
            "已安装",
            "装没装",
            "是否安装",
            "是否可用",
            "重复",
            "冲突",
            "找不到",
            "check ",
            "inspect ",
            "list ",
            "installed",
            "available",
            "on my path",
        ]);
        let host = has(&["我的电脑", "这台电脑", "本机", "电脑上", "本地", "path", "my pc", "my computer", "on this computer", "my laptop"]);
        let availability = has(&["装了", "安装了", "已安装", "装没装", "是否安装", "有没有安装", "是否可用", "installed", "on my path"]);
        if !inspect || !(host || availability || inventory) {
            return None;
        }
        let mut items = selected(text);
        if items.is_empty() && !inventory {
            return None;
        }
        if items.is_empty() {
            items.extend(0..TOOLS.len());
        }
        Some(Self {
            items,
            view: if has(&["重复", "冲突", "duplicate"]) { View::Multiple } else { View::All },
        })
    }

    pub(super) fn refine(&self, text: &str) -> Option<Self> {
        let view = match text {
            "只看缺失项" | "缺了哪些" | "哪些没找到" | "只看未找到" | "show missing" | "missing only" => View::Missing,
            "只看重复项" | "哪些重复了" | "查看冲突" | "show duplicates" | "duplicates only" => View::Multiple,
            "全部工具" | "显示全部工具" | "show all tools" => View::All,
            _ => {
                let token = text.strip_suffix('呢')?.trim();
                if token.is_empty() || !token.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
                    return None;
                }
                let items = selected(token);
                return (!items.is_empty()).then_some(Self { items, view: View::All });
            }
        };
        Some(Self { items: self.items.clone(), view })
    }

    pub(super) fn report(&self, cancel: &AtomicBool) -> Result<String, String> {
        let paths = std::env::var_os("PATH").ok_or("未设置 PATH，无法判断工具是否可用。")?;
        let dirs = std::env::split_paths(&paths);
        let scan = self.inspect(dirs, cancel)?;
        Ok(self.format(&scan, matches!(crate::i18n::current(), 0 | 2)))
    }

    fn inspect(&self, paths: impl Iterator<Item = PathBuf>, cancel: &AtomicBool) -> Result<Scan, String> {
        let mut scan = Scan {
            hits: vec![vec![]; self.items.len()],
            partial: false,
        };
        let mut seen = HashSet::new();
        let start = Instant::now();
        for (i, path) in paths.enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err("已停止".into());
            }
            if i >= 96 || start.elapsed() > Duration::from_secs(2) {
                scan.partial = true;
                break;
            }
            #[cfg(windows)]
            let key = path.as_os_str().to_ascii_lowercase();
            #[cfg(not(windows))]
            let key = path.as_os_str().to_owned();
            if !seen.insert(key) {
                continue;
            }
            if !local_directory(&path) {
                scan.partial = true;
                continue;
            }
            for (at, &tool) in self.items.iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    return Err("已停止".into());
                }
                let binary = path.join(format!("{}{}", TOOLS[tool].binary, std::env::consts::EXE_SUFFIX));
                let m = match binary.symlink_metadata() {
                    Ok(m) => m,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(_) => {
                        scan.partial = true;
                        continue;
                    }
                };
                if linked(&m) {
                    scan.partial = true;
                    continue;
                }
                if !m.is_file() {
                    continue;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if m.permissions().mode() & 0o111 == 0 {
                        continue;
                    }
                }
                scan.hits[at].push(i + 1);
            }
        }
        Ok(scan)
    }

    fn format(&self, scan: &Scan, zh: bool) -> String {
        let pick = |a: &'static str, b: &'static str| if zh { a } else { b };
        let found = scan.hits.iter().filter(|hits| !hits.is_empty()).count();
        let multiple = scan.hits.iter().filter(|hits| hits.len() > 1).count();
        let mut out = format!(
            "## {}\n\n**{found} / {}** {} · {multiple} {}\n\n",
            pick("开发工具 · PATH", "Developer tools · PATH"),
            self.items.len(),
            pick("个命令有候选文件", "commands with candidates"),
            pick("个命令有多个位置", "with multiple locations")
        );
        let mut shown = 0;
        for (&tool, hits) in self.items.iter().zip(&scan.hits) {
            if (self.view == View::Missing && !hits.is_empty()) || (self.view == View::Multiple && hits.len() < 2) {
                continue;
            }
            if shown == 0 {
                out.push_str(pick("| 命令 | PATH 中的位置 |\n| --- | --- |\n", "| Command | PATH positions |\n| --- | --- |\n"));
            }
            shown += 1;
            let positions = if hits.is_empty() {
                pick("未找到", "No match").to_owned()
            } else {
                hits.iter().take(4).map(|n| format!("#{n}")).collect::<Vec<_>>().join(" · ") + if hits.len() > 4 { " …" } else { "" }
            };
            let _ = writeln!(out, "| {} | {positions} |", TOOLS[tool].binary);
        }
        if shown == 0 {
            out.push_str(pick("本次筛选没有匹配项。\n", "No matches for this filter.\n"));
        }
        if multiple > 0 {
            out.push_str(pick(
                "\n同名命令有多个候选。若版本不符，请核对 PATH 顺序并重启应用。\n",
                "\nA command appears in several locations. If versions differ between the terminal and editor, check PATH order and restart the app.\n",
            ));
        }
        if scan.partial {
            out.push_str(pick("\n> 部分目录或链接已跳过。", " \n> Some directories or links were skipped."));
        }
        out.push_str(pick(
            "\n\n编号对应当前 PATH 顺序。仅查找文件，未启动程序或验证版本。未找到的工具也可能已安装。",
            "\n\nNumbers refer to PATH entries for this process. No tools were run or versions verified. Missing entries can still be installed.",
        ));
        out
    }
}

struct Scan {
    hits: Vec<Vec<usize>>,
    partial: bool,
}

use super::os_files::linked;

fn local_directory(path: &Path) -> bool {
    if !path.is_absolute() || path.parent().is_none() || path.components().count() > 32 {
        return false;
    }
    let mut parent = PathBuf::new();
    for component in path.components() {
        parent.push(component);
        match component {
            Component::ParentDir => return false,
            #[cfg(windows)]
            Component::Prefix(prefix) => {
                use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
                let std::path::Prefix::Disk(letter) = prefix.kind() else { return false };
                let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
                // SAFETY: NUL-terminated drive root. Reject remote or unknown drives.
                const DRIVE_FIXED: u32 = 3;
                if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
                    return false;
                }
            }
            Component::Normal(_) => {
                if !parent.symlink_metadata().is_ok_and(|m| m.is_dir() && !linked(&m)) {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::{Op, Plan};
    use super::*;

    #[test]
    fn inventory_requests_are_explicit_and_never_become_installs_or_project_work() {
        let all = Tools::parse("检查这台电脑有哪些开发工具").unwrap();
        assert_eq!(all.items.len(), TOOLS.len());
        for (q, count) in [
            ("电脑上装了 Git 和 CMake 吗", 2),
            ("检查本机 Rust 工具链", 3),
            ("Check my development tools", TOOLS.len()),
            ("Check if python is installed", 2),
            ("检查本机 arm-none-eabi-gcc", 1),
            ("看看本机 PATH 里有没有 OpenOCD", 1),
        ] {
            let plan = Plan::parse(q).unwrap();
            let [Op::Tools(query)] = plan.0.as_slice() else { panic!("{q}") };
            assert_eq!(query.items.len(), count, "{q}");
            assert!(plan.refreshable());
        }
        for q in [
            "帮我安装 git",
            "怎么检查本机 git 版本号",
            "检查当前项目是否安装了 git",
            "检查我的电脑安装了 exe 吗",
            "配置一下本机开发环境",
            "检查我的电脑的 git 仓库",
            "如何检查电脑上有没有 git",
            "检查本机工具链并运行构建",
            "请翻译检查本机工具链",
        ] {
            assert!(!Plan::parse(q).is_some_and(|p| p.0.iter().any(|op| matches!(op, Op::Tools(_)))), "{q}");
        }
        let plan = Plan::parse("看看本机开发工具").unwrap();
        for q in ["只看缺失项", "只看重复项", "Rust 呢", "Git 呢"] {
            assert!(plan.follow_up(q).unwrap().refreshable());
        }
        for q in ["运行git呢", "../呢", "别的软件呢", "python && calc呢"] {
            assert!(plan.follow_up(q).is_none());
        }
    }

    #[test]
    fn synthetic_binaries_are_counted_without_running_or_disclosing_paths() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("private-company-name");
        let second = temp.path().join("second");
        for dir in [&first, &second] {
            std::fs::create_dir(dir).unwrap();
            let file = dir.join(format!("git{}", std::env::consts::EXE_SUFFIX));
            std::fs::write(&file, b"not executable content").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(first.join("git"), first.join("cmake")).unwrap();
        let query = Tools::parse("电脑上装了 git 和 cmake 吗").unwrap();
        let dirs = vec![PathBuf::from("."), first.clone(), first, second];
        let scan = query.inspect(dirs.clone().into_iter(), &AtomicBool::new(false)).unwrap();
        assert_eq!(scan.hits, vec![vec![2, 4], vec![]]);
        assert!(scan.partial);
        let missing = query.refine("只看缺失项").unwrap().format(&scan, true);
        assert!(!missing.contains("git") && missing.contains("cmake"));
        let multiple = query.refine("只看重复项").unwrap().format(&scan, false);
        assert!(multiple.contains("git") && multiple.contains("#2 · #4") && !multiple.contains("cmake"));
        for view in [multiple, missing, query.format(&scan, true)] {
            assert!(!view.contains("private-company-name") && !view.contains("executable content"));
        }
        assert!(query.inspect(dirs.into_iter(), &AtomicBool::new(true)).is_err());
    }
}

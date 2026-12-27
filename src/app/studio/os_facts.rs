//! Local, read-only performance summaries. Run on a worker. User text is
//! a literal display filter only, never a path, command or OS query.
use std::{
    collections::BTreeMap,
    fmt::Write,
    time::{Duration, Instant},
};

const GIB: u64 = 1 << 30;

#[derive(Clone, Copy, PartialEq)]
enum Language {
    Zh,
    En,
}
impl Language {
    fn current() -> Self {
        if matches!(crate::i18n::current(), 0 | 2) {
            Self::Zh
        } else {
            Self::En
        }
    }
    fn pick(self, zh: &'static str, en: &'static str) -> &'static str {
        if self == Self::Zh {
            zh
        } else {
            en
        }
    }
}

fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (shift, unit) = match bytes.ilog2() / 10 {
        1 => (10, "KiB"),
        2 => (20, "MiB"),
        3 => (30, "GiB"),
        4 => (40, "TiB"),
        5 => (50, "PiB"),
        _ => (60, "EiB"),
    };
    format!("{:.1} {unit}", bytes as f64 / (1u64 << shift) as f64)
}

#[derive(Clone, Copy)]
struct Capacity {
    total: u64,
    available: Option<u64>,
}

impl Capacity {
    fn new(total: u64, available: Option<u64>) -> Option<Self> {
        (total > 0).then_some(Self {
            total,
            available: available.filter(|&n| n <= total),
        })
    }
    // Use both limits. A small percentage of a large volume may still
    // represent plenty of free space. This only selects a suggested check.
    fn low(self, limit: u64) -> bool {
        self.available.is_some_and(|n| n < limit && u128::from(n) * 10 < u128::from(self.total))
    }
    fn available_text(self) -> String {
        let Some(n) = self.available else { return "—".into() };
        let percent = 100. * n as f64 / self.total as f64;
        let ratio = if n > 0 && percent < 0.1 {
            "<0.1%".into()
        } else if n < self.total && percent > 99.9 {
            ">99.9%".into()
        } else {
            format!("{percent:.1}%")
        };
        format!("{} ({ratio})", size(n))
    }
}

fn memory_line(out: &mut String, memory: Option<Capacity>, lang: Language) {
    // Linux MemAvailable and Windows ullAvailPhys already account for
    // memory the OS can reclaim. Do not treat the file cache as an app.
    let Some(mem) = memory else {
        out.push_str(lang.pick("- 物理内存统计暂不可用。\n", "- Physical memory counters unavailable.\n"));
        return;
    };
    let total = size(mem.total);
    if mem.available.is_some() {
        let available = mem.available_text();
        if lang == Language::Zh {
            let _ = writeln!(out, "- 内存可用 **{available}**，共 {total}");
        } else {
            let _ = writeln!(out, "- RAM available **{available}** of {total}");
        }
    } else {
        let _ = writeln!(out, "- {} {total} · {}", lang.pick("物理内存", "RAM"), lang.pick("可用量未知", "availability unknown"));
    }
}

// Cumulative scheduler ticks, each pair contains total and idle.
type Ticks = (u64, u64);
fn busy((total, idle): Ticks, (end, rest): Ticks) -> Option<f64> {
    if idle > total || rest > end {
        return None;
    }
    let elapsed = end.checked_sub(total)?;
    let work = elapsed.checked_sub(rest.checked_sub(idle)?)?;
    (elapsed > 0).then(|| 100. * work as f64 / elapsed as f64)
}

struct Cpu {
    average: f64,
    min: f64,
    max: f64,
    ms: u128,
}
impl Cpu {
    fn from_ticks(t: [Ticks; 4], ms: u128) -> Option<Self> {
        let mut cpu = Self {
            average: busy(t[0], t[3])?,
            min: 100.,
            max: 0.,
            ms,
        };
        for pair in t.windows(2) {
            let value = busy(pair[0], pair[1])?;
            cpu.min = cpu.min.min(value);
            cpu.max = cpu.max.max(value);
        }
        Some(cpu)
    }
    fn sample() -> Option<Self> {
        let start = Instant::now();
        let mut t = [platform::cpu()?; 4];
        for tick in &mut t[1..] {
            std::thread::sleep(Duration::from_millis(125));
            *tick = platform::cpu()?;
        }
        Self::from_ticks(t, start.elapsed().as_millis())
    }
}

fn cell(text: &str) -> String {
    // Preserve names such as Notepad++ without turning names from the OS
    // into table delimiters, newlines, links or Markdown instructions.
    let text: String = text.chars().take(64).map(|c| if c.is_alphanumeric() || " .-_()+#&".contains(c) { c } else { '�' }).collect();
    text.replace("__", "_＿")
}

#[cfg(windows)]
fn system_label() -> String {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let mut name = String::from("Windows");
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") {
        if let Ok(release) = key.get_value::<String, _>("DisplayVersion") {
            let _ = write!(name, " {}", cell(&release));
        }
        if let Ok(build) = key.get_value::<String, _>("CurrentBuildNumber") {
            let _ = write!(name, " (Build {})", cell(&build));
        }
    }
    name
}

#[cfg(not(windows))]
fn system_label() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(kernel) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
        return format!("Linux {}", cell(kernel.trim()));
    }
    std::env::consts::OS.to_string()
}

pub(super) fn system() -> Result<String, String> {
    Ok(system_report(
        Language::current(),
        &system_label(),
        std::thread::available_parallelism().ok().map(usize::from),
        platform::uptime(),
        platform::memory(),
        Cpu::sample(),
    ))
}

fn system_report(lang: Language, system: &str, parallelism: Option<usize>, uptime: Option<u64>, memory: Option<Capacity>, cpu: Option<Cpu>) -> String {
    let mut out = format!("## {}\n\n- {system} · {}\n", lang.pick("本机资源概况", "System overview"), std::env::consts::ARCH);
    if let Some(n) = parallelism {
        let _ = writeln!(out, "- {} {n}", lang.pick("可用并行度", "Available parallelism"));
    }
    if let Some(t) = uptime {
        let (d, h, m) = (t / 86400, (t / 3600) % 24, (t / 60) % 60);
        if lang == Language::Zh {
            let _ = writeln!(out, "- 已运行 {d} 天 {h} 小时 {m} 分钟");
        } else {
            let _ = writeln!(out, "- Uptime {d}d {h}h {m}m");
        }
    }
    memory_line(&mut out, memory, lang);
    let low_ram = memory.is_some_and(|m| m.low(GIB));
    let tip = if let Some(c) = cpu {
        let _ = writeln!(
            out,
            "- CPU {} **{:.1}%** · {} ms\n- {} {:.1}%–{:.1}%",
            lang.pick("平均", "average"),
            c.average,
            c.ms,
            lang.pick("三段采样范围", "Range over 3 intervals"),
            c.min,
            c.max
        );
        if c.min >= 90. {
            lang.pick(
                "三段 CPU 采样都较高。卡顿重现时，在系统监视工具中按 CPU 使用率排序。",
                "All three CPU readings were high. Sort apps by CPU usage when the slowdown recurs.",
            )
        } else if c.max >= 90. && c.min < 60. {
            lang.pick(
                "采样期间 CPU 有波动。请在卡顿时复测，确认峰值是否重现。",
                "CPU usage varied. Sample again during a slowdown to see if the peak recurs.",
            )
        } else if low_ram {
            ""
        } else {
            lang.pick(
                "短时平均值可能掩盖单核繁忙。卡顿时可逐核查看使用率。",
                "A short average can hide a busy core. Check per-core usage during a slowdown.",
            )
        }
    } else {
        lang.pick("本次未取得有效 CPU 读数。请稍后重测。", "No valid CPU reading. Sample again in a few seconds.")
    };
    if low_ram {
        out.push_str(lang.pick(
            "\n> 本次可用内存偏少。分别在空闲和卡顿时查「内存占用」，对照同一应用。\n",
            "\n> Available RAM was low in this sample. Compare the same app's memory use at idle and during the slowdown.\n",
        ));
    }
    if !tip.is_empty() {
        let _ = write!(out, "\n> {tip}");
    }
    out
}

// Only trusted OS drive letters and fixed mount labels appear in this table.
type Disks = Vec<(String, Option<Capacity>)>;
pub(super) fn storage() -> Result<String, String> {
    disk_report(platform::disks(), Language::current())
}

fn disk_report(volumes: Disks, lang: Language) -> Result<String, String> {
    if !volumes.iter().any(|(_, v)| v.is_some_and(|c| c.available.is_some())) {
        return Err(lang
            .pick(
                "未能读取本机磁盘可用量，请检查卷是否已挂载且当前用户可访问。",
                "No disk space readings. Check that the volume is mounted and accessible to your account.",
            )
            .into());
    }
    let mut out = String::from(lang.pick("## 本机磁盘空间\n\n| 卷 | 可用 | 总容量 |\n", "## Disk space\n\n| Volume | Available | Total |\n"));
    out.push_str("|---|---|---|\n");
    let missing = volumes.iter().any(|(_, c)| c.and_then(|v| v.available).is_none());
    let mut low = Vec::new();
    let mut full = Vec::new();
    for (name, capacity) in volumes {
        if let Some(c) = capacity {
            let _ = writeln!(out, "| {name} | {} | {} |", c.available_text(), size(c.total));
            if c.available == Some(0) {
                full.push(name);
            } else if c.low(2 * GIB) {
                low.push(name);
            }
        } else {
            let _ = writeln!(out, "| {name} | — | — |");
        }
    }
    out.push_str(lang.pick("\n可用空间按当前账户统计。", "\nAvailable space reflects your account."));
    if missing {
        out.push_str(lang.pick("“—” 表示无法读取。", " A dash means no reading."));
    }
    if !full.is_empty() {
        let names = full.join(lang.pick("、", ", "));
        if lang == Language::Zh {
            let _ = write!(out, "\n\n> **{names}** 对当前账户已无可用空间。请选择其他录制目录，或检查磁盘配额。");
        } else {
            let _ = write!(out, "\n\n> No space is available to this account on **{names}**. Choose another recording folder or check your quota.");
        }
    }
    if !low.is_empty() {
        let names = low.join(lang.pick("、", ", "));
        if lang == Language::Zh {
            let _ = write!(out, "\n\n> **{names}** 剩余空间较少。录制前请核对保存目录和预计文件大小。");
        } else {
            let _ = write!(out, "\n\n> Space is low on **{names}**. Check the destination and expected file size before recording.");
        }
    } else if full.is_empty() {
        out.push_str(lang.pick(
            "\n\n> 若录制时卡顿，请在写入日志时检查磁盘活动和写入速度。",
            "\n\n> If logging stalls, check disk activity and write throughput while recording.",
        ));
    }
    Ok(out)
}

#[derive(Default)]
struct Apps(BTreeMap<String, Option<u64>>);
impl Apps {
    fn add(&mut self, name: &str, bytes: u64) {
        let name = name.trim();
        if name.is_empty() || bytes == 0 {
            return;
        }
        let entry = self.0.entry(name.to_lowercase()).or_insert(Some(0));
        *entry = entry.and_then(|sum| sum.checked_add(bytes));
    }
    fn summary(self, filter: &str, memory: Option<Capacity>, lang: Language) -> String {
        let mut out = String::from(lang.pick("## 应用内存占用\n\n", "## App memory\n\n"));
        memory_line(&mut out, memory, lang);
        let filter = filter.trim().to_lowercase();
        let filter = filter.strip_suffix(".exe").filter(|s| !s.is_empty()).unwrap_or(&filter);
        let mut rows: Vec<_> = self.0.into_iter().filter(|(name, _)| name.contains(filter)).filter_map(|(name, n)| Some((name, n?))).collect();
        if rows.is_empty() {
            let tip = if filter.is_empty() {
                lang.pick(
                    "当前权限下没有可用的应用内存读数。请确认应用已启动，再查询一次。",
                    "No app memory readings are available to this account. Check that the app is running and retry.",
                )
            } else {
                lang.pick(
                    "没有匹配的可读记录。试试更短的应用名，并确认应用正在运行。",
                    "No readable matches. Try a shorter name and check that the app is running.",
                )
            };
            let _ = write!(out, "\n{tip}");
            return out;
        }
        rows.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        out.push_str(lang.pick("\n| 应用 | 驻留内存合计 |\n", "\n| App | Resident memory |\n"));
        out.push_str("|---|---|\n");
        for (name, n) in rows.into_iter().take(10) {
            let _ = writeln!(out, "| {} | {} |", cell(&name), size(n));
        }
        out.push_str(lang.pick(
            "\n按应用名汇总可读取的进程，列出前 10 项。共享内存可能重复计入。",
            "\nUp to 10 apps ranked by resident memory. Shared pages may count more than once.",
        ));
        let tip = if memory.is_some_and(|m| m.low(GIB)) {
            lang.pick(
                "本次可用内存偏少。先记录首项的用量，结束手头任务后再查是否回落。",
                "Available RAM was low. Check whether the top entry drops after the current task finishes.",
            )
        } else {
            lang.pick(
                "重复同一操作，比较每次回到空闲后的读数。单次排名无法判断内存泄漏。",
                "One snapshot cannot establish a leak. Repeat the task and compare readings after the app returns to idle.",
            )
        };
        let _ = write!(out, "\n\n> {tip}");
        out
    }
}

pub(super) fn resources(filter: &str) -> Result<String, String> {
    let lang = Language::current();
    let memory = platform::memory();
    match platform::apps() {
        Ok(apps) => Ok(apps.summary(filter, memory, lang)),
        Err(err) if memory.is_some() => {
            let mut out = String::from(lang.pick("## 应用内存占用\n\n", "## App memory\n\n"));
            memory_line(&mut out, memory, lang);
            let _ = write!(out, "\n> {err}");
            Ok(out)
        }
        Err(err) => Err(err),
    }
}

#[cfg(windows)]
mod platform {
    use super::{Apps, Capacity, Disks, Language, Ticks};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_NO_MORE_FILES, FILETIME, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            RemoteDesktop::ProcessIdToSessionId,
            SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{GetCurrentProcessId, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    };

    pub(super) fn memory() -> Option<Capacity> {
        let mut m = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: m is a writable struct with the required size header.
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return None;
        }
        Capacity::new(m.ullTotalPhys, Some(m.ullAvailPhys))
    }

    pub(super) fn uptime() -> Option<u64> {
        Some(unsafe { GetTickCount64() } / 1000)
    }

    pub(super) fn cpu() -> Option<Ticks> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: three distinct writable FILETIMEs. Kernel time includes idle.
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
            return None;
        }
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        Some((ticks(kernel).checked_add(ticks(user))?, ticks(idle)))
    }

    pub(super) fn disks() -> Disks {
        const DRIVE_FIXED: u32 = 3;
        let mut out = Vec::new();
        let drives = unsafe { GetLogicalDrives() };
        for i in 0..26 {
            if drives & (1u32 << i) == 0 {
                continue;
            }
            let letter = b'A' + i;
            let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
            // SAFETY: NUL-terminated drive root, writable counters and optional null output.
            if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
                continue;
            }
            let (mut available, mut total) = (0, 0);
            let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut available, &mut total, std::ptr::null_mut()) };
            let space = if ok == 0 { None } else { Capacity::new(total, Some(available)) };
            out.push((format!("{}:", char::from(letter)), space));
        }
        out
    }

    fn session_for(pid: u32) -> Option<u32> {
        let mut id = 0;
        // SAFETY: id is writable and used only when the call succeeds.
        (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
    }

    fn resident(pid: u32, expected_session: u32) -> Option<u64> {
        // SAFETY: acquire a query-only, non-inheritable handle. The process
        // may exit or be inaccessible. Never retry with stronger permissions.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw.is_null() {
            return None;
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // A PID could have been recycled before OpenProcess. Recheck while
        // the handle is held, before querying the working set.
        if session_for(pid)? != expected_session {
            return None;
        }
        let cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut m = PROCESS_MEMORY_COUNTERS { cb, ..Default::default() };
        // SAFETY: handle remains open and m has cb bytes.
        (unsafe { K32GetProcessMemoryInfo(handle.as_raw_handle(), &mut m, cb) } != 0).then_some(m.WorkingSetSize as u64)
    }

    pub(super) fn apps() -> Result<Apps, String> {
        let lang = Language::current();
        let session = session_for(unsafe { GetCurrentProcessId() }).filter(|&s| s != 0).ok_or(lang.pick(
            "无法识别当前桌面会话，请在交互式桌面中重试。",
            "Could not identify a desktop session. Retry from an interactive desktop.",
        ))?;
        let failure = lang.pick("无法读取应用统计，请稍后重试。", "Could not read app statistics. Try again later.");
        // SAFETY: system snapshot handle is owned here, with no module or thread data.
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            return Err(failure.into());
        }
        let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut apps = Apps::default();
        // SAFETY: e is correctly sized. Query the error immediately at the
        // end of enumeration, before another OS call can overwrite it.
        let mut found = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut e) };
        while found != 0 {
            if session_for(e.th32ProcessID) == Some(session) {
                if let Some(bytes) = resident(e.th32ProcessID, session) {
                    let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    apps.add(&String::from_utf16_lossy(&e.szExeFile[..end]), bytes);
                }
            }
            found = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut e) };
        }
        if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
            return Err(failure.into());
        }
        Ok(apps)
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Apps, Capacity, Disks, Language, Ticks};
    use std::{fs, os::unix::fs::MetadataExt};

    fn kib(text: &str, field: &str) -> Option<u64> {
        let mut tokens = text.lines().find_map(|line| line.strip_prefix(field))?.split_whitespace();
        let value = tokens.next()?.parse::<u64>().ok()?;
        if tokens.next() != Some("kB") {
            return None;
        }
        value.checked_mul(1024)
    }
    fn parse_memory(text: &str) -> Option<Capacity> {
        Capacity::new(kib(text, "MemTotal:")?, kib(text, "MemAvailable:"))
    }
    pub(super) fn memory() -> Option<Capacity> {
        parse_memory(&fs::read_to_string("/proc/meminfo").ok()?)
    }
    pub(super) fn uptime() -> Option<u64> {
        let s = fs::read_to_string("/proc/uptime").ok()?;
        s.split_whitespace().next()?.split('.').next()?.parse().ok()
    }

    fn parse_ticks(stat: &str) -> Option<Ticks> {
        let mut fields = stat.lines().next()?.split_whitespace();
        if fields.next() != Some("cpu") {
            return None;
        }
        // guest and guest_nice are included in user and nice. Count idle
        // and I/O wait as inactive, not as time spent computing.
        let mut total = 0u64;
        let mut inactive = 0u64;
        for index in 0..8 {
            let n = fields.next()?.parse::<u64>().ok()?;
            total = total.checked_add(n)?;
            if matches!(index, 3 | 4) {
                inactive = inactive.checked_add(n)?;
            }
        }
        Some((total, inactive))
    }
    pub(super) fn cpu() -> Option<Ticks> {
        parse_ticks(&fs::read_to_string("/proc/stat").ok()?)
    }

    fn volume(block: u64, total: u64, available: u64) -> Option<Capacity> {
        Capacity::new(block.checked_mul(total)?, block.checked_mul(available))
    }

    pub(super) fn disks() -> Disks {
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for (label, path) in [("/", c"/"), ("/home", c"/home"), ("/var", c"/var"), ("/tmp", c"/tmp")] {
            let Ok(meta) = fs::metadata(label) else {
                continue;
            };
            if seen.contains(&meta.dev()) {
                continue;
            }
            let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
            // SAFETY: path is a static C string. Only read after successful initialization.
            let space = unsafe {
                if libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) == 0 {
                    let s = stats.assume_init();
                    volume(s.f_frsize as u64, s.f_blocks as u64, s.f_bavail as u64)
                } else {
                    None
                }
            };
            out.push((label.into(), space));
            seen.push(meta.dev());
        }
        out
    }

    fn resident(text: &str, uid: u32) -> Option<(&str, u64)> {
        // Check ownership in the same snapshot as the RSS value. Process
        // IDs may be recycled between directory enumeration and this read.
        let mut ids = text.lines().find_map(|s| s.strip_prefix("Uid:"))?.split_whitespace();
        if ids.next()?.parse::<u32>().ok()? != uid || ids.next()?.parse::<u32>().ok()? != uid {
            return None;
        }
        let name = text.lines().next()?.strip_prefix("Name:")?.trim();
        Some((name, kib(text, "VmRSS:")?))
    }

    pub(super) fn apps() -> Result<Apps, String> {
        let mut apps = Apps::default();
        let uid = unsafe { libc::geteuid() };
        let entries = fs::read_dir("/proc").map_err(|_| Language::current().pick("无法读取应用统计，请检查当前系统是否允许访问 /proc。", "Cannot read app statistics. Check access to /proc."))?;
        for entry in entries.flatten() {
            if !entry.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit) || !entry.metadata().is_ok_and(|m| m.uid() == uid) {
                continue;
            }
            let Ok(s) = fs::read_to_string(entry.path().join("status")) else { continue };
            if let Some((name, bytes)) = resident(&s, uid) {
                apps.add(name, bytes);
            }
        }
        Ok(apps)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn memory_uses_available_not_free_or_a_guessed_cache_credit() {
            let sample = "MemTotal: 100000 kB\nMemFree: 12 kB\nCached: 80000 kB\n";
            assert_eq!(parse_memory(sample).unwrap().available, None);
            let m = parse_memory(&format!("{sample}MemAvailable: 76000 kB\n")).unwrap();
            assert_eq!(m.available, Some(76000 * 1024));
            assert!(!m.low(super::super::GIB));
            assert!(parse_memory("MemTotal: 12 MB").is_none());
            assert!(parse_memory("MemTotal: 18446744073709551615 kB").is_none());
        }

        #[test]
        fn ticks_skip_guest_and_count_iowait_once() {
            assert_eq!(parse_ticks("cpu 20 10 10 35 15 4 3 3 8 5\ncpu0 1"), Some((100, 50)));
            assert_eq!(parse_ticks("cpu 1 2 3"), None);
            assert_eq!(parse_ticks("cpu 18446744073709551615 1 2 3 4 5 6 7 8"), None);
        }

        #[test]
        fn address_space_and_permissions_must_match() {
            let status = "Name: demo\nUid: 1000 1000 1000 1000\nVmRSS: 32 kB\n";
            assert_eq!(resident(status, 1000), Some(("demo", 32768)));
            assert_eq!(resident(status, 2000), None);
            assert_eq!(resident(&status.replace("1000 1000", "1000 0"), 1000), None);
            assert_eq!(resident(&status.replace("VmRSS", "VmSize"), 1000), None);
            assert!(volume(4096, u64::MAX, 0).is_none());
            assert_eq!(volume(4096, 1024, u64::MAX).unwrap().available, None);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::{Apps, Capacity, Disks, Language, Ticks};
    pub(super) fn memory() -> Option<Capacity> {
        None
    }
    pub(super) fn uptime() -> Option<u64> {
        None
    }
    pub(super) fn cpu() -> Option<Ticks> {
        None
    }
    pub(super) fn disks() -> Disks {
        Vec::new()
    }
    pub(super) fn apps() -> Result<Apps, String> {
        Err(Language::current().pick("此平台暂不支持应用统计。", "App statistics are unavailable on this system.").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_handles_idle_overflow_and_intermediate_counter_resets() {
        assert_eq!(busy((100, 80), (200, 100)), Some(80.));
        for pair in [((0, 0), (0, 0)), ((100, 80), (100, 80)), ((100, 80), (101, 85)), ((100, 80), (99, 80)), ((8, 10), (10, 11))] {
            assert_eq!(busy(pair.0, pair.1), None);
        }
        assert_eq!(busy((u64::MAX - 20, 1), (u64::MAX, 6)), Some(75.));
        assert!(Cpu::from_ticks([(100, 0), (200, 20), (190, 30), (400, 60)], 375).is_none());
    }

    #[test]
    fn cpu_distinguishes_a_peak_and_uses_weighted_time() {
        let peak = Cpu::from_ticks([(0, 0), (100, 0), (200, 100), (400, 200)], 384).unwrap();
        assert_eq!((peak.average, peak.min, peak.max), (50., 0., 100.));
        let report = system_report(Language::Zh, "测试", None, None, None, Some(peak));
        assert!(report.contains("50.0%") && report.contains("384 ms") && report.contains("波动"));
        assert!(!report.contains("三段 CPU 采样都较高"));
        let busy = Cpu::from_ticks([(0, 0), (100, 5), (200, 8), (300, 12)], 379).unwrap();
        let report = system_report(Language::En, "Fixture", Some(8), Some(12345), Capacity::new(16 * GIB, Some(GIB / 2)), Some(busy));
        assert!(report.contains("All three CPU readings") && report.contains("Available RAM was low"));
    }

    #[test]
    fn unavailable_counters_do_not_claim_zero_load_or_low_memory() {
        let report = system_report(Language::Zh, "测试", None, None, Capacity::new(4 * GIB, None), None);
        assert!(report.contains("可用量未知") && report.contains("4.0 GiB") && report.contains("未取得有效 CPU"));
        assert!(!report.contains("偏少") && !report.contains("0.0%"));
        assert!(!Capacity::new(u64::MAX, Some(u64::MAX)).unwrap().low(u64::MAX));
        assert_eq!(Capacity::new(1, Some(2)).unwrap().available, None);
        assert_eq!(size(1 << 30), "1.0 GiB");
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1), "1 B");
        assert!(!Capacity::new(10 * GIB, Some(GIB)).unwrap().low(GIB));
        assert!(!Capacity::new(10 * GIB, Some(GIB)).unwrap().low(2 * GIB));
    }

    #[test]
    fn storage_suggestions_require_both_relative_and_absolute_limits() {
        let report = disk_report(
            vec![
                ("C:".into(), Capacity::new(500 * GIB, Some(9 * GIB))),
                ("D:".into(), Capacity::new(3 * GIB, Some(GIB))),
                ("E:".into(), Capacity::new(64 * GIB, Some(GIB))),
                ("F:".into(), None),
                ("G:".into(), Capacity::new(128 * GIB, Some(0))),
            ],
            Language::Zh,
        )
        .unwrap();
        assert!(report.contains("**E:** 剩余空间较少") && report.contains("**G:** 对当前账户已无可用空间") && report.contains("| F: | — | — |") && report.contains("| G: | 0 B"));
        assert!(report.lines().filter(|s| s.starts_with('|')).all(|s| s.matches('|').count() == 4));
        assert!(disk_report(vec![("/".into(), Capacity::new(8, Some(10)))], Language::En).is_err());
        assert!(disk_report(vec![("/".into(), Capacity::new(0, Some(0)))], Language::En).is_err());
        assert_eq!(Capacity::new(100000, Some(1)).unwrap().available_text(), "1 B (<0.1%)");
    }

    #[test]
    fn application_memory_is_aggregated_limited_and_escaped() {
        let mut apps = Apps::default();
        for n in 1..=11u64 {
            apps.add(&format!("app{n}"), n << 20);
        }
        let text = apps.summary("", None, Language::En);
        assert_eq!(text.matches("MiB").count(), 10);
        assert_eq!(cell("Notepad++.exe"), "Notepad++.exe");
        assert!(!cell("__name__").contains("__"));
        assert!(!text.contains("| app1 |"));
        assert!(text.find("app11").unwrap() < text.find("app10").unwrap());
        let mut apps = Apps::default();
        apps.add("App|x\n#", 1 << 20);
        apps.add("APP|x\n#", 2 << 20);
        apps.add("other", 5 << 20);
        let text = apps.summary("app.exe", Capacity::new(4 * GIB, Some(GIB)), Language::Zh);
        assert!(text.contains("3.0 MiB") && !text.contains("other"));
        assert!(!text.contains("|x") && !text.contains("\n#"));
        assert!(text.contains("内存可用") && text.contains("共享内存"));
    }

    #[test]
    fn unreadable_or_overflowing_apps_are_not_claimed_to_be_absent() {
        let mut apps = Apps::default();
        apps.add("demo", u64::MAX);
        apps.add("demo", 1);
        apps.add("demo", 1);
        apps.add("unrelated", 1 << 30);
        let text = apps.summary("demo", None, Language::En);
        assert!(text.contains("No readable matches") && !text.contains("EiB") && !text.contains("unrelated"));
    }
}

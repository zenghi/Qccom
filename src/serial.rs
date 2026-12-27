//! 串口后台线程：端口扫描、收发、自动波特率识别。
//! UI 线程只通过 channel 和这些线程通信，界面永远不会被 IO 卡住。

use crate::i18n::{t, tf};
use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};
pub(crate) mod recovery;
#[cfg(windows)]
use serialport::COMPort as NativePort;
#[cfg(unix)]
use serialport::TTYPort as NativePort;
use serialport::{DataBits, FlowControl, Parity, SerialPort, SerialPortType, StopBits};

pub const COMMON_BAUDS: &[u32] = &[
    1200, 2400, 4800, 9600, 14400, 19200, 38400, 57600, 74880, 115200, 230400, 256000, 460800, 500000, 921600, 1000000, 1500000, 2000000, 3000000,
];

/// 自动识别时的尝试顺序：最常见的放前面，命中高置信度可提前结束。
const AUTOBAUD_ORDER: &[u32] = &[
    115200, 9600, 921600, 57600, 460800, 230400, 38400, 19200, 1500000, 2000000, 74880, 4800, 1000000, 500000, 256000, 3000000, 2400, 1200,
];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub struct PortConfig {
    pub baud: u32,
    pub data_bits: u8,
    pub parity: u8, // 0 无 1 奇 2 偶
    pub stop_bits: u8,
    pub flow: u8, // 0 无 1 软件 2 硬件
}

impl Default for PortConfig {
    fn default() -> Self {
        Self {
            baud: 115200,
            data_bits: 8,
            parity: 0,
            stop_bits: 1,
            flow: 0,
        }
    }
}

impl PortConfig {
    pub fn short(&self) -> String {
        let p = ["N", "O", "E"][self.parity.min(2) as usize];
        format!("{}{}{}", self.data_bits, p, self.stop_bits)
    }

    pub fn builder(&self, name: &str) -> serialport::SerialPortBuilder {
        serialport::new(name, self.baud)
            .data_bits(match self.data_bits {
                5 => DataBits::Five,
                6 => DataBits::Six,
                7 => DataBits::Seven,
                _ => DataBits::Eight,
            })
            .parity(match self.parity {
                1 => Parity::Odd,
                2 => Parity::Even,
                _ => Parity::None,
            })
            .stop_bits(if self.stop_bits == 2 { StopBits::Two } else { StopBits::One })
            .flow_control(match self.flow {
                1 => FlowControl::Software,
                2 => FlowControl::Hardware,
                _ => FlowControl::None,
            })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct PortEntry {
    pub name: String,
    /// 设备描述，比如 "CH340 (1a86:7523)"
    pub desc: String,
}

pub enum Cmd {
    Send(Vec<u8>),
    /// Log this transmission after the transport confirms the write.
    SendObserved(Vec<u8>),
    /// The UI alone owns this round's permit. A stopped, expired or replaced
    /// run must not leave a queued serial write behind.
    Retest(Vec<u8>, std::sync::Weak<()>, Instant),
    Reapply,
    SetDtr(bool),
    SetRts(bool),
    /// MQTT：订阅 / 取消订阅 / 修改发布主题、QoS、保留标志
    Subscribe(String, u8),
    Unsubscribe(String),
    PubOptions(String, u8, bool),
    /// 发送 Break 信号，持续毫秒数
    Break(u32),
    /// 依次设置 DTR / RTS 并保持一段时间（复位、进下载模式这类时序）；None = 不变
    Pulse(Vec<(Option<bool>, Option<bool>, u32)>),
    /// Close the serial handle before letting a terminal command continue.
    Release(Sender<()>),
    Close,
}

pub enum Evt {
    /// Local FIFO marker for consuming the data already queued at a recording boundary.
    RecordingBoundary,
    /// (连接代号, 端口名)
    Opened(u64, String),
    Data(u64, Vec<u8>),
    Sent(u64, Vec<u8>),
    RetestSent(u64, Vec<u8>, std::sync::Weak<()>),
    /// 一整包数据，带来源标签（MQTT 主题、UDP 对方地址）
    Packet(String, Vec<u8>),
    /// 网络连接的状态提示（客户端上线、订阅成功等）
    Sys(String),
    /// TCP 服务器当前连接的客户端数
    Peers(usize),
    /// None = 用户主动关闭；Some(err) = 出错/设备拔出
    Closed(u64, Option<String>),
    /// 输入信号线状态变化：(连接代号, [CTS, DSR, RI, CD])
    Signals(u64, [bool; 4]),
    LineNotice(u64, String),
    /// One observed set of Win32 line flags. Never infer a dropped byte count.
    DriverFault(u64, u32, i64),
    /// 双口监听时第二个串口（B）收到的数据
    DataB(u64, Vec<u8>),
    AutoBaudProgress(u32),
    AutoBaudDone(Result<(u32, f32), String>),
}

fn command_line_port_present(name: &str) -> bool {
    #[cfg(windows)]
    {
        // Virtual COM drivers may register a DOS device without a serial-class device.
        let name: Vec<u16> = name.trim_start_matches(r"\\.\").encode_utf16().chain(Some(0)).collect();
        let mut target = [0u16; 1024];
        unsafe { windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) != 0 }
    }
    #[cfg(not(windows))]
    {
        std::path::Path::new(name).exists()
    }
}

/// 每秒扫描一次端口，列表有变化才通知 UI（热插拔）。
pub fn spawn_port_scanner(extra_port: Option<String>, tx: Sender<Vec<PortEntry>>, ctx: egui::Context) {
    thread::Builder::new()
        .name("port-scan".into())
        .spawn(move || {
            let mut last: Option<Vec<PortEntry>> = None;
            loop {
                // An enumeration error is not a report that every device disappeared.
                if let Ok(mut list) = try_scan_ports() {
                    // Track explicitly requested virtual ports even when the serial class omits them.
                    if let Some(name) = extra_port.as_ref().filter(|p| command_line_port_present(p)) {
                        if !list.iter().any(|p| p.name == *name || cfg!(windows) && p.name.eq_ignore_ascii_case(name)) {
                            list.push(PortEntry {
                                name: name.clone(),
                                desc: t("命令行指定").into(),
                            });
                        }
                    }
                    if last.as_ref() != Some(&list) {
                        if tx.send(list.clone()).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                        last = Some(list);
                    }
                }
                thread::sleep(Duration::from_millis(1000));
            }
        })
        .ok();
}

pub(crate) fn scan_ports() -> Vec<PortEntry> {
    try_scan_ports().unwrap_or_default()
}

pub(crate) fn try_scan_ports() -> serialport::Result<Vec<PortEntry>> {
    let mut out: Vec<PortEntry> = serialport::available_ports()?
        .into_iter()
        .filter(|p| {
            // Linux 下 /dev/ttyS* 往往有几十个空壳端口，只保留真实设备
            !(cfg!(target_os = "linux") && p.port_name.starts_with("/dev/ttyS") && matches!(p.port_type, SerialPortType::Unknown))
        })
        .map(|p| {
            let desc = match &p.port_type {
                SerialPortType::UsbPort(u) => {
                    let name = u.product.clone().or_else(|| u.manufacturer.clone()).unwrap_or_else(|| "USB".into());
                    format!("{} ({:04x}:{:04x})", name, u.vid, u.pid)
                }
                SerialPortType::BluetoothPort => t("蓝牙").into(),
                SerialPortType::PciPort => "PCI".into(),
                SerialPortType::Unknown => String::new(),
            };
            PortEntry { name: p.port_name, desc }
        })
        .collect();
    // COM3 排在 COM10 前面
    out.sort_by(|a, b| natural_key(&a.name).cmp(&natural_key(&b.name)));
    out.dedup_by(|a, b| a.name == b.name);
    // 电路仿真里的串口排在最后
    out.extend(crate::circuit::simport::list().into_iter().map(|(name, desc)| PortEntry { name, desc }));
    Ok(out)
}

fn natural_key(s: &str) -> (String, u64) {
    let digits: String = s.chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    let n: u64 = digits.chars().rev().collect::<String>().parse().unwrap_or(0);
    (s[..s.len() - digits.len()].to_string(), n)
}

pub struct Connection {
    pub cmd: Sender<Cmd>,
}

/// 启动收发线程。驱动打开结果异步返回 Opened 或 Closed，UI 不等待驱动和占用查询。
pub fn open(gen: u64, name: &str, cfg: PortConfig, dtr: bool, rts: bool, tx: Sender<Evt>, ctx: egui::Context) -> Result<Connection, String> {
    open_side(gen, name, cfg, dtr, rts, false, tx, ctx)
}

/// side_b = 双口监听的第二个串口：数据用 DataB 送出
#[allow(clippy::too_many_arguments)]
pub fn open_side(gen: u64, name: &str, cfg: PortConfig, dtr: bool, rts: bool, side_b: bool, tx: Sender<Evt>, ctx: egui::Context) -> Result<Connection, String> {
    if name.starts_with(crate::circuit::simport::PREFIX) {
        return open_sim(gen, name, cfg, side_b, tx, ctx);
    }
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let name = name.to_string();
    thread::Builder::new()
        .name("serial-io".into())
        .spawn(move || {
            let mut port = match cfg.builder(&name).timeout(Duration::from_millis(20)).open_native() {
                Ok(port) => port,
                Err(e) => {
                    let error = crate::portuse::busy_hint(&name, &e.to_string());
                    let _ = tx.send(Evt::Closed(gen, Some(error)));
                    ctx.request_repaint();
                    return;
                }
            };
            // Unplug, cancel or handoff may have happened while the driver was opening.
            let first = match cmd_rx.try_recv() {
                Ok(Cmd::Close) | Err(TryRecvError::Disconnected) => return,
                Ok(Cmd::Release(done)) => {
                    drop(port);
                    let _ = done.send(());
                    return;
                }
                Ok(cmd) => Some(cmd),
                Err(TryRecvError::Empty) => None,
            };
            let mut monitor = recovery::Monitor::new(&port, cfg);
            if port.write_data_terminal_ready(dtr).is_ok() {
                monitor.pin(true, dtr);
            }
            if port.write_request_to_send(rts).is_ok() {
                monitor.pin(false, rts);
            }
            io_loop(gen, port, name, side_b, cmd_rx, tx, ctx, monitor, first)
        })
        .map_err(|e| e.to_string())?;
    Ok(Connection { cmd: cmd_tx })
}

/// 电路仿真里的串口：数据走 simport 的共享缓冲
fn open_sim(gen: u64, name: &str, cfg: PortConfig, side_b: bool, tx: Sender<Evt>, ctx: egui::Context) -> Result<Connection, String> {
    use crate::circuit::simport;
    if !simport::open(name, cfg.baud) {
        return Err(t("仿真串口不存在：先在「电路仿真」里放 USB 转 TTL 或 USB 供电的开发板").into());
    }
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let name = name.to_string();
    thread::Builder::new()
        .name("sim-serial".into())
        .spawn(move || {
            let _ = tx.send(Evt::Opened(gen, name.clone()));
            ctx.request_repaint();
            let mut release = None;
            let reason = loop {
                match simport::read(&name) {
                    None => break Some(t("仿真串口已移除").to_string()),
                    Some(d) if !d.is_empty() => {
                        if tx.send(if side_b { Evt::DataB(gen, d) } else { Evt::Data(gen, d) }).is_err() {
                            break None;
                        }
                        ctx.request_repaint_after(Duration::from_millis(33));
                    }
                    _ => {}
                }
                match cmd_rx.try_recv() {
                    Ok(Cmd::Send(d)) => simport::write(&name, &d),
                    Ok(Cmd::SendObserved(d)) => {
                        simport::write(&name, &d);
                        let _ = tx.send(Evt::Sent(gen, d));
                        ctx.request_repaint();
                    }
                    Ok(Cmd::Close) | Err(TryRecvError::Disconnected) => break None,
                    Ok(Cmd::Release(done)) => {
                        release = Some(done);
                        break None;
                    }
                    _ => {}
                }
                thread::sleep(Duration::from_millis(5));
            };
            simport::close(&name);
            if let Some(done) = release {
                let _ = done.send(());
            }
            let _ = tx.send(Evt::Closed(gen, reason));
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(Connection { cmd: cmd_tx })
}

pub(crate) fn retest_allowed(permit: &std::sync::Weak<()>, until: Instant) -> bool {
    permit.strong_count() > 0 && Instant::now() < until
}

fn read_signals(port: &mut NativePort) -> [bool; 4] {
    [
        port.read_clear_to_send().unwrap_or(false),
        port.read_data_set_ready().unwrap_or(false),
        port.read_ring_indicator().unwrap_or(false),
        port.read_carrier_detect().unwrap_or(false),
    ]
}

#[allow(clippy::too_many_arguments)]
fn io_loop(gen: u64, mut port: NativePort, name: String, side_b: bool, cmd_rx: Receiver<Cmd>, tx: Sender<Evt>, ctx: egui::Context, mut monitor: recovery::Monitor, mut first: Option<Cmd>) {
    let _ = tx.send(Evt::Opened(gen, name));
    ctx.request_repaint();
    let mut buf = vec![0u8; 16 * 1024];
    let mut signals: Option<[bool; 4]> = None;
    let mut sig_at = Instant::now() - Duration::from_secs(1);
    let reason = loop {
        #[cfg(windows)]
        if let Some(message) = monitor.poll(&mut port) {
            let _ = tx.send(Evt::LineNotice(gen, message));
            ctx.request_repaint();
        }
        #[cfg(windows)]
        if monitor.faults != 0 && !side_b {
            let _ = tx.send(Evt::DriverFault(gen, monitor.faults, chrono::Utc::now().timestamp_micros()));
            ctx.request_repaint_after(Duration::from_millis(35));
        }
        // 输入信号线每 250 ms 看一次，有变化才通知
        if !side_b && sig_at.elapsed() >= Duration::from_millis(250) {
            sig_at = Instant::now();
            let now = read_signals(&mut port);
            if signals != Some(now) {
                signals = Some(now);
                let _ = tx.send(Evt::Signals(gen, now));
                ctx.request_repaint();
            }
        }
        match port.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                let d = buf[..n].to_vec();
                if tx.send(if side_b { Evt::DataB(gen, d) } else { Evt::Data(gen, d) }).is_err() {
                    break None;
                }
                // 合并重绘：最多约 30 FPS，数据再快界面也不会把 CPU 吃满
                ctx.request_repaint_after(Duration::from_millis(33));
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => break Some(e.to_string()),
        }
        loop {
            match first.take().map_or_else(|| cmd_rx.try_recv(), Ok) {
                Ok(cmd @ (Cmd::Send(_) | Cmd::SendObserved(_) | Cmd::Retest(..))) => {
                    let (data, observed, retest) = match cmd {
                        Cmd::Send(data) => (data, false, None),
                        Cmd::SendObserved(data) => (data, true, None),
                        Cmd::Retest(data, permit, until) => {
                            if side_b || !retest_allowed(&permit, until) {
                                continue;
                            }
                            (data, true, Some(permit))
                        }
                        _ => unreachable!(),
                    };
                    if let Err(e) = port.write_all(&data).and_then(|_| port.flush()) {
                        // 写超时不算断开，其他错误算
                        if e.kind() != std::io::ErrorKind::TimedOut {
                            let _ = tx.send(Evt::Closed(gen, Some(e.to_string())));
                            ctx.request_repaint();
                            return;
                        }
                    } else if let Some(permit) = retest {
                        let _ = tx.send(Evt::RetestSent(gen, data, permit));
                        ctx.request_repaint();
                    } else if observed {
                        let _ = tx.send(Evt::Sent(gen, data));
                        ctx.request_repaint_after(Duration::from_millis(33));
                    }
                }
                Ok(Cmd::Reapply) => {
                    let message = match monitor.apply(&mut port) {
                        Ok(()) => t("已重新应用串口参数").to_owned(),
                        Err(e) => tf("串口参数恢复失败：{}", &[&e]),
                    };
                    let _ = tx.send(Evt::LineNotice(gen, message));
                    ctx.request_repaint();
                }
                Ok(Cmd::SetDtr(v)) => {
                    if port.write_data_terminal_ready(v).is_ok() {
                        monitor.pin(true, v);
                    }
                }
                Ok(Cmd::SetRts(v)) => {
                    if port.write_request_to_send(v).is_ok() {
                        monitor.pin(false, v);
                    }
                }
                Ok(Cmd::Break(ms)) => {
                    let _ = port.set_break();
                    thread::sleep(Duration::from_millis(ms.clamp(1, 5000) as u64));
                    let _ = port.clear_break();
                }
                Ok(Cmd::Pulse(steps)) => {
                    for (dtr, rts, ms) in steps {
                        if let Some(v) = dtr {
                            if port.write_data_terminal_ready(v).is_ok() {
                                monitor.pin(true, v);
                            }
                        }
                        if let Some(v) = rts {
                            if port.write_request_to_send(v).is_ok() {
                                monitor.pin(false, v);
                            }
                        }
                        thread::sleep(Duration::from_millis(ms.min(5000) as u64));
                    }
                }
                Ok(Cmd::Subscribe(..) | Cmd::Unsubscribe(_) | Cmd::PubOptions(..)) => {}
                Ok(Cmd::Release(done)) => {
                    drop(port);
                    let _ = done.send(());
                    let _ = tx.send(Evt::Closed(gen, None));
                    ctx.request_repaint();
                    return;
                }
                Ok(Cmd::Close) | Err(TryRecvError::Disconnected) => {
                    let _ = tx.send(Evt::Closed(gen, None));
                    ctx.request_repaint();
                    return;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    };
    let _ = tx.send(Evt::Closed(gen, reason));
    ctx.request_repaint();
}

/// 自动识别波特率：依次用候选波特率监听一小段时间，给收到的数据“可读性”打分，取最高分。
/// 需要设备在此期间持续有输出（大多数设备上电/运行时都会打日志）。
pub fn spawn_autobaud(name: String, cfg: PortConfig, tx: Sender<Evt>, ctx: egui::Context) {
    thread::Builder::new()
        .name("autobaud".into())
        .spawn(move || {
            let r = autobaud(&name, cfg, &tx, &ctx);
            let _ = tx.send(Evt::AutoBaudDone(r));
            ctx.request_repaint();
        })
        .ok();
}

fn autobaud(name: &str, cfg: PortConfig, tx: &Sender<Evt>, ctx: &egui::Context) -> Result<(u32, f32), String> {
    let mut best: Option<(u32, f32, usize)> = None;
    let mut any_data = false;
    for &baud in AUTOBAUD_ORDER {
        let _ = tx.send(Evt::AutoBaudProgress(baud));
        ctx.request_repaint();
        let mut c = cfg;
        c.baud = baud;
        // 刚断开的连接可能还没完全释放端口，失败时稍等重试
        let mut tries = 0;
        let mut port = loop {
            match c.builder(name).timeout(Duration::from_millis(30)).open() {
                Ok(p) => break p,
                Err(_) if tries < 10 => {
                    tries += 1;
                    thread::sleep(Duration::from_millis(60));
                }
                Err(e) => return Err(tf("无法打开 {}: {}", &[&name, &crate::portuse::busy_hint(name, &e.to_string())])),
            }
        };
        let _ = port.clear(serialport::ClearBuffer::Input);
        let mut data = Vec::with_capacity(1024);
        let mut buf = [0u8; 1024];
        let start = Instant::now();
        // 丢掉切换瞬间的前几个字节，避免半个字节造成误判
        let mut skipped = false;
        while start.elapsed() < Duration::from_millis(350) && data.len() < 512 {
            if let Ok(n) = port.read(&mut buf) {
                if n > 0 {
                    if !skipped && n > 2 {
                        data.extend_from_slice(&buf[2..n]);
                    } else if skipped {
                        data.extend_from_slice(&buf[..n]);
                    }
                    skipped = true;
                }
            }
        }
        drop(port);
        if data.is_empty() {
            continue;
        }
        any_data = true;
        let s = score(&data);
        if best.map_or(true, |(_, bs, bl)| s > bs || (s == bs && data.len() > bl)) {
            best = Some((baud, s, data.len()));
        }
        if s >= 0.97 && data.len() >= 32 {
            break; // 高置信度，提前结束
        }
    }
    match best {
        Some((baud, s, len)) if s >= 0.80 && len >= 6 => Ok((baud, s)),
        Some((baud, s, _)) => Err(tf("数据可读性太低（最佳 {}，置信度 {}%），可能是二进制协议或非常用波特率", &[&baud, &format!("{:.0}", s * 100.0)])),
        None if !any_data => Err(t("识别期间没有收到任何数据，请让设备输出日志（如复位）后重试").into()),
        None => Err(t("识别失败").into()),
    }
}

/// 可读性评分 0..1：可打印 ASCII、常见控制符、合法 UTF-8/GBK 多字节都算“好字节”。
pub fn score(data: &[u8]) -> f32 {
    if data.is_empty() {
        return 0.0;
    }
    let good_char = |c: char| {
        if c.is_ascii() {
            matches!(c as u8, 0x20..=0x7e | b'\r' | b'\n' | b'\t' | 0x1b)
        } else {
            !c.is_control() && c != '\u{fffd}'
        }
    };
    let ascii_good = |b: u8| matches!(b, 0x20..=0x7e | b'\r' | b'\n' | b'\t' | 0x1b);
    // UTF-8 视角
    let mut good = 0usize;
    let mut rest = data;
    while !rest.is_empty() {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                good += s.chars().filter(|c| good_char(*c)).map(|c| c.len_utf8()).sum::<usize>();
                break;
            }
            Err(e) => {
                let (ok, bad) = rest.split_at(e.valid_up_to());
                let s = std::str::from_utf8(ok).unwrap_or("");
                good += s.chars().filter(|c| good_char(*c)).map(|c| c.len_utf8()).sum::<usize>();
                let skip = e.error_len().unwrap_or(bad.len()).max(1);
                rest = &bad[skip.min(bad.len())..];
            }
        }
    }
    let utf8 = good as f32 / data.len() as f32;
    // GBK 视角
    let mut gbk_good = 0usize;
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        if ascii_good(b) {
            gbk_good += 1;
            i += 1;
        } else if (0xa1..=0xf7).contains(&b) && i + 1 < data.len() && (0xa1..=0xfe).contains(&data[i + 1]) {
            // 只认 GB2312 区（常用汉字和全角符号），随机字节很难凑出来
            gbk_good += 2;
            i += 2;
        } else {
            i += 1;
        }
    }
    let gbk = gbk_good as f32 / data.len() as f32;
    utf8.max(gbk * 0.95)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_serial_port_reports_error_from_worker() {
        let (tx, rx) = mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("absent-device");
        let _conn = open(42, path.to_str().unwrap(), PortConfig::default(), false, false, tx, Default::default()).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Evt::Closed(42, Some(_)))));
    }

    #[test]
    fn readable_text_scores_high() {
        assert!(score(b"I (123) wifi: connected\r\n[INFO] boot ok\r\n") > 0.99);
        assert!(score("温度=25.3℃ 正常\r\n".as_bytes()) > 0.99);
    }

    #[test]
    fn garbage_scores_low() {
        let g: Vec<u8> = (0..200u32).map(|i| (i.wrapping_mul(97).wrapping_add(13) % 256) as u8 | 0x80).collect();
        assert!(score(&g) < 0.8, "{}", score(&g));
        assert!(score(&[0u8; 64]) < 0.1);
        assert!(score(&[0xffu8, 0xfe, 0x00, 0xf0, 0x80, 0x00, 0xff, 0xe0].repeat(10)) < 0.5);
    }

    #[test]
    fn natural_sort() {
        assert!(natural_key("COM3") < natural_key("COM10"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reapply_preserves_open_handle_and_rx_across_a_partial_line() {
        use portable_pty::{native_pty_system, PtySize};
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let port = pair.master.tty_name().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        let (tx, rx) = mpsc::channel();
        let conn = open(19, port.to_str().unwrap(), PortConfig::default(), false, false, tx, Default::default()).unwrap();
        let mut data = vec![];
        let mut applied = false;
        let deadline = Instant::now() + Duration::from_secs(5);
        writer.write_all(b"+CSQ: 27,").unwrap();
        conn.cmd.send(Cmd::Reapply).unwrap();
        let expected = b"+CSQ: 27,99\r\n\x00\xffOK\r\n";
        while data.len() < expected.len() {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap() {
                Evt::Data(19, bytes) => data.extend(bytes),
                Evt::LineNotice(19, msg) => {
                    assert_eq!(msg, t("已重新应用串口参数"));
                    assert!(!applied);
                    applied = true;
                    writer.write_all(b"99\r\n\x00\xffOK\r\n").unwrap();
                }
                Evt::Closed(..) => panic!("unexpected close"),
                _ => {}
            }
        }
        assert!(applied);
        assert_eq!(data, expected);
        conn.cmd.send(Cmd::Close).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn terminal_handoff_releases_the_serial_handle_before_acknowledging() {
        use portable_pty::{native_pty_system, PtySize};
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let name = pair.master.tty_name().unwrap();
        let name = name.to_str().unwrap();
        let original = std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| std::fs::read_link(entry.path()).ok())
            .filter(|path| path == std::path::Path::new(name))
            .count();
        let cfg = PortConfig::default();
        let (events, _rx) = mpsc::channel();
        let conn = open(1, name, cfg, false, false, events, Default::default()).unwrap();
        let (done, released) = mpsc::channel();
        conn.cmd.send(Cmd::Release(done)).unwrap();
        released.recv_timeout(Duration::from_secs(2)).unwrap();
        // The worker must have closed its descriptor before the acknowledgement.
        // Other tests may fork concurrently. An inherited flock can last until exec.
        let descriptors = std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| std::fs::read_link(entry.path()).ok())
            .filter(|path| path == std::path::Path::new(name))
            .count();
        assert_eq!(descriptors, original, "serial worker still owns the PTY");
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            match cfg.builder(name).open() {
                Ok(_) => break,
                Err(error) if Instant::now() >= deadline => panic!("failed to reclaim {name}: {error}"),
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        }
    }
}

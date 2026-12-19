//! A serial recording owns one FIFO and one file writer. Reconnecting never
//! reuses a queue, so a late flush cannot send data into the next file.
use super::{with_path, Limits, Recorder};
use crate::i18n::t;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_PENDING: usize = 4 * 1024 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_millis(100);

struct Line {
    text: String,
    limits: Limits,
    at: Instant,
}

impl Line {
    fn cost(&self) -> usize {
        // Account for short lines, queue nodes and allocator overhead too.
        self.text.capacity().saturating_add(128)
    }
}

#[derive(Default)]
struct Progress {
    path: Option<(PathBuf, bool)>,
    failed: bool,
}

pub(crate) struct Writer {
    path: PathBuf,
    queue: mpsc::Sender<Line>,
    pending: Arc<AtomicUsize>,
    progress: Arc<Mutex<Progress>>,
}

fn stem(port: &str) -> String {
    let port = port.strip_prefix(r"\\.\").unwrap_or(port);
    let safe: String = port.chars().take(48).map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let safe = safe.trim_matches('_');
    // Prefix also makes Windows device names (CON, COM1, ...) safe.
    format!("uart_{}_{}", if safe.is_empty() { "serial" } else { safe }, chrono::Local::now().format("%Y%m%d_%H%M%S_%3f"))
}

fn create(dir: &Path, name: &str) -> io::Result<Recorder> {
    std::fs::create_dir_all(dir).map_err(|e| with_path(e, dir))?;
    for n in 1u64.. {
        // Keep the dash distinct from the _002, _003 split suffixes.
        let file = if n == 1 { format!("{name}.log") } else { format!("{name}-{n}.log") };
        match Recorder::start(dir.join(file)) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            other => return other,
        }
    }
    unreachable!()
}

impl Writer {
    pub(crate) fn start(dir: &Path, port: &str) -> io::Result<(Self, JoinHandle<io::Result<()>>)> {
        if dir.as_os_str().is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, t("请先选择录制目录")));
        }
        let dir = dir.to_owned();
        let name = stem(port);
        let (queue, rx) = mpsc::channel();
        let writer = Self {
            path: dir.join(format!("{name}.log")),
            queue,
            pending: Arc::default(),
            progress: Arc::default(),
        };
        let pending = writer.pending.clone();
        let progress = writer.progress.clone();
        let worker = thread::Builder::new().name("serial-log".into()).spawn(move || {
            let result = write_log(&dir, &name, rx, &pending, &progress);
            if result.is_err() {
                progress.lock().unwrap().failed = true;
            }
            result
        })?;
        Ok((writer, worker))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// A single producer reserves bytes before sending. A slow or disconnected
    /// drive may stop this recording with an error, never block serial RX.
    pub(crate) fn append(&self, text: String, limits: Limits) -> io::Result<bool> {
        let line = Line { text, limits, at: Instant::now() };
        let cost = line.cost();
        if self.pending.load(Ordering::Relaxed).saturating_add(cost) > MAX_PENDING {
            return Err(with_path(io::Error::other(t("录制缓冲已满，请检查存储设备")), &self.path));
        }
        self.pending.fetch_add(cost, Ordering::Relaxed);
        // A disconnected worker reports its I/O error through its JoinHandle,
        // even if the connection was already closed or the tab was removed.
        if self.queue.send(line).is_err() {
            self.pending.fetch_sub(cost, Ordering::Relaxed);
        }
        Ok(false)
    }

    /// Status is coalesced, independent of UI polling and without holding a
    /// lock during filesystem operations. None indicates that writing failed.
    pub(crate) fn poll(&mut self) -> Option<bool> {
        let mut status = self.progress.lock().unwrap();
        if status.failed {
            return None;
        }
        if let Some((path, rotated)) = status.path.take() {
            self.path = path;
            return Some(rotated);
        }
        Some(false)
    }
}

fn write_log(dir: &Path, name: &str, rx: mpsc::Receiver<Line>, pending: &AtomicUsize, progress: &Mutex<Progress>) -> io::Result<()> {
    let mut file = create(dir, name)?;
    progress.lock().unwrap().path = Some((file.path().to_owned(), false));
    loop {
        let Ok(mut line) = rx.recv() else { return file.flush() };
        let start = Instant::now();
        loop {
            let cost = line.cost();
            if file.append_at(&line.text, line.limits, line.at)? {
                progress.lock().unwrap().path = Some((file.path().to_owned(), true));
            }
            pending.fetch_sub(cost, Ordering::Relaxed);
            let Some(wait) = FLUSH_INTERVAL.checked_sub(start.elapsed()) else { break };
            match rx.recv_timeout(wait) {
                Ok(next) => line = next,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return file.flush(),
            }
        }
        file.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::tests::TempDir;
    use std::fs;

    #[test]
    fn portable_names_cannot_escape_the_selected_directory() {
        assert!(stem(r"\\.\COM37").starts_with("uart_COM37_"));
        assert!(stem(r"../../").starts_with("uart_serial_"));
        for input in ["/dev/pts/0", r#"C:\dir/CON?*:"<>|. "#, "串口\n1", "COM3"] {
            let name = stem(input);
            assert!(name.starts_with("uart_"));
            assert!(name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-'));
        }
        assert!(stem(&"串".repeat(1000)).len() < 240);
    }

    #[test]
    fn simultaneous_creates_skip_existing_base_and_rotated_parts() {
        let dir = TempDir::new();
        let folder = dir.0.join("logs");
        let first = create(&folder, "same").unwrap();
        let mut second = create(&folder, "same").unwrap();
        fs::write(folder.join("same-2_002.log"), "old").unwrap();
        let limits = Limits { bytes: 2, ..Default::default() };
        second.append("a", limits).unwrap();
        second.append("b", limits).unwrap();
        assert_eq!(first.path(), folder.join("same.log"));
        assert_eq!(second.path(), folder.join("same-2_003.log"));
        assert_eq!(fs::read(folder.join("same-2_002.log")).unwrap(), b"old");
    }

    #[test]
    fn dropping_sender_flushes_pending_rows_in_order_and_rotates() {
        let dir = TempDir::new();
        let (writer, worker) = Writer::start(&dir.0, "COM99").unwrap();
        let path = writer.path().to_owned();
        let limits = Limits { bytes: 6, ..Default::default() };
        for line in ["ab", "cd", "ef"] {
            writer.append(line.to_owned(), limits).unwrap();
        }
        drop(writer);
        worker.join().unwrap().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"ab\ncd\n");
        assert_eq!(fs::read(crate::record::part_path(&path, 2)).unwrap(), b"ef\n");
    }

    #[test]
    fn full_queue_is_an_explicit_error_and_keeps_accepted_data() {
        let dir = TempDir::new();
        let (writer, worker) = Writer::start(&dir.0, "COM10").unwrap();
        let path = writer.path().to_owned();
        writer.append("ok".into(), Limits::default()).unwrap();
        assert!(writer.append(String::with_capacity(MAX_PENDING), Limits::default()).is_err());
        drop(writer);
        worker.join().unwrap().unwrap();
        assert_eq!(fs::read(path).unwrap(), b"ok\n");
    }
}

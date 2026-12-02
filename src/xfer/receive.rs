use super::{crc16_ccitt, Out, ACK, C, CAN, EOT, NAK, SOH, STX};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReceiveMode {
    Xcrc,
    Xsum,
    Ymodem,
}

struct Incoming {
    temp: NamedTempFile,
    path: PathBuf,
    size: Option<u64>,
    written: u64,
}

impl Incoming {
    fn new(path: PathBuf, size: Option<u64>) -> io::Result<Self> {
        if path.try_exists()? {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, path.display().to_string()));
        }
        let temp = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        Ok(Self { temp, path, size, written: 0 })
    }

    fn finish(mut self) -> io::Result<()> {
        if self.size.is_some_and(|n| n != self.written) {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "incomplete YMODEM file"));
        }
        self.temp.as_file_mut().flush()?;
        self.temp.persist_noclobber(self.path)?;
        Ok(())
    }
}

pub struct Receiver {
    mode: ReceiveMode,
    destination: PathBuf,
    file: Option<Incoming>,
    frame: Vec<u8>,
    next: u8,
    previous: Option<u8>,
    pending_can: bool,
    after_eot: bool,
    retries: u8,
    last: Instant,
    pub final_packet: Vec<u8>,
    pub files: usize,
    pub bytes: u64,
}

impl Receiver {
    pub fn new(mode: ReceiveMode, destination: PathBuf) -> io::Result<Self> {
        let y = mode == ReceiveMode::Ymodem;
        let file = if y { None } else { Some(Incoming::new(destination.clone(), None)?) };
        Ok(Self {
            mode,
            destination,
            file,
            frame: Vec::with_capacity(1029),
            next: if y { 0 } else { 1 },
            previous: None,
            pending_can: false,
            after_eot: false,
            retries: 0,
            last: Instant::now(),
            final_packet: vec![],
            files: 0,
            bytes: 0,
        })
    }

    pub fn request(&self) -> u8 {
        if self.mode == ReceiveMode::Xsum {
            NAK
        } else {
            C
        }
    }

    fn retry(&mut self, signal: u8) -> Vec<Out> {
        self.retries += 1;
        if self.retries > 10 {
            return vec![Out::Send(vec![CAN, CAN]), Out::Fail("transfer retry limit exceeded".into())];
        }
        vec![Out::Send(vec![signal])]
    }

    pub fn tick(&mut self) -> Vec<Out> {
        if self.last.elapsed() < Duration::from_secs(5) {
            return vec![];
        }
        self.last = Instant::now();
        let start = self.frame.is_empty() && (self.previous.is_none() || self.header_ack());
        self.frame.clear();
        self.pending_can = false;
        self.retry(if start { self.request() } else { NAK })
    }

    fn header_ack(&self) -> bool {
        self.mode == ReceiveMode::Ymodem && self.previous == Some(0) && self.file.as_ref().is_some_and(|f| f.written == 0)
    }

    // 返回消费长度，让结束帧后的终端提示符走普通接收路径。
    pub fn read(&mut self, data: &[u8]) -> (usize, Vec<Out>) {
        let mut out = Vec::new();
        for (i, &b) in data.iter().enumerate() {
            let event = if self.frame.is_empty() {
                let cancelled = self.pending_can && b == CAN;
                self.pending_can = b == CAN;
                if cancelled {
                    Ok(vec![Out::Fail("cancelled by sender".into())])
                } else if b == EOT {
                    self.eot()
                } else {
                    if matches!(b, SOH | STX) {
                        self.frame.push(b);
                        self.last = Instant::now();
                    }
                    continue;
                }
            } else {
                self.frame.push(b);
                self.last = Instant::now();
                let size = if self.frame[0] == STX { 1024 } else { 128 };
                if self.frame.len() < 3 + size + if self.mode == ReceiveMode::Xsum { 1 } else { 2 } {
                    continue;
                }
                let event = self.packet(size);
                self.frame.clear();
                event
            };
            self.last = Instant::now();
            let events = event.unwrap_or_else(|e| vec![Out::Send(vec![CAN, CAN]), Out::Fail(e.to_string())]);
            let finished = events.iter().any(|e| matches!(e, Out::Done | Out::Fail(_)));
            out.extend(events);
            if finished {
                return (i + 1, out);
            }
        }
        (data.len(), out)
    }

    fn eot(&mut self) -> io::Result<Vec<Out>> {
        if let Some(file) = self.file.take() {
            file.finish()?;
            self.files += 1;
            self.retries = 0;
        } else if !self.after_eot {
            return Ok(self.retry(NAK));
        }
        if self.mode != ReceiveMode::Ymodem {
            self.final_packet.push(EOT);
            return Ok(vec![Out::Send(vec![ACK]), Out::Done]);
        }
        self.after_eot = true;
        self.previous = None;
        self.next = 0;
        Ok(vec![Out::Send(vec![ACK, C])])
    }

    fn packet(&mut self, size: usize) -> io::Result<Vec<Out>> {
        let n = self.frame[1];
        let body = &self.frame[3..3 + size];
        let tail = &self.frame[3 + size..];
        let valid = if self.mode == ReceiveMode::Xsum {
            tail[0] == body.iter().fold(0u8, |a, b| a.wrapping_add(*b))
        } else {
            tail == crc16_ccitt(body, 0).to_be_bytes()
        };
        if !valid || self.frame[2] != !n {
            return Ok(self.retry(NAK));
        }
        if self.previous == Some(n) {
            return Ok(vec![Out::Send(if self.header_ack() { vec![ACK, C] } else { vec![ACK] })]);
        }
        if self.next != n {
            return Ok(self.retry(NAK));
        }
        self.retries = 0;
        self.after_eot = false;
        self.previous = Some(n);
        self.next = n.wrapping_add(1);
        if let Some(f) = self.file.as_mut() {
            let left = f.size.map(|n| n - f.written).unwrap_or(u64::MAX);
            if left == 0 {
                return Err(io::Error::other("data exceeds declared file size"));
            }
            let len = left.min(size as u64) as usize;
            f.temp.write_all(&body[..len])?;
            f.written += len as u64;
            self.bytes += len as u64;
            return Ok(vec![Out::Send(vec![ACK])]);
        }
        let end = body.iter().position(|&b| b == 0).ok_or_else(|| io::Error::other("unterminated YMODEM name"))?;
        if end == 0 {
            self.final_packet.clone_from(&self.frame);
            return Ok(vec![Out::Send(vec![ACK]), Out::Done]);
        }
        let name = std::str::from_utf8(&body[..end]).map_err(io::Error::other)?;
        if !safe_name(name) {
            return Err(io::Error::other("unsafe YMODEM filename"));
        }
        let field = body[end + 1..].split(|&b| b == 0 || b == b' ').next().unwrap_or_default();
        let length = if field.is_empty() {
            None
        } else {
            if !field.iter().all(u8::is_ascii_digit) {
                return Err(io::Error::other("invalid YMODEM file size"));
            }
            Some(std::str::from_utf8(field).map_err(io::Error::other)?.parse().map_err(io::Error::other)?)
        };
        self.file = Some(Incoming::new(self.destination.join(name), length)?);
        Ok(vec![Out::Send(vec![ACK, C])])
    }
}

fn safe_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    !(name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"]
            .iter()
            .any(|p| base.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xfer::{Proto, Sender};

    fn packet(n: u8, data: &[u8]) -> Vec<u8> {
        Sender::new(Proto::Ymodem, "", vec![]).packet(n, data, 128, 0)
    }

    #[test]
    fn damaged_duplicate_truncated_and_collision() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Receiver::new(ReceiveMode::Ymodem, dir.path().into()).unwrap();
        let head = packet(0, b"test.bin\x00129");
        for _ in 0..2 {
            assert_eq!(r.read(&head).1, [Out::Send(vec![ACK, C])]);
        }
        let mut data = packet(1, &[0x1a; 128]);
        data[10] ^= 4;
        assert_eq!(r.read(&data).1, [Out::Send(vec![NAK])]);
        data[10] ^= 4;
        for _ in 0..2 {
            assert_eq!(r.read(&data).1, [Out::Send(vec![ACK])]);
        }
        assert_eq!(r.bytes, 128);
        assert!(matches!(r.read(&[EOT]).1.last(), Some(Out::Fail(_))));
        drop(r);
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        let path = dir.path().join("race");
        let mut r = Receiver::new(ReceiveMode::Xcrc, path.clone()).unwrap();
        std::fs::write(&path, b"existing").unwrap();
        assert!(matches!(r.read(&[EOT]).1.last(), Some(Out::Fail(_))));
        assert_eq!(std::fs::read(path).unwrap(), b"existing");
    }

    #[test]
    fn unsafe_names_and_idle_cleanup() {
        for name in ["../bad", "/bad", "a:b", "a\\b", "COM1.txt", "NUL", ".", "..", "a.", "a\n"] {
            assert!(!safe_name(name));
        }
        let dir = tempfile::tempdir().unwrap();
        let mut r = Receiver::new(ReceiveMode::Xsum, dir.path().join("file")).unwrap();
        r.read(&[SOH, 1]);
        for _ in 0..10 {
            r.last -= Duration::from_secs(6);
            assert_eq!(r.tick(), [Out::Send(vec![NAK])]);
        }
        r.last -= Duration::from_secs(6);
        assert!(matches!(r.tick().last(), Some(Out::Fail(_))));
        drop(r);
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn wraparound_batch_cancel_and_terminal_tail() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Receiver::new(ReceiveMode::Ymodem, dir.path().into()).unwrap();
        assert_eq!(r.read(&packet(0, b"wrap.bin\x0032895")).1, [Out::Send(vec![ACK, C])]);
        let mut expected = vec![];
        for block in 1..=257 {
            let n = block as u8;
            let p = packet(n, &[n; 128]);
            assert_eq!(r.read(&p).1, [Out::Send(vec![ACK])]);
            if n == 0 {
                assert_eq!(r.read(&p).1, [Out::Send(vec![ACK])]);
            }
            expected.extend([n; 128]);
        }
        expected.truncate(32895);
        for _ in 0..2 {
            assert_eq!(r.read(&[EOT]).1, [Out::Send(vec![ACK, C])]);
        }
        assert_eq!(std::fs::read(dir.path().join("wrap.bin")).unwrap(), expected);
        assert_eq!(r.read(&packet(0, b"second.bin\x00300")).1, [Out::Send(vec![ACK, C])]);
        assert_eq!(r.read(&packet(1, &[42; 128])).1, [Out::Send(vec![ACK])]);
        let (used, events) = r.read(b"\x18\x18prompt>");
        assert_eq!(used, 2);
        assert!(matches!(events.as_slice(), [Out::Fail(_)]));
        drop(r);
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    // PATH must contain lrzsz sx/sb. Independent implementations over a duplex byte stream.
    #[cfg(unix)]
    #[test]
    #[ignore = "requires lrzsz sx and sb in PATH"]
    fn lrzsz_interoperability() {
        use std::{
            io::Read,
            os::{fd::OwnedFd, unix::net::UnixStream},
            process::{Command, Stdio},
        };
        for mode in [ReceiveMode::Xsum, ReceiveMode::Xcrc, ReceiveMode::Ymodem] {
            let source = tempfile::tempdir().unwrap();
            let dest = tempfile::tempdir().unwrap();
            let bytes: Vec<u8> = (0..35001).map(|i| i as u8).chain([0x1a]).collect();
            std::fs::write(source.path().join("binary"), &bytes).unwrap();
            std::fs::write(source.path().join("empty"), []).unwrap();
            let y = mode == ReceiveMode::Ymodem;
            let path = if y { dest.path().into() } else { dest.path().join("binary") };
            let mut r = Receiver::new(mode, path).unwrap();
            let (mut peer, sender) = UnixStream::pair().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut cmd = Command::new(if y { "sb" } else { "sx" });
            cmd.current_dir(source.path()).arg("-q");
            if mode != ReceiveMode::Xsum {
                cmd.arg("-k");
            }
            cmd.arg("binary");
            if y {
                cmd.arg("empty");
            }
            let input: OwnedFd = sender.try_clone().unwrap().into();
            let output: OwnedFd = sender.into();
            let mut child = cmd.stdin(Stdio::from(input)).stdout(Stdio::from(output)).spawn().unwrap();
            peer.write_all(&[r.request()]).unwrap();
            let mut chunk = [0; 113];
            let mut done = false;
            while !done {
                let n = peer.read(&mut chunk).unwrap();
                assert_ne!(n, 0);
                for out in r.read(&chunk[..n]).1 {
                    match out {
                        Out::Send(b) => peer.write_all(&b).unwrap(),
                        Out::Fail(e) => panic!("{e}"),
                        Out::Done => done = true,
                    }
                }
            }
            assert!(child.wait().unwrap().success());
            let saved = std::fs::read(dest.path().join("binary")).unwrap();
            assert_eq!(&saved[..bytes.len()], &bytes);
            if y {
                assert_eq!(saved.len(), bytes.len());
                assert!(std::fs::read(dest.path().join("empty")).unwrap().is_empty());
            } else {
                assert_eq!(saved.len() % 128, 0);
                assert!(saved[bytes.len()..].iter().all(|&b| b == 0x1a));
            }
        }
    }
}

//! Keep line recovery out of the RX stream. Never purge queues, probe other
//! baud rates or reopen a handle in response to payload bytes.
use super::*;

#[cfg(any(windows, test))]
#[derive(Default)]
struct FaultGate {
    previous: Option<Instant>,
    handled: bool,
    attempted: Option<Instant>,
}

#[cfg(any(windows, test))]
impl FaultGate {
    fn observe(&mut self, now: Instant, line_error: bool, brk: bool, drift: bool) -> bool {
        if !line_error && !brk && !drift {
            return false;
        }
        let repeated = self.previous.replace(now).is_some_and(|prev| now.duration_since(prev) <= Duration::from_secs(2));
        if !repeated {
            self.handled = false;
        }
        // BREAK can be intentional (e.g. DMX). Require a framing/parity
        // error on a subsequent poll, and only intervene once per burst.
        if self.handled || (!drift && !(repeated && line_error)) || self.attempted.is_some_and(|t| now.duration_since(t) < Duration::from_secs(10)) {
            return false;
        }
        self.attempted = Some(now);
        self.handled = true;
        true
    }
}

#[cfg(windows)]
pub(super) use win::Monitor;

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Devices::Communication::*;

    pub(in crate::serial) struct Monitor {
        expected: Option<DCB>,
        gate: FaultGate,
        poll_at: Instant,
        check_at: Instant,
        overflow_at: Instant,
        // Latched Windows flags, aggregated by the driver between 150 ms polls.
        pub(in crate::serial) faults: u32,
    }

    fn state(port: &NativePort) -> std::io::Result<DCB> {
        let mut dcb = DCB {
            DCBlength: std::mem::size_of::<DCB>() as u32,
            ..Default::default()
        };
        // SAFETY: the serial worker exclusively owns this open handle.
        if unsafe { GetCommState(port.as_raw_handle(), &mut dcb) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(dcb)
    }

    fn framing(dcb: &DCB) -> (u32, u8, u8, u8) {
        (dcb.BaudRate, dcb.ByteSize, dcb.Parity, dcb.StopBits)
    }

    impl Monitor {
        pub fn new(port: &NativePort, _cfg: PortConfig) -> Self {
            let now = Instant::now();
            // Retain the actual baseline: some USB bridges round custom baud rates.
            let expected = state(port).ok();
            Self {
                expected,
                gate: Default::default(),
                poll_at: now,
                check_at: now,
                overflow_at: now,
                faults: 0,
            }
        }

        // EscapeCommFunction can change the actual output without changing
        // GetCommState. Mirror successful writes, including pulse sequences.
        pub fn pin(&mut self, dtr: bool, high: bool) {
            if let Some(d) = &mut self.expected {
                let shift = if dtr { 4 } else { 12 };
                if (d._bitfield >> shift) & 3 < 2 {
                    d._bitfield = (d._bitfield & !(3 << shift)) | ((high as u32) << shift);
                }
            }
        }

        pub fn apply(&mut self, port: &mut NativePort) -> Result<(), String> {
            let d = self.expected.as_ref().ok_or_else(|| t("无法读取串口参数").to_string())?;
            // SetCommState reprograms the existing handle without PurgeComm.
            if unsafe { SetCommState(port.as_raw_handle(), d) } == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            self.gate.attempted = Some(Instant::now());
            if framing(&state(port).map_err(|e| e.to_string())?) != framing(d) {
                return Err(t("串口参数回读不一致").into());
            }
            Ok(())
        }

        pub fn poll(&mut self, port: &mut NativePort) -> Option<String> {
            self.faults = 0;
            let now = Instant::now();
            if now < self.poll_at {
                return None;
            }
            self.poll_at = now + Duration::from_millis(150);
            let mut flags = 0;
            let mut status = COMSTAT::default();
            // Acknowledge error flags, not the contents of the input buffer.
            if unsafe { ClearCommError(port.as_raw_handle(), &mut flags, &mut status) } == 0 {
                flags = 0;
            }
            let drift = if now >= self.check_at {
                self.check_at = now + Duration::from_secs(1);
                self.expected.as_ref().is_some_and(|d| state(port).is_ok_and(|s| framing(&s) != framing(d)))
            } else {
                false
            };
            self.faults = flags & (CE_FRAME | CE_RXPARITY | CE_BREAK | CE_RXOVER | CE_OVERRUN);
            let line_error = flags & (CE_FRAME | CE_RXPARITY) != 0;
            let overflow = flags & (CE_RXOVER | CE_OVERRUN) != 0 && now >= self.overflow_at;
            if overflow {
                self.overflow_at = now + Duration::from_secs(10);
            }
            if self.gate.observe(now, line_error, flags & CE_BREAK != 0, drift) {
                let cause = if drift { t("串口参数发生变化") } else { t("连续串口线路错误") };
                let result = match self.apply(port) {
                    Ok(()) => t("已重新应用串口参数").to_owned(),
                    Err(e) => tf("串口参数恢复失败：{}", &[&e]),
                };
                let extra = if overflow { t("接收溢出，可能已丢失数据") } else { "" };
                return Some(format!("{cause} (0x{flags:02X}) · {result} {extra}"));
            }
            overflow.then(|| t("接收溢出，可能已丢失数据").to_owned())
        }
    }
}

#[cfg(not(windows))]
pub(super) struct Monitor(u32);
#[cfg(not(windows))]
impl Monitor {
    pub fn new(_: &NativePort, cfg: PortConfig) -> Self {
        Self(cfg.baud)
    }
    pub fn pin(&mut self, _: bool, _: bool) {}
    pub fn apply(&mut self, port: &mut NativePort) -> Result<(), String> {
        port.set_baud_rate(self.0).map_err(|e| e.to_string())
    }
}

// Advisory only. A device can legitimately switch between text and binary.
#[derive(Default)]
pub(crate) struct TextWatch {
    last: Option<Instant>,
    readable: bool,
    bad: u8,
    sample: Vec<u8>,
    after_idle: bool,
}

impl TextWatch {
    pub fn observe(&mut self, now: Instant, mut bytes: &[u8]) -> bool {
        const N: usize = 128;
        if self.last.replace(now).is_some_and(|last| now.duration_since(last) >= Duration::from_millis(300)) {
            if self.readable && !self.after_idle {
                self.after_idle = true;
                self.sample.clear();
            }
        }
        if self.readable && !self.after_idle {
            return false;
        }
        while !bytes.is_empty() {
            let n = bytes.len().min(N - self.sample.len());
            self.sample.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.sample.len() != N {
                break;
            }
            let quality = score(&self.sample);
            self.sample.clear();
            if quality >= 0.85 {
                self.readable = true;
                self.after_idle = false;
                self.bad = 0;
                break;
            }
            if self.after_idle && quality < 0.65 {
                self.bad += 1;
                if self.bad >= 3 {
                    *self = Self::default();
                    return true;
                }
            } else {
                self.bad = 0;
            }
            if !self.readable {
                break;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_break_and_repeated_errors_are_distinct() {
        let t = Instant::now();
        let mut g = FaultGate::default();
        assert!(!g.observe(t, false, true, false));
        assert!(!g.observe(t + Duration::from_millis(180), false, true, false));
        assert!(!g.observe(t + Duration::from_secs(4), false, true, false));
        assert!(g.observe(t + Duration::from_millis(4250), true, false, false));
        for i in 5..20 {
            assert!(!g.observe(t + Duration::from_secs(i), true, false, false));
        }
        assert!(g.observe(t + Duration::from_secs(22), false, false, true));
    }

    #[test]
    fn repeated_framing_errors_need_two_polls_and_respect_cooldown() {
        let t = Instant::now();
        let mut gate = FaultGate::default();
        for (ms, apply) in [(0, false), (150, true), (4000, false), (4200, false), (11000, false), (11200, true)] {
            assert_eq!(gate.observe(t + Duration::from_millis(ms), true, false, false), apply);
        }
    }

    #[test]
    fn only_warn_after_text_idle_and_sustained_noise() {
        let mut w = TextWatch::default();
        let t = Instant::now();
        let text = "设备正常运行，电量 100%\r\n".repeat(16);
        let noise = [0, 0x80, 0xff, b'8'].repeat(128);
        assert!(!w.observe(t, &noise));
        assert!(!w.observe(t, text.as_bytes()));
        assert!(!w.observe(t, &noise));
        let t = t + Duration::from_millis(753);
        assert!(!w.observe(t, &noise[..128]));
        assert!(!w.observe(t, text.as_bytes()));
        let t = t + Duration::from_secs(1);
        assert_eq!(noise.chunks(7).filter(|c| w.observe(t, c)).count(), 1);
        assert!(!w.observe(t + Duration::from_secs(1), &noise));
    }
}

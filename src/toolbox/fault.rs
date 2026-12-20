//! Offline symbol lookup for Cortex-M exception dumps.
use crate::binview::parse::{parse_elf, SHF_ALLOC, SHF_EXEC};
use crate::i18n::{t, tf};
use regex_lite::Regex;
use sha2::{Digest, Sha256};
use std::{path::Path, process::Command};

pub struct Frame {
    pub register: String,
    pub raw: u32,
    pub address: Option<u32>,
    pub detail: String,
    pub source: Option<(String, usize)>,
}

pub struct Report {
    pub digest: String,
    pub frames: Vec<Frame>,
    pub note: String,
}

fn registers(log: &str) -> Result<Vec<Frame>, String> {
    // Also accepts Zephyr's "Faulting instruction address (r15/pc):" and "r14/lr:".
    let pattern = Regex::new(r"(?i)\b(pc|lr)\b\)?\s*[:=]\s*(?:0x)?([0-9a-f]{1,8})\b").unwrap();
    let mut frames = Vec::new();
    for cap in pattern.captures_iter(log) {
        let register = cap[1].to_ascii_uppercase();
        let raw = u32::from_str_radix(&cap[2], 16).unwrap();
        if frames.iter().any(|frame: &Frame| frame.register == register && frame.raw == raw) {
            continue;
        }
        if frames.len() == 32 {
            return Err(t("寄存器记录过多，请选择一次异常的日志。").into());
        }
        let exception_return = register == "LR" && raw & 0xff00_0002 == 0xff00_0000;
        frames.push(Frame {
            register,
            raw,
            address: (!exception_return).then_some(raw & !1),
            detail: if exception_return { t("异常返回编码（EXC_RETURN 范围）").into() } else { String::new() },
            source: None,
        });
    }
    if frames.is_empty() {
        return Err(t("没有找到 PC 或 LR，请粘贴含 PC=08001234 或 r14/lr: 0x08001235 的寄存器记录。").into());
    }
    Ok(frames)
}

fn location(text: &str) -> Option<(String, usize)> {
    let value = text.split(" (discriminator ").next()?;
    let (prefix, last) = value.rsplit_once(':')?;
    let last = last.parse::<usize>().ok()?;
    // LLVM may append a column. Splitting from the right preserves Windows drive letters.
    let (path, line) = prefix.rsplit_once(':').and_then(|(path, n)| n.parse::<usize>().ok().map(|line| (path, line))).unwrap_or((prefix, last));
    (line > 0 && path != "??").then(|| (path.to_owned(), line))
}

pub fn resolve(path: &Path, log: &str) -> Result<Report, String> {
    resolve_with_tools(path, log, &["arm-none-eabi-addr2line", "llvm-addr2line", "addr2line"])
}

fn resolve_with_tools(path: &Path, log: &str, tools: &[&str]) -> Result<Report, String> {
    let mut frames = registers(log)?;
    let path = path.canonicalize().map_err(|e| tf("无法打开 ELF：{}", &[&e]))?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let elf = parse_elf(&bytes)?;
    if elf.machine != 40 || elf.class64 {
        return Err(tf("需要 Cortex-M 的 32 位 ARM ELF；所选目标为 {}。", &[&crate::binview::parse::machine_name(elf.machine)]));
    }
    if bytes[16..18] != (if elf.le { 2u16.to_le_bytes() } else { 2u16.to_be_bytes() }) {
        return Err(t("请选择链接后的可执行固件 ELF。").into());
    }
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let mut addresses = vec![];
    for (index, frame) in frames.iter_mut().enumerate() {
        let Some(address) = frame.address.map(u64::from) else { continue };
        if !elf
            .sections
            .iter()
            .any(|s| s.flags & (SHF_EXEC | SHF_ALLOC) == SHF_EXEC | SHF_ALLOC && address.checked_sub(s.addr).is_some_and(|offset| offset < s.size))
        {
            frame.detail = t("地址在 ELF 的可执行节之外，请核对固件版本和链接地址。").into();
            continue;
        }
        frame.detail = elf
            .syms
            .iter()
            .filter(|s| s.kind == 2 && !s.name.is_empty())
            .find(|s| address.checked_sub(s.value & !1).is_some_and(|offset| offset < s.size || offset == 0))
            .map(|s| s.name.clone())
            .unwrap_or_else(|| t("无函数符号").into());
        addresses.push((index, format!("0x{address:x}")));
    }
    let mut note = String::new();
    if !addresses.is_empty() {
        if elf.sections.iter().any(|s| matches!(s.name.as_str(), ".debug_line" | ".zdebug_line")) {
            note = t("未能运行 addr2line；请安装 GNU Arm 工具链、LLVM 或 GNU binutils。").into();
            // Use the exact bytes fingerprinted above even if a background build replaces the ELF.
            let snapshot = tempfile::tempdir().map_err(|e| e.to_string())?;
            let snapshot_path = snapshot.path().join("firmware.elf");
            std::fs::write(&snapshot_path, &bytes).map_err(|e| e.to_string())?;
            for tool in tools {
                let result = Command::new(tool)
                    .args(["-f", "-C", "-e"])
                    .arg(&snapshot_path)
                    .env("DEBUGINFOD_URLS", "")
                    .env_remove("LLVM_SYMBOLIZER_OPTS")
                    .env_remove("LLVM_ADDR2LINE_OPTS")
                    .args(addresses.iter().map(|(_, a)| a))
                    .output();
                let Ok(out) = result else { continue };
                if !out.status.success() {
                    continue;
                }
                let stdout = String::from_utf8_lossy(&out.stdout);
                let mut lines = stdout.lines();
                for (index, _) in &addresses {
                    let Some((function, source)) = lines.next().zip(lines.next()) else { break };
                    if function != "??" && !function.starts_with('$') {
                        frames[*index].detail = function.to_string();
                    }
                    frames[*index].source = location(source);
                }
                note = tf("符号工具：{}。未显示行号的地址没有可用的源码映射。", &[&tool]);
                break;
            }
        } else {
            note = t("ELF 缺少 DWARF 行号表，仅显示可用函数符号。").into();
        }
    }
    Ok(Report { digest, frames, note })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cortex_m_elf_known_source_location() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolbox/fixtures/cortex-m/firmware.elf");
        let report = resolve(&path, "PC:08001001 LR:08002001").unwrap();
        let pc = &report.frames[0];
        assert_eq!(pc.detail, "read_sensor");
        assert_eq!(pc.address, Some(0x08001000));
        if ["arm-none-eabi-addr2line", "addr2line", "llvm-addr2line"]
            .iter()
            .any(|tool| Command::new(tool).arg("--version").output().is_ok())
        {
            let (file, line) = pc.source.as_ref().expect("DWARF source line");
            assert!(Path::new(file).ends_with("sensor.S"));
            assert_eq!(*line, 11);
        }
        assert!(report.frames[1].source.is_none());
        assert_eq!(report.digest.len(), 64);
    }

    #[test]
    fn cortex_m_symbol_fallback_and_wrong_machine() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolbox/fixtures/cortex-m/firmware.elf");
        let report = resolve_with_tools(&path, "PC=08001000", &[]).unwrap();
        assert_eq!(report.frames[0].detail, "read_sensor");
        assert!(report.frames[0].source.is_none());
        assert!(report.note.contains("addr2line"));
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("firmware.elf");
        let mut raw = std::fs::read(&path).unwrap();
        let offset = raw.windows(11).position(|name| name == b".debug_line").unwrap();
        raw[offset] = b'_';
        std::fs::write(&copy, &raw).unwrap();
        let stripped = resolve_with_tools(&copy, "PC=08001000", &[]).unwrap();
        assert_eq!(stripped.frames[0].detail, "read_sensor");
        assert!(stripped.note.contains("DWARF"));
        raw[18] = 243; // EM_RISCV
        std::fs::write(&copy, &raw).unwrap();
        assert!(resolve(&copy, "PC=08001000").is_err());
    }

    #[test]
    fn zephyr_dump_keeps_raw_pc_and_exception_lr() {
        let frames = registers("r12/ip: 0x12  r14/lr: 0xfffffff9\nFaulting instruction address (r15/pc): 0x080002a1").unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].address, None);
        assert_eq!(frames[1].raw, 0x080002a1);
        assert_eq!(frames[1].address, Some(0x080002a0));
        assert!(registers("xpc: 0xbaad PC: 123456789").is_err());
        assert_eq!(location("src/task.c:42:8"), Some(("src/task.c".into(), 42)));
        assert_eq!(location(r"C:\src\main.c:7 (discriminator 1)"), Some((r"C:\src\main.c".into(), 7)));
    }
}

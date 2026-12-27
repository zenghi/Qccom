//! A grant is local to a single task, command and reviewed input set. A new
//! model edit can request another check, but cannot run that code unattended.
use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;

const MAX_RETRIES: u8 = 2;
type Stamp = [u8; 32];

#[derive(Default)]
pub(super) struct Repair {
    pub enabled: bool,
    command: Option<Verification>,
    snapshot: Option<Stamp>,
    failed_turn: usize,
    retries: u8,
}

#[derive(Default)]
pub(super) struct Attempt {
    expected: Option<Stamp>,
    observed: Option<Stamp>,
}

impl Attempt {
    // Measure staged bytes, including manifests and unread tracked files.
    // Neither the original checkout nor a tool's output represents that set.
    pub(super) fn check(&mut self, ws: &Workspace, temp: &Path, programs: &[(PathBuf, &[&str])], cancel: &AtomicBool) -> Result<(), String> {
        let mut digest = Sha256::new();
        let mut buf = [0u8; 32768];
        let mut add = |path: &Path, label: &[u8], optional: bool| -> Result<(), String> {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            digest.update((label.len() as u64).to_le_bytes());
            digest.update(label);
            let mut file = match std::fs::File::open(path) {
                Ok(file) => file,
                Err(e) if optional && e.kind() == std::io::ErrorKind::NotFound => {
                    digest.update([0]);
                    return Ok(());
                }
                Err(e) => return Err(crate::history::io_msg(e)),
            };
            digest.update([1]);
            let mut input = Sha256::new();
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err("已取消".into());
                }
                let n = file.read(&mut buf).map_err(crate::history::io_msg)?;
                if n == 0 {
                    break;
                }
                input.update(&buf[..n]);
            }
            digest.update(input.finalize());
            Ok(())
        };
        for (program, _) in programs {
            add(program, program.as_os_str().as_encoded_bytes(), false)?;
        }
        for name in ws.build_inputs() {
            add(&temp.join(name), name.as_bytes(), true)?;
        }
        let current = digest.finalize().into();
        if self.expected.is_some_and(|approved| approved != current) {
            return Err(t("构建输入或工具已变化，未执行复测。请重新核对工程。").into());
        }
        self.observed = Some(current);
        Ok(())
    }
}

impl Repair {
    pub(super) fn revised(&mut self) {
        self.snapshot = None;
    }
    pub(super) fn reviewing_fix(&self) -> bool {
        self.enabled && self.command.is_some() && self.snapshot.is_none()
    }
    pub(super) fn remaining(&self) -> u8 {
        MAX_RETRIES.saturating_sub(self.retries)
    }
    pub(super) fn offer(&mut self, action: Verification, turn: usize) -> bool {
        if self.command.is_some_and(|old| old != action) {
            *self = Self::default();
        }
        self.enabled && self.remaining() > 0 && self.command == Some(action) && self.snapshot.is_some() && turn > self.failed_turn
    }
    pub(super) fn begin(&mut self, action: Verification, automatic: bool) -> Result<Option<Attempt>, String> {
        if !self.enabled {
            *self = Self::default();
            return Ok(None);
        }
        if self.command.is_some_and(|old| old != action) || self.remaining() == 0 || automatic && self.snapshot.is_none() {
            return Err("任务授权失效或已达到轮次上限".into());
        }
        self.command = Some(action);
        let expected = if automatic {
            self.retries += 1;
            self.snapshot.take()
        } else {
            None
        };
        Ok(Some(Attempt { expected, observed: None }))
    }
    pub(super) fn finish(&mut self, attempt: Option<Attempt>, passed: bool, turn: usize) {
        let stamp = attempt.and_then(|a| a.observed);
        if passed || stamp.is_none() || self.remaining() == 0 {
            *self = Self::default();
        } else {
            self.failed_turn = turn;
            self.snapshot = stamp;
        }
    }
    pub(super) fn hint(&self, instructions: &mut String) {
        if let Some(action) = self.command {
            instructions.push_str(&format!(
                "\nThe operator requested a repair cycle for {}. Diagnose the first failure from the masked check output. Propose the smallest source fix, then request verify with the same command {} for review. If the failure appears transient, request an unchanged rerun only with specific evidence. Never weaken assertions or change the build to hide a failure. If blocked by the environment, report the exact blocker and stop.",
                action.title(), action.key()
            ));
        }
    }
}

// Provide immediate, non-executing feedback to the existing edit tool.
// Parser recovery is only a hint (especially around C macros). Never mark a
// build as passed, or include any additional source text in the response.
pub(super) fn draft_feedback(ws: &Workspace, path: &str, mut result: String, cancel: &AtomicBool) -> String {
    let language = match path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "rs" => tree_sitter_rust::LANGUAGE,
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "ino" => tree_sitter_cpp::LANGUAGE,
        _ => return result,
    };
    let Ok(doc) = ws.inspect(path) else { return result };
    if cancel.load(Ordering::Acquire) {
        return result;
    }
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language.into()).is_err() {
        return result;
    }
    let start = std::time::Instant::now();
    let mut check = |_: &tree_sitter::ParseState| {
        if cancel.load(Ordering::Acquire) || start.elapsed() > Duration::from_millis(200) {
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(())
        }
    };
    let options = tree_sitter::ParseOptions::new().progress_callback(&mut check);
    let Some(tree) = parser.parse_with_options(&mut |offset, _| doc.as_bytes().get(offset..).unwrap_or_default(), None, Some(options)) else {
        return result;
    };
    let mut node = tree.root_node();
    while node.has_error() {
        if node.is_error() || node.is_missing() {
            let line = node.start_position().row + 1;
            result.push('\n');
            result.push_str(&tf("第 {} 行附近可能有语法错误。请复查草稿，尚未编译。", &[&line]));
            break;
        }
        let mut cursor = node.walk();
        let Some(first) = node.children(&mut cursor).find(|n| n.has_error()) else { break };
        node = first;
    }
    result
}

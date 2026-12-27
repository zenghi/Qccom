//! Local control signals, separate from the provider's tool results and the
//! user-visible model reply. No extra requests and no locally invented turns.
use super::*;
use std::collections::{hash_map::DefaultHasher, HashSet};
use std::hash::{Hash, Hasher};

#[derive(Default)]
pub(super) struct Watch {
    // At most MAX_TOOLS entries. We retain neither parameters nor raw results.
    seen: HashSet<u64>,
    batch: Batch,
    repeated: u8,
    failed: u8,
}

#[derive(Default)]
struct Batch {
    attempted: bool,
    error: bool,
    fresh: bool,
}

impl Watch {
    pub(super) fn observe(&mut self, call: &Call, ok: bool, masked: &str) {
        self.batch.attempted = true;
        if !ok {
            self.batch.error = true;
            return;
        }
        if call.name == "update_plan" {
            // Rewriting the checklist alone doesn't advance the investigation.
            return;
        }
        if matches!(call.name.as_str(), "edit_file" | "create_file") {
            // After an edit even an identical query may be worth repeating.
            self.seen.clear();
            self.batch.fresh = true;
            return;
        }
        // Includes rank_sources, searches, file reads, Git and build checks.
        // Ignore provider call IDs, which necessarily change on every turn.
        let mut h = DefaultHasher::new();
        call.name.hash(&mut h);
        call.args.to_string().hash(&mut h);
        masked.hash(&mut h);
        self.batch.fresh |= self.seen.insert(h.finish());
    }

    // Test at a batch boundary only: every tool result already has its original
    // call ID and a useful operation later in the batch can break a cycle.
    pub(super) fn finish_batch(&mut self) -> Option<&'static str> {
        let batch = std::mem::take(&mut self.batch);
        if !batch.attempted {
            return None;
        }
        if batch.fresh {
            self.repeated = 0;
            self.failed = 0;
            return None;
        }
        self.repeated += 1;
        self.failed = if batch.error { self.failed + 1 } else { 0 };
        let reason = if self.failed >= 3 {
            t("工具连续失败，已暂停。请检查错误并补充要求。")
        } else if self.repeated >= 3 || (self.repeated >= 2 && !self.seen.is_empty() && self.failed == 0) {
            t("连续多轮没有新证据，已暂停。请调整检索范围或补充线索。")
        } else {
            return None;
        };
        // The user can choose to resume or change direction. No implicit retry.
        *self = Self::default();
        Some(reason)
    }
}

impl Task {
    // Reorder only tools already granted by this task. Recovery and fresh
    // verification evidence take precedence over the initial intent.
    pub(super) fn prioritize(&self, tools: &mut [Value], instructions: &mut String) {
        use routing::Intent;
        let (first, second, tip) = if self.watch.repeated > 0 {
            (
                "outline",
                "git_changes",
                "Use a different source of evidence. Isolate the smallest failing example or report what is missing.",
            )
        } else if self.checked.is_some_and(|(_, ok)| !ok) {
            (
                "read_file",
                "search_code",
                "Locate the first failing diagnostic in the verified draft. Separate environment failures from product defects. Do not change a test just to make it pass.",
            )
        } else if !self.review.is_empty() && self.checked.is_none() && !self.plan_only {
            (
                "detect_build",
                "read_file",
                "Check the changed paths and boundary conditions. Prefer the smallest relevant verification supported by this project.",
            )
        } else {
            match self.intent {
            Intent::Review=>("git_changes","git_history","Prioritize reproducible regressions from changed lines. Separate staged, unstaged and draft changes and cite the triggering input."),
            Intent::Diagnosis=>("rank_sources","search_code","Reconstruct the timeline. For device data compare byte counts across transport, decoding, filtering, storage and display. Give one discriminating observation for competing causes. Do not infer a device test from source code."),
            Intent::Change=>("rank_sources","detect_build","Trace affected callers and existing tests before proposing changes. Check empty, boundary and error cases."),
            Intent::General=>("list_files","rank_sources","Answer simple questions directly. Use only the reads needed to support project-specific claims."),
        }
        };
        tools.sort_by_key(|tool| {
            if tool["name"] == first {
                0
            } else if tool["name"] == second {
                1
            } else {
                2
            }
        });
        instructions.push('\n');
        instructions.push_str(tip);
        if self.turns + 1 >= self.budget || self.calls >= MAX_TOOLS - 2 {
            instructions.push_str("\nThis is the last available response or tools are nearly exhausted. Prioritize a concise handoff with confirmed findings, gaps, and the next check. Do not start another investigation.");
        }
    }
    pub(super) fn append_evidence_status(&self, instructions: &mut String) {
        if self.watch.repeated > 0 {
            instructions.push_str("\nThe last tool batch produced no new evidence. Change strategy or explain the blocker. Do not repeat it.");
        }
        match self.checked {
            Some((check, pass)) => {
                let status = if pass { "passed" } else { "did not pass" };
                instructions.push_str(&format!(
                    "\nLatest local verification of this snapshot: {} {status}. Report only the scope of this check. Inspect failure output before proposing a correction.",
                    check.title()
                ));
            }
            None if !self.review.is_empty() => instructions
                .push_str("\nThe current draft has no completed verification since its last edit. Do not claim it was verified. If verification is unavailable explain what remains to be tested."),
            _ => (),
        }
    }

    pub(super) fn report_local_status(&mut self) {
        if self.role.is_some() {
            return;
        }
        let note = match self.checked {
            Some((_, false)) => t("最近一次副本验证未通过，请查看工具输出并修正后复测。"),
            None if !self.review.is_empty() => t("当前草稿尚未验证，请在写入前核对差异。"),
            _ => return,
        };
        self.note = note.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_priorities_preserve_grants_and_follow_failed_checks() {
        let mut task = Task {
            plan_only: true,
            budget: 4,
            ..Default::default()
        };
        for (goal, first) in [("检查断连日志", "rank_sources"), ("Review changes", "git_changes"), ("介绍工程", "list_files")] {
            task.intent = routing::Intent::from_goal(goal);
            let mut specs = tools::spec(true);
            let n = specs.len();
            task.prioritize(&mut specs, &mut String::new());
            assert_eq!(specs[0]["name"], first);
            assert_eq!(specs.len(), n);
            assert!(!specs.iter().any(|t| t["name"] == "edit_file" || t["name"] == "verify"));
        }
        task.checked = Some((Verification::Test, false));
        task.turns = 3;
        let mut instructions = String::new();
        let mut specs = tools::spec(true);
        task.prioritize(&mut specs, &mut instructions);
        assert_eq!(specs[0]["name"], "read_file");
        assert!(instructions.contains("first failing") && instructions.contains("last available"));
    }
    fn call(name: &str) -> Call {
        Call {
            id: "a".into(),
            name: name.into(),
            args: json!({"terms":["retry"]}),
        }
    }

    fn profile() -> Profile {
        Profile::custom(Wire::Chat, "http://localhost:3210/v1".into(), "test".into(), String::new())
    }

    #[test]
    fn repeated_lookup_pauses_before_request_and_revokes_grants() {
        let mut task = Task {
            phase: Phase::Working,
            auto: true,
            consecutive: true,
            grant: true,
            budget: 12,
            turns: 3,
            calls: 3,
            ..Default::default()
        };
        let mut query = call("rank_sources");
        for id in ["a", "b"] {
            query.id = id.into();
            task.watch.observe(&query, true, "src/retry.rs");
            assert!(task.watch.finish_batch().is_none());
        }
        let mut status = String::new();
        task.append_evidence_status(&mut status);
        assert!(status.contains("no new evidence"));
        query.id = "c".into();
        task.watch.observe(&query, true, "src/retry.rs");
        task.poll(&egui::Context::default(), &profile());
        assert_eq!(task.phase, Phase::Paused);
        assert!(!task.auto && !task.consecutive && !task.grant);
        assert!(task.network.is_none() && task.request.is_none());
        assert_eq!((task.turns, task.calls, task.history.len()), (3, 3, 0));
    }

    #[test]
    fn new_evidence_anywhere_in_batch_breaks_cycle() {
        let mut watch = Watch::default();
        let read = call("read_file");
        for output in ["initial", "changed"] {
            watch.observe(&read, true, output);
            assert!(watch.finish_batch().is_none());
            watch.observe(&read, true, output);
            assert!(watch.finish_batch().is_none());
        }
        watch.observe(&read, true, "changed");
        watch.observe(&call("edit_file"), true, "edited");
        assert!(watch.finish_batch().is_none());
        watch.observe(&read, true, "changed");
        assert!(watch.finish_batch().is_none());
        assert_eq!(watch.repeated, 0);
    }

    #[test]
    fn errors_and_plan_only_loops_pause_by_batch() {
        for (name, ok) in [("read_file", false), ("update_plan", true)] {
            let mut watch = Watch::default();
            for i in 1..=3 {
                for _ in 0..3 {
                    watch.observe(&call(name), ok, "unchanged");
                }
                assert_eq!(watch.finish_batch().is_some(), i == 3);
            }
            assert_eq!(watch.repeated, 0);
        }
    }

    #[test]
    fn editing_invalidates_previous_check_and_local_status_stays_separate() {
        let dir = tempfile::tempdir().unwrap();
        let p = profile();
        let mut task = Task {
            phase: Phase::Working,
            binding: Some(Binding::new(dir.path(), &p, "").unwrap()),
            checked: Some((Verification::Test, true)),
            ..Default::default()
        };
        task.pending.push_back(call("edit_file"));
        let diff = view::FileDiff::new(workspace::Change {
            path: "src/main.rs".into(),
            created: false,
            before: "old".into(),
            after: "new".into(),
        });
        task.finish_tools(
            &p,
            ToolResult {
                attempt: None,
                workspace: None,
                diffs: Some(vec![diff]),
                outcome: Ok("edited".into()),
            },
        );
        assert!(task.checked.is_none());
        let mut status = String::new();
        task.append_evidence_status(&mut status);
        assert!(status.contains("no completed verification"));
        task.response(
            Conversation::default(),
            Reply {
                text: "all good".into(),
                ..Default::default()
            },
        );
        assert_eq!(task.phase, Phase::Done);
        assert_eq!(task.history.len(), 2);
        assert_eq!(task.history.last().unwrap().body, "all good");
        let unverified = task.note.clone();
        assert!(!unverified.is_empty());
        task.checked = Some((Verification::Test, false));
        task.report_local_status();
        assert!(!task.note.is_empty() && task.note != unverified);
        assert_eq!(task.history.len(), 2);
    }
}

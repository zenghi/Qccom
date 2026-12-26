//! Local routing only. No classification request, speculative send, fallback
//! to another endpoint, or change to the user's tool permissions.
use super::*;

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(super) enum Intent {
    #[default]
    General,
    Diagnosis,
    Review,
    Change,
}

impl Intent {
    pub(super) fn from_goal(goal: &str) -> Self {
        let q = goal.to_lowercase();
        let contains = |words: &[&str]| words.iter().any(|w| q.contains(w));
        if contains(&["审查", "评审", "审阅", "风险", "review", "git diff", "回归检查"]) {
            Self::Review
        } else if contains(&[
            "排查",
            "失败",
            "错误",
            "故障",
            "日志",
            "抓包",
            "乱码",
            "丢失",
            "超时",
            "断开",
            "断连",
            "异常",
            "卡死",
            "重连",
            "复测",
            "调试",
            "分析",
            "诊断",
            "原因",
            "为什么",
            "debug",
            "trace",
            "error",
            "fail",
            "panic",
            "crash",
            "timeout",
            "reconnect",
            "diagnos",
            "why ",
            "fix ",
            "bug",
        ]) {
            Self::Diagnosis
        } else if contains(&[
            "新增",
            "修改",
            "实现",
            "修复",
            "重构",
            "优化",
            "代码",
            "测试",
            "开发",
            "重写",
            "编译",
            "implement",
            "change ",
            "refactor",
            "build",
            "code",
            "test ",
            "write ",
        ]) {
            Self::Change
        } else {
            Self::General
        }
    }
}

impl Studio {
    pub(super) fn question_profile(&self) -> Profile {
        let mut p = self.profile.clone();
        let q = self.input.trim();
        if !p.quick_model.trim().is_empty()
            && !self.inline
            && !self.private_draft
            && !self.allow_edits
            && !self.allow_plan
            && !self.safety.source
            && !self.safety.log
            && self.safety.attached.is_empty()
            && !q.is_empty()
            && q.chars().take(161).count() <= 160
            && !q.contains(['\n', '\r', '`', '{', '}', ';'])
            && !guard::device_data(q)
            && Intent::from_goal(q) == Intent::General
        {
            p.model = p.quick_model.trim().to_owned();
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn actual_fast_request_matches_preview_without_a_routing_call() {
        let (mut p, server) = provider::agent::tests::server(Wire::Chat, vec![json!({"choices":[{"message":{"role":"assistant","content":"OK"}}]})]);
        p.quick_model = "small".into();
        let mut st = Studio {
            profile: p,
            input: "什么是波特率？".into(),
            ..Default::default()
        };
        st.preview_question(None, false).unwrap();
        let preview = st.safety.preview.as_ref().unwrap();
        assert_eq!(preview.model, "small");
        let body: serde_json::Value = serde_json::from_str(&preview.body).unwrap();
        st.send(&egui::Context::default(), None, false, false);
        assert!(st.in_flight.is_some());
        assert_eq!(server.join().unwrap(), vec![body]);
        assert_eq!(st.profile.model, "fixture");
    }

    #[test]
    fn ambiguous_or_complex_questions_never_leave_main_model_and_stale_routes_stop() {
        let mut st = Studio::default();
        st.profile.key = "fixture-secret".into();
        st.profile.quick_model = "small".into();
        let primary = st.profile.model.clone();
        for input in [
            "核对 Git diff",
            "抓包日志断连",
            "排查串口乱码",
            "debug intermittent timeout",
            "line one\nline two",
            "int a = 0;",
            "修改程序",
        ] {
            st.input = input.into();
            assert_eq!(st.question_profile().model, primary);
        }
        st.input = "AT 是什么".into();
        st.safety.log = true;
        assert_eq!(st.question_profile().model, primary);
        st.safety.log = false;
        st.allow_plan = true;
        assert_eq!(st.question_profile().model, primary);
        st.allow_plan = false;
        st.preview_question(None, false).unwrap();
        st.safety.approval = true;
        st.profile.quick_model = "other".into();
        st.send(&egui::Context::default(), None, false, false);
        assert!(st.in_flight.is_none());
    }
}

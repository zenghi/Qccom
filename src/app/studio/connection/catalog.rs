//! Offline shortcuts for a specific API root. Catalog entries are suggestions,
//! never an entitlement or proof that a user has installed a model.
use super::*;
type Entry = (&'static str, &'static str);

const BOTH: &[Entry] = &[
    ("inclusionai/ling-3.2-flash", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionai/ling-3.2-air", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionai/ling-3.1-flash", "蚂蚁集团 百灵 Ant Group"),
    ("stepfun/step-5", "阶跃星辰"),
    ("stepfun/step-3.7-flash", "阶跃星辰"),
    ("xiaomi/mimo-v2.6-flash", "小米"),
    ("xiaomi/mimo-v2.6-pro", "小米"),
    ("tencent/hy4.1-flash", "腾讯混元"),
    ("deepseek/deepseek-v4.1-flash", "深度求索"),
];
const ROUTER: &[Entry] = &[
    ("ibm-granite/granite-4.2-8b", "IBM"),
    ("liquid/lfm-3-1.7b", "Liquid AI"),
    ("upstage/solar-mini-4-5", "Solar"),
    ("prime-intellect/intellect-4", "Prime Intellect"),
    ("nvidia/nemotron-3.5-lightning", "英伟达"),
    ("mistralai/codestral-2508", "Mistral"),
    ("moonshotai/kimi-k2.7-code", "月之暗面"),
    ("google/gemma-4-26b-a4b-it", "谷歌"),
];
const ZEN: &[Entry] = &[
    ("inclusionai/ling-3.0-flash", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionai/ling-3.0-flash-vl", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionai/llada2.1-flash", "蚂蚁集团 扩散 Ant Group"),
    ("stepfun/step-3.5-flash", "阶跃星辰"),
];
const LOCAL: &[Entry] = &[
    ("inclusionAI/Ling-3.3-flash", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionAI/Ling-3.2-air", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionAI/Ling-3.2-flash", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionAI/Ling-3.0-tiny", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionAI/Ling-Coder-lite", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionAI/Ling-mini-2.0", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionAI/Ring-2.6-1T", "蚂蚁集团 思考 Ant Group"),
    ("inclusionAI/Ring-2.5-1T", "蚂蚁集团 思考 Ant Group"),
    ("inclusionAI/Ring-mini-2.0", "蚂蚁集团 思考 Ant Group"),
    ("inclusionAI/Ring-flash-2.0", "蚂蚁集团 思考 Ant Group"),
    ("inclusionAI/Agent-Venus-35BA3B", "蚂蚁集团 Ant Group"),
];

pub(super) fn items(name: &str) -> impl Iterator<Item = Entry> {
    let (common, extra): (&[Entry], &[Entry]) = match name {
        "ZenMux" => (BOTH, ZEN),
        "OpenRouter" => (BOTH, ROUTER),
        "vLLM / llama.cpp" => (&[], LOCAL),
        _ => (&[], &[]),
    };
    common.iter().chain(extra).copied()
}
pub(super) fn matches(entry: Entry, q: &str) -> bool {
    let hay = format!("{} {}", entry.0, entry.1).to_lowercase();
    q.split_whitespace().all(|s| hay.contains(s))
}
impl Setup {
    pub(super) fn show_catalog(&mut self, ui: &mut egui::Ui) {
        let local = self.draft.name == "vLLM / llama.cpp";
        ui.weak(if local {
            t("需先部署模型。请将模型名称改为本机服务实际提供的 ID。")
        } else {
            t("内置参考列表，可用性与费用以所选服务为准。")
        });
        let search = ui.add(form::field(&mut self.search).id_salt("catalog-filter").char_limit(128).hint_text(t("筛选模型")));
        let q = self.search.trim().to_lowercase();
        let mut first = None;
        let mut choice = None;
        egui::ScrollArea::vertical()
            .id_salt(("catalog", self.draft.name.as_str(), &q))
            .max_height(168.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                for (id, aliases) in items(&self.draft.name).filter(|&e| matches(e, &q)) {
                    first.get_or_insert(id);
                    ui.horizontal_wrapped(|ui| {
                        if ui.selectable_label(self.draft.model == id, id).on_hover_text(aliases).clicked() {
                            choice = Some(id);
                        }
                        if local && ui.link(t("模型说明")).clicked() {
                            // Only literal IDs from LOCAL may reach the system browser.
                            crate::app::open_url(&format!("https://huggingface.co/{id}"));
                        }
                    });
                }
                if first.is_none() {
                    ui.weak(t("没有匹配的模型，可手动输入 ID。"));
                }
            });
        if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            choice = first;
        }
        if let Some(model) = choice {
            self.draft.model = model.to_owned();
            self.catalog = false;
            self.invalidate(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ant_routes_are_separate_and_choosing_one_never_calls_the_network() {
        let mut setup = Setup::new(&Studio::default(), Tab::Agent);
        setup.browser.query = "蚂蚁".into();
        let st = Studio::default();
        let routes = setup.browser.filtered(&st.saved);
        assert_eq!(routes.len(), 3);
        for i in routes {
            setup.select(&st, i);
            assert!(setup.catalog && setup.job.is_none() && setup.draft.key.is_empty());
            let mut ids = std::collections::HashSet::new();
            for (id, _) in items(&setup.draft.name) {
                assert!(ids.insert(id));
                assert!(id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-' | b'_')));
                if setup.draft.base.starts_with("http://") {
                    assert!(id.starts_with("inclusionAI/"));
                } else {
                    assert!(!id.starts_with("inclusionAI/"));
                }
            }
        }
        assert!(items("自定义 · Chat Completions").next().is_none());
    }
}

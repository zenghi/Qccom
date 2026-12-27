//! Offline shortcuts for a specific API root. Catalog entries are suggestions,
//! never an entitlement or proof that a user has installed a model.
use super::*;
type Entry = (&'static str, &'static str);

// These are aggregator IDs, not model names for each vendor's native API.
// Keep the recommendation list and searchable catalog on the same source.
const RECOMMENDED: &[(Entry, &str)] = &[
    (("deepseek/deepseek-v4.1-flash", "深度求索"), "日常日志 · 低成本"),
    (("anthropic/claude-sonnet-5.6", "Claude"), "多文件改码"),
    (("openai/gpt-6.3-astra", "OpenAI"), "复杂疑难 · 高预算"),
    (("moonshotai/kimi-k2.7-code", "月之暗面"), "工程编码"),
    (("qwen/qwen3.7-plus", "千问 通义 阿里云"), "中文文档"),
    (("inclusionai/ling-3.2-flash", "蚂蚁集团 百灵 Ant Group"), "百灵 · 云端"),
];
const LING_LOCAL: &str = "inclusionAI/Ling-3.3-flash";
const BOTH: &[Entry] = &[
    ("inclusionai/ling-3.2-air", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionai/ling-3.1-flash", "蚂蚁集团 百灵 Ant Group"),
    ("stepfun/step-5", "阶跃星辰"),
    ("stepfun/step-3.7-flash", "阶跃星辰"),
    ("xiaomi/mimo-v2.6-flash", "小米"),
    ("xiaomi/mimo-v2.6-pro", "小米"),
    ("tencent/hy4.1-flash", "腾讯混元"),
];
const ROUTER: &[Entry] = &[
    ("ibm-granite/granite-4.2-8b", "IBM"),
    ("liquid/lfm-3-1.7b", "Liquid AI"),
    ("upstage/solar-mini-4-5", "Solar"),
    ("prime-intellect/intellect-4", "Prime Intellect"),
    ("nvidia/nemotron-3.5-lightning", "英伟达"),
    ("mistralai/codestral-2508", "Mistral"),
    ("google/gemma-4-26b-a4b-it", "谷歌"),
];
const ZEN: &[Entry] = &[
    ("inclusionai/ling-3.0-flash", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionai/ling-3.0-flash-vl", "蚂蚁集团 百灵 Ant Group"),
    ("inclusionai/llada2.1-flash", "蚂蚁集团 扩散 Ant Group"),
    ("stepfun/step-3.5-flash", "阶跃星辰"),
];
const LING_ENTRY: Entry = (LING_LOCAL, "蚂蚁集团 百灵 Ant Group");
const LOCAL: &[Entry] = &[
    LING_ENTRY,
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
    let ranked = if matches!(name, "ZenMux" | "OpenRouter") { RECOMMENDED } else { &[] };
    ranked.iter().map(|&(entry, _)| entry).chain(common.iter().chain(extra).copied())
}
// Search aliases never become API model IDs. Preserve punctuation in version
// numbers so that looking up Ling 3.3 cannot select Ling 3.2.
pub(super) fn matches((id, aliases): (&str, &str), q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    // When a dotted version is supplied, do not confuse 3.3 with 3.30
    // or 13.3. A deployment tag or patch number may still follow it.
    let contains = |hay: &str, word: &str| {
        if word.is_empty() {
            return false;
        }
        let version = word.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit());
        if !version {
            return hay.contains(word);
        }
        let digits = |s: &str| s.as_bytes().first().is_some_and(u8::is_ascii_digit);
        hay.match_indices(word)
            .any(|(i, _)| !(digits(word) && hay[..i].as_bytes().last().is_some_and(u8::is_ascii_digit) || word.as_bytes().last().is_some_and(u8::is_ascii_digit) && digits(&hay[i + word.len()..])))
    };
    let hay = format!("{id} {aliases}").to_ascii_lowercase();
    q.split_whitespace().all(|word| {
        let lower = word.to_ascii_lowercase();
        contains(&hay, &lower) || {
            let word = lower.replace("百灵", "ling").replace("百靈", "ling").replace(['-', '_'], "");
            contains(&hay.replace(['-', '_'], ""), &word)
        }
    })
}

pub(super) fn deployment_alias(id: &str) -> &'static str {
    let name = id.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
    if name.starts_with("ling-") || name.starts_with("ling_") || name.starts_with("ling3.") {
        LING_ENTRY.1
    } else {
        ""
    }
}

pub(super) fn ling_match(q: &str) -> bool {
    !q.trim().is_empty() && matches(LING_ENTRY, q)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Role {
    #[default]
    Main,
    Quick,
    Review,
}

impl Role {
    // Editorial preferences per job. Preserve the same IDs and usage notes
    // across the API list and the offline suggestions. No automatic assignment.
    fn suggestions(self) -> impl Iterator<Item = (Entry, &'static str)> {
        let order = match self {
            Self::Main => [1, 3, 2, 4, 0, 5],
            Self::Quick => [0, 5, 4, 3, 1, 2],
            Self::Review => [2, 1, 3, 4, 0, 5],
        };
        order.into_iter().map(|index| RECOMMENDED[index])
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Main => t("主模型"),
            Self::Quick => t("快速模型"),
            Self::Review => t("复核模型"),
        }
    }

    pub(super) fn current(self, profile: &Profile) -> &str {
        match self {
            Self::Main => &profile.model,
            Self::Quick => &profile.quick_model,
            Self::Review => &profile.review_model,
        }
    }

    fn fallback(self, profile: &Profile) -> &'static str {
        match self {
            Self::Main => profile.provider().2,
            Self::Quick | Self::Review => "",
        }
    }
}

impl Setup {
    fn aggregator(&self) -> bool {
        let (name, base, _, _) = self.draft.provider();
        matches!(name, "ZenMux" | "OpenRouter") && self.draft.base.trim_end_matches('/') == base
    }

    fn supports_suggestion(&self, id: &str) -> bool {
        if LOCAL.iter().any(|entry| entry.0 == id) {
            // A loopback URL alone does not mean that e.g. Ollama accepts a
            // Hugging Face repository ID. Other local APIs must list it first.
            let (name, base, _, _) = self.draft.provider();
            let matching_preset = name == "vLLM / llama.cpp" && self.draft.base.trim_end_matches('/') == base;
            return self.draft.validate_address() == Ok(true) && if self.models.is_empty() { matching_preset } else { self.models.iter().any(|model| model == id) };
        }
        self.aggregator() && items(&self.draft.name).any(|entry| entry.0 == id)
    }

    fn apply_suggestion(&mut self, role: Role, id: Option<&str>) {
        if self.job.is_some() || (!self.aggregator() && (role != Role::Main || id.is_none())) {
            return;
        }
        if id.is_some_and(|id| !self.supports_suggestion(id)) {
            return;
        }
        self.assign(role, id.unwrap_or_else(|| role.fallback(&self.draft)));
    }

    pub(super) fn assign_saved(&mut self, role: Role, id: &str) {
        if self.job.is_some() || !self.saved_hits.iter().any(|hit| hit == id) || !provider::valid_deployment(id, &self.draft.key) {
            return;
        }
        self.assign(role, id);
        self.feedback = Some((true, format!("{} · {id}", role.label())));
        self.saved_hits.clear();
    }
    fn assign(&mut self, role: Role, id: &str) {
        if role == Role::Main {
            self.catalog = false;
            self.picking = false;
        }
        if role.current(&self.draft) == id {
            return;
        }
        match role {
            Role::Main => self.draft.model = id.to_owned(),
            Role::Quick => self.draft.quick_model = id.to_owned(),
            Role::Review => self.draft.review_model = id.to_owned(),
        }
        self.invalidate(false);
    }

    fn target_role(&mut self, ui: &mut egui::Ui, served: bool) -> Role {
        let key = ui.id().with("model-role");
        let mut role = ui
            .data(|d| d.get_temp::<(u128, Role)>(key))
            .filter(|(generation, _)| *generation == self.generation)
            .map(|(_, role)| role)
            .unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            for r in [Role::Main, Role::Quick, Role::Review] {
                let hint = match r {
                    Role::Main => t("模型名称 / 部署 ID"),
                    Role::Quick => t("简短问答"),
                    Role::Review => t("协作中的风险审查"),
                };
                ui.selectable_value(&mut role, r, r.label()).on_hover_text(hint);
            }
        });
        ui.data_mut(|d| d.insert_temp(key, (self.generation, role)));
        ui.horizontal(|ui| {
            let current = role.current(&self.draft);
            let fallback = role.fallback(&self.draft);
            let desc = if current.is_empty() && role != Role::Main { t("跟随主模型") } else { current };
            if current != fallback
                && ui
                    .add_enabled(self.job.is_none(), egui::Button::new(t("恢复默认")).small())
                    .on_hover_text(if fallback.is_empty() { t("跟随主模型") } else { fallback })
                    .clicked()
            {
                if served {
                    self.assign(role, fallback);
                } else {
                    self.apply_suggestion(role, None);
                }
            } else {
                ui.add(egui::Label::new(RichText::new(desc).small().color(ACCENT())).truncate()).on_hover_text(desc);
            }
        });
        if role == Role::Review {
            ui.weak(t("风险审查模型需支持工具调用。"));
        }
        role
    }

    fn suggestion(&mut self, ui: &mut egui::Ui, role: Role, id: &'static str, label: &'static str, rank: Option<usize>) {
        let selectable = self.supports_suggestion(id);
        let selected = selectable && role.current(&self.draft) == id;
        let single_line = rank.is_some() && ui.available_width() >= 420.;
        let heading = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            if let Some(n) = rank {
                ui.label(RichText::new(format!("{n:02}")).monospace().color(ACCENT()).strong());
            }
            if selected {
                ui.colored_label(OK(), "✓");
            }
            let text = RichText::new(t(label)).strong().color(if rank.is_none() { VIOLET() } else { TEXT() });
            if single_line {
                ui.add(egui::Label::new(text).truncate()).on_hover_text(t(label));
            } else {
                ui.label(text);
            }
            if id == LING_LOCAL && ui.link(t("模型说明")).clicked() {
                crate::app::open_url(&format!("https://huggingface.co/{LING_LOCAL}"));
            }
        };
        if !single_line {
            ui.horizontal_wrapped(heading);
        }
        ui.horizontal(|ui| {
            if single_line {
                ui.allocate_ui_with_layout(vec2(155., 25.), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(155.);
                    heading(ui);
                });
            }
            if icon_button(ui, Icon::Copy, t("复制模型 ID"), false).clicked() {
                ui.ctx().copy_text(id.to_owned());
                self.feedback = Some((true, tf("已复制 {}", &[&id])));
            }
            let text = RichText::new(id).monospace().size(12.5);
            if selectable {
                if ui
                    .add_enabled(self.job.is_none(), egui::Button::new(text).selected(selected).wrap())
                    .on_hover_text(format!("{} · {}", t("填入模型 ID"), role.label()))
                    .clicked()
                {
                    self.apply_suggestion(role, Some(id));
                }
            } else {
                ui.add(egui::Label::new(text.color(TEXT2())).wrap().selectable(true));
            }
        });
    }

    pub(super) fn recommendations(&mut self, ui: &mut egui::Ui) {
        let heading = format!("{}  ·  Ling 3.3", t("模型推荐"));
        let text = egui::WidgetText::from(RichText::new(&heading).strong().color(ACCENT()));
        let width = (ui.available_width() - ui.spacing().indent - ui.spacing().button_padding.x - 2.).max(8.);
        egui::CollapsingHeader::new(text.into_galley(ui, Some(egui::TextWrapMode::Truncate), width, egui::TextStyle::Button))
            .id_salt("model-suggestions")
            .show(ui, |ui| self.ranking(ui))
            .header_response
            .on_hover_text(heading);
    }

    fn local_ling(&mut self, ui: &mut egui::Ui) {
        self.suggestion(ui, Role::Main, LING_LOCAL, "百灵 · 本机或自托管", None);
        ui.small(format!("vLLM / llama.cpp  ·  {}", t("需先部署模型。请将模型名称改为本机服务实际提供的 ID。")));
    }

    fn ranking(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 3.;
        // Independent of the catalog and the models returned by the API.
        let key = ui.id().with("recommendation-filter");
        let mut query = ui
            .data(|d| d.get_temp::<(u128, String)>(key))
            .filter(|(generation, _)| *generation == self.generation)
            .map(|(_, query)| query)
            .unwrap_or_default();
        form::model_filter(ui, &mut query, (key, self.generation));
        let q = query.trim().to_lowercase();
        ui.data_mut(|d| d.insert_temp(key, (self.generation, query)));
        let local = q.is_empty() || ling_match(&q);
        let aggregator = self.aggregator();
        let role = if aggregator { self.target_role(ui, false) } else { Role::Main };
        let mut ranked = role
            .suggestions()
            .enumerate()
            .filter(|(_, (entry, label))| q.is_empty() || matches((entry.0, &format!("{} {}", entry.1, t(label))), &q))
            .peekable();
        let cloud = ranked.peek().is_some();
        if !local && !cloud {
            ui.weak(t("没有匹配的模型，可手动输入 ID。"));
            return;
        }
        if local && !aggregator {
            self.local_ling(ui);
            ui.separator();
        }
        if cloud {
            ui.strong("ZenMux  ·  OpenRouter").on_hover_text(t("内置参考列表，可用性与费用以所选服务为准。"));
            ui.small(t("QCCOM 按使用场景给出的建议顺序，未进行性能跑分。"));
            for (index, ((id, _), label)) in ranked {
                ui.separator();
                ui.push_id(id, |ui| self.suggestion(ui, role, id, label, Some(index + 1)));
            }
        }
        if local && aggregator {
            if cloud {
                ui.separator();
            }
            self.local_ling(ui);
        }
    }

    // Never synthesize a cloud model ID. The provider may offer e.g. a
    // privately named local deployment with a suffix or a different case.
    fn served_options(&self, role: Role, q: &str) -> Vec<(usize, Option<usize>)> {
        let current = role.current(&self.draft);
        let aggregator = self.aggregator();
        let mut rows = self
            .models
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                let rank = if aggregator { role.suggestions().position(|((key, _), _)| id == key) } else { None };
                if q.is_empty() {
                    return Some((index, rank));
                }
                let alias = rank.and_then(|r| role.suggestions().nth(r)).map(|((_, alias), _)| alias).unwrap_or_else(|| deployment_alias(id));
                matches((id, alias), q).then_some((index, rank))
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|&(i, rank)| {
            let id = &self.models[i];
            (!id.eq_ignore_ascii_case(q), id != current, rank.unwrap_or(usize::MAX))
        });
        rows
    }
    fn choose_served(&mut self, role: Role, id: &str) {
        if self.job.is_some() || !self.models.iter().any(|m| m == id) {
            return;
        }
        self.assign(role, id);
        if role != Role::Main {
            self.feedback = Some((true, format!("{} · {id}", role.label())));
        }
    }
    pub(super) fn show_served(&mut self, ui: &mut egui::Ui) {
        let role = self.target_role(ui, true);
        let enter = form::model_filter(ui, &mut self.search, ("model-filter", self.generation));
        let q = self.search.trim().to_lowercase();
        let options = self.served_options(role, &q);
        let mut choose = form::entered(enter, &options);
        let available = ui.available_width();
        let height = ui.spacing().interact_size.y.max(26.);
        if options.is_empty() {
            ui.weak(t("没有匹配的模型，可手动输入 ID。"));
        } else {
            egui::ScrollArea::vertical()
                .id_salt(("model-picker", self.generation, role as u8, &q))
                .max_height(160.)
                .auto_shrink([false, true])
                .show_rows(ui, height, options.len(), |ui, range| {
                    for i in range {
                        let (idx, rank) = options[i];
                        let id = &self.models[idx];
                        let selected = role.current(&self.draft) == id;
                        ui.push_id(idx, |ui| {
                            let width = ui.available_width().min(available);
                            let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                            if selected || response.hovered() || response.has_focus() {
                                ui.painter().rect_filled(rect, 5., if selected { ACCENT().gamma_multiply(0.14) } else { BG3() });
                            }
                            let mut label = rect.shrink2(vec2(6., 2.));
                            if let Some(n) = rank {
                                ui.painter().text(label.left_center(), Align2::LEFT_CENTER, format!("{:02}", n + 1), FontId::monospace(12.), ACCENT());
                                label.min.x += 24.;
                            }
                            ui.scope_builder(egui::UiBuilder::new().max_rect(label).layout(Layout::left_to_right(Align::Center)), |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(id).monospace().size(12.5).color(if selected { ACCENT() } else { TEXT() }))
                                        .truncate()
                                        .selectable(false)
                                        .sense(Sense::hover()),
                                );
                            });
                            let hint = rank
                                .and_then(|n| role.suggestions().nth(n))
                                .map_or_else(|| id.to_owned(), |(_, label)| format!("{}  ·  {}\n{id}", t("推荐顺序"), t(label)));
                            if response.on_hover_text(hint).clicked() {
                                choose = Some((idx, rank));
                            }
                        });
                    }
                });
        }
        if let Some((idx, _)) = choose {
            let id = self.models[idx].clone();
            self.choose_served(role, &id);
        }
    }
    pub(super) fn show_catalog(&mut self, ui: &mut egui::Ui) {
        let local = self.draft.name == "vLLM / llama.cpp";
        ui.weak(if local {
            t("需先部署模型。请将模型名称改为本机服务实际提供的 ID。")
        } else {
            t("内置参考列表，可用性与费用以所选服务为准。")
        });
        let enter = form::model_filter(ui, &mut self.search, ("catalog-filter", self.generation));
        let q = self.search.trim().to_lowercase();
        let options: Vec<_> = items(&self.draft.name).filter(|&entry| matches(entry, &q)).collect();
        let mut choice = form::entered(enter, &options).map(|entry| entry.0);
        egui::ScrollArea::vertical()
            .id_salt(("catalog", self.draft.name.as_str(), &q))
            .max_height(168.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                for &(id, aliases) in &options {
                    ui.horizontal_wrapped(|ui| {
                        let available = self.job.is_none() && self.supports_suggestion(id);
                        if ui
                            .add_enabled(available, egui::Button::new(id).selected(self.draft.model == id).frame(false).wrap())
                            .on_hover_text(aliases)
                            .clicked()
                        {
                            choice = Some(id);
                        }
                        if local && ui.link(t("模型说明")).clicked() {
                            // Only literal IDs from LOCAL may reach the system browser.
                            crate::app::open_url(&format!("https://huggingface.co/{id}"));
                        }
                    });
                }
                if options.is_empty() {
                    if ling_match(&q) {
                        self.local_ling(ui);
                    } else {
                        ui.weak(t("没有匹配的模型，可手动输入 ID。"));
                    }
                }
            });
        if let Some(model) = choice {
            self.apply_suggestion(Role::Main, Some(model));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn served_deployments_are_assigned_to_one_role_without_rewriting_or_sending() {
        let mut page = Setup::new(&Studio::default(), Tab::Ask);
        let mut p = Profile::custom(Wire::Chat, "http://127.0.0.1:23112/v1".into(), "main".into(), "fake".into());
        p.quick_model = "fast".into();
        page.replace(p.clone(), false);
        page.probes.record(&p, Probe::Tool, Err("unavailable".into()));
        let id = "local/Ling-3.3-flash:Q4";
        page.models = vec!["legacy/Ling-3.2-flash".into(), id.into(), "review".into()];
        assert_eq!(page.served_options(Role::Quick, "百灵 3.3"), [(1, None)]);
        assert_eq!(page.served_options(Role::Quick, "蚂蚁 3.3"), [(1, None)]);
        assert!(page.served_options(Role::Review, "ling-3.1").is_empty());
        page.choose_served(Role::Quick, id);
        page.choose_served(Role::Review, "review");
        page.choose_served(Role::Main, "local/ling-3.3-flash:q4");
        assert_eq!(page.draft.model, "main");
        assert_eq!(page.draft.quick_model, id);
        assert_eq!(page.draft.review_model, "review");
        assert!(page.probes.unsupported(&page.draft, Probe::Tool) && page.job.is_none());
        page.choose_served(Role::Main, id);
        assert_eq!(page.draft.model, id);
        assert_eq!(page.draft.key, p.key);
        assert!(!page.probes.unsupported(&p, Probe::Tool));
        assert_eq!(page.served_options(Role::Main, "")[0], (1, None));
        page.draft.base = "http://localhost:8088".into();
        page.change_address();
        page.choose_served(Role::Quick, id);
        assert!(page.models.is_empty() && page.draft.quick_model.is_empty() && page.draft.key.is_empty());
    }

    #[test]
    fn live_recommendations_only_rank_ids_on_the_actual_aggregator_and_fit_the_sidebar() {
        let st = Studio::default();
        let mut page = Setup::new(&st, Tab::Ask);
        page.select(&st, PROVIDERS.iter().position(|p| p.0 == "ZenMux").unwrap());
        page.draft.model = "custom-deploy".into();
        page.models = vec!["abc".into(), RECOMMENDED[4].0 .0.into(), RECOMMENDED[0].0 .0.into()];
        assert_eq!(page.served_options(Role::Quick, ""), [(2, Some(0)), (1, Some(2)), (0, None)]);
        page.models.extend((1..=1000).map(|n| format!("deploy-{}-{n}", "abc".repeat(55))));
        let ctx = egui::Context::default();
        for w in [300., 390., 800.] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 480.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let r = ui.max_rect();
                        let used = ui.scope(|ui| page.show_served(ui)).response.rect;
                        assert!(used.right() <= r.right() + 1., "{w} {used:?}");
                        assert!(used.height() <= 350., "{w} {used:?}");
                    });
                },
            );
            assert!(output.platform_output.commands.is_empty() && page.job.is_none());
        }
        assert_eq!(page.draft.model, "custom-deploy");
        page.draft.base.push_str("/custom");
        assert!(page.served_options(Role::Quick, "").iter().all(|r| r.1.is_none()));
    }
    #[test]
    fn role_order_is_consistent_for_served_and_offline_ids_without_assigning_them() {
        let st = Studio::default();
        let mut page = Setup::new(&st, Tab::Ask);
        page.select(&st, PROVIDERS.iter().position(|p| p.0 == "OpenRouter").unwrap());
        page.draft.model = "manual".into();
        page.models = RECOMMENDED.iter().rev().map(|entry| entry.0 .0.to_string()).collect();
        for (role, first) in [(Role::Main, 1), (Role::Quick, 0), (Role::Review, 2)] {
            let ids = page.served_options(role, "");
            assert_eq!(ids.len(), RECOMMENDED.len());
            assert_eq!(page.models[ids[0].0], RECOMMENDED[first].0 .0);
            for (n, ((id, _), _)) in role.suggestions().enumerate() {
                assert_eq!(ids[n].1, Some(n));
                assert_eq!(page.models[ids[n].0], id);
            }
            assert_eq!(page.draft.model, "manual");
            assert!(page.job.is_none());
        }
        for id in ["runner/ling-3.30", "runner/ling-13.3-flash", "ling3.31"] {
            for q in ["Ling 3.3", "百灵3.3", "3.3"] {
                assert!(!matches((id, deployment_alias(id)), q), "{id} {q}");
            }
        }
        assert!(matches(("my/Ling-3.3-flash:Q4", ""), "百灵 3.3"));
    }

    #[test]
    fn ling_33_search_returns_local_deployment_only() {
        let st = Studio::default();
        for query in [
            "Ling 3.3",
            "Ling-3.3-flash",
            "百灵 3.3",
            "百灵3.3",
            "Ling3.3",
            "Ling_3.3_FLASH",
            "百靈-3.3",
            "百灵3.3 Flash",
            LING_LOCAL,
        ] {
            let mut setup = Setup::new(&st, Tab::Ask);
            setup.browser.query = query.into();
            let hits = setup.browser.filtered(&st.saved);
            assert_eq!(hits.len(), 1, "{query}");
            setup.select(&st, hits[0]);
            assert_eq!(setup.draft.name, "vLLM / llama.cpp");
            assert!(setup.catalog && setup.job.is_none());
            assert_eq!(items(&setup.draft.name).filter(|&e| matches(e, &setup.search)).map(|e| e.0).collect::<Vec<_>>(), [LING_LOCAL]);
            assert!(ling_match(&setup.search));
            assert!(matches((LING_LOCAL, ""), &setup.search));
            assert!(!matches(("inclusionai/ling-3.2-flash", ""), &setup.search));
            setup.browser.group = Group::Cloud;
            assert!(setup.browser.filtered(&st.saved).is_empty());
        }
    }

    #[test]
    fn recommendations_match_service_without_copying_credentials() {
        let mut st = Studio::default();
        st.profile.key = "first-test-secret".into();
        let mut setup = Setup::new(&st, Tab::Ask);
        for (i, &(name, _, _, _)) in PROVIDERS.iter().enumerate() {
            setup.select(&st, i);
            let cloud = matches!(name, "ZenMux" | "OpenRouter");
            let base = setup.draft.base.clone();
            assert_eq!(setup.supports_suggestion(LING_LOCAL), name == "vLLM / llama.cpp");
            if i != 0 {
                assert!(setup.draft.key.is_empty());
            }
            setup.draft.key = "current-test-secret".into();
            for &((id, _), _) in RECOMMENDED {
                assert_eq!(setup.supports_suggestion(id), cloud);
                assert_eq!(items(name).filter(|e| e.0 == id).count(), usize::from(cloud));
                if cloud {
                    setup.apply_suggestion(Role::Main, Some(id));
                    assert_eq!(setup.draft.model, id);
                    assert_eq!(setup.draft.key, "current-test-secret");
                    assert_eq!(setup.draft.name, name);
                    assert_eq!(setup.draft.base, base);
                    assert!(setup.job.is_none() && setup.feedback.is_none());
                }
            }
        }
        assert_eq!(st.profile.key, "first-test-secret");
    }

    #[test]
    fn role_edits_and_resets_are_isolated_on_both_aggregators() {
        let st = Studio::default();
        for name in ["ZenMux", "OpenRouter"] {
            let mut setup = Setup::new(&st, Tab::Ask);
            setup.select(&st, PROVIDERS.iter().position(|p| p.0 == name).unwrap());
            let default = setup.draft.model.clone();
            setup.draft.key = "unit-test-key".into();
            setup.draft.quick_model = "manual-quick".into();
            setup.draft.review_model = "manual-review".into();
            setup.probes.record(&setup.draft, Probe::Text, Ok(()));
            let ((quick, _), _) = RECOMMENDED[0];
            let ((review, _), _) = RECOMMENDED[1];
            let ((main, _), _) = RECOMMENDED[2];
            setup.apply_suggestion(Role::Quick, Some(quick));
            assert_eq!(setup.draft.quick_model, quick);
            assert_eq!(setup.draft.review_model, "manual-review");
            assert_eq!(setup.draft.model, default);
            setup.apply_suggestion(Role::Review, Some(review));
            assert_eq!(setup.draft.review_model, review);
            assert_eq!(setup.draft.quick_model, quick);
            assert_eq!(setup.draft.model, default);
            assert!(setup.probes.status(&setup.draft, Probe::Text).is_some());
            setup.apply_suggestion(Role::Main, Some(main));
            assert!(setup.probes.status(&setup.draft, Probe::Text).is_none());
            assert_eq!(setup.draft.model, main);
            assert_eq!(setup.draft.review_model, review);
            assert_eq!(setup.draft.quick_model, quick);
            setup.apply_suggestion(Role::Review, None);
            assert!(setup.draft.review_model.is_empty());
            assert_eq!(setup.draft.quick_model, quick);
            assert_eq!(setup.draft.model, main);
            setup.apply_suggestion(Role::Main, None);
            assert_eq!(setup.draft.model, default);
            assert_eq!(setup.draft.quick_model, quick);
            setup.apply_suggestion(Role::Quick, None);
            assert!(setup.draft.quick_model.is_empty() && setup.draft.review_model.is_empty());
            assert_eq!(setup.draft.model, default);
            assert_eq!(setup.draft.key, "unit-test-key");
            assert_eq!(setup.draft.name, name);
            assert!(setup.job.is_none());
        }
    }

    #[test]
    fn mismatched_endpoints_unknown_ids_and_in_progress_checks_block_assignment() {
        let st = Studio::default();
        let mut setup = Setup::new(&st, Tab::Ask);
        setup.select(&st, PROVIDERS.iter().position(|p| p.0 == "OpenRouter").unwrap());
        let ((id, _), _) = RECOMMENDED[0];
        let model = setup.draft.model.clone();
        setup.draft.quick_model = "keep".into();
        setup.apply_suggestion(Role::Main, Some(LING_LOCAL));
        setup.apply_suggestion(Role::Quick, Some("unknown-model"));
        assert_eq!(setup.draft.model, model);
        assert_eq!(setup.draft.quick_model, "keep");
        let (_tx, rx) = mpsc::sync_channel(1);
        setup.job = Some(Job {
            test: Test::List,
            target: None,
            started: Instant::now(),
            rx,
        });
        setup.apply_suggestion(Role::Quick, None);
        setup.apply_suggestion(Role::Main, Some(id));
        assert_eq!(setup.draft.quick_model, "keep");
        assert_eq!(setup.draft.model, model);
        assert!(setup.job.take().is_some());
        setup.draft.base.push_str("/wrong-provider");
        setup.apply_suggestion(Role::Main, Some(id));
        setup.apply_suggestion(Role::Quick, None);
        assert_eq!(setup.draft.model, model);
        assert_eq!(setup.draft.quick_model, "keep");
        setup.draft = Profile::custom(Wire::Chat, "http://127.0.0.1:1122/v1".into(), "local".into(), String::new());
        setup.apply_suggestion(Role::Main, Some(LING_LOCAL));
        assert_eq!(setup.draft.model, "local");
        setup.models.push(LING_LOCAL.into());
        setup.apply_suggestion(Role::Quick, Some(LING_LOCAL));
        assert!(setup.draft.quick_model.is_empty());
        setup.apply_suggestion(Role::Main, Some(LING_LOCAL));
        assert_eq!(setup.draft.model, LING_LOCAL);
        setup.change_address();
        assert!(!setup.supports_suggestion(LING_LOCAL));
        setup.select(&st, PROVIDERS.iter().position(|p| p.0 == "vLLM / llama.cpp").unwrap());
        assert!(setup.supports_suggestion(LING_LOCAL));
        setup.models.push("custom-deployment".into());
        assert!(!setup.supports_suggestion(LING_LOCAL));
    }

    #[test]
    fn ambiguous_search_never_picks_a_provider_or_deployment_on_enter() {
        let st = Studio::default();
        let mut setup = Setup::new(&st, Tab::Ask);
        setup.browser.query = "百灵".into();
        assert_eq!(form::entered(true, &setup.browser.filtered(&st.saved)), None);
        setup.browser.query = "百灵3.3".into();
        let providers = setup.browser.filtered(&st.saved);
        assert_eq!(form::entered(false, &providers), None);
        let index = form::entered(true, &providers).unwrap();
        assert_eq!(PROVIDERS[index].0, "vLLM / llama.cpp");
        assert_eq!(form::entered(true, &[LING_LOCAL, "mirror/Ling-3.3-flash"]), None);
        assert_eq!(form::entered(true, &[LING_LOCAL]), Some(LING_LOCAL));
    }

    #[test]
    fn narrow_and_wide_recommendations_are_passive_and_contained() {
        for width in [236., 335., 436., 720.] {
            let ctx = egui::Context::default();
            let st = Studio::default();
            let mut setup = Setup::new(&st, Tab::Ask);
            for name in ["DeepSeek", "OpenRouter", "vLLM / llama.cpp"] {
                setup.select(&st, PROVIDERS.iter().position(|p| p.0 == name).unwrap());
                let model = setup.draft.model.clone();
                let review = "my-review-model-".repeat(10);
                setup.draft.review_model = review.clone();
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 1850.))),
                    ..Default::default()
                };
                let output = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let w = ui.available_width();
                        setup.recommendations(ui);
                        let role_key = ui.id().with("model-role");
                        let filter_key = ui.id().with("recommendation-filter");
                        ui.data_mut(|d| {
                            d.insert_temp(role_key, (setup.generation, Role::Review));
                            d.insert_temp(filter_key, (setup.generation, if name == "vLLM / llama.cpp" { "百灵3.3".to_owned() } else { String::new() }));
                        });
                        setup.ranking(ui);
                        assert!(ui.min_rect().width() <= w + 2., "{name} {w} {:?}", ui.min_rect());
                    });
                });
                assert!(output.platform_output.commands.is_empty());
                assert_eq!(setup.draft.model, model);
                assert_eq!(setup.draft.review_model, review);
                assert!(setup.job.is_none());
            }
        }
    }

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

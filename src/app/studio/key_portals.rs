//! Explicit account-console links. The browser never receives the user's
//! API endpoint, key, project, model ID or any redirect parameters from QCCOM.
use crate::i18n::t;
use eframe::egui;

// Use exact API roots, not provider names, substring matches or guessed paths.
// In particular, OpenAI-compatible third-party hosts do not use OpenAI keys.
const PORTALS: &[(&str, &str)] = &[
    ("https://api.deepseek.com", "https://platform.deepseek.com/api_keys"),
    ("https://api.openai.com/v1", "https://platform.openai.com/api-keys"),
    ("https://api.anthropic.com/v1", "https://platform.claude.com/keys/api-keys"),
    ("https://generativelanguage.googleapis.com/v1beta/openai", "https://aistudio.google.com/apikey"),
    (
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "https://bailian.console.aliyun.com/cn-beijing/model/settings/api-key",
    ),
    ("https://open.bigmodel.cn/api/paas/v4", "https://bigmodel.cn/usercenter/proj-mgmt/apikeys"),
    ("https://api.moonshot.cn/v1", "https://platform.moonshot.cn/console/api-keys"),
    ("https://ark.cn-beijing.volces.com/api/v3", "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey"),
    ("https://api.minimaxi.com/v1", "https://platform.minimax.cn/console/keys"),
    ("https://api.siliconflow.cn/v1", "https://cloud.siliconflow.cn/account/ak"),
    ("https://api.hunyuan.cloud.tencent.com/v1", "https://console.cloud.tencent.com/hunyuan/api-key"),
    ("https://qianfan.baidubce.com/v2", "https://console.bce.baidu.com/qianfan/ais/console/apiKey"),
    ("https://spark-api-open.xf-yun.com/v1", "https://console.xfyun.cn/services/cbm"),
    ("https://api.z.ai/api/paas/v4", "https://z.ai/manage-apikey/apikey-list"),
    ("https://api.x.ai/v1", "https://console.x.ai/team/default/api-keys"),
    ("https://api.stepfun.com/v1", "https://platform.stepfun.com/interface-key"),
    ("https://zenmux.ai/api/v1", "https://zenmux.ai/platform/api-keys"),
    ("https://openrouter.ai/api/v1", "https://openrouter.ai/settings/keys"),
    ("https://api.mistral.ai/v1", "https://console.mistral.ai/api-keys/"),
    ("https://api.groq.com/openai/v1", "https://console.groq.com/keys"),
    ("https://api.cohere.com/compatibility/v1", "https://dashboard.cohere.com/api-keys"),
    ("https://api.together.xyz/v1", "https://api.together.ai/settings/api-keys"),
    ("https://api.cerebras.ai/v1", "https://cloud.cerebras.ai/"),
    ("https://api.sambanova.ai/v1", "https://cloud.sambanova.ai/apis"),
    ("https://api.fireworks.ai/inference/v1", "https://app.fireworks.ai/settings/users/api-keys"),
    ("https://router.huggingface.co/v1", "https://huggingface.co/settings/tokens"),
    ("https://integrate.api.nvidia.com/v1", "https://build.nvidia.com/settings/api-keys"),
    ("https://api.novita.ai/openai/v1", "https://novita.ai/settings/key-management"),
    ("https://api.deepinfra.com/v1/openai", "https://deepinfra.com/dash/keys"),
    ("https://api-inference.modelscope.cn/v1", "https://modelscope.cn/my/myaccesstoken"),
];

pub(crate) fn portal(base: &str) -> Option<&'static str> {
    let base = base.trim_end_matches('/');
    PORTALS.iter().find_map(|&(root, url)| (root == base).then_some(url))
}

pub(crate) fn key_link(ui: &mut egui::Ui, base: &str) -> bool {
    let Some(url) = portal(base) else { return false };
    let clicked = ui.link(t("获取 API Key")).on_hover_text(url).clicked();
    if clicked {
        crate::app::open_url(url);
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::studio::PROVIDERS;
    use std::collections::BTreeSet;

    #[test]
    fn every_cloud_preset_has_one_static_console_link_and_local_presets_have_none() {
        let mut origins = BTreeSet::new();
        for &(_, base, _, _) in PROVIDERS {
            if !base.starts_with("https://") {
                assert!(portal(base).is_none());
                continue;
            }
            assert!(origins.insert(base));
            let url = portal(base).unwrap_or_else(|| panic!("missing key console for {base}"));
            assert_eq!(portal(&format!("{base}/")), Some(url));
            // Windows open_url invokes cmd /c start. Keep targets free of
            // query strings, user info, shell operators and variable expansion.
            let (host, path) = url.strip_prefix("https://").unwrap().split_once('/').unwrap();
            assert!(host.contains('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')));
            assert!(path.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b':' | b'+')));
        }
        assert_eq!(origins.len(), PORTALS.len());
    }

    #[test]
    fn never_guess_a_portal_for_proxies_or_untrusted_hosts() {
        for base in [
            "https://api.openai.com.evil.example/v1",
            "https://api.openai.com@proxy.example/v1",
            "https://proxy.example/https://api.openai.com/v1",
            "https://api.openai.com/v1?api_key=secret",
            "https://api.openai.com/v1#redirect",
            "https://api.openai.com/v1/chat/completions",
            "http://api.openai.com/v1",
            "https://localhost/v1",
        ] {
            assert!(portal(base).is_none());
        }
    }
}

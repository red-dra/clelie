//! Zero-setup model discovery & on-the-fly HarnessCard synthesis.
//!
//! Users should never have to hand-write `.toml` files just to try a model:
//! - Auto-discovers every installed local Ollama model via `GET /api/tags`.
//! - Synthesizes smart default HarnessCards from `provider/model` specs on the fly.
//! - Reports which cards are immediately ready vs. missing an API key.

use gracelyn_core::card::{
    ActionParadigm, CarryOverFormat, ContextBudgetConfig, EditGrammar, EscalationPolicy,
    ExecutionParadigmConfig, HarnessCard, PrivilegeTier, ProviderKind, SecurityProfile,
    ToolProjectionConfig,
};
use serde_json::Value;
use std::time::Duration;

/// Converts an Ollama model tag like `qwen3.8:27b` into a clean card ID (`qwen3.8-27b`).
pub fn slugify_model_id(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Checks whether a card can run right now (local model or API key env var is set).
pub fn is_card_ready(card: &HarnessCard) -> bool {
    match &card.api_key_env {
        None => true,
        Some(env_name) => std::env::var(env_name)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false),
    }
}

/// Fast-timeout auto-discovery of all locally installed Ollama models.
pub async fn discover_ollama_cards(ollama_host: &str) -> Vec<HarnessCard> {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(800))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let url = format!("{}/api/tags", ollama_host.trim_end_matches('/'));
    let resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };

    let parsed: Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };

    let mut cards = Vec::new();
    let base_url = format!("{}/v1", ollama_host.trim_end_matches('/'));

    if let Some(models) = parsed.get("models").and_then(|v| v.as_array()) {
        for m in models {
            let Some(name) = m.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let id = slugify_model_id(name);
            cards.push(default_card(
                id,
                ProviderKind::OpenaiCompat,
                name.to_string(),
                Some(base_url.clone()),
                None,
                EditGrammar::Hashline,
                EditGrammar::StrReplace,
                32_000,
            ));
        }
    }

    cards
}

/// Zero-config on-the-fly card synthesis from a short string like:
/// - `ollama/llama3.3`
/// - `anthropic/claude-opus-4-6`
/// - `openai/gpt-5-mini`
/// - `gemini/gemini-2.5-flash`
/// - `openrouter/deepseek/deepseek-r1`
pub fn synthesize_card(spec: &str) -> Option<HarnessCard> {
    let (prefix, model) = spec.split_once('/')?;
    let model = model.trim();
    if model.is_empty() {
        return None;
    }

    let id = slugify_model_id(spec);
    match prefix.to_ascii_lowercase().as_str() {
        "ollama" => Some(default_card(
            id,
            ProviderKind::OpenaiCompat,
            model.to_string(),
            Some("http://localhost:11434/v1".to_string()),
            None,
            EditGrammar::Hashline,
            EditGrammar::StrReplace,
            32_000,
        )),
        "anthropic" | "claude" => Some(default_card(
            id,
            ProviderKind::Anthropic,
            model.to_string(),
            None,
            Some("ANTHROPIC_API_KEY".to_string()),
            EditGrammar::StrReplace,
            EditGrammar::Hashline,
            80_000,
        )),
        "openai" | "gpt" => Some(default_card(
            id,
            ProviderKind::OpenaiCompat,
            model.to_string(),
            Some("https://api.openai.com/v1".to_string()),
            Some("OPENAI_API_KEY".to_string()),
            EditGrammar::ApplyPatch,
            EditGrammar::Hashline,
            80_000,
        )),
        "gemini" | "google" => Some(default_card(
            id,
            ProviderKind::Gemini,
            model.to_string(),
            None,
            Some("GEMINI_API_KEY".to_string()),
            EditGrammar::Hashline,
            EditGrammar::StrReplace,
            120_000,
        )),
        "openrouter" => Some(default_card(
            id,
            ProviderKind::OpenaiCompat,
            model.to_string(),
            Some("https://openrouter.ai/api/v1".to_string()),
            Some("OPENROUTER_API_KEY".to_string()),
            EditGrammar::Hashline,
            EditGrammar::StrReplace,
            64_000,
        )),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn default_card(
    id: String,
    provider: ProviderKind,
    model_name: String,
    base_url: Option<String>,
    api_key_env: Option<String>,
    primary: EditGrammar,
    fallback: EditGrammar,
    rot_cliff: usize,
) -> HarnessCard {
    HarnessCard {
        id,
        provider,
        model_name,
        base_url,
        api_key_env,
        role_affinity: vec![],
        tool_projection: ToolProjectionConfig {
            primary_edit_grammar: primary,
            fallback_edit_grammar: fallback,
            max_edit_failures_before_morph: 2,
            max_tools_in_prefix: 16,
        },
        execution_paradigm: ExecutionParadigmConfig {
            default: ActionParadigm::JsonReact,
            promote_to_codeact_tool_calls: 4,
            promote_to_codeact_payload_tokens: 8000,
            force_json_on_capabilities: vec![
                "exec:shell".into(),
                "net:egress:write".into(),
                "fs:delete".into(),
            ],
        },
        context_budget: ContextBudgetConfig {
            advertised_window: rot_cliff * 3,
            effective_rot_cliff: rot_cliff,
            compaction_trigger_ratio: 0.75,
            offload_tool_output_gt_bytes: 10_000,
            inject_env_snapshot: true,
        },
        escalation_policy: EscalationPolicy {
            max_consecutive_sensor_failures: 2,
            escalate_to_card: None,
            carry_over_format: CarryOverFormat::StructuredFailureBrief,
        },
        security: SecurityProfile {
            polymorphic_prompt_delimiters: true,
            privilege_tier: PrivilegeTier::Privileged,
        },
    }
}

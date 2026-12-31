//! Zero-setup model discovery & on-the-fly HarnessCard synthesis.
//!
//! Users should never have to hand-write `.toml` files just to try a model:
//! - Auto-discovers every installed local Ollama model via `GET /api/tags`.
//! - Synthesizes smart default HarnessCards from `provider/model` specs on the fly.
//! - Reports which cards are immediately ready vs. missing an API key.

use clelie_core::card::{
    ContextBudgetConfig, EditGrammar, EscalationPolicy,
    ExecutionParadigmConfig, HarnessCard, PrivilegeTier, ProviderKind, SecurityProfile,
    ToolProjectionConfig,
};
use serde_json::Value;
use std::time::Duration;

const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(800);
const DEFAULT_OLLAMA_PORT: &str = "11434";
const DEFAULT_OLLAMA_HOST: &str = "http://localhost:11434";
const LOCAL_OLLAMA_HOSTS: [&str; 2] = [DEFAULT_OLLAMA_HOST, "http://127.0.0.1:11434"];
const ESTIMATED_WINDOW_MULTIPLIER: usize = 3;
const DISCOVERED_TOOL_OUTPUT_BYTES: usize = 10_000;

pub fn ollama_host_from_env() -> String {
    std::env::var("OLLAMA_HOST").unwrap_or_else(|_| DEFAULT_OLLAMA_HOST.into())
}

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

/// Rewrites a built-in default local Ollama `base_url` (`localhost:11434` / `127.0.0.1:11434`)
/// to match the active `OLLAMA_HOST` so remote/custom-port `OLLAMA_HOST` settings work seamlessly.
pub fn rewrite_local_ollama_base_url(card: &mut HarnessCard, ollama_host: &str) {
    if effective_api_key_env(card).is_some() || card.provider != ProviderKind::OpenaiCompat {
        return;
    }
    let Some(ref base) = card.base_url else {
        return;
    };
    let trimmed = base.trim().trim_end_matches('/');
    if LOCAL_OLLAMA_HOSTS.contains(&trimmed.strip_suffix("/v1").unwrap_or(trimmed)) {
        let norm = normalize_ollama_host(ollama_host);
        card.base_url = Some(format!("{norm}/v1"));
    }
}

fn url_matches_host_prefix(url: &str, host: &str) -> bool {
    url == host || url.starts_with(&format!("{host}/"))
}

/// Returns true if `card` targets the configured Ollama OpenAI-compatible endpoint (`api_key_env == None`).
pub fn is_local_ollama_card(card: &HarnessCard, ollama_host: &str) -> bool {
    if effective_api_key_env(card).is_some() || card.provider != ProviderKind::OpenaiCompat {
        return false;
    }
    let Some(ref base) = card.base_url else {
        return false;
    };
    let norm = normalize_ollama_host(ollama_host);
    let base_trimmed = base.trim().trim_end_matches('/');
    if url_matches_host_prefix(base_trimmed, &norm) {
        return true;
    }
    // Treat localhost:11434 and 127.0.0.1:11434 as equivalent ONLY when `ollama_host` itself is local default.
    LOCAL_OLLAMA_HOSTS.contains(&norm.as_str())
        && LOCAL_OLLAMA_HOSTS.iter().any(|host| url_matches_host_prefix(base_trimmed, host))
}

/// Routing hints contain no host names, URLs or authentication details.
/// A configured Ollama endpoint may be remote.
pub fn provider_label(card: &HarnessCard) -> &'static str {
    let local = card.base_url.as_deref().and_then(|base| reqwest::Url::parse(base).ok())
        .and_then(|url| url.host_str().map(|host| {
            host.eq_ignore_ascii_case("localhost")
                || host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
        })).unwrap_or(false);
    match card.provider {
        ProviderKind::Chatgpt => "ChatGPT via Codex",
        ProviderKind::Agy => "Google Antigravity via agy",
        ProviderKind::OpenaiCompat if local => "local",
        ProviderKind::OpenaiCompat if card.base_url.as_deref().is_some_and(is_deepseek_api) => {
            "DeepSeek"
        }
        ProviderKind::OpenaiCompat => "OpenAI compatible",
        ProviderKind::Anthropic => "Anthropic",
        ProviderKind::Gemini => "Gemini",
        ProviderKind::Mock => "mock",
    }
}

/// Resolves the effective API-key environment variable name for a [`HarnessCard`],
/// applying provider-specific defaults when `api_key_env` is omitted in TOML.
pub fn effective_api_key_env(card: &HarnessCard) -> Option<&str> {
    if let Some(explicit) = card
        .api_key_env
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(explicit);
    }
    match card.provider {
        ProviderKind::Anthropic => Some("ANTHROPIC_API_KEY"),
        ProviderKind::Gemini => Some("GEMINI_API_KEY"),
        ProviderKind::OpenaiCompat if card.base_url.is_none() => Some("OPENAI_API_KEY"),
        ProviderKind::OpenaiCompat | ProviderKind::Chatgpt | ProviderKind::Agy | ProviderKind::Mock => None,
    }
}

/// Pure environment-lookup variant of [`is_card_ready_with_ollama`] (avoids process-global env mutation in tests).
pub fn is_card_ready_with_env(
    card: &HarnessCard,
    live_ollama_models: Option<&std::collections::HashSet<String>>,
    ollama_host: &str,
    get_env: impl Fn(&str) -> Option<String>,
) -> bool {
    if card.provider == ProviderKind::Mock {
        return false;
    }
    match effective_api_key_env(card) {
        None => {
            if let Some(live) = live_ollama_models {
                if is_local_ollama_card(card, ollama_host) {
                    let lower = card.model_name.to_ascii_lowercase();
                    return live.contains(&lower)
                        || (!lower.contains(':') && live.contains(&format!("{lower}:latest")));
                }
            }
            true
        }
        Some(env_name) => get_env(env_name)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false),
    }
}

/// Checks whether a card can run right now, optionally verifying local Ollama cards against
/// the live `/api/tags` discovered model set so uninstalled/offline local TOML cards aren't
/// falsely marked ready.
pub fn is_card_ready_with_ollama(
    card: &HarnessCard,
    live_ollama_models: Option<&std::collections::HashSet<String>>,
    ollama_host: &str,
) -> bool {
    is_card_ready_with_env(card, live_ollama_models, ollama_host, |k| {
        std::env::var(k).ok()
    })
}

/// Checks whether a card has credentials configured (or requires no API key).
pub fn is_card_ready(card: &HarnessCard) -> bool {
    is_card_ready_with_ollama(card, None, DEFAULT_OLLAMA_HOST)
}

/// Normalizes an `OLLAMA_HOST` value (including `0.0.0.0`, `[::]`, portless `127.0.0.1`,
/// or `http://localhost:11434/`) into a connectable `http(s)://host:port` base URL.
pub fn normalize_ollama_host(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return DEFAULT_OLLAMA_HOST.to_owned();
    }
    let (scheme, rest, is_https) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r, true)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r, false)
    } else {
        ("http", trimmed, false)
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    let (raw_host, port_opt): (std::borrow::Cow<'_, str>, Option<&str>) = if authority == "::" {
        (std::borrow::Cow::Borrowed("127.0.0.1"), None)
    } else if authority.starts_with('[') {
        match authority.find(']') {
            Some(end_bracket) => {
                let inner = &authority[1..end_bracket];
                let h = if inner
                    .parse::<std::net::Ipv6Addr>()
                    .is_ok_and(|ip| ip.is_unspecified())
                {
                    std::borrow::Cow::Borrowed("127.0.0.1")
                } else {
                    std::borrow::Cow::Borrowed(&authority[..=end_bracket])
                };
                let after = &authority[end_bracket + 1..];
                let port = after
                    .strip_prefix(':')
                    .filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
                (h, port)
            }
            None => (std::borrow::Cow::Borrowed(authority), None),
        }
    } else if authority.matches(':').count() > 1 {
        if authority
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|ip| ip.is_unspecified())
        {
            (std::borrow::Cow::Borrowed("127.0.0.1"), None)
        } else {
            (std::borrow::Cow::Owned(format!("[{authority}]")), None)
        }
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) {
            (std::borrow::Cow::Borrowed(h), Some(p))
        } else {
            (std::borrow::Cow::Borrowed(authority), None)
        }
    } else {
        (std::borrow::Cow::Borrowed(authority), None)
    };

    let host: &str = match raw_host.as_ref() {
        "" => "localhost",
        "0.0.0.0" | "::" | "[::]" => "127.0.0.1",
        other => other,
    };

    match port_opt {
        Some(port) => format!("{scheme}://{host}:{port}{path}"),
        None if is_https => format!("https://{host}{path}"),
        None => format!("{scheme}://{host}:{DEFAULT_OLLAMA_PORT}{path}"),
    }
}

/// Fast-timeout auto-discovery of all locally installed Ollama models.
pub async fn discover_ollama_cards(ollama_host: &str) -> Vec<HarnessCard> {
    let host = normalize_ollama_host(ollama_host);
    let client = match reqwest::Client::builder()
        .timeout(DISCOVERY_TIMEOUT)
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let url = format!("{host}/api/tags");
    let resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };

    let parsed: Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };

    let mut cards = Vec::new();
    let base_url = format!("{host}/v1");

    if let Some(models) = parsed.get("models").and_then(|v| v.as_array()) {
        for m in models {
            let Some(name) = m.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let id = slugify_model_id(name);
            cards.push(OLLAMA.card(id, name, Some(base_url.clone()), None));
        }
    }
    cards
}

/// One catalog drives provider lookup, UI choices and generated card defaults.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Ollama,
    Fixed(Option<&'static str>),
    Custom,
}

#[derive(Clone, Copy)]
pub struct ProviderPreset {
    pub name: &'static str,
    pub endpoint: Endpoint,
    pub key_env: Option<&'static str>,
    aliases: &'static [&'static str],
    kind: ProviderKind,
    grammar: EditGrammar,
    budget: usize,
}

const OLLAMA: ProviderPreset = ProviderPreset {
    name: "ollama",
    endpoint: Endpoint::Ollama,
    key_env: None,
    aliases: &[],
    kind: ProviderKind::OpenaiCompat,
    grammar: EditGrammar::Hashline,
    budget: 32_000,
};

const COMPATIBLE: ProviderPreset = ProviderPreset {
    name: "compatible",
    endpoint: Endpoint::Custom,
    ..OLLAMA
};

pub const DEEPSEEK_API: &str = "https://api.deepseek.com";
pub const DEEPSEEK_MODELS: &[&str] = &["deepseek-flash", "deepseek-v4-pro"];

pub(crate) fn is_deepseek_api(base: &str) -> bool {
    base.trim_end_matches('/') == DEEPSEEK_API
}

pub const DEEPSEEK: ProviderPreset = ProviderPreset {
    name: "deepseek",
    endpoint: Endpoint::Fixed(Some(DEEPSEEK_API)),
    key_env: Some("DEEPSEEK_API_KEY"),
    budget: 80_000,
    ..COMPATIBLE
};

pub const PROVIDERS: &[ProviderPreset] = &[
    OLLAMA,
    ProviderPreset {
        name: "openai",
        aliases: &["gpt"],
        endpoint: Endpoint::Fixed(Some("https://api.openai.com/v1")),
        key_env: Some("OPENAI_API_KEY"),
        grammar: EditGrammar::ApplyPatch,
        budget: 80_000,
        ..COMPATIBLE
    },
    ProviderPreset {
        name: "agy",
        aliases: &["antigravity"],
        endpoint: Endpoint::Fixed(None),
        key_env: None,
        kind: ProviderKind::Agy,
        grammar: EditGrammar::ApplyPatch,
        budget: 80_000,
    },
    ProviderPreset {
        name: "anthropic",
        aliases: &["claude"],
        endpoint: Endpoint::Fixed(None),
        key_env: Some("ANTHROPIC_API_KEY"),
        kind: ProviderKind::Anthropic,
        grammar: EditGrammar::StrReplace,
        budget: 80_000,
    },
    ProviderPreset {
        name: "gemini",
        aliases: &["google"],
        endpoint: Endpoint::Fixed(None),
        key_env: Some("GEMINI_API_KEY"),
        kind: ProviderKind::Gemini,
        grammar: EditGrammar::Hashline,
        budget: 120_000,
    },
    DEEPSEEK,
    ProviderPreset {
        name: "openrouter",
        endpoint: Endpoint::Fixed(Some("https://openrouter.ai/api/v1")),
        key_env: Some("OPENROUTER_API_KEY"),
        budget: 64_000,
        ..COMPATIBLE
    },
    COMPATIBLE,
];

pub fn provider_preset(name: &str) -> Option<&'static ProviderPreset> {
    PROVIDERS.iter().find(|p| {
        p.name.eq_ignore_ascii_case(name)
            || p.aliases.iter().any(|alias| alias.eq_ignore_ascii_case(name))
    })
}

/// Subscription profiles have no API key, endpoint override or implicit API fallback.
pub fn chatgpt_card(model: &str) -> HarnessCard {
    let mut card = provider_preset("openai").expect("OpenAI preset")
        .card(slugify_model_id(&format!("chatgpt/{model}")), model, None, None);
    card.provider = ProviderKind::Chatgpt;
    card
}

pub fn synthesize_card(spec: &str) -> Option<HarnessCard> {
    let (prefix, model) = spec.split_once('/')?;
    let host = ollama_host_from_env();
    provider_preset(prefix)?.profile(model.trim(), &host, None)
}

pub fn compatible_card(model: &str, url: String, key_env: Option<String>) -> HarnessCard {
    COMPATIBLE.card(
        slugify_model_id(&format!("{}/{model}", COMPATIBLE.name)),
        model, Some(url), key_env,
    )
}

impl ProviderPreset {
    pub fn profile(
        &self,
        model: &str,
        ollama_host: &str,
        custom: Option<(String, Option<String>)>,
    ) -> Option<HarnessCard> {
        if model.is_empty() {
            return None;
        }
        let url = match self.endpoint {
            Endpoint::Ollama => Some(format!("{}/v1", normalize_ollama_host(ollama_host))),
            Endpoint::Fixed(url) => url.map(str::to_owned),
            Endpoint::Custom => {
                let (url, key) = custom?;
                return Some(compatible_card(model, url, key));
            }
        };
        let id = slugify_model_id(&format!("{}/{model}", self.name));
        Some(self.card(id, model, url, self.key_env.map(str::to_owned)))
    }

    fn card(
        &self,
        id: String,
        model: &str,
        base_url: Option<String>,
        api_key_env: Option<String>,
    ) -> HarnessCard {
        let rot_cliff = self.budget;
        let fallback = match self.grammar {
            EditGrammar::Hashline => EditGrammar::StrReplace,
            _ => EditGrammar::Hashline,
        };
        HarnessCard {
            id,
            provider: self.kind,
            model_name: model.to_owned(),
            base_url,
            api_key_env,
            role_affinity: vec![],
            tool_projection: ToolProjectionConfig::new(self.grammar, fallback),
            execution_paradigm: ExecutionParadigmConfig {
                force_json_on_capabilities: vec![
                    "exec:shell".into(),
                    "net:egress:write".into(),
                    "fs:delete".into(),
                ],
                ..ExecutionParadigmConfig::default()
            },
            context_budget: ContextBudgetConfig {
                offload_tool_output_gt_bytes: DISCOVERED_TOOL_OUTPUT_BYTES,
                ..ContextBudgetConfig::new(rot_cliff * ESTIMATED_WINDOW_MULTIPLIER, rot_cliff)
            },
            escalation_policy: EscalationPolicy::default(),
            security: SecurityProfile {
                polymorphic_prompt_delimiters: true,
                privilege_tier: PrivilegeTier::Privileged,
            },
        }
    }
}

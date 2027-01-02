//! Unified multi-model provider fabric for Clelie.
//!
//! Normalizes Anthropic, OpenAI / OpenAI-compatible local servers (Ollama, MLX, vLLM, SGLang),
//! Google Gemini, and deterministic Mock providers behind a single [`traits::ModelProvider`] trait.

pub mod agy;
pub mod anthropic;
pub mod chatgpt;
pub mod deepseek;
pub mod discovery;
pub mod gemini;
pub mod idle;
pub mod mock;
pub mod openai_compat;
pub mod traits;
pub(crate) mod wire;

use clelie_core::card::{HarnessCard, ProviderKind};
use std::sync::Arc;
use traits::{ModelProvider, ProviderError};

fn read_trimmed_api_key(
    env_name: &str,
    get_env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ProviderError> {
    let raw = get_env(env_name).ok_or_else(|| ProviderError::MissingApiKey {
        env_var: env_name.to_string(),
    })?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::MissingApiKey {
            env_var: env_name.to_string(),
        });
    }
    Ok(trimmed.to_string())
}

/// Pure environment-lookup variant of [`build_provider`] (avoids process-global env mutation in tests).
pub fn build_provider_with_env(
    card: &HarnessCard,
    get_env: impl Fn(&str) -> Option<String>,
) -> Result<Arc<dyn ModelProvider>, ProviderError> {
    match card.provider {
        ProviderKind::Chatgpt => Ok(Arc::new(chatgpt::ChatGptProvider)),
        ProviderKind::Agy => Ok(Arc::new(agy::AgyProvider)),
        ProviderKind::Anthropic => {
            let env_name = discovery::effective_api_key_env(card).unwrap_or("ANTHROPIC_API_KEY");
            let key = read_trimmed_api_key(env_name, &get_env)?;
            Ok(Arc::new(anthropic::AnthropicProvider::new(
                key,
                card.base_url.clone(),
            )))
        }
        ProviderKind::OpenaiCompat => {
            let api_key = match discovery::effective_api_key_env(card) {
                Some(env_name) => Some(read_trimmed_api_key(env_name, &get_env)?),
                None => None,
            };
            let base_url = card
                .base_url
                .clone()
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
            Ok(Arc::new(openai_compat::OpenAiCompatProvider::new(
                base_url, api_key,
            )))
        }
        ProviderKind::Gemini => {
            let env_name = discovery::effective_api_key_env(card).unwrap_or("GEMINI_API_KEY");
            let key = read_trimmed_api_key(env_name, &get_env)?;
            Ok(Arc::new(gemini::GeminiProvider::new(
                key,
                card.base_url.clone(),
            )))
        }
        ProviderKind::Mock => Err(ProviderError::UnsupportedProvider(
            "mock provider must be registered explicitly via ProviderRegistry".to_string(),
        )),
    }
}

/// Builds a live HTTP provider from a [`HarnessCard`].
pub fn build_provider(card: &HarnessCard) -> Result<Arc<dyn ModelProvider>, ProviderError> {
    build_provider_with_env(card, |k| std::env::var(k).ok())
}

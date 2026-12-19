//! Unified multi-model provider fabric for Gracelyn.
//!
//! Normalizes Anthropic, OpenAI / OpenAI-compatible local servers (Ollama, MLX, vLLM, SGLang),
//! Google Gemini, and deterministic Mock providers behind a single [`traits::ModelProvider`] trait.

pub mod anthropic;
pub mod discovery;
pub mod gemini;
pub mod mock;
pub mod openai_compat;
pub mod traits;

use gracelyn_core::card::{HarnessCard, ProviderKind};
use std::sync::Arc;
use traits::{ModelProvider, ProviderError};

/// Builds a live HTTP provider from a [`HarnessCard`].
pub fn build_provider(card: &HarnessCard) -> Result<Arc<dyn ModelProvider>, ProviderError> {
    match card.provider {
        ProviderKind::Anthropic => {
            let env_name = card.api_key_env.as_deref().unwrap_or("ANTHROPIC_API_KEY");
            let key = std::env::var(env_name).map_err(|_| ProviderError::MissingApiKey {
                env_var: env_name.to_string(),
            })?;
            Ok(Arc::new(anthropic::AnthropicProvider::new(
                key,
                card.base_url.clone(),
            )))
        }
        ProviderKind::OpenaiCompat => {
            let api_key = match &card.api_key_env {
                Some(env_name) => {
                    Some(std::env::var(env_name).map_err(|_| ProviderError::MissingApiKey {
                        env_var: env_name.to_string(),
                    })?)
                }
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
            let env_name = card.api_key_env.as_deref().unwrap_or("GEMINI_API_KEY");
            let key = std::env::var(env_name).map_err(|_| ProviderError::MissingApiKey {
                env_var: env_name.to_string(),
            })?;
            Ok(Arc::new(gemini::GeminiProvider::new(key)))
        }
        ProviderKind::Mock => Err(ProviderError::UnsupportedProvider(
            "mock provider must be registered explicitly via ProviderRegistry".to_string(),
        )),
    }
}

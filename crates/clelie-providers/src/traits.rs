use async_trait::async_trait;
use clelie_core::ir::{ProjectedToolSpec, ToolInvocation};
use clelie_core::message::{ContentBlock, Message, TokenUsage};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("{0}")]
    DeepSeek(crate::deepseek::Failure),
    #[error("Provider stream interrupted before completion.")]
    StreamInterrupted,
    #[error("The provider rejected the stream.")]
    StreamRejected,
    #[error("The provider was overloaded.")]
    Overloaded,
    #[error("HTTP {status}. The server requested a later retry.")]
    Backoff { status: u16 },
    #[error("Model made no progress for {0} seconds.")]
    Idle(u64),
    #[error("missing API key in environment variable '{env_var}'")]
    MissingApiKey { env_var: String },
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("provider returned status {status}: {body}")]
    ApiError { status: u16, body: String },
    #[error("failed to parse provider response: {0}")]
    Parse(String),
    #[error("unsupported provider configuration: {0}")]
    UnsupportedProvider(String),
    #[error("ChatGPT needs sign-in. Open Models → OpenAI to reconnect through Codex.")]
    ChatGptSignInRequired,
    #[error("ChatGPT via Codex: {0}")]
    Codex(String),
    #[error("Antigravity needs sign-in. Open Models → Antigravity to reconnect.")]
    AgySignInRequired,
    #[error("Antigravity returned an invalid structured result. No action was accepted.")]
    InvalidAgyResult,
    #[error("Antigravity via agy: {0}")]
    Agy(&'static str),
}

impl ProviderError {
    /// Never format an arbitrary HTTP error, request URL, response body,
    /// provider configuration or parser input for another participant.
    pub fn public_reason(&self) -> String {
        match self {
            Self::DeepSeek(_) | Self::StreamInterrupted | Self::StreamRejected |
            Self::Overloaded | Self::Backoff { .. } | Self::AgySignInRequired |
            Self::ChatGptSignInRequired | Self::InvalidAgyResult => self.to_string(),
            Self::Idle(n) => format!("Request timed out after {n}s without output"),
            Self::Http(e) if e.is_timeout() => "Request timed out".into(),
            Self::Http(e) if e.is_connect() => "Connection failed".into(),
            Self::Http(_) => "Connection interrupted".into(),
            Self::ApiError { status, .. } => format!("HTTP {status}"),
            Self::Parse(_) => "Invalid provider response".into(),
            Self::MissingApiKey { .. } => "Missing provider credential".into(),
            Self::UnsupportedProvider(_) => "Provider configuration unavailable".into(),
            Self::Agy(_) => "Antigravity request failed".into(),
            Self::Codex(_) => "ChatGPT request failed".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountModel {
    pub model: String,
    pub display_name: String,
    #[serde(default)]
    pub(crate) hidden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub model: String,
    /// Stable immutable prefix (optimized for KV/prompt caching).
    pub system_prefix: String,
    /// Dynamic suffix (environment snapshots, active morph hints, open goals).
    pub dynamic_suffix: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ProjectedToolSpec>,
    pub max_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionResponse {
    pub content: Vec<ContentBlock>,
    pub usage: TokenUsage,
    #[serde(default)]
    pub truncated_by_max_tokens: bool,
}

impl CompletionResponse {
    pub fn tool_invocations(&self) -> Vec<ToolInvocation> {
        self.content
            .iter()
            .filter_map(|b| match b {
                ContentBlock::ToolUse {
                    id, name, input, ..
                } => Some(ToolInvocation {
                    call_id: id.clone(),
                    tool_name: name.clone(),
                    arguments: input.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    pub fn text(&self) -> String {
        clelie_core::message::public_text(&self.content)
    }
}

#[derive(Debug, Clone)]
pub enum StreamDelta {
    Thinking(String),
    Text(String),
}

pub type DeltaCallback<'a> = &'a (dyn Fn(StreamDelta) + Send + Sync);

#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError>;

    /// Streams token deltas live as the model generates, while returning the full normalized
    /// [`CompletionResponse`] at the end of the turn.
    async fn complete_stream(
        &self,
        request: &CompletionRequest,
        on_delta: DeltaCallback<'_>,
    ) -> Result<CompletionResponse, ProviderError> {
        let resp = self.complete(request).await?;
        for block in &resp.content {
            match block {
                ContentBlock::Thinking { thinking, .. } => {
                    on_delta(StreamDelta::Thinking(thinking.clone()))
                }
                ContentBlock::Text { text } => on_delta(StreamDelta::Text(text.clone())),
                _ => {}
            }
        }
        Ok(resp)
    }
}

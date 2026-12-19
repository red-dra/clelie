use crate::traits::{CompletionRequest, CompletionResponse, ModelProvider, ProviderError};
use async_trait::async_trait;
use gracelyn_core::message::{ContentBlock, Role, TokenUsage};
use serde_json::{json, Value};

pub struct AnthropicProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl AnthropicProvider {
    pub fn new(api_key: String, base_url: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_key,
            base_url: base_url.unwrap_or_else(|| "https://api.anthropic.com".to_string()),
        }
    }
}

#[async_trait]
impl ModelProvider for AnthropicProvider {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        // Partition system prompt into cache-controlled immutable prefix + dynamic suffix.
        let mut system_blocks = vec![json!({
            "type": "text",
            "text": request.system_prefix,
            "cache_control": { "type": "ephemeral" }
        })];
        if !request.dynamic_suffix.is_empty() {
            system_blocks.push(json!({
                "type": "text",
                "text": request.dynamic_suffix
            }));
        }

        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.input_schema
                })
            })
            .collect();

        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|m| {
                let role = match m.role {
                    Role::User | Role::Tool => "user",
                    Role::Assistant => "assistant",
                };
                let blocks: Vec<Value> = m
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::Text { text } => Some(json!({"type": "text", "text": text})),
                        ContentBlock::ToolUse { id, name, input } => Some(json!({
                            "type": "tool_use",
                            "id": id,
                            "name": name,
                            "input": input
                        })),
                        ContentBlock::ToolResult {
                            tool_use_id,
                            content,
                            is_error,
                        } => Some(json!({
                            "type": "tool_result",
                            "tool_use_id": tool_use_id,
                            "content": content,
                            "is_error": is_error
                        })),
                        ContentBlock::Thinking { .. } => None,
                    })
                    .collect();
                json!({ "role": role, "content": blocks })
            })
            .collect();

        let body = json!({
            "model": request.model,
            "max_tokens": request.max_tokens,
            "system": system_blocks,
            "tools": tools,
            "messages": messages,
        });

        let url = format!("{}/v1/messages", self.base_url.trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await?;

        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(ProviderError::ApiError {
                status: status.as_u16(),
                body: text,
            });
        }

        let parsed: Value =
            serde_json::from_str(&text).map_err(|e| ProviderError::Parse(e.to_string()))?;
        let mut content = Vec::new();
        if let Some(arr) = parsed.get("content").and_then(|v| v.as_array()) {
            for item in arr {
                match item.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                            content.push(ContentBlock::Text {
                                text: t.to_string(),
                            });
                        }
                    }
                    Some("thinking") => {
                        if let Some(t) = item.get("thinking").and_then(|v| v.as_str()) {
                            content.push(ContentBlock::Thinking {
                                thinking: t.to_string(),
                            });
                        }
                    }
                    Some("tool_use") => {
                        let id = item
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("call_0")
                            .to_string();
                        let name = item
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let input = item.get("input").cloned().unwrap_or_else(|| json!({}));
                        content.push(ContentBlock::ToolUse { id, name, input });
                    }
                    _ => {}
                }
            }
        }

        let usage = TokenUsage {
            input_tokens: parsed
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
            output_tokens: parsed
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
            cached_input_tokens: parsed
                .pointer("/usage/cache_read_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
        };

        Ok(CompletionResponse { content, usage })
    }
}

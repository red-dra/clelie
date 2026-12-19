use crate::traits::{CompletionRequest, CompletionResponse, ModelProvider, ProviderError};
use async_trait::async_trait;
use gracelyn_core::message::{ContentBlock, Role, TokenUsage};
use serde_json::{json, Value};

/// Adapter for OpenAI and any OpenAI-compatible local/cloud inference engine
/// (Ollama, MLX, vLLM, SGLang, OpenRouter, Together, etc.).
pub struct OpenAiCompatProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
}

impl OpenAiCompatProvider {
    pub fn new(base_url: String, api_key: Option<String>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            base_url,
            api_key,
        }
    }
}

#[async_trait]
impl ModelProvider for OpenAiCompatProvider {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let mut messages = Vec::new();
        let combined_system = if request.dynamic_suffix.is_empty() {
            request.system_prefix.clone()
        } else {
            format!("{}\n\n{}", request.system_prefix, request.dynamic_suffix)
        };
        messages.push(json!({ "role": "system", "content": combined_system }));

        for m in &request.messages {
            match m.role {
                Role::User => {
                    messages.push(json!({ "role": "user", "content": m.text_summary() }));
                }
                Role::Assistant => {
                    let mut tool_calls = Vec::new();
                    let mut text_parts = Vec::new();
                    for b in &m.content {
                        match b {
                            ContentBlock::Text { text } => text_parts.push(text.as_str()),
                            ContentBlock::ToolUse { id, name, input } => {
                                tool_calls.push(json!({
                                    "id": id,
                                    "type": "function",
                                    "function": {
                                        "name": name,
                                        "arguments": input.to_string()
                                    }
                                }));
                            }
                            _ => {}
                        }
                    }
                    let mut msg = json!({
                        "role": "assistant",
                        "content": text_parts.join("\n")
                    });
                    if !tool_calls.is_empty() {
                        msg["tool_calls"] = Value::Array(tool_calls);
                    }
                    messages.push(msg);
                }
                Role::Tool => {
                    for b in &m.content {
                        if let ContentBlock::ToolResult {
                            tool_use_id,
                            content,
                            ..
                        } = b
                        {
                            messages.push(json!({
                                "role": "tool",
                                "tool_call_id": tool_use_id,
                                "content": content
                            }));
                        }
                    }
                }
            }
        }

        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.input_schema
                    }
                })
            })
            .collect();

        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "max_tokens": request.max_tokens
        });
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools);
        }

        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut req = self.client.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }

        let resp = req.send().await?;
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
        let msg = parsed
            .pointer("/choices/0/message")
            .ok_or_else(|| ProviderError::Parse("missing choices[0].message".to_string()))?;

        let mut content = Vec::new();
        if let Some(thinking) = msg
            .get("reasoning_content")
            .or_else(|| msg.get("reasoning"))
            .and_then(|v| v.as_str())
        {
            if !thinking.is_empty() {
                content.push(ContentBlock::Thinking {
                    thinking: thinking.to_string(),
                });
            }
        }
        if let Some(t) = msg.get("content").and_then(|v| v.as_str()) {
            if !t.is_empty() {
                content.push(ContentBlock::Text {
                    text: t.to_string(),
                });
            }
        }
        if let Some(calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
            for call in calls {
                let id = call
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("call_0")
                    .to_string();
                let name = call
                    .pointer("/function/name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let raw_args = call
                    .pointer("/function/arguments")
                    .and_then(|v| v.as_str())
                    .unwrap_or("{}");
                let input = serde_json::from_str(raw_args).unwrap_or_else(|_| json!({}));
                content.push(ContentBlock::ToolUse { id, name, input });
            }
        }

        let usage = TokenUsage {
            input_tokens: parsed
                .pointer("/usage/prompt_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
            output_tokens: parsed
                .pointer("/usage/completion_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
            cached_input_tokens: parsed
                .pointer("/usage/prompt_tokens_details/cached_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
        };

        Ok(CompletionResponse { content, usage })
    }
}

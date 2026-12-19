use crate::traits::{
    CompletionRequest, CompletionResponse, DeltaCallback, ModelProvider, ProviderError, StreamDelta,
};
use async_trait::async_trait;
use clelie_core::message::{ContentBlock, Role, TokenUsage};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub struct AnthropicProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl AnthropicProvider {
    pub fn new(api_key: String, base_url: Option<String>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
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
                            ..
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

    async fn complete_stream(
        &self,
        request: &CompletionRequest,
        on_delta: DeltaCallback<'_>,
    ) -> Result<CompletionResponse, ProviderError> {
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
                            ..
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
            "stream": true
        });

        let url = format!("{}/v1/messages", self.base_url.trim_end_matches('/'));
        let mut resp = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await?;

        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(ProviderError::ApiError {
                status: status.as_u16(),
                body: text,
            });
        }

        let mut sse_bytes: Vec<u8> = Vec::new();
        let mut thinking_acc = String::new();
        let mut text_acc = String::new();
        let mut tool_acc: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        let mut usage = TokenUsage::default();

        while let Some(chunk) = resp.chunk().await? {
            sse_bytes.extend_from_slice(&chunk);
            while let Some(nl_pos) = sse_bytes.iter().position(|&b| b == b'\n') {
                let line_bytes: Vec<u8> = sse_bytes.drain(..=nl_pos).collect();
                let raw_line = String::from_utf8_lossy(&line_bytes).trim().to_string();

                let Some(payload) = raw_line.strip_prefix("data:") else {
                    continue;
                };
                let Ok(val) = serde_json::from_str::<Value>(payload.trim()) else {
                    continue;
                };

                match val.get("type").and_then(|v| v.as_str()) {
                    Some("message_start") => {
                        usage.input_tokens = val
                            .pointer("/message/usage/input_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0) as usize;
                    }
                    Some("content_block_start") => {
                        let idx =
                            val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        if val.pointer("/content_block/type").and_then(|v| v.as_str())
                            == Some("tool_use")
                        {
                            let id = val
                                .pointer("/content_block/id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("call_0")
                                .to_string();
                            let name = val
                                .pointer("/content_block/name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            tool_acc.insert(idx, (id, name, String::new()));
                        }
                    }
                    Some("content_block_delta") => {
                        let idx =
                            val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        match val.pointer("/delta/type").and_then(|v| v.as_str()) {
                            Some("text_delta") => {
                                if let Some(t) = val.pointer("/delta/text").and_then(|v| v.as_str())
                                {
                                    text_acc.push_str(t);
                                    on_delta(StreamDelta::Text(t.to_string()));
                                }
                            }
                            Some("thinking_delta") => {
                                if let Some(th) =
                                    val.pointer("/delta/thinking").and_then(|v| v.as_str())
                                {
                                    thinking_acc.push_str(th);
                                    on_delta(StreamDelta::Thinking(th.to_string()));
                                }
                            }
                            Some("input_json_delta") => {
                                if let Some(pj) = val
                                    .pointer("/delta/partial_json")
                                    .and_then(|v| v.as_str())
                                {
                                    if let Some(entry) = tool_acc.get_mut(&idx) {
                                        entry.2.push_str(pj);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    Some("message_delta") => {
                        usage.output_tokens = val
                            .pointer("/usage/output_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(usage.output_tokens as u64)
                            as usize;
                    }
                    _ => {}
                }
            }
        }

        let mut content = Vec::new();
        if !thinking_acc.is_empty() {
            content.push(ContentBlock::Thinking {
                thinking: thinking_acc,
            });
        }
        if !text_acc.is_empty() {
            content.push(ContentBlock::Text { text: text_acc });
        }
        for (_idx, (id, name, raw_args)) in tool_acc {
            if !name.is_empty() {
                let input = serde_json::from_str(&raw_args).unwrap_or_else(|_| json!({}));
                content.push(ContentBlock::ToolUse { id, name, input });
            }
        }

        Ok(CompletionResponse { content, usage })
    }
}

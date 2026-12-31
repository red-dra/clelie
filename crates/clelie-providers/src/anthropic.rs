use crate::traits::{
    CompletionRequest, CompletionResponse, DeltaCallback, ModelProvider, ProviderError, StreamDelta,
};
use crate::wire::{
    assemble_streamed_blocks, build_http_client, drain_sse_lines, normalize_tool_input_value,
};
use async_trait::async_trait;
use clelie_core::message::{ContentBlock, Message, Role, TokenUsage};
use serde_json::{json, Value};
use std::collections::BTreeMap;

// Anthropic reports uncached tokens, cache writes and cache reads separately.
// Normalize both response formats to the inclusive input count used by Clelie.
fn token_usage(usage: &Value) -> TokenUsage {
    let count = |key: &str| usage[key].as_u64().unwrap_or(0) as usize;
    let cached_input_tokens = count("cache_read_input_tokens");
    TokenUsage {
        input_tokens: count("input_tokens") + count("cache_creation_input_tokens") + cached_input_tokens,
        output_tokens: count("output_tokens"),
        cached_input_tokens,
    }
}

pub struct AnthropicProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl AnthropicProvider {
    pub fn new(api_key: String, base_url: Option<String>) -> Self {
        Self {
            client: build_http_client(),
            api_key,
            base_url: base_url.unwrap_or_else(|| "https://api.anthropic.com".to_string()),
        }
    }

    /// Converts normalized messages into Anthropic wire format, coalescing adjacent
    /// same-role turns (e.g. `Role::Tool` followed by a `Role::User` morph/goal note)
    /// and dropping empty block lists so strict `"user"` <-> `"assistant"` alternation holds.
    pub fn encode_messages(raw_messages: &[Message]) -> Vec<Value> {
        let mut out: Vec<(String, Vec<Value>)> = Vec::new();

        for m in raw_messages {
            let role = match m.role {
                Role::User | Role::Tool => "user",
                Role::Assistant => "assistant",
            };
            let blocks: Vec<Value> = m
                .content
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::Text { text } if !text.is_empty() => {
                        Some(json!({"type": "text", "text": text}))
                    }
                    ContentBlock::ToolUse {
                        id, name, input, ..
                    } => Some(json!({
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
                    _ => None,
                })
                .collect();

            if blocks.is_empty() {
                continue;
            }

            if let Some((last_role, last_blocks)) = out.last_mut() {
                if last_role == role {
                    last_blocks.extend(blocks);
                    continue;
                }
            }
            out.push((role.to_string(), blocks));
        }

        out.into_iter()
            .map(|(role, blocks)| json!({ "role": role, "content": blocks }))
            .collect()
    }

    pub fn build_body(request: &CompletionRequest, stream: bool) -> Value {
        let mut system_blocks = Vec::new();
        if !request.system_prefix.is_empty() {
            system_blocks.push(json!({
                "type": "text",
                "text": request.system_prefix,
                "cache_control": { "type": "ephemeral" }
            }));
        }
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

        let messages = Self::encode_messages(&request.messages);

        let mut body = json!({
            "model": request.model,
            "max_tokens": request.max_tokens,
            "messages": messages,
            "stream": stream
        });
        if !system_blocks.is_empty() {
            body["system"] = Value::Array(system_blocks);
        }
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools);
        }
        body
    }
}

#[async_trait]
impl ModelProvider for AnthropicProvider {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let body = Self::build_body(request, false);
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
                                thought_signature: None,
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
                        let input = normalize_tool_input_value(item.get("input"));
                        content.push(ContentBlock::ToolUse {
                            id,
                            name,
                            input,
                            thought_signature: None,
                        });
                    }
                    _ => {}
                }
            }
        }

        let usage = token_usage(&parsed["usage"]);

        let truncated_by_max_tokens =
            parsed.get("stop_reason").and_then(|v| v.as_str()) == Some("max_tokens");

        Ok(CompletionResponse {
            content,
            usage,
            truncated_by_max_tokens,
        })
    }

    async fn complete_stream(
        &self,
        request: &CompletionRequest,
        on_delta: DeltaCallback<'_>,
    ) -> Result<CompletionResponse, ProviderError> {
        let body = Self::build_body(request, true);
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

        let mut thinking_acc = String::new();
        let mut text_acc = String::new();
        let mut tool_acc: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        let mut usage = TokenUsage::default();
        let mut saw_message_stop = false;
        let mut truncated_by_max_tokens = false;

        drain_sse_lines(&mut resp, |raw_line| {
            let Some(payload) = raw_line.strip_prefix("data:") else {
                return Ok(false);
            };
            let Ok(val) = serde_json::from_str::<Value>(payload.trim()) else {
                return Ok(false);
            };

            match val.get("type").and_then(|v| v.as_str()) {
                Some("error") => {
                    return Err(ProviderError::ApiError {
                        status: 500,
                        body: val.to_string(),
                    });
                }
                Some("message_start") => {
                    usage = token_usage(&val["message"]["usage"]);
                }
                Some("content_block_start") => {
                    let idx = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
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
                    let idx = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    match val.pointer("/delta/type").and_then(|v| v.as_str()) {
                        Some("text_delta") => {
                            if let Some(t) = val.pointer("/delta/text").and_then(|v| v.as_str()) {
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
                            if let Some(pj) =
                                val.pointer("/delta/partial_json").and_then(|v| v.as_str())
                            {
                                if let Some(entry) = tool_acc.get_mut(&idx) {
                                    if !pj.is_empty() { crate::idle::progress(); }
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
                    if val.pointer("/delta/stop_reason").and_then(|v| v.as_str())
                        == Some("max_tokens")
                    {
                        truncated_by_max_tokens = true;
                    }
                }
                Some("message_stop") => {
                    saw_message_stop = true;
                }
                _ => {}
            }
            Ok(false)
        })
        .await?;

        if !saw_message_stop {
            return Err(ProviderError::Parse(
                "Anthropic SSE stream ended prematurely before message_stop".to_string(),
            ));
        }

        let content = assemble_streamed_blocks(thinking_acc, text_acc, tool_acc.into_values());

        Ok(CompletionResponse {
            content,
            usage,
            truncated_by_max_tokens,
        })
    }
}

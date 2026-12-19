use crate::traits::{
    CompletionRequest, CompletionResponse, DeltaCallback, ModelProvider, ProviderError, StreamDelta,
};
use async_trait::async_trait;
use gracelyn_core::message::{ContentBlock, Role, TokenUsage};
use serde_json::{json, Value};
use std::collections::BTreeMap;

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

    fn build_request_body(&self, request: &CompletionRequest, stream: bool) -> Value {
        let mut messages = Vec::new();
        let combined_system = if request.dynamic_suffix.is_empty() {
            request.system_prefix.clone()
        } else {
            format!("{}\n\n{}", request.dynamic_suffix, request.system_prefix)
        };
        // Keep system_prefix FIRST for KV-cache prefix locality:
        let ordered_system = if request.dynamic_suffix.is_empty() {
            combined_system
        } else {
            format!("{}\n\n{}", request.system_prefix, request.dynamic_suffix)
        };
        messages.push(json!({ "role": "system", "content": ordered_system }));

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
            "max_tokens": request.max_tokens,
            "stream": stream
        });
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools);
        }
        body
    }
}

#[async_trait]
impl ModelProvider for OpenAiCompatProvider {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let body = self.build_request_body(request, false);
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

    async fn complete_stream(
        &self,
        request: &CompletionRequest,
        on_delta: DeltaCallback<'_>,
    ) -> Result<CompletionResponse, ProviderError> {
        let body = self.build_request_body(request, true);
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut req = self.client.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }

        let mut resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(ProviderError::ApiError {
                status: status.as_u16(),
                body: text,
            });
        }

        let mut sse_buf = String::new();
        let mut thinking_acc = String::new();
        let mut text_acc = String::new();
        // index -> (id, name, args_json)
        let mut tool_acc: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        let mut usage = TokenUsage::default();

        while let Some(chunk) = resp.chunk().await? {
            sse_buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(nl_pos) = sse_buf.find('\n') {
                let raw_line = sse_buf[..nl_pos].trim().to_string();
                sse_buf.drain(..=nl_pos);

                if raw_line.is_empty() {
                    continue;
                }
                let Some(payload) = raw_line.strip_prefix("data:") else {
                    continue;
                };
                let payload = payload.trim();
                if payload == "[DONE]" {
                    break;
                }

                let Ok(val) = serde_json::from_str::<Value>(payload) else {
                    continue;
                };

                if let Some(u) = val.get("usage") {
                    usage.input_tokens = u
                        .get("prompt_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(usage.input_tokens as u64)
                        as usize;
                    usage.output_tokens = u
                        .get("completion_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(usage.output_tokens as u64)
                        as usize;
                }

                if let Some(delta) = val.pointer("/choices/0/delta") {
                    if let Some(th) = delta
                        .get("reasoning_content")
                        .or_else(|| delta.get("reasoning"))
                        .and_then(|v| v.as_str())
                    {
                        if !th.is_empty() {
                            thinking_acc.push_str(th);
                            on_delta(StreamDelta::Thinking(th.to_string()));
                        }
                    }

                    if let Some(txt) = delta.get("content").and_then(|v| v.as_str()) {
                        if !txt.is_empty() {
                            text_acc.push_str(txt);
                            on_delta(StreamDelta::Text(txt.to_string()));
                        }
                    }

                    if let Some(calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                        for call in calls {
                            let idx = call.get("index").and_then(|v| v.as_u64()).unwrap_or(0)
                                as usize;
                            let entry = tool_acc.entry(idx).or_insert_with(|| {
                                (
                                    format!("call_{idx}"),
                                    String::new(),
                                    String::new(),
                                )
                            });
                            if let Some(id) = call.get("id").and_then(|v| v.as_str()) {
                                if !id.is_empty() {
                                    entry.0 = id.to_string();
                                }
                            }
                            if let Some(name) =
                                call.pointer("/function/name").and_then(|v| v.as_str())
                            {
                                entry.1.push_str(name);
                            }
                            if let Some(args) =
                                call.pointer("/function/arguments").and_then(|v| v.as_str())
                            {
                                entry.2.push_str(args);
                            }
                        }
                    }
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

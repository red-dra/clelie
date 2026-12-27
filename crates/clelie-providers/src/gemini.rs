use crate::traits::{CompletionRequest, CompletionResponse, ModelProvider, ProviderError};
use crate::wire::{build_http_client, normalize_tool_input_value};
use async_trait::async_trait;
use clelie_core::message::{ContentBlock, Message, Role, TokenUsage};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

static GEMINI_CALL_SEQ: AtomicU64 = AtomicU64::new(1);

pub struct GeminiProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl GeminiProvider {
    pub fn new(api_key: String, base_url: Option<String>) -> Self {
        Self {
            client: build_http_client(),
            api_key,
            base_url: base_url
                .unwrap_or_else(|| "https://generativelanguage.googleapis.com".to_string()),
        }
    }

    /// Encodes normalized messages into Gemini `contents`, coalescing adjacent
    /// same-role (`"user"` vs `"model"`) entries and replaying `thoughtSignature`
    /// verbatim on model `thought` and `functionCall` parts.
    pub fn encode_contents(raw_messages: &[Message]) -> Vec<Value> {
        let mut out: Vec<(String, Vec<Value>)> = Vec::new();

        for m in raw_messages {
            let role = match m.role {
                Role::User | Role::Tool => "user",
                Role::Assistant => "model",
            };
            let parts: Vec<Value> = m
                .content
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::Text { text } if !text.is_empty() => Some(json!({ "text": text })),
                    ContentBlock::Thinking {
                        thinking,
                        thought_signature: Some(sig),
                    } if m.role == Role::Assistant => Some(json!({
                        "thought": true,
                        "text": thinking,
                        "thoughtSignature": sig
                    })),
                    ContentBlock::ToolUse {
                        name,
                        input,
                        thought_signature,
                        ..
                    } => {
                        let mut part = json!({
                            "functionCall": { "name": name, "args": input }
                        });
                        if let Some(sig) = thought_signature {
                            part["thoughtSignature"] = json!(sig);
                        }
                        Some(part)
                    }
                    ContentBlock::ToolResult {
                        tool_name, content, ..
                    } => Some(json!({
                        "functionResponse": {
                            "name": tool_name,
                            "response": { "output": content }
                        }
                    })),
                    _ => None,
                })
                .collect();

            if parts.is_empty() {
                continue;
            }

            if let Some((last_role, last_parts)) = out.last_mut() {
                if last_role == role {
                    last_parts.extend(parts);
                    continue;
                }
            }
            out.push((role.to_string(), parts));
        }

        out.into_iter()
            .map(|(role, parts)| json!({ "role": role, "parts": parts }))
            .collect()
    }

    /// Parses a Gemini `generateContent` JSON payload, preserving `thoughtSignature`
    /// and generating globally unique `ToolUse` IDs across turns.
    pub fn parse_response_json(parsed: &Value) -> CompletionResponse {
        let mut content = Vec::new();
        if let Some(parts) = parsed
            .pointer("/candidates/0/content/parts")
            .and_then(|v| v.as_array())
        {
            for (idx, part) in parts.iter().enumerate() {
                let is_thought = part
                    .get("thought")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let thought_sig = part
                    .get("thoughtSignature")
                    .or_else(|| part.get("thought_signature"))
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);

                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    if is_thought {
                        content.push(ContentBlock::Thinking {
                            thinking: t.to_string(),
                            thought_signature: thought_sig.clone(),
                        });
                    } else if !t.is_empty() {
                        content.push(ContentBlock::Text {
                            text: t.to_string(),
                        });
                    }
                } else if is_thought && thought_sig.is_some() {
                    content.push(ContentBlock::Thinking {
                        thinking: String::new(),
                        thought_signature: thought_sig.clone(),
                    });
                }

                if let Some(fc) = part.get("functionCall") {
                    let name = fc
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let args = normalize_tool_input_value(fc.get("args"));
                    let seq = GEMINI_CALL_SEQ.fetch_add(1, Ordering::Relaxed);
                    content.push(ContentBlock::ToolUse {
                        id: format!("gem_{seq}_{idx}"),
                        name,
                        input: args,
                        thought_signature: thought_sig,
                    });
                }
            }
        }

        let count = |key: &str| parsed["usageMetadata"][key].as_u64().unwrap_or(0) as usize;
        let usage = TokenUsage {
            input_tokens: count("promptTokenCount"),
            output_tokens: count("candidatesTokenCount") + count("thoughtsTokenCount"),
            cached_input_tokens: count("cachedContentTokenCount"),
        };

        let truncated_by_max_tokens = parsed
            .pointer("/candidates/0/finishReason")
            .and_then(|v| v.as_str())
            == Some("MAX_TOKENS");

        CompletionResponse {
            content,
            usage,
            truncated_by_max_tokens,
        }
    }

    pub fn build_body(request: &CompletionRequest) -> Value {
        let sys_parts: Vec<&str> = [
            request.system_prefix.as_str(),
            request.dynamic_suffix.as_str(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
        let system_text = sys_parts.join("\n\n");

        let contents = Self::encode_contents(&request.messages);

        let func_decls: Vec<Value> = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema
                })
            })
            .collect();

        let mut body = json!({
            "contents": contents,
            "generationConfig": { "maxOutputTokens": request.max_tokens }
        });
        if !system_text.is_empty() {
            body["systemInstruction"] = json!({ "parts": [{ "text": system_text }] });
        }
        if !func_decls.is_empty() {
            body["tools"] = json!([{ "functionDeclarations": func_decls }]);
        }
        body
    }
}

#[async_trait]
impl ModelProvider for GeminiProvider {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let body = Self::build_body(request);

        let url = format!(
            "{}/v1beta/models/{}:generateContent",
            self.base_url.trim_end_matches('/'),
            request.model
        );

        let resp = self
            .client
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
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
        Ok(Self::parse_response_json(&parsed))
    }
}

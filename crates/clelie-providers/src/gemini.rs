use crate::traits::{CompletionRequest, CompletionResponse, ModelProvider, ProviderError};
use async_trait::async_trait;
use clelie_core::message::{ContentBlock, Role, TokenUsage};
use serde_json::{json, Value};

pub struct GeminiProvider {
    client: reqwest::Client,
    api_key: String,
}

impl GeminiProvider {
    pub fn new(api_key: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client, api_key }
    }
}

#[async_trait]
impl ModelProvider for GeminiProvider {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let system_text = if request.dynamic_suffix.is_empty() {
            request.system_prefix.clone()
        } else {
            format!("{}\n\n{}", request.system_prefix, request.dynamic_suffix)
        };

        let contents: Vec<Value> = request
            .messages
            .iter()
            .map(|m| {
                let role = match m.role {
                    Role::User | Role::Tool => "user",
                    Role::Assistant => "model",
                };
                let parts: Vec<Value> = m
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::Text { text } => Some(json!({ "text": text })),
                        ContentBlock::ToolUse { name, input, .. } => Some(json!({
                            "functionCall": { "name": name, "args": input }
                        })),
                        ContentBlock::ToolResult {
                            tool_name,
                            content,
                            ..
                        } => Some(json!({
                            "functionResponse": {
                                "name": tool_name,
                                "response": { "output": content }
                            }
                        })),
                        ContentBlock::Thinking { .. } => None,
                    })
                    .collect();
                json!({ "role": role, "parts": parts })
            })
            .collect();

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
            "systemInstruction": { "parts": [{ "text": system_text }] },
            "contents": contents,
            "generationConfig": { "maxOutputTokens": request.max_tokens }
        });
        if !func_decls.is_empty() {
            body["tools"] = json!([{ "functionDeclarations": func_decls }]);
        }

        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
            request.model, self.api_key
        );

        let resp = self.client.post(&url).json(&body).send().await?;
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
        if let Some(parts) = parsed
            .pointer("/candidates/0/content/parts")
            .and_then(|v| v.as_array())
        {
            for (idx, part) in parts.iter().enumerate() {
                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    content.push(ContentBlock::Text {
                        text: t.to_string(),
                    });
                }
                if let Some(fc) = part.get("functionCall") {
                    let name = fc
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                    content.push(ContentBlock::ToolUse {
                        id: format!("gemini_call_{idx}_{name}"),
                        name,
                        input: args,
                    });
                }
            }
        }

        let usage = TokenUsage {
            input_tokens: parsed
                .pointer("/usageMetadata/promptTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
            output_tokens: parsed
                .pointer("/usageMetadata/candidatesTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
            cached_input_tokens: parsed
                .pointer("/usageMetadata/cachedContentTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
        };

        Ok(CompletionResponse { content, usage })
    }
}

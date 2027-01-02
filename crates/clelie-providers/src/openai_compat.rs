use crate::traits::{
    CompletionRequest, CompletionResponse, DeltaCallback, ModelProvider, ProviderError, StreamDelta,
};
use crate::wire::{
    assemble_streamed_blocks, build_http_client, drain_sse_lines, parse_tool_args_json,
};
use async_trait::async_trait;
use clelie_core::message::{ContentBlock, Role, TokenUsage};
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
        Self {
            client: build_http_client(),
            base_url,
            api_key,
        }
    }

    /// Official OpenAI endpoints (`api.openai.com`) and OpenAI reasoning/`gpt-5` models reject
    /// deprecated `max_tokens` with HTTP 400 and require `max_completion_tokens`.
    /// Local OpenAI-compatible servers (Ollama, vLLM, SGLang) expect `max_tokens`.
    pub fn uses_max_completion_tokens(base_url: &str, model: &str) -> bool {
        if base_url.to_ascii_lowercase().contains("api.openai.com") {
            return true;
        }
        let m = model.trim().to_ascii_lowercase();
        let bare = m.strip_prefix("openai/").unwrap_or(&m);
        bare.starts_with("gpt-5")
            || bare.starts_with("o1")
            || bare.starts_with("o3")
            || bare.starts_with("o4")
    }

    pub fn build_request_body(&self, request: &CompletionRequest, stream: bool) -> Value {
        Self::render(&self.base_url, request, stream)
    }

    pub(crate) fn render(base_url: &str, request: &CompletionRequest, stream: bool) -> Value {
        let mut messages = Vec::new();
        let ordered_system = if request.dynamic_suffix.is_empty() {
            request.system_prefix.clone()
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
                            ContentBlock::ToolUse {
                                id, name, input, ..
                            } => {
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
                    let content_val = if text_parts.is_empty() && !tool_calls.is_empty() {
                        Value::Null
                    } else {
                        Value::String(text_parts.join("\n"))
                    };
                    let mut msg = json!({
                        "role": "assistant",
                        "content": content_val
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
            "stream": stream
        });
        // Thinking-mode tool calls require replaying the provider's reasoning.
        // Clelie only replays text and tool calls in conversation history.
        if crate::discovery::is_deepseek_api(base_url) {
            body["thinking"] = json!({ "type": "disabled" });
        }
        if Self::uses_max_completion_tokens(base_url, &request.model) {
            body["max_completion_tokens"] = json!(request.max_tokens);
        } else {
            body["max_tokens"] = json!(request.max_tokens);
        }
        if stream {
            body["stream_options"] = json!({ "include_usage": true });
        }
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
        if let Some(err_val) = parsed.get("error") {
            if !err_val.is_null() {
                return Err(ProviderError::ApiError {
                    status: 500,
                    body: err_val.to_string(),
                });
            }
        }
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
                    thought_signature: None,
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
            for (idx, call) in calls.iter().enumerate() {
                let id = call
                    .get("id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("call_{idx}"));
                let name = call
                    .pointer("/function/name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let raw_args = call
                    .pointer("/function/arguments")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let input = parse_tool_args_json(raw_args);
                content.push(ContentBlock::ToolUse {
                    id,
                    name,
                    input,
                    thought_signature: None,
                });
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

        let truncated_by_max_tokens = parsed
            .pointer("/choices/0/finish_reason")
            .and_then(|v| v.as_str())
            == Some("length");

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
        let body = self.build_request_body(request, true);
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut req = self.client.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }

        let deepseek = crate::discovery::is_deepseek_api(&self.base_url);
        Self::read_stream(req.send().await?, deepseek, on_delta).await
    }
}

impl OpenAiCompatProvider {
    async fn read_stream(
        mut resp: reqwest::Response,
        deepseek: bool,
        on_delta: DeltaCallback<'_>,
    ) -> Result<CompletionResponse, ProviderError> {
        let status = resp.status();
        if !status.is_success() {
            if deepseek {
                // Never consume an error body or retry against a server cooldown.
                if resp.headers().contains_key(reqwest::header::RETRY_AFTER) {
                    return Err(ProviderError::Backoff { status: status.as_u16() });
                }
                return Err(ProviderError::ApiError { status: status.as_u16(), body: String::new() });
            }
            let text = resp.text().await.unwrap_or_default();
            return Err(ProviderError::ApiError {
                status: status.as_u16(),
                body: text,
            });
        }

        struct StreamToolSlot {
            wire_id: Option<String>,
            output_id: String,
            name: String,
            raw_args: String,
        }

        let mut thinking_acc = String::new();
        let mut text_acc = String::new();
        let mut tool_slots: Vec<StreamToolSlot> = Vec::new();
        let mut index_to_slot: BTreeMap<usize, usize> = BTreeMap::new();
        let mut usage = TokenUsage::default();
        let mut stream_done = false;
        let mut saw_finish_reason = false;
        let mut completed_tools = false;
        let mut truncated_by_max_tokens = false;

        drain_sse_lines(&mut resp, |raw_line| {
            if raw_line.is_empty() {
                return Ok(false);
            }
            let Some(payload) = raw_line.strip_prefix("data:") else {
                return Ok(false);
            };
            let payload = payload.trim();
            if payload == "[DONE]" {
                stream_done = true;
                return Ok(true);
            }

            let Ok(val) = serde_json::from_str::<Value>(payload) else {
                if deepseek {
                    return Err(ProviderError::Parse("Invalid DeepSeek stream frame".into()));
                }
                return Ok(false);
            };

            if let Some(err_val) = val.get("error") {
                if !err_val.is_null() {
                    if deepseek {
                        // An error event within HTTP 200 is not HTTP 500.
                        return Err(ProviderError::StreamRejected);
                    }
                    return Err(ProviderError::ApiError {
                        status: 500,
                        body: err_val.to_string(),
                    });
                }
            }

            // A usage trailer may follow the terminal choice. More output
            // cannot extend a batch the server already marked as complete.
            if deepseek && saw_finish_reason && val.pointer("/choices/0").is_some() {
                return Err(ProviderError::StreamRejected);
            }
            if let Some(fr) = val
                .pointer("/choices/0/finish_reason")
                .and_then(|v| v.as_str())
            {
                if !fr.is_empty() {
                    if deepseek {
                        match fr {
                            "insufficient_system_resource" => return Err(ProviderError::Overloaded),
                            "tool_calls" => completed_tools = true,
                            "stop" | "length" => (),
                            _ => return Err(ProviderError::StreamRejected),
                        }
                    }
                    saw_finish_reason = true;
                    if fr == "length" {
                        truncated_by_max_tokens = true;
                    }
                }
            }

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
                usage.cached_input_tokens = u
                    .pointer("/prompt_tokens_details/cached_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(usage.cached_input_tokens as u64)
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
                    for (arr_pos, call) in calls.iter().enumerate() {
                        let raw_idx = call
                            .get("index")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as usize)
                            .unwrap_or(arr_pos);
                        let incoming_id = call
                            .get("id")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty());
                        let incoming_name = call
                            .pointer("/function/name")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty());

                        let slot = match index_to_slot.get(&raw_idx).copied() {
                            None => {
                                let new_slot = tool_slots.len();
                                tool_slots.push(StreamToolSlot {
                                    wire_id: None,
                                    output_id: format!("call_{new_slot}"),
                                    name: String::new(),
                                    raw_args: String::new(),
                                });
                                index_to_slot.insert(raw_idx, new_slot);
                                new_slot
                            }
                            Some(existing) => {
                                // Ollama, llama.cpp, and some gateways emit each distinct tool call in its own
                                // SSE chunk reusing `"index": 0` (always carrying the new tool's `function.name`).
                                // Continuation chunks (`incoming_name.is_none()`) NEVER open a new slot, even if
                                // the server echoes a colliding `id` or delivers `id` after chunk 1.
                                let existing_complete_obj = !tool_slots[existing].name.is_empty()
                                    && !tool_slots[existing].raw_args.trim().is_empty()
                                    && serde_json::from_str::<Value>(&tool_slots[existing].raw_args)
                                        .is_ok_and(|v| v.is_object());
                                let starts_distinct_call = incoming_name.is_some()
                                    && !tool_slots[existing].name.is_empty()
                                    && (existing_complete_obj
                                        || match (&tool_slots[existing].wire_id, incoming_id) {
                                            (Some(old_wire), Some(new_wire)) => old_wire != new_wire,
                                            _ => false,
                                        });
                                if starts_distinct_call {
                                    let new_slot = tool_slots.len();
                                    tool_slots.push(StreamToolSlot {
                                        wire_id: None,
                                        output_id: format!("call_{new_slot}"),
                                        name: String::new(),
                                        raw_args: String::new(),
                                    });
                                    index_to_slot.insert(raw_idx, new_slot);
                                    new_slot
                                } else {
                                    existing
                                }
                            }
                        };

                        if let Some(id) = incoming_id {
                            if tool_slots[slot].wire_id.as_deref() != Some(id) {
                                let collides = tool_slots
                                    .iter()
                                    .enumerate()
                                    .any(|(i, s)| i != slot && s.output_id == id);
                                tool_slots[slot].wire_id = Some(id.to_string());
                                tool_slots[slot].output_id = if collides {
                                    format!("{id}_{slot}")
                                } else {
                                    id.to_string()
                                };
                            }
                        }
                        let entry = &mut tool_slots[slot];
                        if let Some(name) =
                            call.pointer("/function/name").and_then(|v| v.as_str())
                        {
                            entry.name.push_str(name);
                        }
                        if let Some(args) =
                            call.pointer("/function/arguments").and_then(|v| v.as_str())
                        {
                            if !args.is_empty() { crate::idle::progress(); }
                            entry.raw_args.push_str(args);
                        }
                    }
                }
            }
            Ok(false)
        })
        .await?;

        if deepseek && !saw_finish_reason {
            return Err(ProviderError::StreamInterrupted);
        }
        if deepseek {
            if clelie_core::message::contains_raw_tool_call(&text_acc) {
                // Let the router request its single answer-only correction,
                // even when the server mislabeled plain DSML as tool_calls.
                tool_slots.clear();
            } else {
                let has_tools = !tool_slots.is_empty();
                if completed_tools != has_tools || tool_slots.iter().any(|slot| {
                    slot.name.trim().is_empty()
                        || !matches!(serde_json::from_str::<Value>(&slot.raw_args), Ok(Value::Object(_)))
                }) {
                    // Reject the whole batch before any of its calls run.
                    return Err(ProviderError::StreamRejected);
                }
            }
        }
        if !stream_done && !saw_finish_reason {
            return Err(ProviderError::Parse(
                "OpenAI-compatible SSE stream ended prematurely before [DONE] or finish_reason"
                    .to_string(),
            ));
        }

        let content = assemble_streamed_blocks(
            thinking_acc,
            text_acc,
            tool_slots
                .into_iter()
                .map(|s| (s.output_id, s.name, s.raw_args)),
        );

        Ok(CompletionResponse {
            content,
            usage,
            truncated_by_max_tokens,
        })
    }
}

#[cfg(test)]
mod deepseek_tests {
    use super::*;
    use crate::discovery::{
        is_card_ready_with_env, provider_label, synthesize_card, DEEPSEEK_MODELS,
    };
    use clelie_core::message::Message;

    #[test]
    fn deepseek_cards_use_only_their_own_credentials() {
        for model in DEEPSEEK_MODELS {
            let card = synthesize_card(&format!("deepseek/{model}")).unwrap();
            assert_eq!(card.model_name, *model);
            assert_eq!(provider_label(&card), "DeepSeek");
            assert_eq!(card.base_url.as_deref(), Some("https://api.deepseek.com"));
            let key = |name: &str| {
                assert_eq!(name, "DEEPSEEK_API_KEY");
                Some("fixture".to_owned())
            };
            assert!(!is_card_ready_with_env(&card, None, "", |_| Some(
                " ".into()
            )));
            assert!(is_card_ready_with_env(&card, None, "", key));
            assert!(crate::build_provider_with_env(&card, key).is_ok());
            assert!(matches!(
                crate::build_provider_with_env(&card, |_| None),
                Err(ProviderError::MissingApiKey { env_var }) if env_var == "DEEPSEEK_API_KEY"
            ));
        }
    }

    #[test]
    fn deepseek_chat_and_streaming_keep_compatible_servers_unchanged() {
        let req = CompletionRequest {
            model: "deepseek-flash".into(),
            system_prefix: "Test".into(),
            dynamic_suffix: String::new(),
            messages: vec![Message::user("hello")],
            tools: vec![],
            max_tokens: 128,
        };
        for stream in [false, true] {
            let build = |base: &str| {
                OpenAiCompatProvider::new(base.into(), Some("fixture-secret".into()))
                    .build_request_body(&req, stream)
            };
            let body = build("https://api.deepseek.com");
            assert_eq!(body["model"], "deepseek-flash");
            assert_eq!(body["messages"][1]["content"], "hello");
            assert_eq!(body["max_tokens"], 128);
            assert_eq!(body["thinking"]["type"], "disabled");
            assert_eq!(body["stream"], stream);
            assert!(!body.to_string().contains("fixture-secret"));
            for base in [
                "http://localhost:11434/v1",
                "https://api.deepseek.com.example/v1",
            ] {
                assert!(build(base).get("thinking").is_none());
            }
        }
    }
}

#[cfg(test)]
mod deepseek_stream_tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    // A real HTTP response, with no credentials and no non-loopback endpoint.
    async fn response(
        status: &str,
        data: &str,
        deepseek: bool,
    ) -> Result<CompletionResponse, ProviderError> {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/chat/completions", server.local_addr().unwrap());
        let bytes = format!("HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}", data.len());
        let write = tokio::spawn(async move {
            let (mut stream, _) = server.accept().await.unwrap();
            let mut buf = [0; 1024];
            let mut used = 0;
            while !buf[..used].ends_with(b"\r\n\r\n") {
                let count = stream.read(&mut buf[used..]).await.unwrap();
                assert!(count > 0, "incomplete mock request headers");
                used += count;
            }
            stream.write_all(bytes.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let reply = client.get(url).send().await.unwrap();
        write.await.unwrap();
        OpenAiCompatProvider::read_stream(reply, deepseek, &|_| {}).await
    }

    #[tokio::test]
    async fn deepseek_stream_distinguishes_status_eof_error_events_and_valid_tools() {
        let http = response("524 Timeout", "PRIVATE", true).await.unwrap_err();
        assert!(matches!(http, ProviderError::ApiError { status: 524, .. }));
        assert!(!http.to_string().contains("PRIVATE"));
        let cooldown = response("503 Busy\r\nRetry-After: 9", "PRIVATE", true)
            .await
            .unwrap_err();
        assert!(matches!(cooldown, ProviderError::Backoff { status: 503 }));
        let embedded = "data: {\"error\":{\"message\":\"PRIVATE\"}}\n\n";
        assert!(matches!(
            response("200 OK", embedded, true).await,
            Err(ProviderError::StreamRejected)
        ));
        let call = json!({"index":0,"id":"a","function":{"name":"read_file","arguments":"{}"}});
        let start = format!(
            ": keep-alive\n\ndata: {}\n\n",
            json!({"choices":[{"delta":{"tool_calls":[call]}}]})
        );
        for end in ["", "data: [DONE]\n"] {
            assert!(matches!(
                response("200 OK", &format!("{start}{end}"), true).await,
                Err(ProviderError::StreamInterrupted)
            ));
        }
        let end = |reason: &str| {
            format!(
                "{start}data: {}\n\ndata: [DONE]\n",
                json!({"choices":[{"delta":{},"finish_reason":reason}]})
            )
        };
        assert!(matches!(
            response("200 OK", &end("length"), true).await,
            Err(ProviderError::StreamRejected)
        ));
        assert!(matches!(
            response("200 OK", &end("insufficient_system_resource"), true).await,
            Err(ProviderError::Overloaded)
        ));
        let ok = response("200 OK", &end("tool_calls"), true).await.unwrap();
        assert_eq!(ok.tool_invocations().len(), 1);
        let unfinished = end("tool_calls").replace(r#""arguments":"{}""#, r#""arguments":"{""#);
        let late = end("tool_calls").replace("data: [DONE]", &start);
        for invalid in [unfinished, late] {
            assert!(matches!(
                response("200 OK", &invalid, true).await,
                Err(ProviderError::StreamRejected)
            ));
        }
        let markup = format!(
            "data: {}\n\n",
            json!({"choices":[{"delta":{"content":"<｜DSML｜tool_calls>"}}]})
        );
        let mixed = markup + &end("tool_calls");
        let repair = response("200 OK", &mixed, true).await.unwrap();
        assert!(repair.tool_invocations().is_empty());
        assert!(clelie_core::message::contains_raw_tool_call(&repair.text()));
        let trailer = end("tool_calls").replace(
            "data: [DONE]",
            "data: {\"choices\":[],\"usage\":{\"completion_tokens\":12}}\n\ndata: [DONE]",
        );
        assert_eq!(
            response("200 OK", &trailer, true)
                .await
                .unwrap()
                .usage
                .output_tokens,
            12
        );
        // Other compatible servers may terminate only with [DONE].
        assert!(response("200 OK", &format!("{start}data: [DONE]\n"), false)
            .await
            .is_ok());
    }
}

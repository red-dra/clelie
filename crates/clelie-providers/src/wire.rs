//! Shared HTTP, SSE byte-line framing, and strict tool-argument JSON helpers across providers.

use crate::traits::ProviderError;
use clelie_core::message::ContentBlock;
use serde_json::{json, Value};
use std::time::Duration;

pub(crate) fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(crate::idle::limit())
        .tcp_keepalive(Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub(crate) fn normalize_tool_input_value(opt: Option<&Value>) -> Value {
    match opt {
        None | Some(Value::Null) => json!({}),
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(other) => json!({
            "__parse_error__": "tool arguments must be a JSON object",
            "__raw__": other
        }),
    }
}

pub(crate) fn parse_tool_args_json(raw_args: &str) -> Value {
    let trimmed = raw_args.trim();
    if trimmed.is_empty() {
        return json!({});
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(Value::Object(map)) => Value::Object(map),
        Ok(Value::Null) => json!({}),
        Ok(other) => json!({
            "__parse_error__": format!("tool arguments must be a JSON object, got {other}"),
            "__raw__": raw_args
        }),
        Err(e) => json!({
            "__parse_error__": e.to_string(),
            "__raw__": raw_args
        }),
    }
}

/// Drains an HTTP response body chunk-by-chunk as UTF-8 SSE lines (handling multi-byte UTF-8
/// characters split across TCP packet boundaries without corruption).
/// The callback returns `Ok(true)` to stop early (e.g. on `data: [DONE]`), or `Ok(false)` to continue.
pub(crate) async fn drain_sse_lines(
    resp: &mut reqwest::Response,
    mut on_line: impl FnMut(&str) -> Result<bool, ProviderError>,
) -> Result<(), ProviderError> {
    let mut sse_bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        sse_bytes.extend_from_slice(&chunk);
        while let Some(nl_pos) = sse_bytes.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = sse_bytes.drain(..=nl_pos).collect();
            let raw_line = String::from_utf8_lossy(&line_bytes);
            if on_line(raw_line.trim())? {
                return Ok(());
            }
        }
    }
    if !sse_bytes.is_empty() {
        let raw_line = String::from_utf8_lossy(&sse_bytes);
        let _ = on_line(raw_line.trim())?;
    }
    Ok(())
}

pub(crate) fn assemble_streamed_blocks(
    thinking: String,
    text: String,
    tools: impl IntoIterator<Item = (String, String, String)>,
) -> Vec<ContentBlock> {
    let mut content = Vec::new();
    if !thinking.is_empty() {
        content.push(ContentBlock::Thinking {
            thinking,
            thought_signature: None,
        });
    }
    if !text.is_empty() {
        content.push(ContentBlock::Text { text });
    }
    for (id, name, raw_args) in tools {
        if !name.is_empty() {
            content.push(ContentBlock::ToolUse {
                id,
                name,
                input: parse_tool_args_json(&raw_args),
                thought_signature: None,
            });
        }
    }
    content
}

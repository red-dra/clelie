use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Shared approximation for message size and the history byte budget.
pub const ESTIMATED_BYTES_PER_TOKEN: usize = 4;

/// Some compatible endpoints leak DeepSeek's internal tool tags as ordinary
/// assistant text. Only structured ToolUse blocks are executable.
pub fn contains_raw_tool_call(text: &str) -> bool {
    text.split('<').skip(1).any(|tag| {
        let tag = tag.trim_start_matches(['/', ' ']);
        let name = tag.trim_start_matches(['|', '｜']);
        name.len() < tag.len()
            && name.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("DSML"))
            && name[4..].starts_with(['|', '｜'])
    })
}

#[test]
fn detects_tool_tags_in_visible_text_only() {
    for tag in ["<｜｜DSML｜｜ calls>", "before <｜DSML｜tool_calls>", "</||DSML||invoke>"] {
        assert!(contains_raw_tool_call(tag));
    }
    for text in ["DSML tool calls", "<tool>ok</tool>", "a < b", "<|other|>"] {
        assert!(!contains_raw_tool_call(text));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thought_signature: Option<String>,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thought_signature: Option<String>,
    },
    ToolResult {
        tool_use_id: String,
        tool_name: String,
        content: String,
        is_error: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<ContentBlock>,
}

/// Join only public text blocks in the order supplied by the provider.
pub fn public_text(content: &[ContentBlock]) -> String {
    content
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: vec![ContentBlock::Text { text: text.into() }],
        }
    }

    pub fn assistant_text(text: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: vec![ContentBlock::Text { text: text.into() }],
        }
    }

    pub fn tool_result(
        tool_use_id: impl Into<String>,
        tool_name: impl Into<String>,
        content: impl Into<String>,
        is_error: bool,
    ) -> Self {
        Self {
            role: Role::Tool,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: tool_use_id.into(),
                tool_name: tool_name.into(),
                content: content.into(),
                is_error,
            }],
        }
    }

    /// Batches all tool results for a multi-call assistant turn into a single `Role::Tool` message.
    pub fn tool_results(results: Vec<ContentBlock>) -> Self {
        Self {
            role: Role::Tool,
            content: results,
        }
    }

    pub fn has_tool_use(&self) -> bool {
        self.content
            .iter()
            .any(|b| matches!(b, ContentBlock::ToolUse { .. }))
    }

    pub fn text_summary(&self) -> String {
        public_text(&self.content)
    }

    /// Rough byte-based token estimator for prefix-budget decisions.
    pub fn estimated_tokens(&self) -> usize {
        let bytes: usize = self
            .content
            .iter()
            .map(|b| match b {
                ContentBlock::Text { text } => text.len(),
                ContentBlock::Thinking { thinking, .. } => thinking.len(),
                ContentBlock::ToolUse { name, input, .. } => name.len() + input.to_string().len(),
                ContentBlock::ToolResult { content, .. } => content.len(),
            })
            .sum();
        (bytes / ESTIMATED_BYTES_PER_TOKEN).max(1)
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub cached_input_tokens: usize,
}

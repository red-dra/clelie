//! Session-only access and explicit continuation of completed conversations.
use super::build_capability_set;
use anyhow::{ensure, Context, Result};
use clelie_core::capability::{CapabilitySet, Provenance};
use clelie_core::message::{public_text, ContentBlock, Message};
use clelie_router::engine::SessionMemory;
use clelie_trace::{replay, TraceEnd, TraceEvent};
use std::{fs::File, io::BufReader, path::Path};
use uuid::Uuid;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Shell {
    #[default]
    Off,
    On,
    Trusted,
}

impl Shell {
    pub fn enabled(self) -> bool {
        self != Self::Off
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::On => "ON",
            Self::Trusted => "TRUSTED",
        }
    }

    pub fn notice(self) -> &'static str {
        match self {
            Self::Off => "Shell off",
            Self::On => "Host shell enabled. Command output locks further commands and edits.",
            Self::Trusted => "Trusted shell for this chat. Commands run as you. Edits and commands remain enabled after output.",
        }
    }

    pub fn capabilities(self) -> CapabilitySet {
        let grants = build_capability_set(self.enabled());
        match self {
            Self::Trusted => grants.with_trusted_shell_output(),
            _ => grants,
        }
    }
}

#[derive(Default, clap::Args)]
pub(crate) struct ChatOptions {
    /// Allow repeated host commands and workspace edits after command output in this chat only.
    /// Use only with trusted projects and providers. Commands run with your account permissions.
    #[arg(long)]
    trusted_shell: bool,
    /// Restore a completed discussion's user prompt and final answer. Repeat in chronological order.
    #[arg(long, value_name = "RUN_ID")]
    resume_run: Vec<Uuid>,
}

#[derive(Default)]
pub(crate) struct ChatStart {
    pub shell: Shell,
    pub session: SessionMemory,
    pub authors: Vec<String>,
}

impl ChatOptions {
    pub fn load(&self, traces: &Path, participants: &[String]) -> Result<ChatStart> {
        let mut start = ChatStart {
            shell: if self.trusted_shell { Shell::Trusted } else { Shell::Off },
            ..ChatStart::default()
        };
        for id in &self.resume_run {
            let run = id.to_string();
            let file = File::open(traces.join(&run).join("trace.jsonl"))?;
            let mut prompt = None;
            let mut candidate = None;
            let mut author = None;
            let mut invalid = false;
            let end = replay(BufReader::new(file), |row| {
                if author.is_some() { invalid = true; }
                match row.event {
                    TraceEvent::RunStarted { run_id, task, participants: roster, .. } => {
                        invalid |= prompt.is_some() || run_id != run || roster.is_empty() || roster != participants;
                        prompt = Some(task);
                    }
                    TraceEvent::ToolExecuted { tool_name, .. } if tool_name == "run_command" => {
                        start.session.active_taint = Some(Provenance::UntrustedExternal { source: tool_name });
                    }
                    TraceEvent::ToolExecuted { tool_name, .. }
                        if tool_name.starts_with("mcp__") || tool_name == "eval_code" => invalid = true,
                    TraceEvent::ModelTurn { turn, card_id, content, tool_calls, .. } => {
                        let text = if tool_calls == 0 {
                            public_text(&content)
                        } else {
                            content.iter().find_map(|block| match block {
                                ContentBlock::ToolUse { name, input, .. }
                                    if name == "team" && input["action"] == "finish" =>
                                    input["message"].as_str().map(str::to_owned),
                                _ => None,
                            }).unwrap_or_default()
                        };
                        candidate = Some((turn, card_id, text));
                    }
                    TraceEvent::RunFinished { run_id, success, total_turns, final_card, .. } => {
                        invalid |= run_id != run || !success || !candidate.as_ref().is_some_and(
                            |(turn, card, text)| *turn == total_turns && *card == final_card && !text.trim().is_empty()
                        );
                        author = Some(final_card);
                    }
                    _ => {}
                }
            })?;
            ensure!(end == TraceEnd::Finished && !invalid,
                "Cannot resume {id}. Choose a completed discussion with the same ordered models.");
            start.authors.push(author.context("Missing final speaker")?);
            start.session.messages.push(Message::user(prompt.context("Missing task")?));
            start.session.messages.push(Message::assistant_text(candidate.context("Missing answer")?.2));
        }
        Ok(start)
    }
}

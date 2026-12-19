//! Zero-loss filesystem JSONL trace recorder for Gracelyn.
//!
//! Designed from day one to bridge the Inner Loop to a future Meta-Harness / Self-Harness
//! outer optimization loop: every turn, grammar morph, model escalation, and sensor verdict
//! is persisted verbatim without aggressive scalar compression.

use chrono::{DateTime, Utc};
use gracelyn_core::card::{ActionParadigm, EditGrammar};
use gracelyn_core::message::TokenUsage;
use gracelyn_sensors::goal::SensorVerdict;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;
use uuid::Uuid;

/// Pluggable live event listener (drives the Midnight Mycelium TUI & future web canvases).
pub trait EventSink: Send + Sync {
    fn on_event(&self, event: &TraceEvent);
    /// Live token delta streamed from a model (ephemeral: not written line-by-line to JSONL).
    fn on_stream_delta(&self, _card_id: &str, _delta: &str, _is_thinking: bool) {}
}

#[derive(Debug, Error)]
pub enum TraceError {
    #[error("trace I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("trace serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum TraceEvent {
    RunStarted {
        run_id: String,
        card_id: String,
        model: String,
        edit_grammar: EditGrammar,
        paradigm: ActionParadigm,
        task: String,
    },
    ThinkingStarted {
        turn: usize,
        card_id: String,
        model: String,
        edit_grammar: EditGrammar,
    },
    ModelTurn {
        turn: usize,
        card_id: String,
        model: String,
        edit_grammar: EditGrammar,
        tool_calls: usize,
        text_preview: String,
        usage: TokenUsage,
    },
    ToolExecuted {
        turn: usize,
        tool_name: String,
        ok: bool,
        is_edit_format_failure: bool,
        output_bytes: usize,
    },
    GrammarMorphed {
        turn: usize,
        card_id: String,
        from: EditGrammar,
        to: EditGrammar,
        reason: String,
    },
    ModelEscalated {
        turn: usize,
        from_card: String,
        to_card: String,
        reason: String,
    },
    SensorChecked {
        turn: usize,
        verdict: SensorVerdict,
    },
    SecurityBlocked {
        turn: usize,
        capability: String,
        reason: String,
    },
    RunFinished {
        run_id: String,
        success: bool,
        total_turns: usize,
        final_card: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEnvelope {
    pub timestamp: DateTime<Utc>,
    #[serde(flatten)]
    pub event: TraceEvent,
}

pub struct TraceRecorder {
    run_id: String,
    trace_file: PathBuf,
    events: Vec<TraceEnvelope>,
    sink: Option<Arc<dyn EventSink>>,
}

impl TraceRecorder {
    pub fn create(traces_root: impl AsRef<Path>) -> Result<Self, TraceError> {
        Self::create_with_sink(traces_root, None)
    }

    pub fn create_with_sink(
        traces_root: impl AsRef<Path>,
        sink: Option<Arc<dyn EventSink>>,
    ) -> Result<Self, TraceError> {
        let run_id = Uuid::new_v4().to_string();
        let run_dir = traces_root.as_ref().join(&run_id);
        fs::create_dir_all(&run_dir)?;
        let trace_file = run_dir.join("trace.jsonl");
        Ok(Self {
            run_id,
            trace_file,
            events: Vec::new(),
            sink,
        })
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn trace_file(&self) -> &Path {
        &self.trace_file
    }

    pub fn events(&self) -> &[TraceEnvelope] {
        &self.events
    }

    pub fn emit_stream_delta(&self, card_id: &str, delta: &str, is_thinking: bool) {
        if let Some(sink) = &self.sink {
            sink.on_stream_delta(card_id, delta, is_thinking);
        }
    }

    pub fn record(&mut self, event: TraceEvent) -> Result<(), TraceError> {
        if let Some(sink) = &self.sink {
            sink.on_event(&event);
        }
        let envelope = TraceEnvelope {
            timestamp: Utc::now(),
            event,
        };
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.trace_file)?;
        let line = serde_json::to_string(&envelope)?;
        writeln!(file, "{line}")?;
        self.events.push(envelope);
        Ok(())
    }
}

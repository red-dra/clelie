//! Bounded JSONL event logs. Published events have been written and synced.
//! Stream deltas are ephemeral. An interrupted run can end in a partial line.

use chrono::{DateTime, Utc};
use clelie_core::{ir::ToolExecutionResult, process::truncate_utf8_bytes};
use clelie_core::card::{ActionParadigm, EditGrammar};
use clelie_core::message::{ContentBlock, TokenUsage};
use clelie_sensors::goal::SensorVerdict;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;
use uuid::Uuid;

/// Pluggable live event listener (drives the Midnight Mycelium TUI & future web canvases).
pub trait EventSink: Send + Sync {
    fn on_event(&self, event: &TraceEvent);
    /// Live token delta streamed from a model (ephemeral: not written line-by-line to JSONL).
    fn on_stream_delta(&self, _card_id: &str, _delta: &str, _is_thinking: bool) {}
    /// Ephemeral retry notice. This must never be treated as model output.
    fn on_inference_retry(&self, _card_id: &str, _reason: &str) {}
}

#[derive(Debug, Error)]
pub enum TraceError {
    #[error("trace I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("trace serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Aggregate sizing only. Never store prompt text or credentials here.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct RequestMetrics {
    pub before_bytes: usize,
    pub rendered_bytes: usize,
    pub reserved_output_tokens: usize,
    pub reduced_results: usize,
    pub repeated_reads: usize,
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
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        participants: Vec<String>,
    },
    ThinkingStarted {
        turn: usize,
        card_id: String,
        model: String,
        edit_grammar: EditGrammar,
        #[serde(default)]
        estimated_context_tokens: usize,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        offered_peers: Vec<String>,
        #[serde(default)]
        compaction_threshold_tokens: usize,
        #[serde(default)]
        context: RequestMetrics,
    },
    ModelTurn {
        turn: usize,
        card_id: String,
        model: String,
        edit_grammar: EditGrammar,
        tool_calls: usize,
        content: Vec<ContentBlock>,
        usage: TokenUsage,
    },
    ToolExecuted {
        turn: usize,
        call_id: String,
        tool_name: String,
        arguments: Value,
        ok: bool,
        is_edit_format_failure: bool,
        output_bytes: usize,
        #[serde(default)]
        output_truncated: bool,
        output: String,
    },
    Collaboration {
        turn: usize,
        call_id: String,
        from_card: String,
        to_card: String,
        action: String,
        message: String,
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
    EscalationRolledBack {
        turn: usize,
        failed_card: String,
        restored_card: String,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stop_reason: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEnvelope {
    pub timestamp: DateTime<Utc>,
    #[serde(flatten)]
    pub event: TraceEvent,
}

const MAX_TOOL_OUTPUT_KIB: usize = 64;
const MAX_TOOL_OUTPUT_BYTES: usize = MAX_TOOL_OUTPUT_KIB * 1024;

impl TraceEvent {
    pub fn tool_executed(turn: usize, arguments: Value, result: &ToolExecutionResult) -> Self {
        let output_bytes = result.output.len();
        let prefix = truncate_utf8_bytes(&result.output, MAX_TOOL_OUTPUT_BYTES);
        let output_truncated = prefix.len() != output_bytes;
        let output = if output_truncated {
            format!("{prefix}\n...[trace output truncated at {MAX_TOOL_OUTPUT_KIB} KiB]")
        } else {
            prefix.to_owned()
        };
        Self::ToolExecuted {
            turn,
            call_id: result.call_id.clone(),
            tool_name: result.tool_name.clone(),
            arguments,
            ok: result.ok,
            is_edit_format_failure: result.is_edit_format_failure,
            output_bytes,
            output_truncated,
            output,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum TraceEnd {
    Finished,
    Interrupted,
    PartialRecord,
}

/// Stream complete JSONL records. Never silently skip corrupt terminated lines.
/// Leave any unfinished tail untouched for inspection.
pub fn replay(mut input: impl BufRead, mut accept: impl FnMut(TraceEnvelope)) -> Result<TraceEnd, TraceError> {
    let mut line = Vec::new();
    let mut end = TraceEnd::Interrupted;
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(end);
        }
        if !line.ends_with(b"\n") {
            return Ok(TraceEnd::PartialRecord);
        }
        let envelope: TraceEnvelope = serde_json::from_slice(&line)?;
        end = if matches!(envelope.event, TraceEvent::RunFinished { .. }) {
            TraceEnd::Finished
        } else {
            TraceEnd::Interrupted
        };
        accept(envelope);
    }
}

pub struct TraceRecorder {
    run_id: String,
    trace_file: PathBuf,
    file: Option<File>,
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
        let root_ref = traces_root.as_ref();
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(root_ref)?;
        let run_dir = root_ref.join(&run_id);
        builder.recursive(false).create(&run_dir)?;
        let trace_file = run_dir.join("trace.jsonl");
        let file = OpenOptions::new().create_new(true).append(true).mode(0o600).open(&trace_file)?;
        Ok(Self {
            run_id,
            trace_file,
            file: Some(file),
            sink,
        })
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn trace_file(&self) -> &Path {
        &self.trace_file
    }

    pub fn emit_stream_delta(&self, card_id: &str, delta: &str, is_thinking: bool) {
        if let Some(sink) = &self.sink {
            sink.on_stream_delta(card_id, delta, is_thinking);
        }
    }

    pub fn record(&mut self, event: TraceEvent) -> Result<(), TraceError> {
        let envelope = TraceEnvelope { timestamp: Utc::now(), event };
        let mut line = serde_json::to_vec(&envelope)?;
        line.push(b'\n');
        // A failed append may leave a partial record. Stop this recorder
        // permanently so no later event can turn that tail into a middle line.
        let mut file = self.file.take().ok_or_else(|| io::Error::other("previous trace write failed"))?;
        file.write_all(&line)?;
        file.sync_data()?;
        self.file = Some(file);
        if let Some(sink) = &self.sink {
            sink.on_event(&envelope.event);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clelie_core::capability::Provenance;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn event() -> TraceEvent {
        let output = "界".repeat(MAX_TOOL_OUTPUT_BYTES / "界".len() + 1);
        TraceEvent::tool_executed(1, Value::Null, &ToolExecutionResult {
            call_id: "example".into(), tool_name: "read_file".into(), ok: true,
            is_edit_format_failure: false, output, provenance: Provenance::TrustedUser,
        })
    }

    #[test]
    fn pre_budget_traces_remain_readable() {
        let event: TraceEvent = serde_json::from_str(r#"{
            "event":"thinking_started","turn":1,"card_id":"one",
            "model":"fixture","edit_grammar":"hashline"
        }"#).unwrap();
        let TraceEvent::ThinkingStarted { context, .. } = event else { panic!() };
        assert_eq!(context.rendered_bytes, 0);
    }

    #[test]
    fn replay_only_accepts_complete_records() {
        let mut data = serde_json::to_vec(&TraceEnvelope { timestamp: Utc::now(), event: event() }).unwrap();
        data.push(b'\n');
        assert_eq!(replay(&data[..], |_| {}).unwrap(), TraceEnd::Interrupted);
        data.extend_from_slice(b"{\"timestamp\":");
        let mut count = 0;
        let end = replay(&data[..], |row| {
            count += 1;
            let TraceEvent::ToolExecuted { output_truncated, output_bytes, output, .. } = row.event else { panic!() };
            assert!(output_truncated && output_bytes > MAX_TOOL_OUTPUT_BYTES);
            assert!(output.ends_with("KiB]"));
        }).unwrap();
        assert_eq!((count, end), (1, TraceEnd::PartialRecord));
        data.push(b'\n');
        assert!(replay(&data[..], |_| {}).is_err());
    }

    #[test]
    fn failed_write_never_reaches_live_sink() {
        struct Sink(AtomicBool);
        impl EventSink for Sink {
            fn on_event(&self, _: &TraceEvent) { self.0.store(true, Ordering::SeqCst); }
        }
        let sink = Arc::new(Sink(AtomicBool::new(false)));
        let base = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let mut recorder = TraceRecorder::create_with_sink(&base, Some(sink.clone())).unwrap();
        recorder.file = Some(File::open(recorder.trace_file()).unwrap()); // read-only
        assert!(recorder.record(event()).is_err());
        assert!(recorder.record(event()).is_err());
        assert!(!sink.0.load(Ordering::SeqCst));
        std::fs::remove_dir_all(base).unwrap();
    }
}

use crate::context::ContextEngine;
use clelie_core::capability::{CapabilitySet, Provenance};
use clelie_core::card::{CardError, CardRegistry, CarryOverFormat, EditGrammar, HarnessCard};
use clelie_core::ir::CanonicalTool;
use clelie_core::message::Message;
use clelie_projectors::projector::ToolProjector;
use clelie_providers::traits::{CompletionRequest, ModelProvider, ProviderError, StreamDelta};
use clelie_sensors::goal::{ProvedGate, SensorSuite, SensorVerdict};
use clelie_trace::{EventSink, TraceError, TraceEvent, TraceRecorder};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RouterError {
    #[error("card error: {0}")]
    Card(#[from] CardError),
    #[error("provider error: {0}")]
    Provider(#[from] ProviderError),
    #[error("trace error: {0}")]
    Trace(#[from] TraceError),
    #[error("no provider registered for card '{0}'")]
    MissingProvider(String),
    #[error("security policy violation: {0}")]
    SecurityPolicy(String),
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub run_id: String,
    pub trace_file: PathBuf,
    pub success: bool,
    /// Unforgeable compile-time witness proving every deterministic sensor passed.
    pub proved: Option<ProvedGate>,
    pub final_card_id: String,
    pub final_edit_grammar: EditGrammar,
    pub final_response: String,
    pub total_turns: usize,
    pub grammar_morphs: usize,
    pub model_escalations: usize,
    pub last_verdict: SensorVerdict,
}

/// Safe UTF-8 byte boundary truncation helper (never panics on multi-byte characters).
fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Inner-loop polymorphic model harness engine.
pub struct PolymorphicInnerLoop {
    registry: CardRegistry,
    providers: HashMap<String, Arc<dyn ModelProvider>>,
    workspace_root: PathBuf,
    traces_root: PathBuf,
    canonical_tools: Vec<CanonicalTool>,
    capabilities: CapabilitySet,
    max_turns: usize,
    event_sink: Option<Arc<dyn EventSink>>,
}

impl PolymorphicInnerLoop {
    pub fn new(
        registry: CardRegistry,
        workspace_root: impl Into<PathBuf>,
        traces_root: impl Into<PathBuf>,
        capabilities: CapabilitySet,
    ) -> Self {
        Self {
            registry,
            providers: HashMap::new(),
            workspace_root: workspace_root.into(),
            traces_root: traces_root.into(),
            canonical_tools: vec![
                CanonicalTool::ListFiles,
                CanonicalTool::ReadFile,
                CanonicalTool::EditFile,
                CanonicalTool::RunCommand,
                CanonicalTool::EvalCode,
            ],
            capabilities,
            max_turns: 16,
            event_sink: None,
        }
    }

    pub fn with_max_turns(mut self, max_turns: usize) -> Self {
        self.max_turns = max_turns;
        self
    }

    pub fn with_event_sink(mut self, sink: Arc<dyn EventSink>) -> Self {
        self.event_sink = Some(sink);
        self
    }

    pub fn register_provider(
        &mut self,
        card_id: impl Into<String>,
        provider: Arc<dyn ModelProvider>,
    ) {
        self.providers.insert(card_id.into(), provider);
    }

    fn resolve_provider(&self, card: &HarnessCard) -> Result<Arc<dyn ModelProvider>, RouterError> {
        if let Some(p) = self.providers.get(&card.id) {
            return Ok(Arc::clone(p));
        }
        let live = clelie_providers::build_provider(card)?;
        Ok(live)
    }

    pub async fn run(
        &self,
        initial_card_id: &str,
        task: &str,
        sensors: &SensorSuite,
    ) -> Result<RunOutcome, RouterError> {
        let mut active_card = self.registry.get(initial_card_id)?.clone();
        let mut visited_cards: HashSet<String> = HashSet::from([active_card.id.clone()]);

        let mut projector = ToolProjector::new(
            &self.workspace_root,
            active_card.tool_projection.primary_edit_grammar,
            active_card.execution_paradigm.default,
        );

        let mut tracer =
            TraceRecorder::create_with_sink(&self.traces_root, self.event_sink.clone())?;
        tracer.record(TraceEvent::RunStarted {
            run_id: tracer.run_id().to_string(),
            card_id: active_card.id.clone(),
            model: active_card.model_name.clone(),
            edit_grammar: projector.edit_grammar(),
            paradigm: projector.paradigm(),
            task: task.to_string(),
        })?;

        let (mut system_prefix, mut ppa_boundary) =
            ContextEngine::build_immutable_prefix(&active_card);
        let mut messages = vec![Message::user(task)];
        let mut consecutive_edit_failures: usize = 0;
        let mut consecutive_sensor_failures: usize = 0;
        let mut grammar_morphs: usize = 0;
        let mut model_escalations: usize = 0;
        let mut active_taint: Option<Provenance> = None;
        let mut last_open_goals_text: Option<String> = None;
        let mut last_verdict = SensorVerdict::fail(vec![]);
        let mut final_response = String::new();
        let mut turns_executed = 0;

        for turn in 1..=self.max_turns {
            turns_executed = turn;
            ContextEngine::compact_if_needed(&active_card, &mut messages);

            let projected_tools = projector.project_tools(&self.canonical_tools);
            let dynamic_suffix = ContextEngine::build_dynamic_suffix(
                &active_card,
                projector.edit_grammar(),
                &self.workspace_root,
                last_open_goals_text.as_deref(),
            );

            let provider = self.resolve_provider(&active_card)?;
            let req = CompletionRequest {
                model: active_card.model_name.clone(),
                system_prefix: system_prefix.clone(),
                dynamic_suffix,
                messages: messages.clone(),
                tools: projected_tools,
                max_tokens: 4096,
            };

            tracer.record(TraceEvent::ThinkingStarted {
                turn,
                card_id: active_card.id.clone(),
                model: active_card.model_name.clone(),
                edit_grammar: projector.edit_grammar(),
            })?;

            let stream_card_id = active_card.id.clone();
            let sink_ref = self.event_sink.clone();
            let resp = provider
                .complete_stream(&req, &move |delta| {
                    if let Some(sink) = &sink_ref {
                        match delta {
                            StreamDelta::Thinking(t) => {
                                sink.on_stream_delta(&stream_card_id, &t, true)
                            }
                            StreamDelta::Text(t) => {
                                sink.on_stream_delta(&stream_card_id, &t, false)
                            }
                        }
                    }
                })
                .await?;
            let tool_calls = resp.tool_invocations();
            let text_reply = resp.text();

            tracer.record(TraceEvent::ModelTurn {
                turn,
                card_id: active_card.id.clone(),
                model: active_card.model_name.clone(),
                edit_grammar: projector.edit_grammar(),
                tool_calls: tool_calls.len(),
                text_preview: text_reply.chars().take(160).collect(),
                usage: resp.usage,
            })?;

            messages.push(Message {
                role: clelie_core::message::Role::Assistant,
                content: resp.content.clone(),
            });

            if !tool_calls.is_empty() {
                for call in tool_calls {
                    // Fail-closed capability & taint proof gate: unknown tools are immediately blocked,
                    // and `projector.execute` requires an unforgeable `AuthorizedToolCall` witness.
                    let Some(canonical) = projector.resolve_canonical(&call.tool_name) else {
                        let reason = format!("unrecognized tool '{}'", call.tool_name);
                        tracer.record(TraceEvent::SecurityBlocked {
                            turn,
                            capability: "unknown".to_string(),
                            reason: reason.clone(),
                        })?;
                        messages.push(Message::tool_result(
                            call.call_id,
                            call.tool_name,
                            format!("SECURITY BLOCKED: {reason}"),
                            true,
                        ));
                        continue;
                    };

                    let cap_id = canonical.capability_id();
                    let auth_proof = match self.capabilities.authorize_proof(
                        &cap_id,
                        canonical.is_side_effecting(),
                        active_card.security.privilege_tier,
                        active_taint.as_ref(),
                    ) {
                        Ok(proof) => proof,
                        Err(sec_err) => {
                            let reason = sec_err.to_string();
                            tracer.record(TraceEvent::SecurityBlocked {
                                turn,
                                capability: cap_id,
                                reason: reason.clone(),
                            })?;
                            messages.push(Message::tool_result(
                                call.call_id,
                                call.tool_name,
                                format!("SECURITY BLOCKED: {reason}"),
                                true,
                            ));
                            continue;
                        }
                    };

                    let result = projector.execute(&call, &auth_proof);
                    if result.provenance.is_tainted() {
                        active_taint = Some(result.provenance.clone());
                    }

                    tracer.record(TraceEvent::ToolExecuted {
                        turn,
                        tool_name: result.tool_name.clone(),
                        ok: result.ok,
                        is_edit_format_failure: result.is_edit_format_failure,
                        output_bytes: result.output.len(),
                    })?;

                    // UTF-8 byte-safe truncation + real PPA delimiter wrapping.
                    let max_bytes = active_card.context_budget.offload_tool_output_gt_bytes;
                    let bounded = if result.output.len() > max_bytes {
                        let clipped = truncate_utf8_bytes(&result.output, max_bytes);
                        let omitted = result.output.len().saturating_sub(clipped.len());
                        format!(
                            "{clipped}\n...[truncated {omitted} bytes to protect attention budget]"
                        )
                    } else {
                        result.output.clone()
                    };
                    let delivered_output = ppa_boundary.wrap_untrusted_output(&bounded);

                    messages.push(Message::tool_result(
                        result.call_id,
                        result.tool_name,
                        delivered_output,
                        !result.ok,
                    ));

                    // Polymorphic Edit-Grammar Morphing: detect repeated format failures and morph live!
                    if result.is_edit_format_failure {
                        consecutive_edit_failures += 1;
                        let threshold = active_card.tool_projection.max_edit_failures_before_morph;
                        let fallback = active_card.tool_projection.fallback_edit_grammar;
                        if consecutive_edit_failures >= threshold
                            && projector.edit_grammar() != fallback
                        {
                            let old_grammar = projector.edit_grammar();
                            projector.set_edit_grammar(fallback);
                            grammar_morphs += 1;
                            consecutive_edit_failures = 0;

                            let reason = format!(
                                "{threshold} consecutive edit-format failures under `{old_grammar:?}`; morphing to `{fallback:?}`"
                            );
                            tracer.record(TraceEvent::GrammarMorphed {
                                turn,
                                card_id: active_card.id.clone(),
                                from: old_grammar,
                                to: fallback,
                                reason: reason.clone(),
                            })?;

                            messages.push(Message::user(format!(
                                "[CLELIE HARNESS MORPH]: {reason}. Re-read the target file to obtain updated anchors/format and retry the edit."
                            )));
                        }
                    } else if result.ok {
                        consecutive_edit_failures = 0;
                    }
                }
                continue;
            }

            // Model emitted no tool calls -> run Rattle-style deterministic Sensor Proof Gate!
            final_response = text_reply;
            match sensors.prove(&self.workspace_root, &final_response) {
                Ok(proof_witness) => {
                    let verdict = SensorVerdict::pass();
                    tracer.record(TraceEvent::SensorChecked {
                        turn,
                        verdict: verdict.clone(),
                    })?;
                    tracer.record(TraceEvent::RunFinished {
                        run_id: tracer.run_id().to_string(),
                        success: true,
                        total_turns: turns_executed,
                        final_card: active_card.id.clone(),
                    })?;
                    return Ok(RunOutcome {
                        run_id: tracer.run_id().to_string(),
                        trace_file: tracer.trace_file().to_path_buf(),
                        success: true,
                        proved: Some(proof_witness),
                        final_card_id: active_card.id,
                        final_edit_grammar: projector.edit_grammar(),
                        final_response,
                        total_turns: turns_executed,
                        grammar_morphs,
                        model_escalations,
                        last_verdict: verdict,
                    });
                }
                Err(verdict) => {
                    tracer.record(TraceEvent::SensorChecked {
                        turn,
                        verdict: verdict.clone(),
                    })?;
                    last_verdict = verdict.clone();

                    consecutive_sensor_failures += 1;
                    let goals_formatted = verdict.format_open_goals();
                    last_open_goals_text = Some(goals_formatted.clone());

                    let should_escalate = consecutive_sensor_failures
                        >= active_card.escalation_policy.max_consecutive_sensor_failures
                        && active_card.escalation_policy.escalate_to_card.is_some();

                    if should_escalate {
                        if let Some(target_card_id) =
                            active_card.escalation_policy.escalate_to_card.clone()
                        {
                            // Prevent A -> B -> A escalation cycles and tolerate missing backup cards.
                            if !visited_cards.contains(&target_card_id) {
                                if let Ok(next_card) = self.registry.get(&target_card_id).cloned() {
                                    visited_cards.insert(next_card.id.clone());
                                    let prev_card_id = active_card.id.clone();
                                    let reason = format!(
                                        "{consecutive_sensor_failures} consecutive verification sensor failures on `{prev_card_id}`"
                                    );

                                    tracer.record(TraceEvent::ModelEscalated {
                                        turn,
                                        from_card: prev_card_id.clone(),
                                        to_card: next_card.id.clone(),
                                        reason: reason.clone(),
                                    })?;

                                    if active_card.escalation_policy.carry_over_format
                                        == CarryOverFormat::StructuredFailureBrief
                                    {
                                        let brief = ContextEngine::build_structured_failure_brief(
                                            task,
                                            &prev_card_id,
                                            &reason,
                                            Some(&goals_formatted),
                                            &messages,
                                        );
                                        messages = vec![brief];
                                    } else {
                                        messages.push(Message::user(goals_formatted));
                                    }

                                    active_card = next_card;
                                    let (new_prefix, new_boundary) =
                                        ContextEngine::build_immutable_prefix(&active_card);
                                    system_prefix = new_prefix;
                                    ppa_boundary = new_boundary;
                                    projector.set_edit_grammar(
                                        active_card.tool_projection.primary_edit_grammar,
                                    );
                                    projector.set_paradigm(active_card.execution_paradigm.default);
                                    consecutive_sensor_failures = 0;
                                    consecutive_edit_failures = 0;
                                    model_escalations += 1;
                                    continue;
                                }
                            }
                        }
                    }

                    messages.push(Message::user(goals_formatted));
                }
            }
        }

        tracer.record(TraceEvent::RunFinished {
            run_id: tracer.run_id().to_string(),
            success: false,
            total_turns: turns_executed,
            final_card: active_card.id.clone(),
        })?;

        Ok(RunOutcome {
            run_id: tracer.run_id().to_string(),
            trace_file: tracer.trace_file().to_path_buf(),
            success: false,
            proved: None,
            final_card_id: active_card.id,
            final_edit_grammar: projector.edit_grammar(),
            final_response,
            total_turns: turns_executed,
            grammar_morphs,
            model_escalations,
            last_verdict,
        })
    }
}

mod round;
use crate::discussion::{Decision, Discussion, PeerResult, Speaker};
use crate::context::ContextEngine;
use clelie_core::capability::{CapabilitySet, Provenance};
use clelie_core::card::{
    ActionParadigm, CardError, CardRegistry, CarryOverFormat, EditGrammar, HarnessCard,
    PrivilegeTier,
};
use clelie_core::ir::{CanonicalTool, ToolExecutionResult};
use clelie_core::message::{contains_raw_tool_call, ContentBlock, Message, Role};
use clelie_core::process::truncate_utf8_bytes;
use clelie_projectors::projector::{CodeSandbox, ToolProjector};
use clelie_providers::traits::{CompletionRequest, ModelProvider, ProviderError, StreamDelta};
use clelie_sensors::goal::{ProvedGate, SensorSuite, SensorVerdict};
use clelie_trace::{EventSink, TraceError, TraceEvent, TraceRecorder};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RouterError {
    #[error("Required context exceeds the estimated input budget ({required} tokens, {available} available after reserving output).")]
    ContextLimit { required: usize, available: usize },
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
    #[error("{0} could not return a final answer after one retry. Retry with another model.")]
    InvalidCrewReply(String),
}

impl RouterError {
    // Trace and collaboration diagnostics cannot include raw transport errors.
    fn public_reason(&self) -> String {
        match self {
            Self::ContextLimit { .. } => self.to_string(),
            Self::Provider(error) => error.public_reason(),
            Self::MissingProvider(_) => "Model provider unavailable".into(),
            Self::InvalidCrewReply(_) => "Invalid final answer after a tool-free correction".into(),
            Self::SecurityPolicy(_) => "Crew request stopped by the host".into(),
            Self::Trace(_) => "Local trace unavailable".into(),
            Self::Card(_) => "Model profile unavailable".into(),
        }
    }
}

/// Persistent interactive session memory carrying BOTH conversation history and
/// monotonic CaMeL taint state across turns so untrusted taint is never laundered.
#[derive(Debug, Clone, Default)]
pub struct SessionMemory {
    pub messages: Vec<Message>,
    pub active_taint: Option<Provenance>,
}

impl SessionMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.messages.clear();
        self.active_taint = None;
    }

    /// Commit one exchange per user request. Never replay a failed attempt's
    /// tool transcript, partial claims or provider error body as an answer.
    pub(crate) fn remember(&mut self, task: &str, result: Result<&RunOutcome, &RouterError>) {
        let reply = match result {
            // A rejected input must not poison all subsequent requests. Keep
            // existing history and external restrictions exactly as they are.
            Err(RouterError::ContextLimit { .. }) => return,
            Ok(out) => out.stop_reason().unwrap_or_else(|| out.final_response.clone()),
            Err(RouterError::Provider(_) | RouterError::MissingProvider(_)) =>
                "Clelie stopped before completing this request because the model provider failed.".into(),
            Err(_) => "Clelie stopped before completing this request. No final answer was recorded.".into(),
        };
        self.messages.push(Message::user(task));
        self.messages.push(Message::assistant_text(reply));
    }
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub run_id: String,
    pub trace_file: PathBuf,
    pub success: bool,
    /// Unforgeable compile-time witness proving >= 1 deterministic sensor passed with 0 open goals.
    /// `None` when no sensors were configured or when verification failed.
    pub proved: Option<ProvedGate>,
    pub final_card_id: String,
    pub final_edit_grammar: EditGrammar,
    pub final_response: String,
    pub total_turns: usize,
    pub grammar_morphs: usize,
    pub model_escalations: usize,
    pub checks_run: usize,
    pub last_verdict: SensorVerdict,
    /// Monotonic CaMeL taint state at the end of the run.
    pub final_taint: Option<Provenance>,
}

impl RunOutcome {
    fn finish(self, tracer: &mut TraceRecorder) -> Result<Self, RouterError> {
        tracer.record(TraceEvent::RunFinished {
            run_id: self.run_id.clone(),
            success: self.success,
            total_turns: self.total_turns,
            final_card: self.final_card_id.clone(),
            stop_reason: self.stop_reason(),
        })?;
        Ok(self)
    }

    pub fn stop_reason(&self) -> Option<String> {
        if self.success {
            return None;
        }
        let reason = if self.checks_run == 0 {
            "No complete answer was returned. No verification check ran."
        } else {
            "Verification still had unresolved checks."
        };
        Some(format!("Clelie stopped {} at the {}-turn limit. {reason}",
            self.final_card_id, self.total_turns))
    }
}

const MIN_RESPONSE_TOKENS: usize = 256;
const CANCELLATION_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

fn finish_cancelled(
    tracer: &mut TraceRecorder,
    turns_executed: usize,
    final_card: &str,
) -> Result<RunOutcome, RouterError> {
    tracer.record(TraceEvent::RunFinished {
        run_id: tracer.run_id().to_string(),
        success: false,
        total_turns: turns_executed,
        final_card: final_card.to_string(),
        stop_reason: Some("Cancelled by user.".into()),
    })?;
    Err(RouterError::SecurityPolicy(
        "run cancelled by user".to_string(),
    ))
}

fn run_blocking_in_place<R>(f: impl FnOnce() -> R) -> R {
    if tokio::runtime::Handle::try_current()
        .map(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
        .unwrap_or(false)
    {
        tokio::task::block_in_place(f)
    } else {
        f()
    }
}

/// Optional tools owned by a single local crew conversation. The host shell
/// and the world journal are never used to service these requests.
#[async_trait::async_trait]
pub trait WorldTools: Send + Sync {
    /// Asynchronous jobs may receive outside input between two tool calls.
    fn external_activity(&self) -> bool { false }

    /// Build an independent copy before an invited model can make edits.
    async fn fork(&self, model: &str) -> Option<(PathBuf, Arc<dyn WorldTools>)>;

    async fn execute(
        &self,
        call: clelie_core::capability::AuthorizedToolCall<'_>,
    ) -> ToolExecutionResult;
}

type CharacterUpdate = dyn Fn(&str, &serde_json::Value) -> Result<(), String> + Send + Sync;

/// Inner-loop polymorphic model harness engine.
#[derive(Clone)]
pub struct PolymorphicInnerLoop {
    registry: CardRegistry,
    providers: HashMap<String, Arc<dyn ModelProvider>>,
    workspace_root: PathBuf,
    traces_root: PathBuf,
    canonical_tools: Vec<CanonicalTool>,
    capabilities: CapabilitySet,
    max_turns: Option<usize>,
    event_sink: Option<Arc<dyn EventSink>>,
    initial_taint: Option<Provenance>,
    code_sandbox: Option<Arc<dyn CodeSandbox>>,
    world_tools: Option<Arc<dyn WorldTools>>,
    character_update: Option<Arc<CharacterUpdate>>,
    disable_env_snapshot: bool,
    allow_model_escalation: bool,
    known_ready_cards: Option<HashSet<String>>,
    cancel_flag: Option<Arc<AtomicBool>>,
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
                CanonicalTool::WriteFile,
                CanonicalTool::EditFile,
                CanonicalTool::RunCommand,
                CanonicalTool::EvalCode,
            ],
            capabilities,
            max_turns: None,
            event_sink: None,
            initial_taint: None,
            code_sandbox: None,
            world_tools: None,
            character_update: None,
            disable_env_snapshot: false,
            allow_model_escalation: true,
            known_ready_cards: None,
            cancel_flag: None,
        }
    }

    pub fn with_world_tools(mut self, tools: Arc<dyn WorldTools>) -> Self {
        use CanonicalTool::*;
        self.canonical_tools = vec![
            ReadTask, WebSearch, WebFetch, ListFiles, ReadFile, WorkspaceCommand, WriteFile, EditFile,
        ];
        self.world_tools = Some(tools);
        self
    }

    /// A chat can grant the current speaker access to its own character.
    /// The provider never supplies the target identity.
    pub fn with_character_updates(
        mut self,
        update: impl Fn(&str, &serde_json::Value) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.character_update = Some(Arc::new(update));
        self.canonical_tools.push(CanonicalTool::UpdateCharacter);
        self
    }

    pub fn with_cancel_flag(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel_flag = Some(flag);
        self
    }

    fn is_cancelled(&self) -> bool {
        self.cancel_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
    }

    async fn wait_for_cancel(flag: Option<&Arc<AtomicBool>>) {
        match flag {
            Some(f) => loop {
                if f.load(Ordering::Relaxed) {
                    return;
                }
                tokio::time::sleep(CANCELLATION_POLL_INTERVAL).await;
            },
            None => std::future::pending::<()>().await,
        }
    }

    pub fn registry(&self) -> &CardRegistry {
        &self.registry
    }

    pub fn capabilities(&self) -> &CapabilitySet {
        &self.capabilities
    }

    pub fn with_capabilities(mut self, capabilities: CapabilitySet) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn without_env_snapshot(mut self) -> Self {
        self.disable_env_snapshot = true;
        self
    }

    /// Keep retries on the selected card even when a configured backup is online.
    pub fn without_model_escalation(mut self) -> Self {
        self.allow_model_escalation = false;
        self
    }

    pub fn with_ready_cards(mut self, ready_ids: HashSet<String>) -> Self {
        self.known_ready_cards = Some(ready_ids);
        self
    }

    /// Opt into a finite run, for example to exercise failure paths with scripted
    /// providers. Normal runs have no turn limit.
    pub fn with_max_turns(mut self, max_turns: usize) -> Self {
        self.max_turns = Some(max_turns);
        self
    }

    pub fn with_event_sink(mut self, sink: Arc<dyn EventSink>) -> Self {
        self.event_sink = Some(sink);
        self
    }

    pub fn with_initial_taint(mut self, taint: Provenance) -> Self {
        self.initial_taint = Some(taint);
        self
    }

    pub fn with_code_sandbox(mut self, sandbox: Arc<dyn CodeSandbox>) -> Self {
        self.code_sandbox = Some(sandbox);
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

    fn is_escalation_target_available(&self, card: &HarnessCard) -> bool {
        if self.providers.contains_key(&card.id) {
            return true;
        }
        if let Some(ref ready_ids) = self.known_ready_cards {
            if !ready_ids.contains(&card.id) {
                return false;
            }
        } else if !clelie_providers::discovery::is_card_ready(card) {
            return false;
        }
        self.resolve_provider(card).is_ok()
    }

    fn select_paradigm(
        &self,
        card: &HarnessCard,
        cumulative_tool_calls: usize,
        estimated_tokens: usize,
    ) -> ActionParadigm {
        if self.code_sandbox.is_none() || !self.capabilities.is_granted("exec:sandbox_code") {
            return ActionParadigm::JsonReact;
        }
        let force_json = card
            .execution_paradigm
            .force_json_on_capabilities
            .iter()
            .any(|cap| self.capabilities.is_granted(cap));
        if force_json {
            return ActionParadigm::JsonReact;
        }
        if card.execution_paradigm.default == ActionParadigm::CodeAct
            || cumulative_tool_calls >= card.execution_paradigm.promote_to_codeact_tool_calls
            || estimated_tokens >= card.execution_paradigm.promote_to_codeact_payload_tokens
        {
            ActionParadigm::CodeAct
        } else {
            ActionParadigm::JsonReact
        }
    }

    pub async fn run(
        &self,
        initial_card_id: &str,
        task: &str,
        sensors: &SensorSuite,
    ) -> Result<RunOutcome, RouterError> {
        let mut session = SessionMemory::new();
        self.run_with_session(initial_card_id, &mut session, task, sensors)
            .await
    }

    /// Runs a task while reading from and monotonically updating `session` (history + taint).
    pub async fn run_with_session(
        &self,
        initial_card_id: &str,
        session: &mut SessionMemory,
        task: &str,
        sensors: &SensorSuite,
    ) -> Result<RunOutcome, RouterError> {
        self.run_conversation(initial_card_id, session, task, sensors, Discussion::default()).await
    }

    pub(crate) async fn run_conversation(
        &self,
        initial_card_id: &str,
        session: &mut SessionMemory,
        task: &str,
        sensors: &SensorSuite,
        discussion: Discussion<'_>,
    ) -> Result<RunOutcome, RouterError> {
        let result = self.run_loop(initial_card_id, session, task, sensors, "", discussion).await;
        session.remember(task, result.as_ref());
        result
    }

    pub(crate) async fn run_loop(
        &self,
        initial_card_id: &str,
        session: &mut SessionMemory,
        task: &str,
        sensors: &SensorSuite,
        peer_notes: &str,
        mut discussion: Discussion<'_>,
    ) -> Result<RunOutcome, RouterError> {
        if task.trim().is_empty() {
            return Err(RouterError::SecurityPolicy(
                "task prompt must not be empty".to_string(),
            ));
        }
        if self.is_cancelled() {
            return Err(RouterError::SecurityPolicy(
                "run cancelled by user".to_string(),
            ));
        }
        if !self.workspace_root.is_dir() {
            return Err(RouterError::SecurityPolicy(format!(
                "workspace root '{}' is not an existing directory",
                self.workspace_root.display()
            )));
        }

        let active_card = self.registry.get(initial_card_id)?;
        let initial_tier = active_card.security.privilege_tier;
        let mut visited_cards: HashSet<String> = HashSet::from([active_card.id.clone()]);

        let custom_api_envs: Vec<String> = self
            .registry
            .list()
            .into_iter()
            .filter_map(|c| {
                clelie_providers::discovery::effective_api_key_env(c).map(ToString::to_string)
            })
            .collect();

        let mut projector = ToolProjector::new(
            &self.workspace_root,
            active_card.tool_projection.primary_edit_grammar,
            self.select_paradigm(active_card, 0, 0),
        )
        .with_scrubbed_envs(custom_api_envs);
        if let Some(ref sb) = self.code_sandbox {
            projector = projector.with_code_sandbox(Arc::clone(sb));
        }
        if let Some(ref flag) = self.cancel_flag {
            projector = projector.with_cancel_flag(Arc::clone(flag));
        }

        let mut tracer =
            TraceRecorder::create_with_sink(&self.traces_root, self.event_sink.clone())?;
        tracer.record(TraceEvent::RunStarted {
            run_id: tracer.run_id().to_string(),
            card_id: active_card.id.clone(),
            model: active_card.model_name.clone(),
            edit_grammar: projector.edit_grammar(),
            paradigm: projector.paradigm(),
            task: task.to_string(),
            participants: discussion.participants(),
        })?;

        let prior_history: Vec<Message> = session
            .messages
            .iter()
            .filter_map(|m| match m.role {
                Role::User => Some(Message::user(m.text_summary())),
                Role::Assistant if !m.has_tool_use() => Some(Message::assistant_text(m.text_summary())),
                _ => None,
            })
            .collect();
        if !session.active_taint.as_ref().is_some_and(Provenance::is_tainted) {
            if let Some(origin) = &self.initial_taint {
                session.active_taint = Some(origin.clone());
            }
        }
        let observe_jobs = |taint: &mut Option<Provenance>| {
            if !taint.as_ref().is_some_and(Provenance::is_tainted)
                && self.world_tools.as_ref().is_some_and(|tools| tools.external_activity())
            {
                *taint = Some(Provenance::UntrustedExternal { source: "crew HTTPS".into() });
            }
        };
        observe_jobs(&mut session.active_taint);
        let guided = sensors.guidance().map(|s| format!("{s}\n\n{task}"));
        let task = guided.as_deref().unwrap_or(task);
        let opening_turns = discussion.invited.len();
        let mut turns_executed = opening_turns;
        let mut awaiting_first_reply = true;
        let observations;
        let notes = if turns_executed == 0 {
            peer_notes
        } else {
            self.collect_contributions(
                &mut discussion, active_card, &prior_history, &mut session.active_taint, task, &mut tracer,
            ).await?;
            observations = discussion.observations();
            &observations
        };
        let mut active = Speaker::new(active_card, &prior_history, task, notes);
        let inspection = self.capabilities.attenuate(
            ["fs:list", "fs:read", "web:read", "tasks:read"]
                .into_iter()
                .filter(|cap| self.capabilities.is_granted(cap))
        ).map_err(|e| RouterError::SecurityPolicy(e.to_string()))?;
        let mut consecutive_sensor_failures: usize = 0;
        let mut cumulative_tool_calls: usize = 0;
        let mut grammar_morphs: usize = 0;
        let mut model_escalations: usize = 0;
        let mut last_verdict = SensorVerdict::fail(vec![]);
        let mut checks_run = 0;
        let mut proved = None;
        let mut final_response = String::new();
        let mut pending_rollback: Option<Speaker> = None;

        'turns: loop {
            if self.is_cancelled() || self.max_turns == Some(turns_executed) {
                break;
            }
            turns_executed += 1;
            let turn = turns_executed;

            let remaining = self.max_turns.map(|limit| limit - turn);
            if discussion
                .caller_reserve()
                .zip(remaining)
                .is_some_and(|(reserve, left)| left < reserve)
            {
                discussion.resume(
                    &mut active,
                    &mut tracer,
                    turn,
                    PeerResult::Unavailable("Peer failed to complete within the shared turn budget."),
                )?;
            }
            let consulting = discussion.consulting();
            let reads = if self.world_tools.is_some() {
                crate::window::repeated_task_reads(&active.messages)
            } else {
                0
            };
            let consultation_wrap_up = discussion.should_summarize(remaining);
            let capabilities = if consulting { &inspection } else { &self.capabilities };
            let wrap_up = (remaining == Some(0) && cumulative_tool_calls > 0) || reads >= 3;
            let mut repairing = false;
            let (resp, offer) = loop {
                projector.set_edit_grammar(active.grammar);
                let est_tokens: usize = active.messages.iter().map(Message::estimated_tokens).sum();
                projector.set_paradigm(self.select_paradigm(
                    &active.card,
                    cumulative_tool_calls,
                    est_tokens,
                ));

                observe_jobs(&mut session.active_taint);
                let projected_tools = projector.project_tools(
                    &self.canonical_tools,
                    capabilities,
                    active.card.security.privilege_tier,
                    session.active_taint.as_ref(),
                    active.card.tool_projection.max_tools_in_prefix,
                );
                let mut suffix_card = active.card.clone();
                let allow_snapshot = !self.disable_env_snapshot
                    && capabilities.is_granted("fs:list")
                    && !session.active_taint.as_ref().is_some_and(Provenance::is_tainted);
                if !allow_snapshot {
                    suffix_card.context_budget.inject_env_snapshot = false;
                }
                let dynamic_suffix = ContextEngine::build_dynamic_suffix(
                    &suffix_card,
                    &self.workspace_root,
                    &active.boundary,
                );

                let mut req = CompletionRequest {
                    model: active.card.model_name.clone(),
                    system_prefix: active.prefix.clone(),
                    dynamic_suffix,
                    messages: active.messages.clone(),
                    tools: projected_tools,
                    max_tokens: active.card.context_budget.max_output_tokens.max(MIN_RESPONSE_TOKENS),
                };
                if reads >= 2 {
                    req.system_prefix.push_str("\nThe same task read returned identical evidence. Use that evidence now. If more is needed, request a different field or range.");
                }
                let offer = discussion.offer(&active.card, &mut req, remaining);
                if consultation_wrap_up {
                    req.tools.retain(|tool| tool.canonical == CanonicalTool::Team);
                    req.system_prefix.push_str("\nReturn your findings now. No more inspection turns remain.");
                }
                if wrap_up || repairing {
                    req.tools.clear();
                    req.system_prefix.push_str(
                        "\nThis is your final turn. Answer the user's request now using the evidence \
                         already gathered. Follow the requested format, cite specific evidence where \
                         relevant, and identify anything you could not verify. No further tools are available.",
                    );
                    // End with an explicit request for the deliverable instead
                    // of leaving a tool result as the last message.
                    if self.world_tools.is_some() {
                        req.messages.push(Message::user(if repairing {
                            "The last reply was unusable. Return only the final answer in the required \
                             format, including JSON if requested. No more tool calls or tool markup. \
                             State any limitations honestly."
                        } else {
                            "Finish now using only the evidence already available. Return the requested \
                             answer or JSON object in the original format. Do not request more tools \
                             or write tool tags. Be clear about anything you could not verify."
                        }));
                    }
                }

                let estimate = active.window.prepare(&active.card, &active.boundary, &mut req, reads);
                tracer.record(TraceEvent::ThinkingStarted {
                    context: estimate.metrics,
                    turn,
                    card_id: active.card.id.clone(),
                    model: active.card.model_name.clone(),
                    edit_grammar: projector.edit_grammar(),
                    estimated_context_tokens: estimate.input,
                    offered_peers: offer.peers(),
                    compaction_threshold_tokens: estimate.threshold,
                })?;

                let stream_res = match estimate.check() {
                    Ok(()) => self.request_turn(&active.card, &req, true).await,
                    Err(error) => Err(error),
                };
                // The provider may resolve between cancellation polls, including
                // when its connection closes at the same time as Ctrl+C.
                if self.is_cancelled() {
                    return finish_cancelled(&mut tracer, turns_executed, &active.card.id);
                }
                match stream_res {
                    Ok(r) => {
                        active.window.observe(&estimate, r.usage.input_tokens);
                        if (self.world_tools.is_some() || clelie_providers::deepseek::applies(&active.card))
                            && round::needs_repair(&r, wrap_up || repairing)
                        {
                            // Charge the failed attempt, but never replay the
                            // malformed turn or execute any part of its batch.
                            tracer.record(TraceEvent::ModelTurn {
                                turn,
                                card_id: active.card.id.clone(),
                                model: active.card.model_name.clone(),
                                edit_grammar: projector.edit_grammar(),
                                tool_calls: 0,
                                content: vec![],
                                usage: r.usage,
                            })?;
                            if repairing {
                                let error = RouterError::InvalidCrewReply(active.card.id.clone());
                                tracer.record(TraceEvent::RunFinished {
                                    run_id: tracer.run_id().to_owned(),
                                    success: false,
                                    total_turns: turns_executed,
                                    final_card: active.card.id.clone(),
                                    stop_reason: Some(error.to_string()),
                                })?;
                                return Err(error);
                            }
                            repairing = true;
                            continue;
                        }
                        pending_rollback = None;
                        awaiting_first_reply = false;
                        discussion.accepted();
                        break (r, offer);
                    }
                    // The adapter rejects a malformed envelope before there
                    // is a model turn to inspect. Discard it and use the same
                    // single tool-free repair as invalid final replies.
                    Err(RouterError::Provider(ProviderError::InvalidAgyResult))
                        if self.world_tools.is_some() && !repairing =>
                    {
                        repairing = true;
                        continue;
                    }
                    Err(failure) => {
                        let reason = failure.public_reason();
                        if let Some(previous) = pending_rollback.take() {
                            tracer.record(TraceEvent::EscalationRolledBack {
                                turn,
                                failed_card: active.card.id.clone(),
                                restored_card: previous.card.id.clone(),
                                reason: reason.clone(),
                            })?;
                            active = previous;
                            model_escalations = model_escalations.saturating_sub(1);
                            continue;
                        }
                        if discussion.resume(&mut active, &mut tracer, turn,
                            PeerResult::Unavailable(&format!("Peer unavailable. {reason}. Disclose the missing contribution.")))? {
                            continue 'turns;
                        }
                        if awaiting_first_reply && remaining != Some(0) {
                            if let Some(peer) = discussion.alternate(&active.card) {
                                discussion.contribute(&mut tracer, turn, &active.card.id, &peer.id, Err(&reason))?;
                                active = Speaker::new(peer, &prior_history, task, notes);
                                visited_cards.insert(peer.id.clone());
                                continue 'turns;
                            }
                        }
                        tracer.record(TraceEvent::RunFinished {
                            run_id: tracer.run_id().to_owned(),
                            success: false,
                            total_turns: turns_executed,
                            final_card: active.card.id.clone(),
                            stop_reason: Some(reason),
                        })?;
                        return Err(failure);
                    }
                }
            };
            let mut tool_calls = resp.tool_invocations();
            let mut text_reply = resp.text();

            tracer.record(TraceEvent::ModelTurn {
                turn,
                card_id: active.card.id.clone(),
                model: active.card.model_name.clone(),
                edit_grammar: projector.edit_grammar(),
                tool_calls: tool_calls.len(),
                content: resp.content.clone(),
                usage: resp.usage,
            })?;

            if wrap_up && !tool_calls.is_empty() {
                // A provider can still emit a call with no tools advertised.
                // Never execute a call whose result cannot reach the model.
                final_response.clear();
                break;
            }

            let mut assistant_blocks = resp.content;
            if tool_calls.is_empty() && text_reply.trim().is_empty() {
                assistant_blocks.push(ContentBlock::Text {
                    text: "[incomplete turn: no visible response or tool call emitted]".to_string(),
                });
            }
            active.messages.push(Message {
                role: Role::Assistant,
                content: assistant_blocks,
            });

            // Decide the whole batch before any workspace action can run.
            // A routing call cannot race an edit or be inferred from prose.
            let mut finishing = false;
            let mut rejected = None;
            let team_name = CanonicalTool::Team.capability_id();
            if let Some(call) = tool_calls.iter().find(|c| c.tool_name == team_name) {
                let from = active.card.id.clone();
                let decision = if tool_calls.len() != 1 || resp.truncated_by_max_tokens {
                    Err("Send a single complete team call by itself. No calls in this batch ran.")
                } else {
                    discussion.route(offer, call, &mut active, &prior_history, task, turn)
                };
                match decision {
                    Ok(action) => {
                        discussion.record(&mut tracer, turn, call, &from, &active.card.id, None)?;
                        cumulative_tool_calls += 1;
                        match action {
                            Decision::Switch => continue,
                            Decision::Finish(answer) => {
                                finishing = true;
                                text_reply = answer;
                                // A finish is an answer candidate. Keep the transcript
                                // valid if a sensor asks the model for corrections.
                                *active.messages.last_mut().unwrap() = Message::assistant_text(&text_reply);
                                tool_calls.clear();
                            }
                        }
                    }
                    Err(reason) => rejected = Some(reason),
                }
            } else if consultation_wrap_up && !tool_calls.is_empty() {
                rejected = Some("No inspection turns remain.");
            }

            if !tool_calls.is_empty() {
                final_response = text_reply;
                cumulative_tool_calls += tool_calls.len();
                let mut batch_results: Vec<ContentBlock> = Vec::with_capacity(tool_calls.len());
                let mut deferred_morph_notice: Option<String> = None;

                for call in tool_calls {
                    if self.is_cancelled() {
                        break;
                    }
                    // The model may have been thinking while a job connected.
                    // Authorize again for every call, including calls in one batch.
                    observe_jobs(&mut session.active_taint);
                    let canonical = match (self.world_tools.is_some(), call.tool_name.as_str()) {
                        (_, "update_character") if self.character_update.is_some() => Some(CanonicalTool::UpdateCharacter),
                        (true, "read_task") => Some(CanonicalTool::ReadTask),
                        (true, "web_search") => Some(CanonicalTool::WebSearch),
                        (true, "web_fetch") => Some(CanonicalTool::WebFetch),
                        (true, "run_command") => Some(CanonicalTool::workspace_command(session.active_taint.as_ref())),
                        _ => projector.resolve_canonical(&call.tool_name),
                    };
                    let authorization = match (rejected, canonical.as_ref()) {
                        (Some(reason), _) => Err(reason.to_owned()),
                        (_, None) => Err(format!("unrecognized tool '{}'", call.tool_name)),
                        (_, Some(tool)) => capabilities.authorize_invocation(
                            &call, tool.clone(), active.card.security.privilege_tier, session.active_taint.as_ref(),
                        ).map_err(|e| e.to_string()),
                    };
                    let auth_proof = match authorization {
                        Ok(proof) => proof,
                        Err(reason) => {
                            tracer.record(TraceEvent::SecurityBlocked {
                                turn,
                                capability: canonical.map_or_else(|| call.tool_name.clone(), |t| t.capability_id()),
                                reason: reason.clone(),
                            })?;
                            batch_results.push(ContentBlock::ToolResult {
                                tool_use_id: call.call_id,
                                tool_name: call.tool_name,
                                content: format!("SECURITY BLOCKED: {reason}"),
                                is_error: true,
                            });
                            continue;
                        }
                    };
                    let canonical = auth_proof.canonical().clone();
                    let result = match (&self.world_tools, &canonical) {
                        (_, CanonicalTool::UpdateCharacter) => {
                            let update = self.character_update.as_ref().expect("chat tool registered");
                            match update(&active.card.id, &call.arguments) {
                                Ok(()) => ToolExecutionResult::ok(&call, "Update queued for this reply.",
                                    Provenance::WorkspaceFile { path: "own character".into() }),
                                Err(reason) => ToolExecutionResult::err(&call, reason, false),
                            }
                        }
                        (
                            Some(tools),
                            CanonicalTool::ReadTask
                            | CanonicalTool::WorkspaceCommand
                            | CanonicalTool::WorkspaceInspect
                            | CanonicalTool::WebSearch
                            | CanonicalTool::WebFetch,
                        ) => tools.execute(auth_proof).await,
                        _ => Self::execute_blocking(&projector, auth_proof),
                    };
                    // Task reads have their own result-aware check. The general
                    // consultation guard only compares names and arguments.
                    if consulting && result.ok && call.tool_name != "read_task" {
                        discussion.inspected(&call);
                    }
                    if result.provenance.is_tainted() {
                        session.active_taint = Some(result.provenance.clone());
                    }

                    tracer.record(TraceEvent::tool_executed(turn, call.arguments.clone(), &result))?;

                    let max_bytes = active.card.context_budget.offload_tool_output_gt_bytes;
                    let bounded = if result.output.len() > max_bytes {
                        let clipped = truncate_utf8_bytes(&result.output, max_bytes);
                        let omitted = result.output.len().saturating_sub(clipped.len());
                        format!(
                            "{clipped}\n...[truncated {omitted} bytes to protect attention budget — use `read_file` with `start_line` and `end_line` to inspect remaining ranges]"
                        )
                    } else {
                        result.output.clone()
                    };
                    let delivered_output = active.boundary.wrap_untrusted_output(&bounded);

                    batch_results.push(ContentBlock::ToolResult {
                        tool_use_id: result.call_id,
                        tool_name: result.tool_name,
                        content: delivered_output,
                        is_error: !result.ok,
                    });

                    if result.is_edit_format_failure {
                        active.edit_failures += 1;
                        let threshold = active.card.tool_projection.max_edit_failures_before_morph;
                        let fallback = active.card.tool_projection.fallback_edit_grammar;
                        if remaining != Some(0)
                            && active.edit_failures >= threshold
                            && projector.edit_grammar() != fallback
                        {
                            let old_grammar = projector.edit_grammar();
                            active.grammar = fallback;
                            grammar_morphs += 1;
                            active.edit_failures = 0;

                            let reason = format!(
                                "{threshold} consecutive edit-format failures under `{old_grammar:?}`; morphing to `{fallback:?}`"
                            );
                            tracer.record(TraceEvent::GrammarMorphed {
                                turn,
                                card_id: active.card.id.clone(),
                                from: old_grammar,
                                to: fallback,
                                reason: reason.clone(),
                            })?;

                            deferred_morph_notice = Some(format!(
                                "[CLELIE HARNESS MORPH]: {reason}. Re-read the target file to obtain updated anchors/format and retry the edit."
                            ));
                        }
                    } else if result.ok
                        && matches!(canonical, CanonicalTool::EditFile | CanonicalTool::WriteFile)
                    {
                        active.edit_failures = 0;
                    }
                }

                if self.is_cancelled() {
                    return finish_cancelled(&mut tracer, turns_executed, &active.card.id);
                }

                active.messages.push(Message::tool_results(batch_results));
                if let Some(notice) = deferred_morph_notice {
                    active.messages.push(Message::user(notice));
                }
                continue;
            }

            // Guard against max_output_tokens cutoffs (e.g. long reasoning chains) or empty turns:
            // never treat a truncated or blank turn as a finished answer!
            if resp.truncated_by_max_tokens || text_reply.trim().is_empty() {
                final_response = text_reply;
                active.messages.push(Message::user(
                    "[CLELIE RUNTIME]: Your previous turn hit max_output_tokens or emitted no visible answer/tool call. Continue concisely and emit your required tool call or complete final response.",
                ));
                continue;
            }

            if consulting && !finishing {
                discussion.resume(&mut active, &mut tracer, turn, PeerResult::Reply(&text_reply))?;
                continue;
            }

            // Only a complete reply can finish a run. Only real checks mint a proof.
            final_response = text_reply;
            if sensors.is_empty() {
                last_verdict = SensorVerdict::pass();
                break;
            }

            if self.is_cancelled() {
                return finish_cancelled(&mut tracer, turns_executed, &active.card.id);
            }
            checks_run += 1;
            let prove_res = Self::prove_blocking(sensors, &self.workspace_root, &final_response);
            if self.is_cancelled() {
                return finish_cancelled(&mut tracer, turns_executed, &active.card.id);
            }
            match prove_res {
                Ok(proof_witness) => {
                    proved = Some(proof_witness);
                    last_verdict = SensorVerdict::pass();
                    tracer.record(TraceEvent::SensorChecked {
                        turn,
                        verdict: last_verdict.clone(),
                    })?;
                    break;
                }
                Err(verdict) => {
                    tracer.record(TraceEvent::SensorChecked {
                        turn,
                        verdict: verdict.clone(),
                    })?;
                    last_verdict = verdict.clone();

                    // A consultant can submit an answer but cannot repair files.
                    // Unwind any nested questions so the owner can repair the files.
                    if consulting {
                        let note = format!("Proposed answer from {} failed verification: {final_response}", active.card.id);
                        while discussion.consulting() {
                            discussion.resume(&mut active, &mut tracer, turn, PeerResult::VerificationFailed(&note))?;
                        }
                    }
                    consecutive_sensor_failures += 1;
                    let raw_goals = verdict.format_open_goals();
                    let wrapped_goals = format!(
                        "[CLELIE SENSOR GATE — OPEN GOALS REMAIN]:\n{}",
                        active.boundary.wrap_untrusted_output(&raw_goals)
                    );

                    let should_escalate = self.allow_model_escalation
                        && remaining != Some(0)
                        && consecutive_sensor_failures
                            >= active.card.escalation_policy.max_consecutive_sensor_failures
                        && active.card.escalation_policy.escalate_to_card.is_some();

                    if should_escalate {
                        if let Some(target_card_id) =
                            active.card.escalation_policy.escalate_to_card.clone()
                        {
                            if !visited_cards.contains(&target_card_id) {
                                if let Ok(next_card) = self.registry.get(&target_card_id).cloned() {
                                    let privilege_escalation_violation = initial_tier
                                        == PrivilegeTier::Quarantined
                                        || (active.card.security.privilege_tier
                                            == PrivilegeTier::Quarantined
                                            && next_card.security.privilege_tier
                                                == PrivilegeTier::Privileged);

                                    if !privilege_escalation_violation
                                        && self.is_escalation_target_available(&next_card)
                                    {
                                        visited_cards.insert(next_card.id.clone());
                                        let prev_card_id = active.card.id.clone();
                                        let mut fallback = active.clone();
                                        fallback.messages.push(Message::user(wrapped_goals.clone()));
                                        pending_rollback = Some(fallback);

                                        let carry_over =
                                            active.card.escalation_policy.carry_over_format;
                                        let reason = format!(
                                            "{consecutive_sensor_failures} consecutive verification sensor failures on `{prev_card_id}`"
                                        );

                                        tracer.record(TraceEvent::ModelEscalated {
                                            turn,
                                            from_card: prev_card_id.clone(),
                                            to_card: next_card.id.clone(),
                                            reason: reason.clone(),
                                        })?;

                                        active.card = next_card;
                                        active.window = crate::window::WorkingSet::new(prior_history.len());
                                        if carry_over == CarryOverFormat::StructuredFailureBrief {
                                            let (new_prefix, new_boundary) =
                                                ContextEngine::build_immutable_prefix_with_boundary(
                                                    &active.card,
                                                    (!peer_notes.is_empty()).then_some(&active.boundary),
                                                );
                                            let brief =
                                                ContextEngine::build_structured_failure_brief(
                                                    &active.task,
                                                    &prev_card_id,
                                                    &reason,
                                                    Some(&raw_goals),
                                                    &active.messages,
                                                    &new_boundary,
                                                );
                                            let mut rebuilt = prior_history.clone();
                                            rebuilt.push(brief);
                                            active.messages = rebuilt;
                                            active.prefix = new_prefix;
                                            active.boundary = new_boundary;
                                        } else {
                                            active.messages.push(Message::user(wrapped_goals));
                                            let (new_prefix, same_boundary) =
                                                ContextEngine::build_immutable_prefix_with_boundary(
                                                    &active.card,
                                                    Some(&active.boundary),
                                                );
                                            active.prefix = new_prefix;
                                            active.boundary = same_boundary;
                                        }

                                        active.grammar = active.card.tool_projection.primary_edit_grammar;
                                        consecutive_sensor_failures = 0;
                                        active.edit_failures = 0;
                                        model_escalations += 1;
                                        continue;
                                    }
                                }
                            }
                        }
                    }

                    active.messages.push(Message::user(wrapped_goals));
                }
            }
        }

        if self.is_cancelled() {
            return finish_cancelled(&mut tracer, turns_executed, &active.card.id);
        }

        observe_jobs(&mut session.active_taint);
        RunOutcome {
            run_id: tracer.run_id().to_string(),
            trace_file: tracer.trace_file().to_path_buf(),
            success: last_verdict.passed(),
            proved,
            final_card_id: active.card.id,
            final_edit_grammar: active.grammar,
            final_response,
            total_turns: turns_executed,
            grammar_morphs,
            model_escalations,
            checks_run,
            last_verdict,
            final_taint: session.active_taint.clone(),
        }
        .finish(&mut tracer)
    }

    fn execute_blocking(
        projector: &ToolProjector,
        auth: clelie_core::capability::AuthorizedToolCall<'_>,
    ) -> clelie_core::ir::ToolExecutionResult {
        run_blocking_in_place(|| projector.execute(auth))
    }

    fn prove_blocking(
        sensors: &SensorSuite,
        workspace_root: &std::path::Path,
        final_response: &str,
    ) -> Result<ProvedGate, SensorVerdict> {
        run_blocking_in_place(|| sensors.prove(workspace_root, final_response))
    }
}

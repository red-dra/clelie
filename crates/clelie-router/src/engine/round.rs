//! Linked crew contributors get independent workspaces and tool loops.
//! Only public findings go to the presenter. Unlinked character chats may
//! revise a profile without receiving a workspace or environment snapshot.
use super::*;
use clelie_providers::traits::CompletionResponse;
use tokio::task::JoinSet;

pub(super) fn needs_repair(response: &CompletionResponse, final_turn: bool) -> bool {
    let text = response.text();
    contains_raw_tool_call(&text)
        || (final_turn
            && (text.trim().is_empty()
                || response
                    .content
                    .iter()
                    .any(|b| matches!(b, ContentBlock::ToolUse { .. }))))
}

// Parallel streams must not overwrite the presenter's live answer.
struct ContributionSink(Arc<dyn EventSink>);
impl EventSink for ContributionSink {
    fn on_inference_retry(&self, card: &str, reason: &str) {
        self.0.on_inference_retry(card, reason);
    }

    fn on_event(&self, event: &TraceEvent) {
        if !matches!(
            event,
            TraceEvent::RunStarted { .. } | TraceEvent::RunFinished { .. }
        ) {
            self.0.on_event(event);
        }
    }
}

struct Contribution {
    result: Result<String, String>,
    taint: Option<Provenance>,
}

impl PolymorphicInnerLoop {
    // Box the participant loop because it reuses the regular router. An
    // empty discussion has no invited crew, so this cannot invite recursively.
    fn contribution(
        mut self,
        id: String,
        task: String,
        mut session: SessionMemory,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Contribution, RouterError>> + Send>,
    > {
        Box::pin(async move {
            let prompt = if let Some(parent) = &self.world_tools {
                let Some((dir, tools)) = parent.fork(&id).await else {
                    return Ok(Contribution {
                        result: Err("Contributor workspace unavailable.".into()),
                        taint: session.active_taint,
                    });
                };
                self.workspace_root = dir;
                self.world_tools = Some(tools);
                self.max_turns = Some(16);
                format!("Contribute your own verified findings to the presenter. Use the offered tools as needed. Your private scratch edits are not shared. Describe the exact changes and checks in your public contribution. Do not claim publication.\n{task}")
            } else {
                self.capabilities = self
                    .capabilities
                    .attenuate(["character:update"])
                    .map_err(|e| RouterError::SecurityPolicy(e.to_string()))?;
                self.disable_env_snapshot = true;
                self.max_turns = Some(3);
                format!("Give your own public contribution to the presenter. Teammates will see it.\n{task}")
            };
            self.event_sink = self
                .event_sink
                .take()
                .map(|s| Arc::new(ContributionSink(s)) as Arc<dyn EventSink>);
            match self
                .run_with_session(&id, &mut session, &prompt, &SensorSuite::new())
                .await
            {
                Ok(out) => Ok(Contribution {
                    result: if out.success && !out.final_response.trim().is_empty() {
                        Ok(out.final_response)
                    } else {
                        Err(format!("No usable answer after {} turns.", out.total_turns))
                    },
                    taint: out.final_taint,
                }),
                // An unavailable peer can be skipped. A peer stuck in the
                // same invalid tool loop must stop the repeating worker.
                Err(error @ RouterError::InvalidCrewReply(_)) => Err(error),
                // A peer can affect shared files before an interrupted reply.
                Err(error) => Ok(Contribution {
                    result: Err(error.public_reason()),
                    taint: session.active_taint,
                }),
            }
        })
    }

    pub(super) async fn request_turn(
        &self,
        card: &HarnessCard,
        req: &CompletionRequest,
        stream: bool,
    ) -> Result<CompletionResponse, RouterError> {
        // Parallel deltas would mix different speakers' text in the same draft.
        // Their completed content and usage still arrive as separate ModelTurns.
        let sink = self.event_sink.clone().filter(|_| stream);
        let id = card.id.clone();
        let on_delta = move |delta: StreamDelta| {
            let (StreamDelta::Thinking(text) | StreamDelta::Text(text)) = &delta;
            if !text.is_empty() {
                clelie_providers::idle::progress();
            }
            if let Some(sink) = &sink {
                match delta {
                    StreamDelta::Thinking(t) => sink.on_stream_delta(&id, &t, true),
                    StreamDelta::Text(t) => sink.on_stream_delta(&id, &t, false),
                }
            }
        };
        tokio::select! {
            biased;
            () = Self::wait_for_cancel(self.cancel_flag.as_ref()) => {
                Err(RouterError::SecurityPolicy("run cancelled by user".into()))
            }
            result = async {
                let provider = self.resolve_provider(card)?;
                let result = if clelie_providers::deepseek::applies(card) {
                    clelie_providers::deepseek::stream(provider.as_ref(), req, &on_delta, |reason| {
                        if let Some(sink) = &self.event_sink {
                            sink.on_inference_retry(&card.id, reason);
                        }
                    }).await
                } else {
                    clelie_providers::idle::guard(provider.complete_stream(req, &on_delta)).await
                };
                result.map_err(RouterError::Provider)
            } => result,
        }
    }

    pub(super) async fn collect_contributions(
        &self,
        discussion: &mut Discussion<'_>,
        presenter: &HarnessCard,
        history: &[Message],
        taint: &mut Option<Provenance>,
        task: &str,
        tracer: &mut TraceRecorder,
    ) -> Result<(), RouterError> {
        if self
            .max_turns
            .is_some_and(|limit| limit <= discussion.invited.len())
        {
            return Err(RouterError::SecurityPolicy(
                "The turn limit needs at least one turn per selected model.".into(),
            ));
        }
        if self.world_tools.is_some()
            || (self.character_update.is_some() && self.capabilities.is_granted("character:update"))
        {
            let mut peers = JoinSet::new();
            for (index, card) in discussion.invited.iter().enumerate() {
                let session = SessionMemory {
                    messages: history.to_vec(),
                    active_taint: taint.clone(),
                };
                let run = self
                    .clone()
                    .contribution(card.id.clone(), task.to_owned(), session);
                peers.spawn(async move { (index, run.await) });
            }
            while let Some(job) = peers.join_next().await {
                let (index, reply) = job.map_err(|_| {
                    RouterError::SecurityPolicy("A crew contribution stopped unexpectedly.".into())
                })?;
                if self.is_cancelled() {
                    return Ok(());
                }
                let card = discussion.invited[index];
                let reply = reply?;
                // Completion order must never let a clean contributor erase
                // the provenance of an earlier peer's observations.
                if let Some(origin) = reply.taint.filter(Provenance::is_tainted) {
                    *taint = Some(origin);
                }
                discussion.contribute(
                    tracer,
                    index + 1,
                    &card.id,
                    &presenter.id,
                    reply.result.as_deref().map_err(String::as_str),
                )?;
            }
            return Ok(());
        }
        let mut jobs = JoinSet::new();
        for (index, card) in discussion.invited.iter().enumerate() {
            let turn = index + 1;
            let mut speaker = Speaker::new(card, history, task, "");
            ContextEngine::compact_history(
                card,
                &mut speaker.messages,
                task,
                history,
                &mut speaker.dropped,
            );
            tracer.record(TraceEvent::ThinkingStarted {
                turn,
                card_id: card.id.clone(),
                model: card.model_name.clone(),
                edit_grammar: speaker.grammar,
                offered_peers: Vec::new(),
                estimated_context_tokens: speaker
                    .messages
                    .iter()
                    .map(Message::estimated_tokens)
                    .sum(),
                compaction_threshold_tokens: card.compaction_threshold_tokens(),
            })?;
            let request = CompletionRequest {
                model: card.model_name.clone(),
                system_prefix: format!(
                    "{}\nYou are {}. Give your own public contribution to this group request. \
                     Teammates will see it. No tools are available on this turn. \
                     Do not claim actions you have not taken.",
                    speaker.prefix,
                    serde_json::json!(card.id)
                ),
                dynamic_suffix: String::new(),
                messages: speaker.messages,
                tools: Vec::new(),
                max_tokens: card
                    .context_budget
                    .max_output_tokens
                    .max(MIN_RESPONSE_TOKENS),
            };
            let engine = self.clone();
            jobs.spawn(async move {
                let result = engine.request_turn(&speaker.card, &request, false).await;
                (turn, result)
            });
        }
        while let Some(job) = jobs.join_next().await {
            let (turn, response) = job.map_err(|_| {
                RouterError::SecurityPolicy("A model task stopped unexpectedly.".into())
            })?;
            if self.is_cancelled() {
                // Dropping JoinSet also aborts all still-running requests.
                return Ok(());
            }
            let card = discussion.invited[turn - 1];
            let response = match response {
                Ok(response) => response,
                Err(error) => {
                    discussion.contribute(
                        tracer,
                        turn,
                        &card.id,
                        &presenter.id,
                        Err(&error.public_reason()),
                    )?;
                    continue;
                }
            };
            let reply = {
                let text = response.text();
                let calls = response.tool_invocations().len();
                let markup = contains_raw_tool_call(&text);
                let reply = if markup || calls != 0 {
                    Err("Unexpected tool request in an answer-only contribution.".to_string())
                } else if response.truncated_by_max_tokens {
                    Err("Contribution exceeded the output limit.".to_string())
                } else if text.trim().is_empty() {
                    Err("The model returned an empty response.".to_string())
                } else {
                    Ok(text)
                };
                tracer.record(TraceEvent::ModelTurn {
                    turn,
                    card_id: card.id.clone(),
                    model: card.model_name.clone(),
                    edit_grammar: card.tool_projection.primary_edit_grammar,
                    tool_calls: calls,
                    content: if markup { vec![] } else { response.content },
                    usage: response.usage,
                })?;
                reply
            };
            discussion.contribute(
                tracer,
                turn,
                &card.id,
                &presenter.id,
                reply.as_deref().map_err(String::as_str),
            )?;
        }
        Ok(())
    }
}

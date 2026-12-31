//! The independent turns have no tools or environment snapshot. One speaker
//! receives their public observations, then ordinary discussion rules apply.
use super::*;
use clelie_providers::traits::CompletionResponse;
use tokio::task::JoinSet;

impl PolymorphicInnerLoop {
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
                clelie_providers::idle::guard(provider.complete_stream(req, &on_delta))
                    .await.map_err(RouterError::Provider)
            } => result,
        }
    }

    pub(super) async fn collect_contributions(
        &self,
        discussion: &mut Discussion<'_>,
        presenter: &HarnessCard,
        history: &[Message],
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
                (turn, result.ok())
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
            let mut reply = None;
            if let Some(response) = response {
                let text = response.text();
                let calls = response.tool_invocations().len();
                if calls == 0 && !response.truncated_by_max_tokens && !text.trim().is_empty() {
                    reply = Some(text);
                }
                tracer.record(TraceEvent::ModelTurn {
                    turn,
                    card_id: card.id.clone(),
                    model: card.model_name.clone(),
                    edit_grammar: card.tool_projection.primary_edit_grammar,
                    tool_calls: calls,
                    content: response.content,
                    usage: response.usage,
                })?;
            }
            discussion.contribute(tracer, turn, &card.id, &presenter.id, reply.as_deref())?;
        }
        Ok(())
    }
}

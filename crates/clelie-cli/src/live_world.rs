//! Use the regular discussion router without CLI history, file tools or shell grants.
pub(crate) use crate::crew_feed::Work;
use anyhow::{ensure, Result};
use clelie_core::{capability::CapabilitySet, card::CardRegistry};
use clelie_providers::traits::ProviderError;
use clelie_router::{
    engine::{PolymorphicInnerLoop, RouterError, SessionMemory},
    team::run_crew,
};
use clelie_sensors::goal::SensorSuite;
use clelie_trace::{EventSink, TraceEvent};
use clelie_world::v2;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

// Only explicit team messages belong in the game. Never collect reasoning or raw tool output.
#[derive(serde::Serialize)]
pub struct Exchange {
    from: String,
    to: String,
    action: String,
    message: String,
}

#[derive(Default)]
pub struct Progress {
    active: Mutex<String>,
    work: Work,
    round: usize,
    usage: Option<Arc<crate::usage::WorldUsage>>,
    contributors: Mutex<Vec<String>>,
    exchanges: Option<Mutex<Vec<Exchange>>>,
}

impl Progress {
    pub fn track(mut self, usage: &Arc<crate::usage::WorldUsage>, work: Work) -> Arc<Self> {
        self.usage = Some(usage.clone());
        self.work = work;
        Arc::new(self)
    }

    pub fn next(round: &mut usize) -> Self {
        let progress = Self {
            round: *round,
            ..Self::default()
        };
        *round = round.wrapping_add(1);
        progress
    }

    pub fn for_chat(round: &mut usize) -> Self {
        Self {
            exchanges: Some(Mutex::default()),
            ..Self::next(round)
        }
    }

    pub fn take_exchanges(&self) -> Vec<Exchange> {
        self.exchanges
            .as_ref()
            .map(|v| std::mem::take(&mut *v.lock().unwrap()))
            .unwrap_or_default()
    }

    pub fn status(&self) -> String {
        self.active.lock().unwrap().clone()
    }
}

// A worker can hold on to Progress after a pass ends. Keep the meter ticket
// on the live run only, so cancellation and timeout also stop the clock.
struct RunProgress {
    progress: Arc<Progress>,
    ticket: Option<crate::usage::Ticket>,
}
impl EventSink for RunProgress {
    fn on_inference_retry(&self, card: &str, reason: &str) {
        self.progress.provider_note(card, "retry", reason);
    }

    fn on_stream_delta(&self, card_id: &str, delta: &str, is_thinking: bool) {
        if let Some(ticket) = &self.ticket {
            let public = if !is_thinking && self.progress.work.shared() {
                delta
            } else {
                ""
            };
            ticket.streaming(card_id, is_thinking, public);
        }
    }

    fn on_event(&self, event: &TraceEvent) {
        if let Some(ticket) = &self.ticket {
            ticket.observe(event);
        }
        self.progress.observe(event);
    }
}

impl Progress {
    fn provider_note(&self, card: &str, action: &str, reason: &str) {
        if self.work.shared() || matches!(self.work, Work::Design(_)) {
            if let Some(usage) = &self.usage {
                usage.crew.note(&self.work, card, "", action, reason);
            }
        }
    }

    fn observe(&self, event: &TraceEvent) {
        match event {
            TraceEvent::ThinkingStarted { card_id, turn, .. } => {
                *self.active.lock().unwrap() = format!("{card_id} · turn {turn}");
            }
            TraceEvent::RunFinished { success: false, final_card, stop_reason: Some(reason), .. }
                if reason.starts_with("DeepSeek unavailable · ") =>
            {
                self.provider_note(final_card, "unavailable", reason);
            }
            TraceEvent::ModelTurn { card_id, .. } => {
                let mut ids = self.contributors.lock().unwrap();
                if !ids.contains(card_id) {
                    ids.push(card_id.clone());
                }
            }
            TraceEvent::Collaboration {
                from_card,
                to_card,
                action,
                message,
                ..
            } if matches!(
                action.as_str(),
                "ask" | "handoff" | "reply" | "contribution" | "unavailable"
            ) =>
            {
                if action == "unavailable" {
                    self.contributors
                        .lock()
                        .unwrap()
                        .retain(|id| id != from_card);
                }
                if let Some(usage) = self.usage.as_ref().filter(|_| self.work.shared()) {
                    usage
                        .crew
                        .note(&self.work, from_card, to_card, action, message);
                }
                if let Some(log) = &self.exchanges {
                    log.lock().unwrap().push(Exchange {
                        from: from_card.clone(),
                        to: to_card.clone(),
                        action: action.clone(),
                        message: message.clone(),
                    });
                }
            }
            _ => {}
        }
    }
}

pub struct Answer {
    pub(crate) question: v2::Question,
    pub author: String,
    pub(crate) peers: Vec<String>,
    pub text: String,
}

impl Answer {
    pub fn publish_if_current(self, dir: &Path) -> Result<Option<u64>> {
        self.question
            .publish_if_current(dir, self.author, self.peers, &self.text)
    }

    pub fn publish(self, dir: &Path) -> Result<u64> {
        self.question
            .publish(dir, self.author, self.peers, &self.text)
    }
}

pub fn engine(registry: CardRegistry, dir: &Path, traces: &Path) -> PolymorphicInnerLoop {
    PolymorphicInnerLoop::new(registry, dir, traces, CapabilitySet::default())
        .without_env_snapshot()
        .without_model_escalation()
}

pub async fn ask(
    engine: PolymorphicInnerLoop,
    models: &[String],
    question: v2::Question,
    progress: Arc<Progress>,
) -> Result<Answer> {
    let (author, peers, text) = discuss(engine, models, &question.prompt, progress).await?;
    Ok(Answer {
        question,
        author,
        peers,
        text,
    })
}

/// Only a failed model response can be delegated. Configuration, journal,
/// policy and transport errors must still stop a Studio submission.
#[derive(Debug)]
pub struct Unavailable(Option<clelie_providers::deepseek::Failure>);

impl Unavailable {
    // Only provider-authored safe summaries may cross the Studio pipe.
    pub fn diagnostic(&self) -> Option<String> {
        self.0.as_ref().map(ToString::to_string)
    }
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(failure) => write!(f, "{failure}"),
            None => f.write_str("Model unavailable"),
        }
    }
}
impl std::error::Error for Unavailable {}

pub async fn discuss(
    engine: PolymorphicInnerLoop,
    models: &[String],
    prompt: &str,
    progress: Arc<Progress>,
) -> Result<(String, Vec<String>, String)> {
    ensure!(!models.is_empty(), "Select a model first.");
    let engine = engine.with_event_sink(Arc::new(RunProgress {
        ticket: progress
            .usage
            .as_ref()
            .map(|u| u.begin(progress.work.clone())),
        progress: progress.clone(),
    }));
    let result = run_crew(
        &engine,
        &mut SessionMemory::new(),
        prompt,
        models,
        &SensorSuite::new(),
        &|_, _| {},
        progress.round,
    )
    .await;
    // Never expose raw provider bodies or request URLs in a shared feed.
    let unavailable = |message: String| anyhow::Error::new(Unavailable(None)).context(message);
    let out = match result {
        Ok(out) => out,
        Err(RouterError::Provider(ProviderError::DeepSeek(failure))) => {
            return Err(anyhow::Error::new(Unavailable(Some(failure))))
        }
        Err(RouterError::Provider(ProviderError::ApiError { status, .. })) => {
            return Err(unavailable(format!(
                "Model service returned HTTP {status}. Check the selected account."
            )))
        }
        Err(RouterError::Provider(ProviderError::Http(_) | ProviderError::Parse(_))) => {
            return Err(unavailable(
                "Model connection or response failed. Check the provider and retry.".into(),
            ))
        }
        Err(e @ (RouterError::Provider(_) | RouterError::MissingProvider(_))) => {
            return Err(unavailable(e.to_string()))
        }
        Err(e) => return Err(e.into()),
    };
    if !out.success || out.final_response.trim().is_empty() {
        return Err(unavailable("No complete answer received.".into()));
    }
    if let Some(usage) = &progress.usage {
        usage
            .crew
            .output(&progress.work, &out.final_card_id, &out.final_response);
    }
    let mut peers = progress.contributors.lock().unwrap().clone();
    peers.retain(|id| id != &out.final_card_id);
    Ok((out.final_card_id, peers, out.final_response))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::WorldUsage;
    use clelie_core::card::EditGrammar;
    use serde_json::json;

    fn start(usage: &Arc<WorldUsage>, work: Work) -> RunProgress {
        let sink = RunProgress {
            ticket: Some(usage.begin(work.clone())),
            progress: Progress::default().track(usage, work),
        };
        sink.on_event(&TraceEvent::ThinkingStarted {
            context: Default::default(),
            card_id: "pilot".into(),
            model: "test".into(),
            turn: 1,
            edit_grammar: EditGrammar::Hashline,
            estimated_context_tokens: 90,
            compaction_threshold_tokens: 800,
            offered_peers: vec![],
        });
        sink
    }

    #[tokio::test]
    async fn crew_tracks_overlapping_calls_and_only_streams_public_output() {
        let usage = Arc::new(WorldUsage::default());
        let task = start(&usage, Work::Task(5));
        task.on_stream_delta("pilot", "hidden", true);
        task.on_stream_delta("pilot", "Draft answer", false);
        let dm = start(&usage, Work::Direct);
        dm.on_stream_delta("pilot", "private", false);
        let state = usage.crew.changes(None).await;
        assert_eq!(state["active"].as_array().unwrap().len(), 2);
        assert_eq!(state["active"][1]["draft"], "Draft answer");
        assert!(!state.to_string().contains("private"));
        assert!(!state.to_string().contains("hidden"));
        drop(dm);
        assert_eq!(usage.snapshot()["session"]["waiting"], json!(["pilot"]));
        assert!(!usage.snapshot().to_string().contains("Draft answer"));
        let state = usage.crew.changes(state["revision"].as_u64()).await;
        assert_eq!(state["active"][0]["work"], "Task #5");
        assert_eq!(state["active"][0]["phase"], "Writing");
        drop(task);
        let state = usage.crew.changes(state["revision"].as_u64()).await;
        assert_eq!(state["active"], json!([]));
        assert_eq!(usage.snapshot()["session"]["waiting"], json!([]));
    }

    #[tokio::test]
    async fn live_log_replays_only_new_public_messages_and_omits_unrelated_fields() {
        let usage = Arc::new(WorldUsage::default());
        let crew = &usage.crew;
        for i in 0..46 {
            crew.output(&Work::Group, "pilot", &format!("Reply {i}"));
        }
        let initial = crew.changes(None).await;
        assert_eq!(initial["notes"].as_array().unwrap().len(), 40);
        crew.output(&Work::Direct, "pilot", "private");
        let design = Work::Design("Review".into());
        crew.output(&design, "pilot", r#"{"edits":[{"replace":"private"}]}"#);
        crew.output(
            &design,
            "peer",
            r#"{"approve":false,"finding":"Check fog","notes":"private"}"#,
        );
        let update = crew.changes(initial["revision"].as_u64()).await;
        assert_eq!(update["notes"].as_array().unwrap().len(), 2);
        assert_eq!(update["notes"][1]["message"], "Check fog");
        assert!(!update.to_string().contains("private"));
    }

    #[tokio::test]
    async fn owner_proposals_replay_complete_literal_pairs_without_model_metadata() {
        let usage = Arc::new(WorldUsage::default());
        let crew = &usage.crew;
        let code = "a".repeat(8500);
        let edits = json!([
            {"find":"<em>before</em>","replace":code},
            {"find":"remove this","replace":""}
        ]);
        let mut proposal = json!({"edits":edits,"prompt":"private"});
        proposal["edits"][0]["notes"] = json!("private");
        let work = Work::Design("Task #5".into());
        crew.output(
            &work,
            "author",
            &format!("{}json\n{proposal}\n{}", "\x60\x60\x60", "\x60\x60\x60"),
        );
        let feed = crew.changes(None).await;
        assert_eq!(feed["notes"][0]["message"], "2 proposed edits");
        assert_eq!(feed["notes"][0]["edits"], edits);
        assert!(!feed.to_string().contains("private"));
        assert!(!usage.snapshot().to_string().contains("<em>"));
        crew.output(
            &work,
            "author",
            &json!({"edits":[{"find":"x","replace":"a".repeat(9000)}]}).to_string(),
        );
        let update = crew.changes(feed["revision"].as_u64()).await;
        assert!(update["notes"][0].get("edits").is_none());
    }
}

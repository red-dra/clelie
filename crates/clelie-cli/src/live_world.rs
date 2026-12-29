//! Use the regular discussion router without CLI history, file tools or shell grants.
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
    round: usize,
    usage: Option<Arc<crate::usage::WorldUsage>>,
    contributors: Mutex<Vec<String>>,
    exchanges: Option<Mutex<Vec<Exchange>>>,
}

impl Progress {
    pub fn track(mut self, usage: &Arc<crate::usage::WorldUsage>) -> Arc<Self> {
        self.usage = Some(usage.clone());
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
    fn on_event(&self, event: &TraceEvent) {
        if let Some(ticket) = &self.ticket {
            ticket.observe(event);
        }
        self.progress.observe(event);
    }
}

impl Progress {
    fn observe(&self, event: &TraceEvent) {
        match event {
            TraceEvent::ThinkingStarted { card_id, turn, .. } => {
                *self.active.lock().unwrap() = format!("{card_id} · turn {turn}");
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
    question: v2::Question,
    pub author: String,
    peers: Vec<String>,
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
pub struct Unavailable;

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Model unavailable")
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
        ticket: progress.usage.as_ref().map(|u| u.begin()),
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
    let unavailable = |message: String| anyhow::Error::new(Unavailable).context(message);
    let out = match result {
        Ok(out) => out,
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
    let mut peers = progress.contributors.lock().unwrap().clone();
    peers.retain(|id| id != &out.final_card_id);
    Ok((out.final_card_id, peers, out.final_response))
}

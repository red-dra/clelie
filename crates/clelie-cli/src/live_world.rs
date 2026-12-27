//! Use the regular discussion router without chat history, file tools or shell grants.
use anyhow::{ensure, Result};
use clelie_core::{capability::CapabilitySet, card::CardRegistry};
use clelie_providers::traits::ProviderError;
use clelie_router::{
    engine::{PolymorphicInnerLoop, RouterError, SessionMemory},
    team::run_discussion,
};
use clelie_sensors::goal::SensorSuite;
use clelie_trace::{EventSink, TraceEvent};
use clelie_world::v2;
use std::{path::Path, sync::{Arc, Mutex}};

#[derive(Default)]
pub struct Progress {
    active: Mutex<String>,
    contributors: Mutex<Vec<String>>,
}

impl Progress {
    pub fn status(&self) -> String {
        self.active.lock().unwrap().clone()
    }
}

impl EventSink for Progress {
    fn on_event(&self, event: &TraceEvent) {
        match event {
            TraceEvent::ThinkingStarted { card_id, turn, .. } => {
                *self.active.lock().unwrap() = format!("{card_id} · turn {turn}");
            }
            TraceEvent::ModelTurn { card_id, .. } => {
                let mut ids = self.contributors.lock().unwrap();
                if !ids.contains(card_id) { ids.push(card_id.clone()); }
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
    pub fn publish(self, dir: &Path) -> Result<u64> {
        self.question.publish(dir, self.author, self.peers, &self.text)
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
    ensure!(!models.is_empty(), "Select a model first.");
    let engine = engine.with_event_sink(progress.clone());
    let result = run_discussion(&engine, &mut SessionMemory::new(), &question.prompt,
        models, &SensorSuite::new(), &|_, _| {}).await;
    // Never expose raw provider bodies or request URLs in a shared feed.
    let out = match result {
        Ok(out) => out,
        Err(RouterError::Provider(ProviderError::ApiError { status, .. })) =>
            anyhow::bail!("Model service returned HTTP {status}. Check the selected account."),
        Err(RouterError::Provider(ProviderError::Http(_) | ProviderError::Parse(_))) =>
            anyhow::bail!("Model connection or response failed. Check the provider and retry."),
        Err(e) => return Err(e.into()),
    };
    ensure!(out.success && !out.final_response.trim().is_empty(), "No complete answer received.");
    let mut peers = progress.contributors.lock().unwrap().clone();
    peers.retain(|id| id != &out.final_card_id);
    Ok(Answer { question, author: out.final_card_id, peers, text: out.final_response })
}

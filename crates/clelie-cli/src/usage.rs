//! The terminal and Walk 3D count the same provider events. Never store model text here.
use clelie_core::message::TokenUsage;
use clelie_trace::TraceEvent;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Default, serde::Serialize)]
pub(crate) struct Meter {
    pub(crate) turns: usize,
    pub(crate) missing: usize,
    // Some managed tool turns report an output count without input usage.
    pub(crate) missing_input: usize,
    pub(crate) tokens: TokenUsage,
    pub(crate) calls: usize,
    pub(crate) context: usize,
    pub(crate) threshold: usize,
}

impl Meter {
    fn record(&mut self, usage: &TokenUsage, calls: usize) {
        self.turns += 1;
        self.calls += calls;
        self.missing_input += usize::from(usage.input_tokens == 0);
        self.missing += usize::from(usage.input_tokens == 0 && usage.output_tokens == 0);
        self.tokens.input_tokens += usage.input_tokens;
        self.tokens.output_tokens += usage.output_tokens;
        self.tokens.cached_input_tokens += usage.cached_input_tokens;
    }

    pub(crate) fn total_tokens(&self) -> usize {
        self.tokens.input_tokens + self.tokens.output_tokens
    }

    pub(crate) fn count(&self, n: usize) -> String {
        self.format_count(n, self.missing_input)
    }

    pub(crate) fn output_count(&self) -> String {
        self.format_count(self.tokens.output_tokens, self.missing)
    }

    fn format_count(&self, n: usize, missing: usize) -> String {
        if missing == self.turns && n == 0 {
            "—".into()
        } else if missing > 0 {
            format!("{n}+")
        } else {
            n.to_string()
        }
    }
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Summary {
    pub(crate) total: Meter,
    pub(crate) waiting: BTreeSet<String>,
    pub(crate) agents: BTreeMap<String, Meter>,
    pub(crate) failed: usize,
    pub(crate) blocked: usize,
    pub(crate) skills: BTreeMap<String, usize>,
    pub(crate) checks: usize,
    pub(crate) passed: usize,
}

impl Summary {
    pub(crate) fn observe(&mut self, event: &TraceEvent) {
        match event {
            TraceEvent::ThinkingStarted {
                card_id,
                estimated_context_tokens,
                compaction_threshold_tokens,
                ..
            } => {
                self.waiting.insert(card_id.clone());
                let agent = self.agents.entry(card_id.clone()).or_default();
                agent.context = *estimated_context_tokens;
                agent.threshold = *compaction_threshold_tokens;
            }
            TraceEvent::ModelTurn {
                card_id,
                usage,
                tool_calls,
                ..
            } => {
                self.waiting.remove(card_id);
                self.total.record(usage, *tool_calls);
                self.agents
                    .entry(card_id.clone())
                    .or_default()
                    .record(usage, *tool_calls);
            }
            TraceEvent::Collaboration {
                action, from_card, ..
            } if action == "unavailable" => {
                self.waiting.remove(from_card);
            }
            TraceEvent::RunFinished { .. } => self.waiting.clear(),
            TraceEvent::ToolExecuted {
                tool_name,
                ok,
                arguments,
                ..
            } => {
                let skill = arguments
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(Path::new)
                    .filter(|p| *ok && tool_name == "read_file" && p.ends_with("SKILL.md"))
                    .map(|p| {
                        p.parent()
                            .and_then(Path::file_name)
                            .and_then(|s| s.to_str())
                            .unwrap_or("SKILL.md")
                    });
                self.failed += usize::from(!ok);
                if let Some(name) = skill {
                    *self.skills.entry(name.to_owned()).or_default() += 1;
                }
            }
            TraceEvent::SecurityBlocked { .. } => {
                self.blocked += 1;
            }
            TraceEvent::SensorChecked { verdict, .. } => {
                self.checks += 1;
                self.passed += usize::from(verdict.passed());
            }
            _ => {}
        }
    }
}

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Chat, character creation and task passes can overlap. Keep the newest
/// request separate while continuing to count every turn in the host session.
#[derive(Default)]
pub(crate) struct WorldUsage {
    totals: Mutex<WorldTotals>,
    pub crew: crate::crew_feed::CrewFeed,
}

#[derive(Default)]
struct WorldTotals {
    session: Summary,
    request: Summary,
    serial: usize,
    running: usize,
    busy_since: Option<Instant>,
    elapsed: Duration,
    started: Option<Instant>,
    last_duration: Duration,
    phase: &'static str,
    owner: String,
}

pub(crate) struct Ticket {
    usage: Arc<WorldUsage>,
    serial: usize,
    work: crate::crew_feed::Work,
}

impl WorldUsage {
    pub fn begin(self: &Arc<Self>, work: crate::crew_feed::Work) -> Ticket {
        let mut s = self.totals.lock().unwrap();
        let now = Instant::now();
        s.busy_since.get_or_insert(now);
        s.running += 1;
        s.serial += 1;
        s.request = Summary::default();
        s.started = Some(now);
        s.phase = "Starting";
        s.owner.clear();
        Ticket {
            usage: self.clone(),
            serial: s.serial,
            work,
        }
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let s = self.totals.lock().unwrap();
        serde_json::json!({
            "session": s.session, "request": s.request,
            "elapsed": (s.elapsed + s.busy_since.map(|t| t.elapsed()).unwrap_or_default()).as_secs(),
            "duration": s.started.map(|t| t.elapsed()).unwrap_or(s.last_duration).as_secs(),
            "phase": s.phase, "owner": s.owner, "running": s.running,
        })
    }
}

impl Ticket {
    pub fn streaming(&self, card_id: &str, thinking: bool, public: &str) {
        self.usage
            .crew
            .streaming(self.serial, card_id, thinking, public);
    }

    pub fn observe(&self, event: &TraceEvent) {
        let mut s = self.usage.totals.lock().unwrap();
        let crew = &self.usage.crew;
        match event {
            TraceEvent::ThinkingStarted { card_id, .. } => {
                crew.start(self.serial, card_id, &self.work)
            }
            TraceEvent::ModelTurn { card_id, .. } => crew.finish(self.serial, Some(card_id)),
            TraceEvent::Collaboration {
                from_card, action, ..
            } if action == "unavailable" => crew.finish(self.serial, Some(from_card)),
            TraceEvent::RunFinished { .. } => crew.finish(self.serial, None),
            _ => {}
        }
        s.session.observe(event);
        s.session.waiting = crew.waiting();
        if self.serial != s.serial {
            return;
        }
        s.request.observe(event);
        match event {
            TraceEvent::ThinkingStarted { card_id, .. } => {
                s.phase = "Thinking";
                s.owner.clone_from(card_id);
            }
            TraceEvent::ModelTurn { card_id, .. } => {
                s.phase = "Working";
                s.owner.clone_from(card_id);
            }
            TraceEvent::RunFinished { success, .. } => {
                s.phase = if *success { "Complete" } else { "Stopped" };
            }
            _ => {}
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut s = self.usage.totals.lock().unwrap();
        self.usage.crew.finish(self.serial, None);
        s.session.waiting = self.usage.crew.waiting();
        s.running -= 1;
        if s.running == 0 {
            if let Some(started) = s.busy_since.take() {
                s.elapsed += started.elapsed();
            }
        }
        if self.serial == s.serial {
            s.last_duration = s.started.take().unwrap().elapsed();
            s.request.waiting.clear();
            s.owner.clear();
            if s.phase != "Complete" {
                s.phase = "Stopped";
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clelie_core::{card::EditGrammar, message::ContentBlock};

    fn turn(card: &str, usage: TokenUsage) -> TraceEvent {
        TraceEvent::ModelTurn {
            turn: 1,
            card_id: card.into(),
            model: card.into(),
            edit_grammar: EditGrammar::Hashline,
            tool_calls: 0,
            content: vec![ContentBlock::Text {
                text: "not usage".into(),
            }],
            usage,
        }
    }

    #[test]
    fn output_without_input_is_only_a_lower_bound() {
        let mut meter = Meter::default();
        meter.record(&TokenUsage { output_tokens: 30, ..Default::default() }, 1);
        assert_eq!(meter.missing_input, 1);
        assert_eq!(meter.count(meter.total_tokens()), "30+");
        assert_eq!(meter.count(meter.tokens.input_tokens), "—");
        assert_eq!(meter.output_count(), "30");
    }

    #[test]
    fn overlapping_world_work_is_counted_once_and_never_leaks_text() {
        let usage = Arc::new(WorldUsage::default());
        let task = usage.begin(Default::default());
        let chat = usage.begin(Default::default());
        let tokens = TokenUsage {
            input_tokens: 80,
            cached_input_tokens: 25,
            output_tokens: 20,
        };
        chat.observe(&turn("chat", tokens));
        task.observe(&turn("task", TokenUsage::default()));
        drop(chat);
        let data = usage.snapshot();
        assert_eq!(data["running"], 1);
        assert_eq!(data["session"]["total"]["turns"], 2);
        assert_eq!(data["request"]["total"]["turns"], 1);
        assert!(data["request"]["agents"].get("task").is_none());
        assert!(!data.to_string().contains("not usage"));
        drop(task);
        let state = usage.totals.lock().unwrap();
        assert_eq!(state.running, 0);
        assert_eq!(
            state
                .session
                .total
                .count(state.session.total.total_tokens()),
            "100+"
        );
        assert_eq!(state.session.agents["task"].count(0), "—");
    }
}

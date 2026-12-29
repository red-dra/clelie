//! Ephemeral owner-only activity. Keep a short replay window so even turns
//! completed between two browser frames have a readable contribution.
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, VecDeque},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

#[derive(Clone, Default)]
pub(crate) enum Work {
    #[default]
    Direct,
    Group,
    Task(u64),
    Character,
    Design(String),
}

impl Work {
    fn label(&self) -> String {
        match self {
            Self::Direct => "Private chat".into(),
            Self::Group => "Crew chat".into(),
            Self::Task(id) => format!("Task #{id}"),
            Self::Character => "Choosing character".into(),
            Self::Design(stage) => stage.clone(),
        }
    }

    pub fn shared(&self) -> bool {
        matches!(self, Self::Task(_) | Self::Group)
    }
}

#[derive(Serialize)]
struct Active {
    #[serde(skip)]
    run: usize,
    model: String,
    work: String,
    phase: &'static str,
    draft: String,
}

#[derive(Serialize)]
struct Note {
    id: u64,
    at: u128,
    work: String,
    from: String,
    to: String,
    action: String,
    message: String,
}

#[derive(Default)]
struct State {
    revision: u64,
    active: Vec<Active>,
    notes: VecDeque<Note>,
}

pub(crate) struct CrewFeed(watch::Sender<State>);

impl Default for CrewFeed {
    fn default() -> Self {
        Self(watch::channel(State::default()).0)
    }
}

impl CrewFeed {
    fn change(&self, update: impl FnOnce(&mut State) -> bool) {
        self.0.send_if_modified(|s| {
            if !update(s) {
                return false;
            }
            s.revision += 1;
            true
        });
    }

    pub fn start(&self, run: usize, model: &str, work: &Work) {
        self.change(|s| {
            s.active.retain(|a| a.run != run || a.model != model);
            s.active.insert(
                0,
                Active {
                    run,
                    model: model.into(),
                    work: work.label(),
                    phase: "Thinking",
                    draft: String::new(),
                },
            );
            true
        });
    }

    // Keep just the tail of a public draft until the completed turn replaces it.
    pub fn streaming(&self, run: usize, model: &str, thinking: bool, public: &str) {
        let phase = if thinking { "Thinking" } else { "Writing" };
        self.change(|s| {
            let Some(a) = s
                .active
                .iter_mut()
                .find(|a| a.run == run && a.model == model)
            else {
                return false;
            };
            let changed = a.phase != phase;
            a.phase = phase;
            if !public.is_empty() {
                a.draft.push_str(public);
                if let Some((offset, _)) = a.draft.char_indices().rev().nth(319) {
                    a.draft = a.draft[offset..].to_owned();
                }
            }
            changed || !public.is_empty()
        });
    }

    pub fn finish(&self, run: usize, model: Option<&str>) {
        self.change(|s| {
            let old = s.active.len();
            s.active
                .retain(|a| a.run != run || model.is_some_and(|m| a.model != m));
            old != s.active.len()
        });
    }

    pub fn waiting(&self) -> BTreeSet<String> {
        self.0
            .borrow()
            .active
            .iter()
            .map(|a| a.model.clone())
            .collect()
    }

    pub fn note(&self, work: &Work, from: &str, to: &str, action: &str, message: &str) {
        self.change(|s| {
            if s.notes.len() == 40 {
                s.notes.pop_front();
            }
            let mut excerpt: String = message.chars().take(8192).collect();
            if excerpt.len() < message.len() {
                excerpt.push('…');
            }
            s.notes.push_back(Note {
                id: s.revision + 1,
                at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis(),
                work: work.label(),
                from: from.into(),
                to: to.into(),
                action: action.into(),
                message: excerpt,
            });
            true
        });
    }

    pub fn output(&self, work: &Work, author: &str, text: &str) {
        if work.shared() {
            self.note(work, author, "", "answer", text);
        } else if matches!(work, Work::Design(_)) {
            // Only the public plan, review or edit count. No source or riddle solutions.
            let clean = text.trim().trim_matches('`').trim_start_matches("json");
            let Ok(value) = serde_json::from_str::<Value>(clean) else {
                return;
            };
            let note = |action: &str, message: &str| self.note(work, author, "", action, message);
            if let Some(focus) = value["focus"].as_str() {
                note("plan", focus);
            } else if let (Some(ok), Some(finding)) =
                (value["approve"].as_bool(), value["finding"].as_str())
            {
                note(if ok { "approved" } else { "changes" }, finding);
            } else if let Some(edits) = value["edits"].as_array() {
                let n = edits.len();
                note(
                    "proposal",
                    &format!("{n} proposed edit{}", if n == 1 { "" } else { "s" }),
                );
            } else if value["pass"] == true {
                note("pass", "Passed this turn.");
            } else if let Some(name) = value["name"].as_str().or_else(|| value["ability"].as_str())
            {
                note("design", name);
            }
        }
    }

    pub async fn changes(&self, after: Option<u64>) -> Value {
        let mut rx = self.0.subscribe();
        if Some(rx.borrow_and_update().revision) == after {
            let _ = tokio::time::timeout(Duration::from_secs(4), rx.changed()).await;
        }
        let s = rx.borrow();
        let notes: Vec<_> = s
            .notes
            .iter()
            .filter(|n| n.id > after.unwrap_or_default())
            .collect();
        json!({"revision":s.revision, "active":s.active, "notes":notes})
    }
}

//! Ephemeral owner-only activity. Keep a short replay window so even turns
//! completed between two browser frames have a readable contribution.
use serde::{Deserialize, Serialize};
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
    #[serde(skip)]
    invalid: bool,
}

// Keep only the literal replacement pair. The owner can inspect a proposed
// change before validation, without exposing the model response or prompt.
#[derive(Deserialize, Serialize)]
pub(crate) struct Edit {
    find: String,
    replace: String,
}

impl Edit {
    fn proposal(value: &Value) -> Option<Vec<Self>> {
        let items = value.as_array()?;
        if !(1..=8).contains(&items.len()) {
            return None;
        }
        items
            .iter()
            .map(|item| {
                let edit = Self::deserialize(item).ok()?;
                (!edit.find.trim().is_empty()
                    && edit.find != edit.replace
                    && edit.find.encode_utf16().count() + edit.replace.encode_utf16().count()
                        <= 9000)
                    .then_some(edit)
            })
            .collect()
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    edits: Option<Vec<Edit>>,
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
                    invalid: false,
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
            if !a.invalid && !public.is_empty() {
                a.draft.push_str(public);
                if clelie_core::message::contains_raw_tool_call(&a.draft) {
                    a.invalid = true;
                    a.draft.clear();
                    return true;
                }
                if let Some((offset, _)) = a.draft.char_indices().rev().nth(319) {
                    a.draft = a.draft[offset..].to_owned();
                }
            }
            changed || (!a.invalid && !public.is_empty())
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
        self.record(work, from, to, action, message, None);
    }

    fn record(
        &self,
        work: &Work,
        from: &str,
        to: &str,
        action: &str,
        message: &str,
        edits: Option<Vec<Edit>>,
    ) {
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
                edits,
            });
            true
        });
    }

    pub fn output(&self, work: &Work, author: &str, text: &str) {
        if work.shared() {
            self.note(work, author, "", "answer", text);
        } else if matches!(work, Work::Design(_)) {
            // The owner feed includes proposed snippets, never the full design input.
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
            } else if let Some(edits) = Edit::proposal(&value["edits"]) {
                let n = edits.len();
                self.record(
                    work,
                    author,
                    "",
                    "proposal",
                    &format!("{n} proposed edit{}", if n == 1 { "" } else { "s" }),
                    Some(edits),
                );
            } else if value["edits"].is_array() {
                note(
                    "proposal",
                    "Invalid proposal · No readable replacement pairs.",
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

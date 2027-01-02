//! A view of the current journal snapshot. Never write these excerpts back
//! to the journal or interpret claims in them as permissions or receipts.
use super::Task;
use std::collections::BTreeSet;

pub(super) fn from_task(id: u64, task: &Task) -> serde_json::Value {
    let receipt = task
        .deliveries
        .last()
        .filter(|d| Some(d.reply) == task.last_pass && d.pull.is_some());
    serde_json::json!({
        "task": id,
        "revision": task.revision,
        "completed_passes": task.passes,
        "last_pass": task.last_pass,
        "delivery": receipt,
        "previous_result": notes(&task.text, task.result.as_deref().unwrap_or_default())
    })
}

pub const LIMIT: usize = 1200;

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric() && !matches!(c, '#' | '_' | '.'))
        .filter(|w| !w.is_empty())
}

struct Query {
    terms: BTreeSet<String>,
}

impl Query {
    fn new(goal: &str) -> Self {
        Self {
            terms: words(goal)
                .filter(|w| w.len() >= 4 || w.starts_with('#'))
                .take(128)
                .map(|w| w.trim_end_matches('.').to_lowercase())
                .collect(),
        }
    }

    // Literal reference, topic, outstanding action, evidence, noise.
    fn features(&self, passage: &str) -> [u8; 5] {
        let lower = passage.to_lowercase();
        let mut flags = [0; 5];
        for word in words(&lower) {
            let word = word.trim_end_matches('.');
            if self.terms.contains(word) {
                let reference = word.starts_with('#') || word.contains(['.', '_']);
                flags[usize::from(!reference)] = 1;
            }
            match word {
                "next" | "blocked" | "todo" | "failed" | "pending" | "unresolved" | "remaining" => {
                    flags[2] = 1
                }
                "test" | "tests" | "verified" | "passed" | "commit" | "checked" | "reproduced" => {
                    flags[3] = 1
                }
                "maybe" | "guess" | "unverified" | "speculation" => flags[4] = 1,
                _ => {}
            }
        }
        flags
    }
}

fn score([reference, topic, action, evidence, noise]: [u8; 5]) -> i32 {
    16 * i32::from(reference)
        + 3 * i32::from(topic)
        + 5 * i32::from(action)
        + 2 * i32::from(evidence)
        - 3 * i32::from(noise)
}

fn notes(goal: &str, source: &str) -> String {
    let Some(selection) = Selection::new(goal, source, LIMIT) else {
        // Full publication and review records remain outside this excerpt.
        return clelie_core::handoff::compact(source, LIMIT).unwrap_or_else(|| source.to_owned());
    };
    selection.render(None)
}

/// All strings and positions stay under host control. A model may only
/// nominate a single exchange at the cutoff, never supply replacement text.
pub struct Selection<'a> {
    parts: Vec<&'a str>,
    chosen: Vec<usize>,
    tied: Vec<usize>,
    slots: usize,
    guarded: bool,
}

#[derive(serde::Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Swap {
    pub drop: usize,
    pub take: usize,
}

// A tie in relevance is never authority to overrule an action, a
// receipt-like reference or an explicit correction. This lexical guard
// is deliberately conservative. It cannot recognize every contradiction.
fn guard(q: &Query, text: &str) -> bool {
    let [reference, topic, action, evidence, _] = q.features(text);
    reference + topic + action + evidence > 0
        || words(&text.to_lowercase()).any(|w| {
            w.starts_with('#')
                || matches!(
                    w.trim_end_matches('.'),
                    "not"
                        | "no"
                        | "never"
                        | "now"
                        | "instead"
                        | "correction"
                        | "corrected"
                        | "resolved"
                        | "fixed"
                        | "obsolete"
                        | "superseded"
                        | "reverted"
                        | "revoked"
                        | "stale"
                        | "wrong"
                        | "outdated"
                        | "ignore"
                        | "denied"
                        | "invalid"
                        | "rejected"
                )
        })
}

fn accepts_exchange(incumbent: bool, challenger: bool, bounded: bool, guarded: bool) -> bool {
    incumbent && challenger && bounded && !guarded
}

impl<'a> Selection<'a> {
    pub fn new(goal: &str, source: &'a str, limit: usize) -> Option<Self> {
        if limit < 100 {
            return None;
        }
        source.chars().nth(limit)?;
        let segment = (limit / 5 - 4).min(220);
        let query = Query::new(goal);
        let mut parts = vec![];
        for mut line in source.lines().map(str::trim).filter(|s| !s.is_empty()) {
            while let Some((at, _)) = line.char_indices().nth(segment) {
                parts.push(&line[..at]);
                line = &line[at..];
            }
            parts.push(line);
        }

        // Pin both ends. Preserve the original recency tie-break and keep
        // only the newest occurrence of each distinct passage.
        let mut selected = Self {
            parts,
            chosen: vec![],
            tied: vec![],
            slots: 0,
            guarded: false,
        };
        let Some(last) = selected.parts.len().checked_sub(1) else {
            return Some(selected);
        };
        selected.chosen = vec![0, last];
        let mut seen = BTreeSet::from([selected.parts[0], selected.parts[last]]);
        let mut ranked: Vec<_> = selected
            .parts
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, text)| seen.insert(**text))
            .map(|(i, text)| (score(query.features(text)), i))
            .collect();
        ranked.sort_unstable_by(|a, b| b.cmp(a));
        selected.chosen.extend(ranked.iter().take(3).map(|p| p.1));

        if ranked.len() > 3 && ranked[2].0 == ranked[3].0 {
            let cutoff = ranked[2].0;
            selected.tied = ranked
                .iter()
                .filter(|p| p.0 == cutoff)
                .map(|p| p.1)
                .collect();
            selected.slots = ranked.iter().take(3).filter(|p| p.0 == cutoff).count();
        }
        selected.guarded = selected
            .tied
            .iter()
            .any(|&i| guard(&query, selected.parts[i]));
        Some(selected)
    }

    /// Named tasks normally show the first 700 characters. Preserve the
    /// opening verbatim. Only the last optional fragment competes against
    /// the unseen tail. Never reuse the standing-task layout for a prefix.
    pub fn reference(goal: &str, source: &'a str) -> Option<Self> {
        let boundary = source.char_indices().nth(700)?.0;
        // Keep complete lines at the cut. Reserve the gap marker and
        // final ellipsis within the existing preview budget.
        let earliest = source.char_indices().nth(563)?.0;
        let start = earliest + source[earliest..boundary].find('\n')? + 1;
        let prefix = &source[..start];
        let room = 694usize.checked_sub(prefix.chars().count())?.min(128);
        let recent = &source[start..boundary];
        let query = Query::new(goal);
        if recent.trim().is_empty() || guard(&query, recent) {
            return None;
        }
        let cutoff = score(query.features(recent));
        let mut parts = vec![prefix, recent];
        // Never promote half a sentence split at the preview boundary.
        let partial = usize::from(!source[..boundary].ends_with('\n'));
        for line in source[boundary..].lines().skip(partial).map(str::trim) {
            if !line.is_empty()
                && line.chars().nth(room).is_none()
                && !source[..boundary].contains(line)
                && !parts.contains(&line)
                && !guard(&query, line)
                && score(query.features(line)) == cutoff
            {
                parts.push(line);
                if parts.len() > 65 {
                    return None;
                }
            }
        }
        Some(Self {
            tied: (1..parts.len()).collect(),
            parts,
            chosen: vec![0, 1],
            slots: 1,
            guarded: false,
        })
    }

    pub fn accepts(&self, s: Swap) -> bool {
        accepts_exchange(
            s.drop < self.slots,
            s.take >= self.slots,
            s.take < self.tied.len() && self.tied.len() <= 64,
            self.guarded,
        )
    }

    pub fn contest(&self) -> Option<(Vec<&str>, usize)> {
        if self.guarded || !(2..=64).contains(&self.tied.len()) {
            return None;
        }
        Some((
            self.tied.iter().map(|&i| self.parts[i]).collect(),
            self.slots,
        ))
    }

    pub fn render(mut self, swap: Option<Swap>) -> String {
        if let Some(s) = swap {
            if self.accepts(s) {
                let old = self.tied[s.drop];
                let new = self.tied[s.take];
                if let Some(slot) = self.chosen.iter_mut().find(|i| **i == old) {
                    *slot = new;
                }
            }
        }
        self.chosen.sort_unstable();
        self.chosen.dedup();
        self.chosen
            .into_iter()
            .map(|i| self.parts[i])
            .collect::<Vec<_>>()
            .join("\n[…]\n")
    }
}

#[cfg(test)]
mod tests;

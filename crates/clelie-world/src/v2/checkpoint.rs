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

const LIMIT: usize = 1200;
const SEGMENT: usize = 220;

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
    if source.chars().nth(LIMIT).is_none() {
        return source.to_owned();
    }
    let query = Query::new(goal);
    let mut parts = vec![];
    for mut line in source.lines().map(str::trim).filter(|s| !s.is_empty()) {
        while let Some((at, _)) = line.char_indices().nth(SEGMENT) {
            parts.push(&line[..at]);
            line = &line[at..];
        }
        parts.push(line);
    }
    if parts.is_empty() {
        return String::new();
    }

    // Pin the opening and next step. Select three distinct passages, favor
    // recent ties, then restore original order. Excerpts are never summaries.
    let last = parts.len() - 1;
    let mut chosen = vec![0, last];
    let mut ranked: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(i, part)| (score(query.features(part)), i))
        .collect();
    ranked.sort_unstable();
    for (_, i) in ranked.into_iter().rev() {
        if !chosen.iter().any(|&n| parts[n] == parts[i]) {
            chosen.push(i);
            if chosen.len() == 5 {
                break;
            }
        }
    }
    chosen.sort_unstable();
    chosen.dedup();
    chosen
        .into_iter()
        .map(|i| parts[i])
        .collect::<Vec<_>>()
        .join("\n[…]\n")
}

#[cfg(test)]
mod tests;

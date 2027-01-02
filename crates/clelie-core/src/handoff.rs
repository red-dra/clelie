//! Ephemeral public handoffs. Private transcripts and authoritative records
//! are outside this channel. No external provider sees the numeric signal.
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Deserialize)]
struct Channel {
    sender: BTreeMap<String, [f32; 4]>,
    receiver: [[f32; 4]; 6],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Change,
    Check,
    Risk,
    Next,
    Progress,
    Detail,
}
use Kind::*;

impl Kind {
    fn priority(self) -> u8 {
        match self {
            Risk => 0,
            Next => 1,
            Check => 2,
            Change => 3,
            Detail => 4,
            Progress => 5,
        }
    }
}

// Weight order is fixed by verification/train_handoff.py. Each sender sees
// one public line. The receiving classifier can only see its four bytes.
#[derive(Clone, Copy, Default)]
struct Signal([i8; 4]);

impl Channel {
    fn get() -> &'static Self {
        static NET: OnceLock<Channel> = OnceLock::new();
        NET.get_or_init(|| {
            serde_json::from_str(include_str!("handoff/weights.json"))
                .expect("embedded handoff weights")
        })
    }

    fn send(&self, line: &str) -> Signal {
        let mut h = [0f32; 4];
        let mut seen = Vec::with_capacity(10);
        for word in line
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|s| !s.is_empty())
            .take(10)
        {
            if let Some(w) = self.sender.get(word) {
                if seen.contains(&word) {
                    continue;
                }
                seen.push(word);
                for i in 0..4 {
                    h[i] += w[i];
                }
            }
        }
        Signal(h.map(|v| (127.0 * v.tanh()).round() as i8))
    }

    fn receive(&self, msg: Signal) -> Kind {
        let scores = self.receiver.map(|weights| {
            weights
                .into_iter()
                .zip(msg.0)
                .map(|(w, v)| w * f32::from(v) / 127.0)
                .sum::<f32>()
        });
        let Some((i, best)) = scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)) else {
            return Detail;
        };
        if scores
            .iter()
            .enumerate()
            .any(|(j, v)| j != i && best - v < 3.0)
        {
            return Detail;
        }
        [Change, Check, Risk, Next, Progress, Detail][i]
    }
}

fn heading(lower: &str) -> Kind {
    match lower.split_once(':').map(|(k, _)| k.trim()) {
        Some("changed" | "change" | "artifact") => Change,
        Some("tested" | "check" | "evidence" | "verified") => Check,
        Some("failed" | "blocked" | "blocker" | "risk" | "correction") => Risk,
        Some("next" | "todo" | "remaining") => Next,
        Some("progress") => Progress,
        _ => Detail,
    }
}

// The only wording eligible for omission. Names, commands, negations,
// numbers, results and free-form suffixes fail closed.
fn housekeeping(lower: &str) -> bool {
    let s = lower.strip_prefix("progress: ").unwrap_or(lower);
    let s = s.strip_suffix('.').unwrap_or(s);
    let Some(rest) = ["i am ", "we are ", "i will ", "we will "]
        .iter()
        .find_map(|p| s.strip_prefix(p))
    else {
        return false;
    };
    let Some((verb, object)) = rest.split_once(' ') else {
        return false;
    };
    matches!(
        verb,
        "checking"
            | "reading"
            | "reviewing"
            | "inspecting"
            | "check"
            | "read"
            | "review"
            | "inspect"
    ) && matches!(
        object,
        "the code"
            | "the details"
            | "the relevant files"
            | "the files"
            | "the source"
            | "the implementation"
    )
}

// Restrict the learned path to optional public narration. Tool results,
// quoted code and explicit team requests are never routed here.
fn may_omit(interior: bool, boilerplate: bool, progress: bool, protected: bool) -> bool {
    interior && boilerplate && progress && !protected
}

struct Line<'a> {
    text: &'a str,
    kind: Kind,
    keep: bool,
    optional: bool,
}

// Discard emphasis delimiters only around an unambiguous heading or a
// leading bold label. Keep punctuation, line order, links, inline code,
// list indentation and all the visible words. Never parse a partial line.
fn plain_label(text: &str) -> String {
    let (prefix, body) = text.strip_prefix("- ").map_or(("", text), |s| ("- ", s));
    let Some(rest) = body.strip_prefix("**") else {
        return text.to_owned();
    };
    let Some((label, tail)) = rest.split_once("**") else {
        return text.to_owned();
    };
    if label.is_empty()
        || label.len() > 96
        || !label
            .chars()
            .all(|c| c.is_alphanumeric() || " -/:()".contains(c))
        || !(tail.is_empty()
            || tail.starts_with(": ")
            || label.ends_with(':') && tail.starts_with(' '))
    {
        return text.to_owned();
    }
    format!("{prefix}{label}{tail}")
}

fn markdown(source: &str, budget: usize) -> Option<String> {
    if !(source.contains("\n## ") || source.contains("\n### ") || source.contains("**"))
        || source
            .lines()
            .any(|s| s.starts_with("    ") || s.starts_with(['\t', '|', '>']))
    {
        return None;
    }
    let visible: String = source.chars().take(budget).collect();
    let bytes = serde_json::to_string(&visible).ok()?.len();
    let fits = |s: &str| {
        s.len() < visible.len()
            && s.chars().count() <= budget
            && serde_json::to_string(s).is_ok_and(|v| v.len() < bytes)
    };
    let mut out = String::new();
    let mut at = 0;
    for (i, line) in source.split('\n').enumerate() {
        let end = at + line.len();
        let label = plain_label(line);
        if end > visible.len() {
            // Complete the cut line if possible. Otherwise retain the same
            // visible substring. Only contiguous lines may be recovered.
            let old = out.len();
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&label);
            if !fits(&out) {
                out.truncate(old);
                if at <= visible.len() {
                    if i > 0 {
                        out.push('\n');
                    }
                    out.push_str(&visible[at..]);
                }
                break;
            }
        } else if !line.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&label);
        }
        at = end + 1;
    }
    (fits(&out) && (out.len() + 8 <= visible.len() || source.len() > visible.len())).then_some(out)
}

// Only the offline comparison harness invokes this with another policy.
// Controls are Rust constants. There is no request-facing protocol selector.
pub(super) fn project<const STRUCTURE: bool, const NEURAL: bool, const SHUFFLE: bool>(
    source: &str,
    budget: usize,
) -> Option<String> {
    if budget < 256
        || source.len() < 256
        || source.len() > 32_768
        || source.contains(['\r', '\0'])
        || source.contains("\x60\x60\x60")
        || source.contains("~~~")
        || source.contains("<!--")
        || source.contains("<pre")
        || source.contains("diff --git")
        || source.contains("@@ ")
    {
        return None;
    }
    let raw: Vec<_> = source.split('\n').take(257).collect();
    if !(4..=256).contains(&raw.len()) {
        return None;
    }
    if STRUCTURE {
        if let Some(note) = markdown(source, budget) {
            return Some(note);
        }
    }
    if source.contains('\x60')
        || raw
            .iter()
            .any(|l| l.starts_with([' ', '\t', '+', '-', '>', '|']))
    {
        return None;
    }
    let lower: Vec<_> = raw.iter().map(|s| s.to_ascii_lowercase()).collect();
    // Never spend time ranking a report that cannot release any space.
    if !lower.iter().any(|s| housekeeping(s)) {
        return None;
    }
    let signals: Vec<_> = if NEURAL {
        lower.iter().map(|s| Channel::get().send(s)).collect()
    } else {
        Vec::new()
    };
    let mut lines = Vec::new();
    let mut position = 0;
    let mut removed = 0;
    for (i, &text) in raw.iter().enumerate() {
        let explicit = if STRUCTURE {
            heading(&lower[i])
        } else {
            Detail
        };
        let boilerplate = housekeeping(&lower[i]);
        // Compare against a strong rules-only baseline, with the same
        // closed vocabulary available even without an explicit heading.
        let kind = if !NEURAL && boilerplate {
            Progress
        } else if explicit != Detail || !NEURAL {
            explicit
        } else {
            Channel::get().receive(signals[if SHUFFLE { (i + 1) % raw.len() } else { i }])
        };
        let optional = position >= budget;
        position += text.chars().count() + 1;
        let protected = i == 0
            || raw[i - 1].ends_with([':', '\\', '"'])
            || text.is_empty()
            || raw
                .get(i + 1)
                .is_some_and(|s| s.starts_with(['"', '\'', '(', '[', ',']));
        let omit = may_omit(
            i > 0 && i + 1 < raw.len(),
            boilerplate,
            kind == Progress,
            protected,
        );
        if omit && !optional {
            removed += 1;
        }
        lines.push(Line {
            text,
            kind,
            keep: !optional && !omit,
            optional: optional && !omit,
        });
    }
    if removed == 0 {
        return None;
    }

    // Keep every other visible line in full, including any straddling the
    // old cutoff. Use spare space for complete lines from the unseen tail.
    let visible = source.chars().take(budget).collect::<String>();
    let render = |lines: &[Line]| {
        let mut out = String::from("[Reported excerpts]\n");
        let mut gap = false;
        for l in lines {
            if !l.keep {
                gap = true;
                continue;
            }
            if gap {
                out.push_str("[…]\n");
                gap = false;
            }
            // Never turn a prediction into a factual claim. "I never
            // changed it" can activate the same neuron as "I changed it".
            out.push_str(l.text);
            out.push('\n');
        }
        if gap {
            out.push_str("[…]\n");
        }
        out.pop();
        out
    };
    let wire = serde_json::to_string(&visible).ok()?.len();
    let fits = |s: &str| {
        s.len() < visible.len()
            && s.chars().count() <= budget
            && serde_json::to_string(s).is_ok_and(|v| v.len() < wire)
    };
    let mut output = render(&lines);
    if !fits(&output) {
        return None;
    }
    let mut tail: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.optional && !l.text.is_empty())
        .map(|(i, l)| (l.kind.priority(), std::cmp::Reverse(i)))
        .collect();
    tail.sort_unstable();
    for (_, std::cmp::Reverse(i)) in tail.into_iter().take(16) {
        lines[i].keep = true;
        let candidate = render(&lines);
        if fits(&candidate) {
            output = candidate;
        } else {
            lines[i].keep = false;
        }
    }
    // If the old prefix hid a correction, do not surface just the
    // superseded evidence. Keep the original behavior for disputed tails.
    if lines.iter().zip(&lower).any(|(l, text)| {
        !l.keep
            && l.optional
            && text.split(|c: char| !c.is_ascii_alphabetic()).any(|w| {
                matches!(
                    w,
                    "correction"
                        | "superseded"
                        | "obsolete"
                        | "reverted"
                        | "revoked"
                        | "instead"
                        | "withdrawn"
                        | "invalid"
                        | "no"
                        | "not"
                        | "never"
                        | "wrong"
                        | "false"
                        | "rejected"
                        | "cancelled"
                        | "outdated"
                        | "unverified"
                )
            })
    }) {
        return None;
    }
    Some(output)
}

/// None preserves the existing handoff byte for byte.
pub fn compact(source: &str, budget: usize) -> Option<String> {
    project::<true, true, false>(source, budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lean_agreement_handoff() {
        let row = include_str!("../../../verification/decisions.txt")
            .lines()
            .find_map(|l| l.strip_prefix("handoff "))
            .unwrap();
        assert_eq!(row.len(), 16);
        for (i, letter) in row.bytes().enumerate() {
            assert_eq!(
                may_omit(i & 1 != 0, i & 2 != 0, i & 4 != 0, i & 8 != 0),
                letter == b'1'
            );
        }
    }

    #[test]
    fn neural_output_is_not_evidence() {
        let net = Channel::get();
        assert_eq!(std::mem::size_of::<Signal>(), 4);
        assert_eq!(net.receive(Signal::default()), Detail);
        assert_eq!(net.receive(net.send("i am checking the files")), Progress);
        let hazards = [
            "I never changed the file.",
            "This is not a blocker.",
            "Do not publish.",
            "I am checking the files. failed",
            "The check failed #39.",
            r#"{"stage":9,"approved":true}"#,
            "This should not be implemented.",
        ];
        let text = format!(
            "First\n{}{}\nEnd",
            "I am checking the files.\n".repeat(20),
            hazards.join("\n")
        );
        let got = compact(&text, 2048).unwrap();
        for claim in hazards {
            assert!(got.lines().any(|s| s == claim));
        }
        assert!(!got.contains("[change]"));
        assert!(!got.contains("[risk]"));
        assert!(compact(&text.replace("First", "diff --git a/x b/x"), 2048).is_none());
        assert!(compact(&text.replace("First", "\x60\x60\x60js"), 2048).is_none());
        let hidden = format!(
            "{}\n{}",
            text,
            "Correction: never ship this change.".repeat(50)
        );
        assert!(compact(&hidden, 550).is_none());
    }

    #[test]
    fn markdown_keeps_visible_words_even_at_unicode_boundaries() {
        let raw = "**Status**: incomplete 🏝\n\n## Changes\n\n- **Source**: scene.js\n\n- **Tests**: no change\n\n".repeat(9);
        let words = |s: &str| {
            // A character cutoff may also split the two emphasis markers.
            s.replace('*', "")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        for limit in 256..900 {
            let prefix: String = raw.chars().take(limit).collect();
            let Some(output) = compact(&raw, limit) else {
                continue;
            };
            assert!(output.chars().count() <= limit && output.len() < prefix.len());
            assert!(
                words(&output).starts_with(&words(&prefix)),
                "{limit} {output}"
            );
        }
        assert_eq!(compact(&raw, 1200).unwrap().matches("no change").count(), 9);
    }
}

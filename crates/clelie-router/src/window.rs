//! Disposable projection of one speaker's prompt. The source messages,
//! host capabilities, task journal and external provenance never live here.
use crate::engine::RouterError;
use clelie_core::{
    card::HarnessCard,
    message::{ContentBlock, Message, Role},
    process::truncate_utf8_bytes,
    proof::PpaBoundary,
};
use clelie_providers::{rendered_bytes, traits::CompletionRequest};
use clelie_trace::RequestMetrics;

const RECENT: usize = 3;
const BATCH: usize = 5;

#[derive(Clone, Default)]
pub(crate) struct WorkingSet {
    history: usize,
    cutoff: usize,
    trim_history: bool,
    overhead: usize,
}

pub(crate) struct Estimate {
    pub input: usize,
    pub threshold: usize,
    pub metrics: RequestMetrics,
    capacity: usize,
}

impl Estimate {
    pub fn check(&self) -> Result<(), RouterError> {
        if self.input > self.capacity {
            return Err(RouterError::ContextLimit {
                required: self.input,
                available: self.capacity,
            });
        }
        Ok(())
    }
}

// Estimate, never bill, for managed providers that omit usage on tool turns.
// Only learn a positive margin. Missing usage cannot lower the next estimate.
fn tokens(bytes: usize) -> usize {
    bytes.div_ceil(3)
}

impl WorkingSet {
    pub fn new(history: usize) -> Self {
        Self {
            history,
            ..Self::default()
        }
    }

    pub fn observe(&mut self, estimate: &Estimate, reported: usize) {
        let extra = reported.saturating_sub(tokens(estimate.metrics.rendered_bytes));
        self.overhead = self.overhead.max(extra);
    }

    pub fn prepare(
        &mut self,
        card: &HarnessCard,
        boundary: &PpaBoundary,
        req: &mut CompletionRequest,
        repeated_reads: usize,
    ) -> Estimate {
        let before_bytes = rendered_bytes(card, req);
        let capacity = card
            .context_budget
            .advertised_window
            .saturating_sub(req.max_tokens);
        let threshold = card
            .compaction_threshold_tokens()
            .min(capacity.saturating_mul(7) / 10);
        let mut size = Estimate {
            capacity,
            threshold,
            input: tokens(before_bytes).saturating_add(self.overhead),
            metrics: RequestMetrics {
                before_bytes,
                rendered_bytes: before_bytes,
                reserved_output_tokens: req.max_tokens,
                repeated_reads: repeated_reads.saturating_sub(1),
                ..Default::default()
            },
        };
        let groups = req.messages.iter().filter(|m| m.role == Role::Tool).count();
        let eligible = groups.saturating_sub(RECENT);
        // Reuse a stable prefix across requests. Rebuild each projection from
        // the originals so a second pass can never quote a clipped excerpt.
        self.cutoff = self.cutoff.max(eligible / BATCH * BATCH);
        for pressure in [false, true] {
            if pressure {
                if size.input <= threshold {
                    break;
                }
                self.cutoff = eligible;
                self.trim_history = true;
            }
            let trimmed = self.trim_history && shorten_history(&mut req.messages, self.history);
            let reduced = if self.cutoff > 0 {
                reduce_results(&mut req.messages, boundary, groups, self.cutoff)
            } else {
                0
            };
            // An excerpt is always shorter than the reduction threshold.
            // A pressure sweep cannot shorten or count an excerpt twice.
            if trimmed || reduced > 0 {
                size.metrics.reduced_results += reduced;
                size.metrics.rendered_bytes = rendered_bytes(card, req);
                size.input = tokens(size.metrics.rendered_bytes).saturating_add(self.overhead);
            }
        }
        size
    }
}

fn shorten_history(messages: &mut [Message], history: usize) -> bool {
    let mut changed = false;
    for message in messages.iter_mut().take(history.saturating_sub(1)) {
        if message.role != Role::Assistant {
            continue;
        }
        for block in &mut message.content {
            if let ContentBlock::Text { text } = block {
                if let Some(short) = excerpt(text) {
                    *text = short;
                    changed = true;
                }
            }
        }
    }
    changed
}

fn reduce_results(
    messages: &mut [Message],
    boundary: &PpaBoundary,
    groups: usize,
    cutoff: usize,
) -> usize {
    let tag = boundary.tag();
    let (opening, closing) = (format!("<{tag}>\n"), format!("\n</{tag}>"));
    let mut reduced = 0;
    for (i, m) in messages
        .iter_mut()
        .filter(|m| m.role == Role::Tool)
        .enumerate()
    {
        // Keep the whole batch with a failure. A successful sibling can
        // contain the evidence needed to explain the error.
        let failed = m
            .content
            .iter()
            .any(|b| matches!(b, ContentBlock::ToolResult { is_error: true, .. }));
        for block in &mut m.content {
            let ContentBlock::ToolResult { content, .. } = block else {
                continue;
            };
            let payload = content
                .strip_prefix(&opening)
                .and_then(|s| s.strip_suffix(&closing));
            if !may_reduce(i < cutoff, failed, groups - i <= RECENT, payload.is_some()) {
                continue;
            }
            if let Some(short) = payload.and_then(excerpt) {
                *content = boundary.wrap_untrusted_output(&short);
                reduced += 1;
            }
        }
    }
    reduced
}

fn may_reduce(selected: bool, failed: bool, recent: bool, wrapped: bool) -> bool {
    selected && !failed && !recent && wrapped
}

fn excerpt(text: &str) -> Option<String> {
    if text.len() <= 640 {
        return None;
    }
    let head = truncate_utf8_bytes(text, 256);
    let mut end = text.len() - 192;
    while !text.is_char_boundary(end) {
        end += 1;
    }
    Some(format!(
        "{head}\n[… {} bytes omitted from earlier evidence …]\n{}",
        end - head.len(),
        &text[end..]
    ))
}

// Count only adjacent successful task-only rounds. Match ids inside each
// pair, but ignore the fresh id a provider assigns on the next round.
pub(crate) fn repeated_task_reads(messages: &[Message]) -> usize {
    fn reads(pair: &[Message]) -> Option<Vec<(&serde_json::Value, &str)>> {
        let [calls, results] = pair else { return None };
        if calls.role != Role::Assistant || results.role != Role::Tool || results.content.is_empty()
        {
            return None;
        }
        let mut calls = calls
            .content
            .iter()
            .filter(|b| matches!(b, ContentBlock::ToolUse { .. }));
        let mut reads = Vec::new();
        for result in &results.content {
            let ContentBlock::ToolUse {
                id, name, input, ..
            } = calls.next()?
            else {
                return None;
            };
            let ContentBlock::ToolResult {
                tool_use_id,
                tool_name,
                content,
                is_error: false,
            } = result
            else {
                return None;
            };
            if id != tool_use_id
                || name != "read_task"
                || name != tool_name
                || content.contains("...[truncated ")
            {
                return None;
            }
            reads.push((input, content.as_str()));
        }
        calls.next().is_none().then_some(reads)
    }

    let mut pairs = messages.rchunks_exact(2);
    let Some(last) = pairs.next().and_then(reads) else {
        return 0;
    };
    1 + pairs
        .take(2)
        .take_while(|p| reads(p).as_ref() == Some(&last))
        .count()
}

#[cfg(test)]
mod tests;

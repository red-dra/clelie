//! Only TaskDone publishes a reply. Both panes reference that same reply.
use super::*;
use clelie_core::message::{public_text, ContentBlock};
use std::collections::VecDeque;

const MAX_ENTRIES: usize = 600;
const SCROLL_HINT_MIN_WIDTH: usize = 50;
const CONTINUATION_INDENT: &str = "   ";

type Row = Line<'static>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Output,
    Trace { expanded: bool },
}

enum Entry {
    Prompt(String),
    Text { sigil: &'static str, tone: LineTone, text: String },
    Reply { model: Arc<str>, text: Arc<str> },
    Turn { number: usize, card: String, grammar: EditGrammar },
    Thought { card: String, text: String },
}

impl Entry {
    fn render(&self, rows: &mut Vec<Row>, width: usize, view: View) {
        match self {
            Self::Prompt(text) => render_text(rows, "↝", SPORE_CYAN, text, width),
            Self::Reply { model, text } => {
                if let View::Trace { expanded, .. } = view {
                    if !expanded {
                        render_text(rows, "✓", SPORE_CYAN, "Final reply → Output", width);
                        return;
                    }
                    render_text(rows, "✓", SPORE_CYAN, &format!("Final reply · {model}"), width);
                }
                render_text(rows, "◈", BONE_WHITE, text, width);
            }
            Self::Thought { card, text } => {
                render_thought(rows, card, text, width);
            }
            Self::Turn { number, card, grammar } => {
                let mut text = format!("turn {number} · {card} ({grammar:?})");
                if Span::raw(&text).width() + CONTINUATION_INDENT.len() > width {
                    text = format!("{number} · {card}");
                }
                render_text(rows, "◈", SUB_TEAL, &text, width);
            }
            Self::Text { sigil, tone, text } => {
                let color = match tone {
                    LineTone::Muted => GHOST_MUTED,
                    LineTone::Cyan => SPORE_CYAN,
                    LineTone::Teal => SUB_TEAL,
                    LineTone::Magenta => NEON_MAGENTA,
                    LineTone::Bone => BONE_WHITE,
                };
                render_text(rows, sigil, color, text, width);
            }
        }
    }
}

fn render_thought(rows: &mut Vec<Row>, card: &str, text: &str, width: usize) {
    let title = format!("Thinking · {card} · {} chars", text.chars().count());
    render_text(rows, "▾", SUB_TEAL, &title, width);
    render_text(rows, "·", GHOST_MUTED, text, width);
}

fn render_text(rows: &mut Vec<Row>, sigil: &str, color: Color, text: &str, width: usize) {
    let style = Style::default().fg(color);
    let prefix = format!(" {sigil} ");
    for (i, line) in text.lines().enumerate() {
        let lead = if i == 0 { &prefix } else { CONTINUATION_INDENT };
        let wrapped = wrap_prefixed_line(lead, style, line, style, None, width);
        rows.extend(wrapped);
    }
}

#[derive(Default)]
pub(super) struct Transcript {
    entries: VecDeque<Entry>,
    rows: Vec<Row>,
    layout: Option<(usize, View)>,
    top: Option<usize>,
    limit: usize,
    pub area: Rect,
}

/// Index the prompts already held in Output. Returning past the newest
/// prompt restores the unsent draft, including any pasted line breaks.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct History {
    offset: usize,
    draft: String,
}

impl History {
    pub fn recall(&mut self, output: &Transcript, input: &mut String, older: bool) {
        let next = if older { self.offset + 1 } else { self.offset.saturating_sub(1) };
        if next == self.offset {
            return;
        }
        if next == 0 {
            *input = std::mem::take(&mut self.draft);
        } else {
            let prompt = output.entries.iter().rev().filter_map(|entry| match entry {
                Entry::Prompt(text) => Some(text),
                _ => None,
            }).nth(next - 1);
            let Some(prompt) = prompt else { return };
            if self.offset == 0 {
                self.draft = std::mem::take(input);
            }
            input.clone_from(prompt);
        }
        self.offset = next;
    }
}

impl Transcript {
    pub(super) fn public_entries(&self) -> Vec<(Option<String>, String)> {
        self.entries.iter().filter_map(|entry| match entry {
            Entry::Prompt(text) => Some((None, text.clone())),
            Entry::Reply { model, text } => Some((Some(model.to_string()), text.to_string())),
            _ => None,
        }).collect()
    }

    pub fn prompt(&mut self, input: &str) {
        self.append(Entry::Prompt(input.to_owned()));
        self.follow();
    }

    pub fn push(&mut self, sigil: &'static str, tone: LineTone, text: impl Into<String>) {
        self.append(Entry::Text { sigil, tone, text: text.into() });
    }

    pub fn last(&self) -> Option<&str> {
        match self.entries.back() {
            Some(Entry::Text { text, .. }) => Some(text),
            Some(Entry::Reply { text, .. }) => Some(text),
            _ => None,
        }
    }

    /// A submitted prompt can be the newest entry while a reply is pending.
    pub fn last_reply(&self) -> Option<Arc<str>> {
        self.entries.iter().rev().find_map(|entry| match entry {
            Entry::Reply { text, .. } => Some(text.clone()),
            _ => None,
        })
    }

    fn append(&mut self, entry: Entry) {
        if self.entries.len() == MAX_ENTRIES {
            self.entries.pop_front();
            self.layout = None;
        }
        if let Some((width, view)) = self.layout {
            entry.render(&mut self.rows, width, view);
        }
        self.entries.push_back(entry);
    }

    pub fn scroll(&mut self, step: isize) {
        let offset = self.top.unwrap_or(self.limit).saturating_add_signed(step);
        self.top = (offset < self.limit).then_some(offset);
    }

    pub fn follow(&mut self) {
        self.top = None;
    }

    fn view(&mut self, area: Rect, view: View, live: &[Row]) -> Vec<Row> {
        let width = usize::from(panel_inner(area).width);
        let height = usize::from(panel_inner(area).height);
        self.area = area;
        if self.layout != Some((width, view)) {
            self.rows.clear();
            for entry in &self.entries {
                entry.render(&mut self.rows, width, view);
            }
            self.layout = Some((width, view));
        }
        self.limit = (self.rows.len() + live.len()).saturating_sub(height);
        self.top = self.top.filter(|&top| top < self.limit);
        self.rows.iter().chain(live).skip(self.top.unwrap_or(self.limit))
            .take(height).cloned().collect()
    }

    pub fn conversation(&mut self, area: Rect) -> Vec<Line<'static>> {
        self.view(area, View::Output, &[])
    }
}

#[derive(Default)]
pub(super) struct TracePane {
    pub log: Transcript,
    pub expanded: bool,
    pub thinking: String,
    thinking_card: String,
    pub draft: String,
}

impl TracePane {
    // Reuse the public conversation entries. Never copy thoughts, prompts or
    // raw tool output into the compact Crew preview.
    pub fn crew_preview(&self, width: usize) -> Vec<Row> {
        let preview = if !self.draft.trim().is_empty() {
            Some(("Draft", self.draft.as_str()))
        } else {
            self.log.entries.iter().rev().find_map(|entry| match entry {
                Entry::Reply { model, text } => Some((model.as_ref(), text.as_ref())),
                Entry::Text { sigil: "↳" | "↝", text, .. } => Some(("Crew", text.as_str())),
                _ => None,
            })
        };
        let mut lines = Vec::new();
        if let Some((label, text)) = preview {
            let message: String = text.chars().take(240)
                .map(|c| if c.is_control() { ' ' } else { c }).collect();
            render_text(&mut lines, "↳", LAVENDER, &format!("{label} · {message}"), width);
        }
        lines
    }

    pub fn publish(&mut self, output: &mut Transcript, model: String, response: &str) {
        self.draft.clear();
        let text: Arc<str> = trim_outer_blank_lines(response).into();
        let model: Arc<str> = model.into();
        output.append(Entry::Reply { model: model.clone(), text: text.clone() });
        self.log.append(Entry::Reply { model, text });
        output.follow();
    }

    pub fn start_turn(&mut self, number: usize, card: String, grammar: EditGrammar) {
        self.commit_draft();
        self.thinking_card.clone_from(&card);
        self.log.append(Entry::Turn { number, card, grammar });
    }

    pub fn finish_turn(&mut self, card: &str, content: &[ContentBlock], tool_calls: usize) {
        self.thinking_card = card.to_owned();
        // Some adapters only provide the complete blocks at the end of a turn.
        let need_thinking = self.thinking.is_empty();
        // A streamed preview can differ from the provider's completed blocks.
        self.draft = public_text(content);
        for block in content {
            match block {
                ContentBlock::Thinking { thinking, .. } if need_thinking => self.thinking.push_str(thinking),
                _ => {}
            }
        }
        if tool_calls > 0 {
            self.commit_draft();
            let noun = if tool_calls == 1 { "call" } else { "calls" };
            self.log.push("⧗", LineTone::Cyan, format!("{tool_calls} tool {noun}"));
        } else {
            self.commit_thinking();
        }
    }

    fn commit_thinking(&mut self) {
        let text = std::mem::take(&mut self.thinking);
        if !text.trim().is_empty() {
            self.log.append(Entry::Thought { card: self.thinking_card.clone(), text });
        }
    }

    pub fn commit_draft(&mut self) {
        self.commit_note("Draft");
    }

    pub fn commit_note(&mut self, label: &str) {
        self.commit_thinking();
        let draft = std::mem::take(&mut self.draft);
        if !draft.trim().is_empty() {
            self.log.push("↳", LineTone::Muted, format!("{label} · {}", trim_outer_blank_lines(&draft)));
        }
    }

    pub fn draw(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect, hits: &mut Vec<(Rect, HitTarget)>) {
        if area.is_empty() {
            self.log.area = area;
            return;
        }
        let width = usize::from(panel_inner(area).width);
        let mut live = Vec::new();
        if !self.thinking.is_empty() {
            render_thought(&mut live, &self.thinking_card, &self.thinking, width);
        }
        if !self.draft.is_empty() {
            render_text(&mut live, "↳", GHOST_MUTED, &format!("Draft · {}", self.draft), width);
        }
        let view = View::Trace { expanded: self.expanded };
        let rows = self.log.view(area, view, &live);
        let action = if self.expanded { "back" } else { "expand" };
        let arrow = if self.log.top.is_some() { " ↓" } else if self.log.limit > 0 { " ↑" } else { "" };
        let hint = if self.expanded && width > SCROLL_HINT_MIN_WIDTH { " · ↑↓ scroll" } else { "" };
        let title = format!(" Trace · F4 {action}{hint}{arrow} ");
        let block = Block::bordered().border_type(BorderType::Rounded)
            .title(Span::styled(title, Style::default().fg(SPORE_CYAN)))
            .border_style(Style::default().fg(BORDER_TEAL))
            .style(Style::default().bg(PANEL_BG));
        hits.push((Rect { height: 1, ..area }, HitTarget::ToggleTrace));
        frame.render_widget(Paragraph::new(rows).block(block), area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thoughts_stay_visible_in_both_trace_sizes_and_out_of_output() {
        let mut trace = TracePane::default();
        trace.finish_turn("model", &[ContentBlock::Thinking {
            thinking: "Provider summary".into(), thought_signature: None,
        }], 0);
        let area = Rect::new(0, 0, 80, 12);
        for expanded in [false, true] {
            let lines = trace.log.view(area, View::Trace { expanded }, &[]);
            assert!(lines.iter().any(|l| l.to_string().contains("Provider summary")));
        }
        assert!(trace.crew_preview(48).is_empty());
        let mut output = Transcript::default();
        trace.publish(&mut output, "model".into(), "Public answer");
        assert!(trace.crew_preview(48)[0].to_string().contains("Public answer"));
        assert_eq!(output.public_entries(), vec![(Some("model".into()), "Public answer".into())]);
    }
}

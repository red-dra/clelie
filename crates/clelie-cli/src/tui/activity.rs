//! Derive the sidebar from existing trace events, without retaining prompts or tool output.
mod bar;
mod graphics;

use super::*;
use bar::{BarFrame, Bars};
use graphics::Graphics;
use clelie_core::message::ContentBlock;
use crate::usage::{Meter, Summary};
use std::collections::{BTreeMap, VecDeque};

const SPINNER_INTERVAL: Duration = Duration::from_millis(80);
const SECONDS_PER_MINUTE: u64 = 60;
const STATUS_PADDING: usize = 4; // Left indent, time separator and right margin
const AGENT_PADDING: usize = 4; // Left indent, spinner and two separators

#[derive(Default)]
pub(super) struct Activity {
    bars: BTreeMap<String, Bars>,
    graphics: Graphics,
    session: Summary,
    request: Summary,
    request_only: bool,
    owner: String,
    pending: VecDeque<String>,
    started: Option<Instant>,
    elapsed: Duration,
    previous: Duration,
    phase: &'static str,
    pub(super) area: Rect,
    scroll: usize,
}

impl Activity {
    pub(super) fn clear(&mut self) {
        // Keep the previous placements until the terminal has removed them.
        *self = Self { graphics: std::mem::take(&mut self.graphics), ..Self::default() };
    }

    pub(super) fn present_bars(&mut self) -> std::io::Result<()> {
        self.graphics.present(&mut std::io::stdout().lock())
    }

    pub(super) fn spinner(&self) -> &'static str {
        const FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let millis = self.started.map_or(0, |start| start.elapsed().as_millis());
        FRAMES[(millis / SPINNER_INTERVAL.as_millis()) as usize % FRAMES.len()]
    }

    pub(super) fn begin(&mut self) {
        self.request = Summary::default();
        self.scroll = 0;
        self.previous += std::mem::take(&mut self.elapsed);
        self.started = Some(Instant::now());
        self.phase = "Starting";
        self.owner.clear();
        self.pending.clear();
    }

    pub(super) fn streaming(&mut self, thinking: bool) {
        self.phase = if thinking { "Thinking" } else { "Replying" };
    }

    pub(super) fn finish(&mut self, phase: &'static str) {
        if let Some(start) = self.started.take() {
            self.elapsed = start.elapsed();
            self.phase = phase;
        }
        self.pending.clear();
    }

    pub(super) fn toggle(&mut self) {
        self.request_only = !self.request_only;
        self.scroll = 0;
    }

    pub(super) fn contains(&self, x: u16, y: u16) -> bool {
        rect_contains(self.area, x, y)
    }

    pub(super) fn scroll(&mut self, step: isize) {
        self.scroll = self.scroll.saturating_add_signed(step);
    }

    pub(super) fn observe(&mut self, event: &TraceEvent) {
        self.request.observe(event);
        self.session.observe(event);
        match event {
            TraceEvent::ThinkingStarted { card_id, .. } => {
                self.scroll = 0;
                self.phase = "Thinking";
                self.owner.clone_from(card_id);
            }
            TraceEvent::ModelTurn { card_id, content, .. } => {
                self.phase = "Working";
                self.owner.clone_from(card_id);
                self.pending = content.iter().filter_map(|block| match block {
                    ContentBlock::ToolUse { name, .. } => Some(name.clone()),
                    _ => None,
                }).collect();
            }
            TraceEvent::ToolExecuted { .. } | TraceEvent::SecurityBlocked { .. } => {
                self.pending.pop_front();
            }
            TraceEvent::Collaboration { action, .. } => {
                self.pending.clear();
                self.phase = match action.as_str() {
                    "ask" => "Consulting",
                    "handoff" => "Handing off",
                    "finish" => "Finishing",
                    _ => "Working",
                };
            }
            TraceEvent::RunFinished { .. } => self.phase = "Finishing",
            _ => {}
        }
    }

    pub(super) fn active(&self, id: &str) -> bool {
        self.started.is_some() && (self.request.waiting.contains(id)
            || (!self.pending.is_empty() && self.owner == id))
    }

    pub(super) fn crew_lines(&self) -> Vec<Line<'static>> {
        self.request.agents.keys().filter(|id| self.active(id)).map(|id| {
            let phase = match self.pending.front() {
                Some(tool) => format!("Running {tool}"),
                None if self.owner == *id && self.phase == "Replying" => "Writing".into(),
                None => "Thinking".into(),
            };
            Line::styled(format!(" {} {id} · {phase}", self.spinner()), Style::default().fg(SPORE_CYAN))
        }).collect()
    }

    fn lines(&mut self, width: usize, height: usize) -> Vec<Line<'static>> {
        let summary = if self.request_only { &self.request } else { &self.session };
        let meter = &summary.total;
        let mut lines = Vec::new();
        let row = |text: String, fg| {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            Line::styled(format!(" {text}"), Style::default().fg(fg))
        };
        let now = Instant::now();
        let duration = self.started.map(|s| now.duration_since(s)).unwrap_or(self.elapsed);
        let secs = if self.request_only { duration } else { self.previous + duration }.as_secs();
        let status = match (self.started, self.pending.front()) {
            (_, Some(tool)) => format!("Running {tool}"),
            (Some(_), _) if self.request.waiting.len() > 1 =>
                format!("Thinking · {} models", self.request.waiting.len()),
            (Some(_), _) => match self.request.waiting.first() {
                Some(id) if *id != self.owner => format!("Thinking {id}"),
                _ => format!("{} {}", self.phase, self.owner),
            },
            _ if self.phase.is_empty() => "Idle".into(),
            _ => self.phase.to_owned(),
        };
        let elapsed = format!("{:02}:{:02}", secs / SECONDS_PER_MINUTE, secs % SECONDS_PER_MINUTE);
        let size = width.saturating_sub(elapsed.len() + STATUS_PADDING);
        lines.push(row(format!("{status:<size$.size$} {elapsed}"), SPORE_CYAN));
        let status_rows = lines.len();
        let tokens = &meter.tokens;
        lines.push(row(format!("{} in  ·  {} out", meter.count(tokens.input_tokens),
            meter.output_count()), BONE_WHITE));
        lines.push(row(format!("{} cached  ·  {} turns", meter.count(tokens.cached_input_tokens), meter.turns), GHOST_MUTED));
        lines.push(row(format!("Tools {} · {} err {} blocked", meter.calls, summary.failed, summary.blocked),
            if summary.failed + summary.blocked > 0 { NEON_MAGENTA } else { SPORE_CYAN }));

        let show_share = summary.agents.len() > 1;
        let header_rows = lines.len() + 1; // Include the agents and skills summary.
        let rows_per_agent = 1 + usize::from(show_share) + 1; // Name, optional share, context
        let compact = height < header_rows + summary.agents.len() * rows_per_agent;
        let skills = summary.skills.values().sum::<usize>();
        let details = if compact {
            let details = lines.split_off(status_rows);
            lines.push(row(format!("Tools {} · Skills {} · Agents {}", meter.calls, skills,
                summary.agents.len()), SPORE_CYAN));
            details
        } else {
            lines.push(row(format!("Agents {}  ·  skill reads {skills}", summary.agents.len()), SPORE_CYAN));
            Vec::new()
        };
        let share_total = if show_share { meter.total_tokens() } else { 0 };
        let spinner = self.spinner();
        let mut agents: Vec<_> = summary.agents.iter().collect();
        agents.sort_by_key(|(id, _)| !self.active(id));
        for &(id, agent) in &agents {
            let active = self.active(id);
            let count = agent.count(agent.total_tokens());
            let stats = format!("{}t {} tok", agent.turns, count);
            let size = width.saturating_sub(stats.len() + AGENT_PADDING);
            let icon = if active { spinner } else { " " };
            lines.push(row(format!("{icon} {id:<size$.size$} {stats}"), if active { SPORE_CYAN } else { BONE_WHITE }));
            let mut frame = BarFrame {
                now, width, compact, active_for: active.then_some(duration),
                graphics: &mut self.graphics,
            };
            frame.render(&mut lines, self.bars.entry(id.clone()).or_default(), agent, share_total);
        }
        lines.extend(details);
        for (name, count) in &summary.skills {
            lines.push(row(format!("  {name} ×{count}"), SUB_TEAL));
        }
        if meter.missing > 0 {
            lines.push(row(format!("{} turns missing usage", meter.missing), GHOST_MUTED));
        }
        if summary.checks > 0 {
            lines.push(row(format!("Checks passed {}/{}", summary.passed, summary.checks), SUB_TEAL));
        }
        if meter.calls > 0 {
            lines.push(row("Tool calls by agent".into(), SPORE_CYAN));
            for (id, agent) in agents {
                lines.push(row(format!("  {} · {id}", agent.calls), BONE_WHITE));
            }
        }
        lines
    }

    pub(super) fn draw(
        &mut self,
        frame: &mut ratatui::Frame<'_>,
        area: Rect,
        sensor: Option<&str>,
        shell: Shell,
        crew: &[String],
    ) {
        self.area = area;
        let inner = panel_inner(area);
        let height = usize::from(inner.height);
        let mut lines = self.lines(usize::from(inner.width), height);
        let portraits = self.phase.is_empty() && !self.request_only && height >= 6 && !crew.is_empty();
        if portraits {
            lines.truncate(1);
            lines.resize(height-1, Line::default());
        }
        let shell = shell.label().to_ascii_lowercase();
        let sensor = sensor.unwrap_or("none");
        lines.push(Line::styled(
            format!(" Shell {shell} · Check {sensor}"),
            Style::default().fg(GHOST_MUTED),
        ));
        let limit = lines.len().saturating_sub(height);
        self.scroll = self.scroll.min(limit);
        self.graphics.place(inner, self.scroll);
        let scope = if self.request_only { "request" } else { "session" };
        let arrow = if self.scroll < limit { " ↓" } else if limit > 0 { " ↑" } else { "" };
        let block = Block::bordered().border_type(BorderType::Rounded)
            .title(Span::styled(format!(" Activity · F3 {scope}{arrow} "), Style::default().fg(SPORE_CYAN)))
            .border_style(Style::default().fg(BORDER_TEAL))
            .style(Style::default().bg(PANEL_BG));
        frame.render_widget(Paragraph::new(lines).block(block).scroll((self.scroll as u16, 0)), area);
        if portraits {
            let h = (inner.height-2).min(5);
            sky::crew(frame, Rect { y: inner.y + (inner.height-h)/2, height: h, ..inner }, crew);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crew_only_shows_working_models_and_usage_follows_them() {
        let mut panel = Activity::default();
        panel.begin();
        panel.session.agents.insert("alpha".into(), Meter::default());
        panel.observe(&TraceEvent::ThinkingStarted {
            context: Default::default(),
            turn: 1,
            card_id: "zeta".into(),
            model: "test".into(),
            edit_grammar: EditGrammar::Hashline,
            estimated_context_tokens: 23,
            offered_peers: vec![],
            compaction_threshold_tokens: 123,
        });
        let crew = panel.crew_lines();
        assert_eq!(crew.len(), 1);
        assert!(crew[0].to_string().contains("zeta · Thinking"));
        let rows = panel.lines(34, 24);
        let agent = |id: &str| rows.iter().position(|l| {
            let line = l.to_string();
            line.contains(id) && line.contains("tok")
        }).unwrap();
        assert!(agent("zeta") < agent("alpha"));
        panel.finish("Stopped");
        assert!(panel.crew_lines().is_empty());
    }
}

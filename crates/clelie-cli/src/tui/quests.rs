//! Optional session objectives. Following a link only navigates the UI.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Quest { Reply, Crew, Trace, Visit, Task }

use Quest::*;

const QUESTS: [(Quest, &str, &str); 5] = [
    (Reply, "First light", "Receive a reply in chat"),
    (Crew, "Star party", "Select two or more models"),
    (Trace, "Behind the lens", "Expand the trace"),
    (Visit, "Wayfinder", "Visit Town Square"),
    (Task, "Noticeboard", "Save a Town Square task"),
];

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Progress([bool; QUESTS.len()]);

impl Progress {
    pub(super) fn earn(&mut self, quest: Quest) -> Option<&'static str> {
        let index = QUESTS.iter().position(|(q, _, _)| *q == quest)?;
        if std::mem::replace(&mut self.0[index], true) { return None; }
        Some(QUESTS[index].1)
    }

    fn scene(self) -> sky::Scene {
        if self.count() == QUESTS.len() { sky::Scene::Aurora } else { sky::Scene::Observatory }
    }

    fn count(self) -> usize { self.0.iter().filter(|&&lit| lit).count() }

    pub(super) fn badge(self, wide: bool) -> String {
        let stars: String = self.0.map(|lit| if lit { '✦' } else { '◇' }).iter().collect();
        let chart = if wide { format!(" {stars}") } else { String::new() };
        format!(" F1 Quests{chart}  {}/{} ", self.count(), QUESTS.len())
    }
}

#[derive(Default)]
pub(super) struct Board {
    pub progress: Progress,
    pub open: bool,
    cursor: usize,
    targets: Vec<(Rect, Option<Quest>)>,
}

impl CockpitState {
    pub(super) fn check_crew(&mut self) {
        let ids = self.active_mind_ids();
        if ids.windows(2).any(|pair| pair[0] != pair[1]) { self.earn(Crew); }
    }

    pub(super) fn earn(&mut self, quest: Quest) {
        if let Some(name) = self.quests.progress.earn(quest) {
            self.trace.log.push("✦", LineTone::Cyan, format!("Quest complete · {name}"));
            if self.quests.progress.count() == QUESTS.len() {
                self.flash("✦ All five stars lit");
            } else {
                self.flash("✦ +1 star");
            }
        }
    }

    pub(super) fn show_quests(&mut self) {
        self.clear_selection();
        self.hit_boxes.clear();
        self.quests.open = true;
        self.quests.cursor = self.quests.progress.0.iter().position(|v| !v).unwrap_or(0);
        self.quests.targets.clear();
    }

    pub(super) fn quest_event(&mut self, event: Event) {
        let board = &mut self.quests;
        let choice = match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::F(1) | KeyCode::Esc => None,
                KeyCode::Up | KeyCode::BackTab => {
                    board.cursor = (board.cursor + QUESTS.len() - 1) % QUESTS.len();
                    return;
                }
                KeyCode::Down | KeyCode::Tab => {
                    board.cursor = (board.cursor + 1) % QUESTS.len();
                    return;
                }
                KeyCode::Enter => Some(QUESTS[board.cursor].0),
                _ => return,
            },
            Event::Mouse(m) if m.kind == MouseEventKind::Down(MouseButton::Left) => {
                let Some((_, target)) = board.targets.iter()
                    .find(|(r, _)| rect_contains(*r, m.column, m.row)) else { return };
                *target
            }
            _ => return,
        };
        board.open = false;
        match choice {
            None => {}
            Some(Reply) => {
                if self.trace.expanded { self.toggle_trace(); }
            }
            Some(Crew) => self.open_picker(),
            Some(Trace) => {
                if !self.trace.expanded { self.toggle_trace(); }
            }
            Some(Visit) => self.open_world(),
            Some(Task) => {
                self.open_world();
                if let Some(world) = &mut self.world { world.new_task(); }
            }
        }
    }
}

impl Board {
    pub(super) fn draw(&mut self, frame: &mut ratatui::Frame<'_>) {
        self.targets.clear();
        let area = frame.area();
        frame.render_widget(Block::default().style(Style::default().bg(VOID_BG)), area);
        let width = area.width.min(76);
        let height = area.height.min(25);
        let panel = Rect::new((area.width-width)/2, (area.height-height)/2, width, height);
        let bold = |c| Style::default().fg(c).add_modifier(Modifier::BOLD);
        if width < 32 || height < 11 {
            frame.render_widget(Paragraph::new("Esc · Back   Resize to 32×11").style(bold(GOLD)), panel);
            return;
        }
        let block = Block::bordered().border_type(BorderType::Rounded)
            .style(Style::default().bg(PANEL_BG).fg(BONE_WHITE))
            .border_style(Style::default().fg(BORDER_TEAL))
            .title(Span::styled(" ✦ Session quests ", bold(GOLD)))
            .title_top(Line::styled(" Esc Back ", bold(SPORE_CYAN)).right_aligned());
        frame.render_widget(block, panel);
        self.targets.push((Rect::new(panel.right()-11, panel.y, 10, 1), None));
        let row = |i| Rect::new(panel.x+1, panel.y+i, width-2, 1);
        let double = height >= 21;
        let stride = if double { 2 } else { 1 };
        let extra = height - (6 + QUESTS.len() as u16 * stride);
        let art = if extra >= 5 { extra } else { 0 };
        if art > 0 {
            sky::draw(frame, Rect { height: art, ..row(1) }, self.progress.scene());
        }
        let top = art + 1 + (extra-art)/2;
        let count = self.progress.count();
        let mut spans = Vec::new();
        for (i, &lit) in self.progress.0.iter().enumerate() {
            if i > 0 {
                let edge = if width >= 45 { " ── " } else { "─" };
                spans.push(Span::styled(edge, Style::default().fg(
                    if lit && self.progress.0[i-1] { GOLD } else { BORDER_TEAL })));
            }
            spans.push(Span::styled(if lit { "✦" } else { "◇" }, bold(if lit { GOLD } else { GHOST_MUTED })));
        }
        let label = if count == QUESTS.len() { "Aurora unlocked".into() }
            else { format!("{count}/{} stars", QUESTS.len()) };
        spans.push(Span::styled(format!("   {label}"), bold(GOLD)));
        frame.render_widget(Paragraph::new(Line::from(spans)).centered(), row(top));
        for (i, &(quest, title, hint)) in QUESTS.iter().enumerate() {
            let selected = self.cursor == i;
            let lit = self.progress.0[i];
            let y = top + 2 + i as u16 * stride;
            let rect = Rect { height: stride, ..row(y) };
            let mark = if lit { "✦" } else { "◇" };
            let symbol = if selected { "›" } else { " " };
            let mut line = vec![Span::styled(format!(" {symbol} {mark} "), bold(if lit { GOLD } else { SPORE_CYAN }))];
            if width >= 56 {
                line.push(Span::styled(format!("{title:<17}"), bold(if lit { GOLD } else { BONE_WHITE })));
            }
            line.push(Span::styled(hint, Style::default().fg(if selected { BONE_WHITE } else { GHOST_MUTED })));
            let bg = if selected { ACTIVE_BG } else { PANEL_BG };
            frame.render_widget(Paragraph::new(Line::from(line)).style(Style::default().bg(bg)), row(y));
            self.targets.push((rect, Some(quest)));
        }
        let hint = if width < 62 {
            "↑ ↓ Choose   Enter Open"
        } else if count == QUESTS.len() {
            "↑ ↓ Choose   Enter Open   ·   All five stars lit"
        } else {
            "↑ ↓ Choose   Enter Open   ·   Light all five for an aurora"
        };
        frame.render_widget(Paragraph::new(hint).centered().style(bold(SPORE_CYAN)), row(height-2));
    }
}

pub(super) fn welcome(frame: &mut ratatui::Frame<'_>, rect: Rect, state: &mut CockpitState) {
    if rect.width < 30 || rect.height < 3 { return; }
    let art = if rect.height >= 9 { (rect.height-5).clamp(5, 15) } else { 0 };
    let y = rect.y + (rect.height - art - 3)/2;
    let row = |y| Rect::new(rect.x, y, rect.width, 1);
    if art > 0 {
        sky::draw(frame, Rect { y: rect.y, height: art + (y - rect.y).min(3), ..rect }, state.quests.progress.scene());
    }
    let title = if state.quests.progress.count() == QUESTS.len() { "✦  All five stars lit  ✦" }
        else { "✦  The Observatory  ✦" };
    let gold = Style::default().fg(GOLD).add_modifier(Modifier::BOLD);
    frame.render_widget(Paragraph::new(title).centered().style(gold), row(y+art));
    let hint = if rect.width >= 42 { "Type a message below to start your chat." } else { "Type below to start a chat." };
    frame.render_widget(Paragraph::new(hint).centered().style(Style::default().fg(BONE_WHITE)), row(y+art+1));
    let label = " F1  View quests ";
    let w = label.len() as u16;
    let button = Rect::new(rect.x+(rect.width-w)/2, y+art+2, w, 1);
    let bg = if state.is_hovered(button) { HOVER_BG } else { PILL_BG };
    frame.render_widget(Paragraph::new(label).style(gold.bg(bg)), button);
    state.hit_boxes.push((button, HitTarget::Quests));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_are_idempotent_and_survive_the_update_handoff() {
        let mut progress = Progress::default();
        assert!(progress.earn(Visit).is_some());
        assert!(progress.earn(Visit).is_none());
        assert_eq!(progress.count(), 1);
        let saved = serde_json::to_string(&progress).unwrap();
        let mut restored: Progress = serde_json::from_str(&saved).unwrap();
        assert!(restored.earn(Visit).is_none());
        assert!(restored.scene() == sky::Scene::Observatory);
        for (quest, _, _) in QUESTS { restored.earn(quest); }
        assert!(restored.scene() == sky::Scene::Aurora);
        assert!(restored.badge(true).contains("5/5"));
    }

    #[test]
    fn quest_targets_fit_the_board_after_resizing() {
        let mut board = Board::default();
        for (w, h) in [(106, 32), (80, 24), (48, 18), (32, 11), (12, 5), (1, 1)] {
            let backend = ratatui::backend::TestBackend::new(w, h);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|f| board.draw(f)).unwrap();
            if w < 32 {
                assert!(board.targets.is_empty());
                continue;
            }
            assert_eq!(board.targets.len(), 1 + QUESTS.len());
            for (i, (r, target)) in board.targets.iter().enumerate() {
                assert!(r.right() <= w && r.bottom() <= h);
                assert!(!board.targets[..i].iter().any(|(other, _)| r.intersects(*other)));
                if i > 0 { assert!(*target == Some(QUESTS[i-1].0)); }
            }
        }
    }
}

//! Town Square has its own journal, input and inference task, separate from chat.
use super::*;
use crate::explore::Host;
use crate::live_world::{self, Answer, Progress};
#[cfg(test)]
use clelie_core::card::CardRegistry;
use clelie_world::v2::{self, board::{self, Mode as TaskMode}};
use ratatui::widgets::Wrap;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Action {
    Back, Models, Feed, Tasks, Memory, Post, Reply, Propose, Save, Ask, Stop, Remember, Refresh, Select(u64), Queue(TaskMode), Walk,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Resume {
    draft: String,
    mode: Action,
    tab: Action,
    target: Option<u64>,
    scroll: usize,
}

struct Pending {
    progress: Arc<Progress>,
    handle: JoinHandle<Result<Answer>>,
    started: Instant,
}

pub(super) struct WorldPanel {
    dir: Option<PathBuf>,
    snapshot: v2::Snapshot,
    models: Vec<String>,
    round: usize,
    draft: String,
    mode: Action,
    tab: Action,
    target: Option<u64>,
    scroll: usize,
    rows: Vec<(Option<u64>, Line<'static>)>,
    wrap_width: u16,
    note: String,
    buttons: Vec<(Rect, Action)>,
    requested: Option<v2::Question>,
    pending: Option<Pending>,
    pub(super) host: Option<Host>,
    launch: bool,
    saved_task: bool,
    pub(super) go_back: bool,
    pub(super) pick_models: bool,
}

impl Drop for WorldPanel {
    fn drop(&mut self) {
        if let Some(job) = &self.pending { job.handle.abort(); }
    }
}

impl WorldPanel {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.requested.is_some() || self.host.as_ref().is_some_and(Host::busy)
    }

    pub(super) fn snapshot(&self) -> Resume {
        Resume {
            draft: self.draft.clone(), mode: self.mode, tab: self.tab,
            target: self.target, scroll: self.scroll,
        }
    }

    pub(super) fn restore(saved: Resume) -> Self {
        let mut panel = Self::new();
        panel.draft = saved.draft;
        panel.mode = saved.mode;
        panel.tab = saved.tab;
        panel.target = saved.target;
        panel.scroll = saved.scroll;
        panel
    }

    pub(super) fn new() -> Self {
        Self::from_dir(crate::resolve_world_dir(None))
    }

    fn from_dir(directory: Result<PathBuf>) -> Self {
        let (dir, note) = match directory {
            Ok(dir) => (Some(dir), String::new()),
            Err(e) => (None, e.to_string()),
        };
        Self {
            dir, note, snapshot: v2::Snapshot::default(), models: Vec::new(), round: 0,
            draft: String::new(), mode: Action::Post, tab: Action::Feed, target: None,
            scroll: 0, rows: Vec::new(), wrap_width: 0, buttons: Vec::new(),
            host: None, launch: false, requested: None, pending: None, saved_task: false, go_back: false, pick_models: false,
        }
    }

    pub(super) fn open(&mut self, models: Vec<String>) {
        self.go_back = false;
        self.pick_models = false;
        self.models = models;
        self.refresh();
    }

    fn refresh(&mut self) {
        if let Some(dir) = &self.dir {
            match v2::snapshot(dir) {
                Ok(snapshot) => {
                    self.snapshot = snapshot;
                    self.wrap_width = 0;
                    self.note.clear();
                }
                Err(e) => self.note = e.to_string(),
            }
        }
    }

    fn show(&mut self, tab: Action) {
        self.tab = tab;
        self.scroll = 0;
        self.wrap_width = 0;
        self.note.clear();
    }

    pub(super) fn take_saved_task(&mut self) -> bool {
        std::mem::take(&mut self.saved_task)
    }

    pub(super) fn new_task(&mut self) {
        if self.draft.is_empty() {
            self.act(Action::Propose);
            self.show(Action::Tasks);
            self.note = "Write a task · Ctrl+S saves locally · Enter asks your models.".into();
        } else {
            self.note = "Draft kept. Finish it before choosing New task.".into();
        }
    }

    fn save_draft(&mut self, mode: TaskMode) -> Result<u64> {
        let dir = self.dir.as_ref().ok_or_else(|| anyhow::anyhow!("Town Square storage unavailable."))?;
        let text = self.draft.trim().to_owned();
        anyhow::ensure!(!text.is_empty(), "Write something first.");
        let task = self.mode == Action::Propose || mode != TaskMode::Local;
        let id = if task {
            board::add(dir, text, mode)?
        } else if self.mode == Action::Reply {
            let parent = self.target.ok_or_else(|| anyhow::anyhow!("Select an entry in Feed first."))?;
            v2::reply_silent(dir, parent, text)?
        } else {
            v2::post_silent(dir, text)?
        };
        self.saved_task |= task;
        self.draft.clear();
        self.target = Some(id);
        self.mode = Action::Reply;
        self.show(if task { Action::Tasks } else { Action::Feed });
        self.refresh();
        Ok(id)
    }

    fn request(&mut self) -> Result<()> {
        anyhow::ensure!(!self.models.is_empty(), "Choose models with F2, then reopen Town Square with F6.");
        let target = if !self.draft.trim().is_empty() {
            Some(self.save_draft(TaskMode::Local)?)
        } else {
            anyhow::ensure!(self.target.is_some(), "Type a post or select an entry in Feed or Tasks.");
            self.target
        };
        let dir = self.dir.as_ref().ok_or_else(|| anyhow::anyhow!("Town Square storage unavailable."))?;
        self.requested = Some(v2::question(dir, target)?);
        self.show(Action::Feed);
        Ok(())
    }

    pub(super) async fn start_requested(&mut self, disc: &crate::DiscoveredRegistry, traces: &Path) {
        if std::mem::take(&mut self.launch) {
            let Some(dir) = &self.dir else { return };
            self.note = match Host::open(&mut self.host, dir, traces, disc, &self.models).await {
                Ok(()) => "Opened Aether Isles · Keep Clelie running to stay connected.".into(),
                Err(e) => e.to_string(),
            };
            return;
        }
        let Some(question) = self.requested.take() else { return };
        let Some(dir) = &self.dir else { return };
        let engine = live_world::engine(disc.registry.clone(), dir, traces);
        let models = self.models.clone();
        let progress = Arc::new(Progress::next(&mut self.round));
        let updates = progress.clone();
        let handle = tokio::spawn(async move {
            live_world::ask(engine, &models, question, updates).await
        });
        self.pending = Some(Pending { progress, handle, started: Instant::now() });
    }

    pub(super) async fn poll(&mut self) {
        if !self.pending.as_ref().is_some_and(|job| job.handle.is_finished()) { return; }
        let job = self.pending.take().unwrap();
        let Some(dir) = &self.dir else { return };
        // Only a still-active job can publish. A cancelled result is discarded.
        let result = job.handle.await.unwrap_or_else(|_| Err(anyhow::anyhow!("Model task stopped.")))
            .and_then(|answer| answer.publish(dir));
        match result {
            Ok(id) => {
                self.show(Action::Feed);
                self.refresh();
                if self.draft.is_empty() {
                    self.target = Some(id);
                    self.mode = Action::Reply;
                }
                if self.note.is_empty() {
                    self.note = format!("Answer #{id} · Reply below or choose Post for a new thread.");
                }
            }
            Err(e) => self.note = format!("{} · F7 to retry", e),
        }
    }

    fn stop(&mut self) {
        if let Some(job) = self.pending.take() {
            job.handle.abort();
            self.note = "Stopped. Your post is still in Feed.".into();
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Back | Action::Models => {
                self.stop();
                self.pick_models = action == Action::Models;
                self.go_back = true;
            }
            Action::Feed | Action::Tasks | Action::Memory => self.show(action),
            Action::Post | Action::Propose => {
                self.mode = action;
                self.target = None;
                self.note.clear();
            }
            Action::Reply => {
                self.show(Action::Feed);
                self.mode = Action::Reply;
                self.note = "Click an entry or use ↑ ↓ to choose a reply target.".into();
            }
            Action::Select(id) => {
                self.target = Some(id);
                self.mode = Action::Reply;
                self.note = format!("Selected event #{id} · Type a reply or press F7 to ask about it.");
            }
            Action::Walk => self.launch = true,
            Action::Refresh => self.refresh(),
            Action::Stop => self.stop(),
            Action::Remember => {
                let Some(dir) = &self.dir else { return };
                let Some(id) = self.target else {
                    self.note = "Select a model answer in Feed first.".into();
                    return;
                };
                match v2::remember_reply(dir, id) {
                    Ok(_) => {
                        self.show(Action::Memory);
                        self.refresh();
                        self.note = format!("Saved answer #{id}. Recent memories go to future discussions.");
                    }
                    Err(e) => self.note = e.to_string(),
                }
            }
            Action::Save | Action::Queue(_) => {
                let mode = if let Action::Queue(mode) = action { mode } else { TaskMode::Local };
                self.note = match self.save_draft(mode) {
                    Ok(id) if mode == TaskMode::Local => format!("Saved #{id} locally · F7 to ask your models."),
                    Ok(_) => "Queued · Manage the live worker in clelie world explore → Tasks.".into(),
                    Err(e) => e.to_string(),
                };
            }
            Action::Ask if self.pending.is_none() && self.requested.is_none() => {
                if let Err(e) = self.request() { self.note = e.to_string(); }
            }
            Action::Ask => {}
        }
    }

    pub(super) fn handle(&mut self, event: Event) {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Esc | KeyCode::F(6) => self.act(Action::Back),
                KeyCode::Enter if !self.draft.trim().is_empty() => self.act(Action::Ask),
                KeyCode::Tab | KeyCode::BackTab => {
                    let tabs = [Action::Feed, Action::Tasks, Action::Memory];
                    let i = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
                    self.act(tabs[(i + if key.code == KeyCode::Tab { 1 } else { 2 }) % tabs.len()]);
                }
                KeyCode::F(2) => self.act(Action::Models),
                KeyCode::F(3) => self.act(Action::Reply),
                KeyCode::F(4) => self.act(Action::Propose),
                KeyCode::F(5) => self.refresh(),
                KeyCode::F(7) if self.pending.is_some() => self.stop(),
                KeyCode::F(7) => self.act(Action::Ask),
                KeyCode::F(8) => self.act(Action::Remember),
                KeyCode::F(11) => self.act(Action::Walk),
                KeyCode::F(9) if self.tab == Action::Tasks => self.act(Action::Queue(TaskMode::Once)),
                KeyCode::F(10) if self.tab == Action::Tasks => self.act(Action::Queue(TaskMode::Permanent)),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.stop(),
                KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => self.act(Action::Post),
                KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => self.act(Action::Save),
                KeyCode::Up | KeyCode::Down => {
                    let ids: Vec<_> = match self.tab {
                        Action::Feed => self.snapshot.events.iter().map(|(id, _)| *id).collect(),
                        Action::Tasks => self.snapshot.task_events.clone(),
                        _ => Vec::new(),
                    };
                    if let Some(last) = ids.len().checked_sub(1) {
                        let index = match ids.iter().position(|id| Some(*id) == self.target) {
                            Some(i) if key.code == KeyCode::Down => i.saturating_sub(1),
                            Some(i) => (i+1).min(last),
                            None => last,
                        };
                        self.act(Action::Select(ids[index]));
                        self.scroll = self.rows.iter().position(|(id, _)| *id == self.target).unwrap_or(0);
                    }
                }
                KeyCode::Backspace => { self.draft.pop(); }
                KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(5),
                KeyCode::PageDown => self.scroll = self.scroll.saturating_add(5),
                KeyCode::Char(c) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                    self.append(c);
                }
                _ => {}
            },
            Event::Paste(text) => {
                let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
                for c in normalized.chars().filter(|c| !c.is_control() || *c == '\n') {
                    if !self.append(c) { break; }
                }
            }
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some((_, action)) = self.buttons.iter()
                        .find(|(r, _)| rect_contains(*r, mouse.column, mouse.row)) {
                        self.act(*action);
                    }
                }
                MouseEventKind::ScrollUp => self.scroll = self.scroll.saturating_sub(3),
                MouseEventKind::ScrollDown => self.scroll = self.scroll.saturating_add(3),
                _ => {}
            },
            _ => {}
        }
    }
    fn append(&mut self, c: char) -> bool {
        if self.draft.len() + c.len_utf8() > v2::MAX_TEXT_BYTES {
            self.note = format!("Draft limit reached ({} bytes).", v2::MAX_TEXT_BYTES);
            return false;
        }
        self.note.clear();
        self.draft.push(c);
        true
    }

    fn bar(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect, items: &[(&str, Action)]) {
        let mut x = area.x;
        let mut y = area.y;
        for (label, action) in items {
            let width = (label.len() as u16 + 2).min(area.width);
            if x + width > area.right() { x = area.x; y += 1; }
            if y >= area.bottom() { break; }
            let rect = Rect::new(x, y, width, 1);
            let style = if *action == self.tab || *action == self.mode {
                Style::default().bg(SPORE_CYAN).fg(VOID_BG).add_modifier(Modifier::BOLD)
            } else if matches!(action, Action::Ask | Action::Stop) {
                Style::default().fg(SPORE_CYAN).bg(ACTIVE_BG)
            } else {
                Style::default().fg(BONE_WHITE).bg(PILL_BG)
            };
            frame.render_widget(Paragraph::new(format!("[{label}]")).style(style), rect);
            self.buttons.push((rect, *action)); x += width + 1;
        }
    }

    fn wrap_entries(&mut self, width: u16) {
        if self.wrap_width == width { return; }
        self.wrap_width = width;
        self.rows.clear();
        let count = match self.tab {
            Action::Tasks => self.snapshot.tasks.len(),
            Action::Memory => self.snapshot.memories.len(),
            _ => self.snapshot.events.len(),
        };
        for index in (0..count).rev() {
            let (id, text) = match self.tab {
                Action::Tasks => (Some(self.snapshot.task_events[index]), &self.snapshot.tasks[index]),
                Action::Memory => (None, &self.snapshot.memories[index]),
                _ => {
                    let (id, text) = &self.snapshot.events[index];
                    (Some(*id), text)
                }
            };
            let answer = self.tab == Action::Feed && self.snapshot.answers.binary_search(&id.unwrap_or(0)).is_ok();
            let first = if self.tab == Action::Feed { format!(" #{}  ", id.unwrap()) } else { " · ".into() };
            for (i, line) in text.split('\n').enumerate() {
                let color = if i == 0 && answer { SPORE_CYAN } else { BONE_WHITE };
                let prefix = if i == 0 { first.as_str() } else { "   " };
                let wrapped = wrap_prefixed_line(prefix, Style::default().fg(SUB_TEAL), line,
                    Style::default().fg(color), None, width as usize);
                self.rows.extend(wrapped.into_iter().map(|row| (id, row)));
            }
        }
    }

    pub(super) fn draw(&mut self, frame: &mut ratatui::Frame<'_>) {
        self.buttons.clear();
        let area = frame.area();
        frame.render_widget(Block::default().style(Style::default().bg(VOID_BG).fg(BONE_WHITE)), area);
        if area.width < 30 || area.height < 16 {
            frame.render_widget(Paragraph::new("Town Square · resize to 30x16\nEsc · Back"), area);
            return;
        }
        let wide = area.width >= 72;
        let live = !self.models.is_empty();
        let title = if live && area.width >= 42 {
            format!(" ◈ Town Square  ·  Live  ·  {} selected", self.models.len())
        } else if live {
            format!(" ◈ Town Square · {} selected", self.models.len())
        } else { " ◈ Town Square  ·  Local".to_owned() };
        let model_line = if live {
            self.models.join(" · ")
        } else { "F2 to choose models · Save locally without a model".into() };
        let mut names = wrap_prefixed_line(" ", Style::default(), &model_line,
            Style::default().fg(GHOST_MUTED), None, area.width as usize);
        let limit = if area.height >= 22 { 3 } else { 1 };
        if names.len() > limit {
            names.truncate(limit);
            names[limit-1] = Line::styled(" … F2 to view all models", Style::default().fg(GHOST_MUTED));
        }
        let header = 1 + names.len() as u16;
        let rows = Layout::vertical([
            Constraint::Length(header),
            Constraint::Length(if area.width >= 74 { 1 } else if area.width >= 35 { 2 } else { 3 }),
            Constraint::Min(3),
            Constraint::Length(if area.width >= 68 { 1 } else if area.width >= 38 { 2 } else { 3 }),
            Constraint::Length(3),
            Constraint::Length(2),
        ]).split(area);
        let mut top = vec![Line::styled(title, Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD))];
        top.extend(names);
        frame.render_widget(Paragraph::new(top).style(Style::default().bg(PANEL_BG)), rows[0]);
        self.bar(frame, rows[1], &[
            (if wide { "Esc Back" } else { "Back" },Action::Back),
            ("F2 Models",Action::Models),("Feed",Action::Feed),("Tasks",Action::Tasks),
            ("Memory",Action::Memory),("Walk 3D",Action::Walk),(if wide { "F5 Refresh" } else { "Refresh" },Action::Refresh)
        ]);

        let (name, count, empty) = match self.tab {
            Action::Tasks => ("Tasks", self.snapshot.tasks.len(), "Choose New task and type a request."),
            Action::Memory => ("Memory", self.snapshot.memories.len(), "Select an answer in Feed and choose Remember. Recent memories are shared with the models."),
            _ => ("Feed", self.snapshot.events.len(), "Type below to ask your models, or choose Save only."),
        };
        let border = |label: String| Block::bordered().border_type(BorderType::Rounded)
            .border_style(Style::default().fg(BORDER_TEAL))
            .title(Span::styled(label, Style::default().fg(SPORE_CYAN)));
        let list = border(format!(" {name} · {count} "));
        let body = list.inner(rows[2]);
        frame.render_widget(list, rows[2]);
        if count == 0 && self.tab == Action::Feed && body.width >= 55 && body.height >= 7 {
            let guide = vec![
                Line::styled("✦  Start a discussion  ✦", Style::default().fg(GOLD).add_modifier(Modifier::BOLD)),
                Line::raw(if live { "Type a post and press Enter to ask your models." }
                    else { "Choose models with F2, then return with F6." }),
                Line::raw(""),
                Line::styled("Models can reply, consult each other or hand off.", Style::default().fg(GHOST_MUTED)),
                Line::styled("Save only keeps a post local until you share it.", Style::default().fg(GHOST_MUTED)),
            ];
            let art = if body.height >= 11 { (body.height - 6).min(12) } else { 0 };
            sky::draw(frame, Rect { height: art, ..body }, sky::Scene::Town);
            let top = body.y + art + (body.height - art - guide.len() as u16) / 2;
            frame.render_widget(Paragraph::new(guide).centered(), Rect::new(body.x, top, body.width, 5));
        } else if count == 0 {
            frame.render_widget(Paragraph::new(empty).wrap(Wrap { trim: true })
                .style(Style::default().fg(GHOST_MUTED)), body);
        }
        self.wrap_entries(body.width);
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(usize::from(body.height)));
        for (i, (id, row)) in self.rows.iter().skip(self.scroll).take(body.height as usize).enumerate() {
            let rect = Rect::new(body.x, body.y + i as u16, body.width, 1);
            let selected = id.is_some() && *id == self.target && self.mode == Action::Reply;
            let bg = if selected { ACTIVE_BG } else { VOID_BG };
            frame.render_widget(Paragraph::new(row.clone()).style(Style::default().bg(bg)), rect);
            if let Some(id) = id { self.buttons.push((rect,Action::Select(*id))); }
        }

        let ask = if self.pending.is_some() { ("F7 Stop", Action::Stop) } else { ("F7 Ask", Action::Ask) };
        if self.tab == Action::Tasks {
            self.bar(frame, rows[3], &[
                ("New task", Action::Propose), ("Save only", Action::Save),
                ("F9 Once", Action::Queue(TaskMode::Once)),
                ("F10 Permanent", Action::Queue(TaskMode::Permanent)), ask,
            ]);
        } else {
            self.bar(frame, rows[3], &[
                ("Post", Action::Post), ("Reply", Action::Reply), ("New task", Action::Propose),
                ("Save only",Action::Save), ask, ("F8 Remember", Action::Remember)
            ]);
        }
        let mode = match self.mode {
            Action::Reply => self.target.map(|id| format!("Reply to #{id}")).unwrap_or_else(|| "Select a post".into()),
            Action::Propose => "New task".into(),
            _ => "Post".into(),
        };
        let verb = if !live { "F2 models" } else if self.pending.is_some() { "Draft" } else { "Enter asks" };
        let input = border(format!(" {mode} · {verb} "));
        let field = input.inner(rows[4]);
        frame.render_widget(input, rows[4]);
        let draft = self.draft.replace('\n', " ↵ ");
        let mut lines = wrap_prefixed_line(" ", Style::default(), &draft, Style::default().fg(BONE_WHITE),
            Some(("▍",Style::default().fg(SPORE_CYAN))), field.width as usize);
        if let Some(last) = lines.pop() { frame.render_widget(last, field); }
        let status = if let Some(job) = &self.pending {
            format!("Working · {} · {}s · F7 stops · Esc stops and exits",
                job.progress.status(), job.started.elapsed().as_secs())
        } else if !self.note.is_empty() {
            self.note.clone()
        } else if self.tab == Action::Tasks {
            "F9/F10 queue the draft for the live worker · Provider usage applies.\nCtrl+S saves locally · Esc back".into()
        } else if wide {
            "Tab views · ↑ ↓ select · F7 ask · Ctrl+S save only · Esc back\nAsking shares the thread and recent memories. Provider usage applies.".into()
        } else { "Tab views · Esc back\nAsking uses provider quota.".into() };
        frame.render_widget(Paragraph::new(status).wrap(Wrap { trim: true })
            .style(Style::default().fg(SUB_TEAL)), rows[5]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clelie_providers::mock::MockProvider;
    use clelie_core::card::{EditGrammar, PrivilegeTier};
    use std::time::Duration;

    fn panel() -> (WorldPanel, PathBuf) {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        (WorldPanel::from_dir(Ok(dir.clone())), dir)
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(event::KeyEvent::new(code, KeyModifiers::empty()))
    }

    #[test]
    fn task_shortcut_respects_drafts_and_requires_a_successful_save() {
        let (mut panel, dir) = panel();
        panel.handle(Event::Paste("existing post".into()));
        panel.new_task();
        assert!(panel.mode == Action::Post);
        assert_eq!(panel.draft, "existing post");
        panel.draft.clear();
        panel.new_task();
        assert!(panel.mode == Action::Propose);
        panel.act(Action::Save);
        assert!(!panel.take_saved_task());
        panel.handle(Event::Paste("Check the sky".into()));
        panel.act(Action::Save);
        assert!(panel.take_saved_task());
        assert!(!panel.take_saved_task());
        assert!(!panel.busy());
        assert_eq!(panel.snapshot.tasks.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn queue_shortcuts_share_the_board_and_keep_local_drafts_private() {
        let (mut panel, dir) = panel();
        panel.new_task();
        for (text, code) in [("ongoing", 10), ("one-time", 9)] {
            panel.handle(Event::Paste(text.into()));
            panel.handle(key(KeyCode::F(code)));
        }
        panel.new_task();
        panel.handle(Event::Paste("save only".into()));
        panel.act(Action::Save);
        let items = board::list(&dir).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].mode, TaskMode::Permanent);
        assert_eq!(items[1].mode, TaskMode::Once);
        assert_eq!(panel.snapshot.tasks.len(), 3);
        assert!(!panel.busy());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn panel_mouse_controls_and_input_are_isolated() {
        let (mut panel, _) = panel();
        panel.handle(Event::Paste("hello".into()));
        panel.handle(key(KeyCode::Enter));
        assert!(panel.requested.is_none());
        assert_eq!(panel.draft, "hello");
        for (w,h) in [(80,24),(48,18),(30,16),(10,5),(1,1)] {
            panel.show(Action::Feed);
            let backend = ratatui::backend::TestBackend::new(w,h);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|f| panel.draw(f)).unwrap();
            if w >= 30 {
                for action in [Action::Ask, Action::Save, Action::Remember, Action::Models, Action::Walk] {
                    assert!(panel.buttons.iter().any(|(_,a)| *a == action));
                }
                let (r,_) = *panel.buttons.iter().find(|(_,a)| *a == Action::Tasks).unwrap();
                panel.handle(Event::Mouse(event::MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left), column:r.x, row:r.y, modifiers:KeyModifiers::empty()
                }));
                assert!(panel.tab == Action::Tasks);
                terminal.draw(|f| panel.draw(f)).unwrap();
                for action in [Action::Ask, Action::Save, Action::Queue(TaskMode::Once), Action::Queue(TaskMode::Permanent)] {
                    assert!(panel.buttons.iter().any(|(_,a)| *a == action), "missing task control at width {w}");
                }
            }
        }
        panel.act(Action::Back);
        assert!(panel.go_back);
        assert_eq!(panel.draft,"hello");
    }

    #[test]
    fn keyboard_steps_and_replies_use_the_local_journal() {
        let (mut panel, dir) = panel();
        panel.handle(Event::Paste("First post".into()));
        panel.act(Action::Save);
        panel.handle(key(KeyCode::Down));
        panel.handle(Event::Paste("Follow-up".into()));
        panel.act(Action::Save);
        assert_eq!(panel.snapshot.events[1].1, "You replied to #0  ·  Follow-up");
        assert!(panel.requested.is_none());
        for _ in 0..5 { v2::step_silent(&dir).unwrap(); }
        panel.refresh();
        panel.handle(key(KeyCode::Tab));
        assert!(panel.tab == Action::Tasks);
        assert_eq!(panel.snapshot.tasks[0], "#1 [remembered] First post");
        panel.handle(key(KeyCode::Tab));
        assert!(panel.tab == Action::Memory);
        assert_eq!(panel.snapshot.memories.len(), 1);
        panel.handle(key(KeyCode::F(4)));
        panel.handle(Event::Paste("Next task".into()));
        panel.handle(key(KeyCode::Esc));
        assert!(panel.go_back);
        panel.open(vec![]);
        assert_eq!(panel.draft,"Next task");
        panel.act(Action::Save);
        assert!(panel.tab == Action::Tasks);
        assert_eq!(panel.snapshot.tasks[1], "#2 [open] Next task");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn selected_model_answers_task_and_saved_answer_survives_reopening() {
        let (mut panel, dir) = panel();
        let mut registry = CardRegistry::new();
        registry.register(crate::mock_card("chosen", EditGrammar::Hashline, EditGrammar::StrReplace,
            PrivilegeTier::Privileged, None));
        panel.open(vec!["chosen".into()]);
        panel.act(Action::Propose);
        panel.handle(Event::Paste("Write a plan".into()));
        panel.handle(key(KeyCode::Enter));
        let mut engine = live_world::engine(registry, &dir, &dir.join("traces"));
        engine.register_provider("chosen", Arc::new(MockProvider::from_handlers(vec![Box::new(|req| {
            assert_eq!(req.model,"chosen");
            assert!(req.tools.is_empty() && req.dynamic_suffix.is_empty());
            assert!(req.messages[0].text_summary().contains("Write a plan"));
            crate::CompletionResponse {
                content: vec![crate::ContentBlock::Text {text:"Plan A".into()}],
                usage: crate::TokenUsage::default(), truncated_by_max_tokens:false
            }
        })])));
        let question = panel.requested.take().unwrap();
        let answer = live_world::ask(engine, &panel.models, question, Arc::default()).await.unwrap();
        panel.pending = Some(Pending { progress: Arc::default(), started: Instant::now(),
            handle: tokio::spawn(async move { Ok(answer) }) });
        tokio::time::timeout(Duration::from_secs(2), async {
            while panel.pending.is_some() {
                tokio::task::yield_now().await;
                panel.poll().await;
            }
        }).await.unwrap();
        assert!(panel.snapshot.events[1].1.contains("chosen → #0\nPlan A"));
        assert_eq!(panel.snapshot.tasks[0], "#1 [answered] Write a plan");
        panel.handle(key(KeyCode::F(8)));
        panel.open(vec!["other".into()]);
        assert_eq!(panel.snapshot.memories.len(),1);
        assert_eq!(panel.snapshot.events.len(),3);
        assert!(panel.requested.is_none() && panel.pending.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn stopping_discards_late_answers_and_allows_retry_without_duplicate_posts() {
        let (mut panel, dir) = panel();
        panel.open(vec!["example".into()]);
        panel.handle(Event::Paste("Hello".into()));
        panel.handle(key(KeyCode::Enter));
        panel.start_requested(&crate::DiscoveredRegistry::default(), &dir.join("traces")).await;
        panel.handle(key(KeyCode::F(7)));
        panel.poll().await;
        assert!(panel.pending.is_none());
        panel.handle(key(KeyCode::F(7)));
        assert!(panel.requested.is_some());
        assert_eq!(v2::snapshot(&dir).unwrap().events.len(),1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

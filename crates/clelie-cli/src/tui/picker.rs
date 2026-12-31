//! Model selection is isolated from the conversation input, including pasted text.
use super::*;
use crate::onboarding::{self, pick, setup_hint};
use clelie_providers::discovery::{Endpoint, ProviderPreset, PROVIDERS};
use crate::{effective_api_key_env, is_local_ollama_card};
use clelie_providers::traits::AccountModel as Model;
use std::collections::HashMap;

#[derive(Default)]
enum SessionStatus {
    #[default]
    Unknown,
    Checking(JoinHandle<Result<bool, clelie_providers::traits::ProviderError>>),
    SignedIn,
    SignIn,
}

enum Account {
    Loading { login: bool, task: JoinHandle<Result<Option<Vec<Model>>>> },
    SignIn,
    Choose { models: Vec<Model>, cursor: usize },
    Error(String),
}

#[derive(Clone)]
enum Action {
    Toggle(usize),
    Provider(&'static ProviderPreset),
    Field(usize),
    Save,
    Submit,
    Refresh,
    World,
    Cancel,
}

const MIN_WIDTH: u16 = 48;
const MIN_HEIGHT: u16 = 17;
const MAX_WIDTH: u16 = 94;
const MAX_HEIGHT: u16 = 30;
const HEADER_ROWS: u16 = 3;
const NOTE_ROWS: u16 = 3;
const FIELD_ROWS: u16 = 2; // Label and input
const BUTTON_GAP: u16 = 2;
const BACK_LABEL: &str = " Esc · Back ";
const FORM_FIELDS: &[(&str, &str)] = &[
    ("Model ID", "Name used by the provider"),
    ("API base URL", "https://your-server/v1"),
    ("Key variable · optional", "Environment variable name only"),
];

fn picker_row(area: Rect, y: u16) -> Rect {
    Rect::new(area.x + 1, area.y + y, area.width.saturating_sub(2), 1)
}

struct AddForm {
    provider: &'static ProviderPreset,
    fields: [String; FORM_FIELDS.len()],
    focus: usize,
}

impl AddForm {
    fn count(&self) -> usize {
        if self.provider.endpoint == Endpoint::Custom { FORM_FIELDS.len() } else { 1 }
    }

    fn save(
        &self,
        disc: &mut DiscoveredRegistry,
        cards_dir: Option<&Path>,
    ) -> Result<(Vec<String>, String)> {
        let [model, base, key] = &self.fields;
        let card = onboarding::profile(disc, self.provider, model, base, key)?;
        onboarding::add(disc, cards_dir, card)
    }
}

fn input_line(frame: &mut ratatui::Frame<'_>, area: Rect, text: &str, hint: &str, focused: bool) {
    let entry = Line::from(vec![
        Span::styled(if focused { " › " } else { "   " }, Style::default().fg(SPORE_CYAN)),
        Span::raw(text),
        Span::styled(if focused { "▍" } else { "" }, Style::default().fg(SPORE_CYAN)),
        Span::styled(if text.is_empty() { hint } else { "" }, Style::default().fg(GHOST_MUTED)),
    ]);
    let scroll = entry.width().saturating_sub(area.width as usize) as u16;
    frame.render_widget(Paragraph::new(entry).style(Style::default().fg(BONE_WHITE).bg(VOID_BG))
        .scroll((0, scroll)), area);
}

#[derive(Default)]
pub(super) struct Picker {
    selected: Vec<String>,
    cursor: usize,
    input: String,
    form: Option<AddForm>,
    account: Option<Account>,
    provider: AccountProvider,
    sessions: HashMap<AccountProvider, SessionStatus>,
    provider_focus: Option<usize>,
    note: String,
    buttons: Vec<(Rect, Action)>,
}

impl Picker {
    pub(super) fn selected(&self) -> &[String] {
        &self.selected
    }

    pub(super) fn new(selected: Vec<String>, disc: &DiscoveredRegistry) -> Self {
        let note = disc.warnings.first().cloned().unwrap_or_default();
        let mut picker = Self { selected, note, ..Self::default() };
        picker.check_session(disc);
        picker
    }

    pub(super) fn reconnect(selected: Vec<String>, provider: AccountProvider) -> Self {
        Self {
            selected,
            provider,
            sessions: HashMap::from([(provider, SessionStatus::SignIn)]),
            account: Some(Account::SignIn),
            ..Self::default()
        }
    }

    fn check_session(&mut self, disc: &DiscoveredRegistry) {
        for (_, status) in self.sessions.drain() {
            if let SessionStatus::Checking(task) = status { task.abort(); }
        }
        for card in disc.registry.list() {
            if let Some(provider) = AccountProvider::from_kind(card.provider) {
                self.sessions.entry(provider).or_insert_with(|| {
                    SessionStatus::Checking(tokio::spawn(provider.signed_in()))
                });
            }
        }
    }

    fn button(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect, action: Action, text: &str) {
        self.buttons.push((area, action));
        frame.render_widget(
            Paragraph::new(text).style(Style::default().fg(SPORE_CYAN).bg(PILL_BG)),
            area,
        );
    }

    // Keep the click target and the space reserved for its label in sync.
    fn footer_button(
        &mut self,
        frame: &mut ratatui::Frame<'_>,
        row: Rect,
        width: u16,
        action: Action,
        text: &str,
    ) -> Rect {
        let cell = Rect { width, ..row };
        self.button(frame, cell, action, text);
        Rect { x: cell.right() + BUTTON_GAP, ..row }
    }

    fn move_cursor(&mut self, delta: isize) {
        self.provider_focus = None;
        if let Some(Account::Choose { models, cursor }) = &mut self.account {
            *cursor = cursor.saturating_add_signed(delta).min(models.len().saturating_sub(1));
        } else if let Some(form) = &mut self.form {
            form.focus = form.focus.saturating_add_signed(delta).min(form.count() - 1);
        } else {
            self.cursor = self.cursor.saturating_add_signed(delta);
        }
    }

    fn edit(&mut self) -> &mut String {
        self.note.clear();
        self.provider_focus = None;
        match &mut self.form {
            Some(form) => &mut form.fields[form.focus],
            None => &mut self.input,
        }
    }

    pub(super) fn connect(&mut self, provider: AccountProvider, login: bool) {
        if let Some(SessionStatus::Checking(task)) = self.sessions.remove(&provider) {
            task.abort();
        }
        self.provider = provider;
        self.provider_focus = None;
        self.note.clear();
        self.account = Some(Account::Loading {
            login,
            task: tokio::spawn(provider.catalog(login)),
        });
    }

    pub(super) async fn poll_account(&mut self) {
        for status in self.sessions.values_mut() {
            if let SessionStatus::Checking(task) = status {
                if task.is_finished() {
                    *status = match task.await {
                        Ok(Ok(true)) => SessionStatus::SignedIn,
                        Ok(Ok(false)) => SessionStatus::SignIn,
                        _ => SessionStatus::Unknown,
                    };
                }
            }
        }
        let Some(Account::Loading { task, .. }) = &mut self.account else { return };
        if !task.is_finished() { return; }
        self.account = Some(match task.await {
            Ok(Ok(Some(models))) => {
                self.sessions.insert(self.provider, SessionStatus::SignedIn);
                Account::Choose { models, cursor: 0 }
            }
            Ok(Ok(None)) => {
                self.sessions.insert(self.provider, SessionStatus::SignIn);
                Account::SignIn
            }
            Ok(Err(err)) => Account::Error(err.to_string()),
            Err(_) => Account::Error(format!("Could not start {}.", self.provider.cli())),
        });
    }

    fn draw_account(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect) {
        let row = |y| picker_row(area, y);
        let last = area.height-1;
        let style = Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD);
        frame.render_widget(Paragraph::new(self.provider.title()).style(style), row(0));
        let Some(account) = &self.account else { return };
        let agy = self.provider == AccountProvider::Antigravity;
        let (hint, button) = match account {
            Account::Loading { login, .. } if agy => (
                if *login { "Finish signing in with Google in your browser." }
                else { "Checking Antigravity sign-in and available models…" }, None
            ),
            Account::SignIn if agy => (
                "Sign in with Google in your browser. Antigravity CLI manages the account on this computer.",
                Some(" Sign in with Google ")
            ),
            Account::Loading { login, .. } => (
                if *login { "Finish signing in with ChatGPT in your browser." }
                else { "Checking your Codex sign-in and available models…" }, None
            ),
            Account::SignIn => (
                "Connect your ChatGPT account through Codex. Sign-in opens in your browser and changes the account used by the local Codex CLI.",
                Some(" Sign in with ChatGPT ")
            ),
            Account::Error(message) => (message.as_str(), Some(" Try again ")),
            Account::Choose { models, cursor } => {
                let list_start = 1 + NOTE_ROWS;
                let footer_rows = 3; // Spacing and action buttons
                let slots = usize::from(area.height - list_start - footer_rows);
                let offset = cursor / slots * slots;
                for (i, model) in models.iter().enumerate().skip(offset).take(slots) {
                    let line = row(list_start + (i-offset) as u16);
                    let active = i == *cursor;
                    let marker = if active { "›" } else { " " };
                    let label = format!(" {marker}  {}", model.display_name);
                    let mut text = Paragraph::new(label);
                    if active { text = text.style(style.bg(ACTIVE_BG)); }
                    frame.render_widget(text, line);
                    self.buttons.push((line, Action::Toggle(i)));
                }
                let hint = if agy { "Choose a model from agy. Your Antigravity plan limits apply." }
                    else { "Choose a model available through Codex. Your ChatGPT plan limits apply." };
                (hint, Some(" Enter · Add model "))
            }
        };
        let message = if self.note.is_empty() { hint } else { &self.note };
        frame.render_widget(Paragraph::new(message).wrap(ratatui::widgets::Wrap { trim: true }),
            Rect { height: NOTE_ROWS, ..row(1) });
        const ACCOUNT_ACTION_WIDTH: u16 = 23;
        let actions = row(last);
        if let Some(label) = button {
            self.button(frame, Rect { width: ACCOUNT_ACTION_WIDTH, ..actions }, Action::Submit, label);
        }
        let back = Rect {
            x: actions.x + ACCOUNT_ACTION_WIDTH + BUTTON_GAP,
            width: BACK_LABEL.len() as u16,
            ..actions
        };
        self.button(frame, back, Action::Cancel, BACK_LABEL);
    }

    fn account_action(&mut self, action: Option<Action>, state: &mut CockpitState, dir: Option<&Path>) {
        match (&mut self.account, action) {
            (_, Some(Action::Cancel)) => {
                if let Some(Account::Loading { task, .. }) = self.account.take() {
                    task.abort();
                }
                self.account = None;
                self.note.clear();
            }
            (Some(Account::SignIn), Some(Action::Submit)) => self.connect(self.provider, true),
            (Some(Account::Error(_)), Some(Action::Submit)) => self.connect(self.provider, false),
            (Some(Account::Choose { models, cursor }), Some(action @ (Action::Toggle(_) | Action::Submit))) => {
                let index = if let Action::Toggle(i) = action { i } else { *cursor };
                let Some(model) = models.get(index) else { return };
                match onboarding::add_subscription(&mut state.disc, dir, self.provider, model) {
                    Err(err) => self.note = err.to_string(),
                    Ok((ids, _)) => {
                        self.note = format!("{} selected via {}. Enter to start.", model.display_name, self.provider.name());
                        self.account = None;
                        self.accept(ids);
                    }
                }
            }
            _ => {}
        }
    }

    fn accept(&mut self, ids: Vec<String>) {
        self.form = None;
        self.input.clear();
        for id in ids {
            if !self.selected.contains(&id) {
                self.selected.push(id);
            }
        }
    }

    fn draw_form(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect) {
        let Some(form) = &self.form else { return };
        let row = |n| picker_row(area, n);
        let title = format!("Add model  /  {}", form.provider.name);
        frame.render_widget(Paragraph::new(title).style(Style::default().fg(SPORE_CYAN)
            .add_modifier(Modifier::BOLD)), row(0));
        let help = match form.provider.key_env {
            Some(key) => format!("Authentication uses {key}"),
            None if form.provider.endpoint == Endpoint::Ollama => "Use an installed Ollama tag.".into(),
            None => "Use an OpenAI-compatible API base URL.".into(),
        };
        frame.render_widget(Paragraph::new(help), row(1));
        for (i, (label, hint)) in FORM_FIELDS.iter().enumerate().take(form.count()) {
            let y = HEADER_ROWS + FIELD_ROWS * i as u16;
            let fg = if form.focus == i { SPORE_CYAN } else { GHOST_MUTED };
            frame.render_widget(Paragraph::new(*label).style(Style::default().fg(fg)), row(y));
            let hint = if form.provider.name == "deepseek" {
                "deepseek-flash or deepseek-v4-pro"
            } else {
                hint
            };
            input_line(frame, row(y + 1), &form.fields[i], hint, i == form.focus);
            self.buttons.push((
                Rect {
                    height: FIELD_ROWS,
                    ..row(y)
                },
                Action::Field(i),
            ));
        }
        let y = area.height - NOTE_ROWS - 2; // Gap and action row
        let help = if self.note.is_empty() { "Never paste a secret. Tab changes fields." } else { &self.note };
        frame.render_widget(Paragraph::new(help).wrap(ratatui::widgets::Wrap { trim: true })
            .style(Style::default().fg(BONE_WHITE)), Rect { height: NOTE_ROWS, ..row(y) });
        let next = form.focus+1 < form.count();
        let last = row(area.height-1);
        let label = if next { " Enter · Next " } else { " Enter · Save " };
        let back = self.footer_button(frame, last, Span::raw(label).width() as u16, Action::Submit, label);
        let save = self.footer_button(frame, back, BACK_LABEL.len() as u16, Action::Cancel, BACK_LABEL);
        if next {
            let label = "  Save  ";
            self.footer_button(frame, save, label.len() as u16, Action::Save, label);
        }
    }

    pub(super) fn draw(&mut self, frame: &mut ratatui::Frame<'_>, disc: &DiscoveredRegistry) {
        self.buttons.clear();
        let full = frame.area();
        frame.render_widget(Block::default().style(Style::default().bg(VOID_BG)), full);
        if full.width < MIN_WIDTH || full.height < MIN_HEIGHT {
            frame.render_widget(Paragraph::new(format!("Resize to {MIN_WIDTH} × {MIN_HEIGHT} or use clelie --plain")), full);
            return;
        }
        let w = full.width.min(MAX_WIDTH);
        let h = full.height.min(MAX_HEIGHT);
        let panel = Rect::new((full.width-w)/2, (full.height-h)/2, w, h);
        let block = Block::bordered()
            .title(Span::styled(" ◈ clelie  /  Models ", Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD)))
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(BORDER_TEAL))
            .style(Style::default().bg(PANEL_BG).fg(BONE_WHITE));
        let area = block.inner(panel);
        frame.render_widget(block, panel);
        if self.account.is_some() {
            self.draw_account(frame, area);
            return;
        }
        if self.form.is_some() {
            self.draw_form(frame, area);
            return;
        }
        let Rect { x, width, .. } = picker_row(area, 0);
        let row = |y| Rect::new(x, y, width, 1);
        let style = |color| Style::default().fg(color);
        let top = area.y;
        let bottom = area.bottom() - 1;
        let cards = ordered_cards(&disc.registry, &disc.live_ollama_models, &disc.ollama_host);
        self.cursor = self.cursor.min(cards.len().saturating_sub(1));
        let title = if width >= 58 { "✦  Choose your crew" } else { "Choose models" };
        frame.render_widget(Paragraph::new(title).style(
            style(GOLD).add_modifier(Modifier::BOLD)), row(top));
        let refresh = " F5 Refresh ";
        let refresh_width = refresh.len() as u16;
        let refresh_area = Rect::new(x + width - refresh_width, top, refresh_width, 1);
        let world = " F6 Town Square ";
        let world_width = world.len() as u16;
        self.button(frame, Rect::new(refresh_area.x - world_width - 1, top, world_width, 1), Action::World, world);
        self.button(frame, refresh_area, Action::Refresh, refresh);
        let full_help = "Click or use ↑ ↓ and Space to select. Enter starts the conversation.";
        let help = if usize::from(width) > Span::raw(full_help).width() {
            full_help
        } else {
            "↑ ↓ move   Space select   Enter continue"
        };
        frame.render_widget(Paragraph::new(help).style(style(GHOST_MUTED)), row(top+1));
        // Lay out the footer from the bottom so model rows never overlap it.
        let hint_rows = 2;
        let hint_y = bottom - hint_rows;
        let input_y = hint_y - 1;
        let provider_rows = 2;
        let providers_y = input_y - provider_rows;
        let heading_y = providers_y - 1;
        let selected_y = heading_y - 2; // Leave a blank line under the selection.
        let list_y = top + HEADER_ROWS;
        let slots = usize::from(selected_y - list_y);
        let offset = (self.cursor / slots) * slots;
        if cards.is_empty() {
            frame.render_widget(
                Paragraph::new("No models found. Add one below or start Ollama and refresh.")
                    .wrap(ratatui::widgets::Wrap { trim: true }).style(style(SUB_TEAL)),
                Rect::new(x, list_y, width, FIELD_ROWS),
            );
        }
        for (index, card) in cards.iter().enumerate().skip(offset).take(slots) {
            let line = row(list_y + (index - offset) as u16);
            self.buttons.push((line, Action::Toggle(index)));
            let order = self.selected.iter().position(|id| id == &card.id);
            let mark = order.map(|n| format!("[{}]", n+1)).unwrap_or_else(|| "[ ]".into());
            let account = AccountProvider::from_kind(card.provider);
            let label = if let Some(provider) = account {
                format!("{}  ·  {}", provider.name(), card.model_name)
            } else if is_local_ollama_card(card, &disc.ollama_host) {
                format!("ollama/{}", card.model_name)
            } else {
                format!("{}  ·  {}", card.id, card.model_name)
            };
            let status = if let Some(provider) = account {
                match self.sessions.get(&provider).unwrap_or(&SessionStatus::Unknown) {
                    SessionStatus::Checking(_) => "checking…",
                    SessionStatus::SignedIn => "signed in",
                    SessionStatus::SignIn => "sign in",
                    SessionStatus::Unknown if provider == AccountProvider::Antigravity => "check agy",
                    SessionStatus::Unknown => "check Codex",
                }.to_string()
            } else if setup_hint(disc, card).is_none() {
                if is_local_ollama_card(card, &disc.ollama_host) {
                    "ready".to_string()
                } else {
                    "configured".to_string()
                }
            } else if let Some(key) = effective_api_key_env(card) {
                format!("set {key}")
            } else {
                "offline".to_string()
            };
            let fg = if order.is_some() { GOLD } else { BONE_WHITE };
            let bg = if index == self.cursor { ACTIVE_BG } else { PANEL_BG };
            let arrow = if self.cursor == index { "›" } else { " " };
            let prefix = format!("{arrow}{:>2} {mark} ", index + 1);
            let used = Span::raw(&prefix).width() + Span::raw(&status).width() + 2; // Gap and margin
            let size = usize::from(width).saturating_sub(used);
            let text = format!("{prefix}{label:<size$.size$} {status}");
            frame.render_widget(Paragraph::new(text).style(style(fg).bg(bg)), line);
        }

        let used = if cards.is_empty() { FIELD_ROWS } else { cards.len().min(slots) as u16 };
        let space = selected_y.saturating_sub(list_y + used);
        if space >= 5 {
            let h = space.min(8);
            let preview = Rect::new(x, selected_y-h, width, h);
            if self.selected.is_empty() {
                sky::draw(frame, preview, sky::Scene::Observatory);
            } else {
                sky::crew(frame, Rect { y: preview.y+(h-5)/2, ..preview }, &self.selected);
            }
        }
        let selected = format!("Selected  {}", if self.selected.is_empty() {
            "none".into()
        } else { self.selected.join(" + ") });
        frame.render_widget(Paragraph::new(selected).style(style(SPORE_CYAN)), row(selected_y));
        frame.render_widget(Paragraph::new("Add a model  ·  click or Tab to choose")
            .style(style(BONE_WHITE).add_modifier(Modifier::BOLD)), row(heading_y));
        let mut px = x;
        let mut py = providers_y;
        for (i, provider) in PROVIDERS.iter().enumerate() {
            let name = match provider.name {
                "openai" => "OpenAI",
                "agy" => "Antigravity",
                "deepseek" => "DeepSeek",
                name => name,
            };
            let len = name.len() as u16 + 2;
            if px + len > x+width {
                px = x;
                py += 1;
            }
            let label = if self.provider_focus == Some(i) {
                format!("[{name}]")
            } else {
                format!(" {name} ")
            };
            self.button(frame, Rect::new(px, py, len, 1), Action::Provider(provider), &label);
            // At the minimum width the buttons' own padding separates them.
            px += len + u16::from(width >= 45);
        }
        input_line(frame, row(input_y), &self.input, "Choose a provider above or enter list numbers", self.provider_focus.is_none());
        let hint = if !self.note.is_empty() {
            self.note.as_str()
        } else if self.input.starts_with("compatible/") {
            "compatible/model https://host/v1 [KEY_ENV]"
        } else {
            "OpenAI and Antigravity support sign-in. Never paste API keys here."
        };
        frame.render_widget(Paragraph::new(hint).style(style(if self.note.is_empty() {
            GHOST_MUTED
        } else { BONE_WHITE })).wrap(ratatui::widgets::Wrap { trim: true }),
            Rect::new(x, hint_y, width, hint_rows));
        let submit = if self.provider_focus.is_some() || self.input.contains('/') { " Enter · Add " } else { " Enter · Start " };
        const SUBMIT_WIDTH: u16 = 16;
        const CANCEL_WIDTH: u16 = 13;
        let next = self.footer_button(frame, row(bottom), SUBMIT_WIDTH, Action::Submit, submit);
        let back = if self.input.is_empty() { BACK_LABEL } else { " Esc · Reset " };
        self.footer_button(frame, next, CANCEL_WIDTH, Action::Cancel, back);
    }

    // Return true only when the terminal itself should exit.
    pub(super) async fn handle(
        mut self,
        event: Event,
        state: &mut CockpitState,
        effects: &mut EffectManager<()>,
        cards_dir: Option<&Path>,
    ) -> bool {
        let action = match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Esc => Some(Action::Cancel),
                KeyCode::F(6) => Some(Action::World),
                KeyCode::F(5) if self.form.is_none() => Some(Action::Refresh),
                KeyCode::Enter => Some(Action::Submit),
                KeyCode::Tab | KeyCode::BackTab if self.account.is_none() => {
                    let back = key.code == KeyCode::BackTab;
                    if let Some(form) = &mut self.form {
                        let count = form.count();
                        form.focus = (form.focus + if back { count-1 } else { 1 }) % count;
                    } else {
                        let count = PROVIDERS.len();
                        let i = self.provider_focus.unwrap_or(count);
                        let next = (i + if back { count } else { 1 }) % (count+1);
                        self.provider_focus = (next < count).then_some(next);
                    }
                    None
                }
                KeyCode::Up => { self.move_cursor(-1); None }
                KeyCode::Down => { self.move_cursor(1); None }
                KeyCode::Char(' ') if self.account.is_some() => Some(Action::Submit),
                KeyCode::Char(' ') if self.form.is_none() && self.input.is_empty() => Some(Action::Toggle(self.cursor)),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return true,
                KeyCode::Char(c) if self.account.is_none() && !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.edit().push(c);
                    None
                }
                KeyCode::Backspace if self.account.is_none() => { self.edit().pop(); None }
                _ => None,
            },
            Event::Paste(text) if self.account.is_none() => {
                if text.trim().contains(char::is_control) {
                    self.note = "Paste one line at a time.".into();
                } else {
                    self.edit().push_str(text.trim());
                }
                None
            }
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => self.buttons.iter()
                    .find(|(r, _)| rect_contains(*r, mouse.column, mouse.row))
                    .map(|(_, action)| action.clone()),
                MouseEventKind::ScrollUp => { self.move_cursor(-1); None }
                MouseEventKind::ScrollDown => { self.move_cursor(1); None }
                _ => None,
            },
            _ => None,
        };
        if matches!(action, Some(Action::World)) {
            state.picker = Some(self);
            state.open_world();
            return false;
        }
        if self.account.is_some() {
            self.account_action(action, state, cards_dir);
            state.picker = Some(self);
            return false;
        }
        let disc = &mut state.disc;
        let action = match (action, self.provider_focus) {
            (Some(Action::Submit), Some(i)) => Some(Action::Provider(&PROVIDERS[i])),
            (other, _) => other,
        };
        let account = match &action {
            Some(Action::Provider(provider)) => AccountProvider::parse(provider.name),
            Some(Action::Submit) if self.form.is_none() => AccountProvider::parse(&self.input),
            _ => None,
        };
        if let Some(account) = account {
            self.connect(account, false);
            state.picker = Some(self);
            return false;
        }
        match action {
            Some(Action::Cancel) if self.form.is_some() || self.provider_focus.is_some() => {
                self.form = None;
                self.provider_focus = None;
                self.note.clear();
            }
            Some(Action::Cancel) if !self.input.is_empty() => {
                self.input.clear();
                self.note.clear();
            }
            Some(Action::Cancel) => return state.participants.is_empty(),
            Some(Action::Provider(provider)) => {
                self.provider_focus = None;
                self.form = Some(AddForm { provider, fields: Default::default(), focus: 0 });
                self.note.clear();
            }
            Some(Action::Field(i)) => {
                if let Some(form) = &mut self.form {
                    form.focus = i;
                }
            }
            Some(Action::World) => unreachable!(),
            Some(Action::Refresh) => {
                refresh_discovered_registry(disc, cards_dir).await;
                self.check_session(disc);
                self.selected.retain(|id| disc.registry.get(id).is_ok());
                self.note = disc.warnings.first().cloned().unwrap_or_else(|| {
                    format!("{} models ready.", ready_card_ids(disc).len())
                });
            }
            Some(Action::Toggle(index)) => {
                let cards = ordered_cards(&disc.registry, &disc.live_ollama_models, &disc.ollama_host);
                if let Some(card) = cards.get(index) {
                    self.cursor = index;
                    self.note.clear();
                    self.provider_focus = None;
                    if let Err(error) = onboarding::toggle(disc, &mut self.selected, &card.id) {
                        self.note = error.to_string();
                    }
                }
            }
            Some(submit @ (Action::Submit | Action::Save)) => {
                let result = if let Some(form) = &mut self.form {
                    if matches!(submit, Action::Submit) && form.focus+1 < form.count() {
                        form.focus += 1;
                        state.picker = Some(self);
                        return false;
                    }
                    Some(form.save(disc, cards_dir))
                } else if self.input.trim().is_empty() {
                    None
                } else {
                    Some(pick(disc, cards_dir, self.input.trim()))
                };
                if let Some(result) = result {
                    match result {
                        Err(e) => {
                            self.note = e.to_string();
                            state.picker = Some(self);
                            return false;
                        }
                        Ok((ids, note)) => {
                            self.accept(ids);
                            if !note.is_empty() {
                                self.note = note;
                                state.picker = Some(self);
                                return false;
                            }
                        }
                    }
                }
                if self.selected.is_empty() {
                    self.note = "Choose a model or add one with provider/model.".into();
                } else if let Some(provider) = self.selected.iter()
                    .filter_map(|id| AccountProvider::from_kind(disc.registry.get(id).ok()?.provider))
                    .find(|p| matches!(self.sessions.get(p), Some(SessionStatus::SignIn)))
                {
                    self.provider = provider;
                    self.note.clear();
                    self.account = Some(Account::SignIn);
                } else {
                    state.select_models(self.selected, effects);
                    return false;
                }
            }
            None => {}
        }
        state.picker = Some(self);
        false
    }
}

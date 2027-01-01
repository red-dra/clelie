//! Clelie Interactive TUI — Minimalist Astral Sigils + Mouse Click, Drag-Select & Copy.
//!
//! - Zero emojis: 1-cell geometric & astral sigils (`◈ ◉ ● ○ ✦ ⌬ ⧗ ∿ ▸ ▾ ↝ ⎘ ↻ ✕ ⏎`).
//! - Output holds prompts and final replies. Activity summarizes usage. Trace follows model turns.
//! - Website-style mouse interaction: click models & pills (with hover glow), two-finger
//!   trackpad scroll, and click-and-drag anywhere in `output` to
//!   highlight text and auto-copy directly to the macOS clipboard (`pbcopy` + OSC 52 fallback).

mod activity;
mod sky;
mod quests;
use quests::Quest;
mod picker;
mod world;
mod transcript;
mod selection;
use selection::Selection;
use unicode_segmentation::UnicodeSegmentation;
use transcript::{History, TracePane, Transcript};
use picker::Picker;
use crate::onboarding::AccountProvider;

use crate::{
    ChatOptions, Shell, Verification, card_is_ready, select_participants,
    load_registry_with_discovery, ordered_cards, parse_relay_stages, ready_card_ids,
    refresh_discovered_registry, DiscoveredRegistry,
};
use anyhow::Result;
use clelie_core::card::EditGrammar;
use clelie_core::process::truncate_utf8_bytes;
use clelie_router::engine::{PolymorphicInnerLoop, SessionMemory};
use clelie_router::team::{run_discussion, run_relay_with_session};
use clelie_trace::{EventSink, TraceEvent};
use ratatui::{
    crossterm::{
        event::{
            self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste,
            EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton,
            MouseEventKind,
        },
        execute,
    },
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread;
use std::time::{Duration, Instant};
use tachyonfx::{fx, pattern::RadialPattern, EffectManager, Interpolation};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::task::JoinHandle;

// --- Palette ---
const GOLD: Color = Color::Rgb(255, 211, 123);
const LAVENDER: Color = Color::Rgb(190, 167, 255);
const VOID_BG: Color = Color::Rgb(8, 11, 28);
const PANEL_BG: Color = Color::Rgb(14, 19, 42);
const PILL_BG: Color = Color::Rgb(29, 36, 68);
const HOVER_BG: Color = Color::Rgb(49, 57, 103);
const ACTIVE_BG: Color = Color::Rgb(24, 65, 81);
const ACTIVE_PINK_BG: Color = Color::Rgb(54, 18, 39);
const SEL_BG: Color = Color::Rgb(38, 88, 96);
const BORDER_TEAL: Color = Color::Rgb(76, 88, 142);
const SPORE_CYAN: Color = Color::Rgb(102, 252, 241);
const SUB_TEAL: Color = Color::Rgb(121, 199, 203);
const NEON_MAGENTA: Color = Color::Rgb(255, 128, 173);
const BONE_WHITE: Color = Color::Rgb(228, 247, 245);
const GHOST_MUTED: Color = Color::Rgb(161, 175, 210);

const NATIVE_COPY_TIMEOUT: Duration = Duration::from_millis(300);
const COPY_POLL_INTERVAL: Duration = Duration::from_millis(10);
const CANCEL_GRACE_PERIOD: Duration = Duration::from_millis(400);
const STATUS_FLASH_DURATION: Duration = Duration::from_millis(1_800);
const EVENT_POLL_INTERVAL: Duration = Duration::from_millis(24);
const BOOT_DURATION_MS: u32 = 550;
const RIPPLE_DURATION_MS: u32 = 380;
const RIPPLE_HSL_SHIFT: [f32; 3] = [145.0, 35.0, 16.0];
const WHEEL_ROWS: isize = 3;
const ARROW_ROWS: isize = 2;
const PAGE_ROWS: isize = 10;
const TAB_SPACES: &str = "    ";

const HEADER_ROWS: u16 = 4;
const MIN_BODY_ROWS: u16 = 8;
const INPUT_ROWS: u16 = 3;
const MIN_OUTPUT_COLUMNS: u16 = 36;
const SIDEBAR_WIDTH_DIVISOR: u16 = 3;
const MIN_SIDEBAR_COLUMNS: u16 = 32;
const MAX_SIDEBAR_COLUMNS: u16 = 42;

/// Common single-cell border used for drawing, scrolling and mouse hit testing.
fn panel_inner(area: Rect) -> Rect {
    Block::bordered().inner(area)
}

const MAX_OSC52_CLIPBOARD_BYTES: usize = 64 * 1024;
const MAX_NATIVE_CLIPBOARD_BYTES: usize = 256 * 1024;

/// RFC 4648 encoding shared by OSC 52 clipboard transfers and terminal images.
pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Builds a bounded OSC 52 clipboard escape sequence (`<= 64 KiB` UTF-8 safe).
pub(crate) fn osc52_clipboard_sequence(text: &str) -> String {
    let bounded = truncate_utf8_bytes(text, MAX_OSC52_CLIPBOARD_BYTES);
    format!("\x1b]52;c;{}\x07", encode_base64(bounded.as_bytes()))
}

/// Pipes UTF-8 text into macOS `/usr/bin/pbcopy` with secret env scrubbing, background stdin
/// writer (preventing >64 KiB pipe deadlocks), and a hard 300ms timeout so UI never stalls.
fn try_native_pbcopy(text: &str) -> bool {
    if !cfg!(target_os = "macos")
        || std::env::var_os("SSH_TTY").is_some()
        || std::env::var_os("SSH_CONNECTION").is_some()
    {
        return false;
    }
    let payload = truncate_utf8_bytes(text, MAX_NATIVE_CLIPBOARD_BYTES)
        .as_bytes()
        .to_vec();
    let mut cmd = Command::new("/usr/bin/pbcopy");
    cmd.env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for key in ["PATH", "HOME", "USER", "TMPDIR", "__CF_USER_TEXT_ENCODING", "LANG"] {
        if let Some(val) = std::env::var_os(key) {
            cmd.env(key, val);
        }
    }
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        thread::spawn(move || {
            let _ = stdin.write_all(&payload);
        });
    }
    let deadline = Instant::now() + NATIVE_COPY_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                thread::sleep(COPY_POLL_INTERVAL);
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Copies `text` to the user's clipboard: prefers native macOS `pbcopy` locally (works in
/// Terminal.app, iTerm2, Ghostty, Warp, Kitty, and tmux), falling back to OSC 52 over SSH.
fn copy_to_system_clipboard(text: &str) -> std::io::Result<()> {
    if try_native_pbcopy(text) {
        return Ok(());
    }
    let seq = osc52_clipboard_sequence(text);
    let mut out = std::io::stdout();
    out.write_all(seq.as_bytes())?;
    out.flush()
}

fn rect_contains(r: Rect, col: u16, row: u16) -> bool {
    col >= r.x
        && col < r.x.saturating_add(r.width)
        && row >= r.y
        && row < r.y.saturating_add(r.height)
}

/// Extracts the substring of `line` overlapping terminal display columns `[start_col..=end_col]`.
pub(crate) fn slice_columns(line: &str, start_col: usize, end_col_inclusive: usize) -> String {
    if start_col > end_col_inclusive {
        return String::new();
    }
    let mut out = String::new();
    let mut col = 0usize;
    for glyph in line.graphemes(true) {
        let cw = Span::raw(glyph).width();
        if col + cw > start_col && col <= end_col_inclusive {
            out.push_str(glyph);
        }
        col += cw;
        if col > end_col_inclusive {
            break;
        }
    }
    out.trim_end().to_string()
}

#[derive(Clone, PartialEq, Eq)]
enum HitTarget {
    Quests,
    Models,
    TownSquare,
    ToggleUsage,
    ToggleCrew,
    ModeSolo,
    ModeRelay,
    ToggleShell,
    ToggleTrace,
    CopySelectionOrReply,
    PulseRipple,
    RefreshModels,
    ClearOrAbort,
    SendInput,
    SelectModel(String),
    ToggleParticipant(String),
}

#[derive(Clone)]
enum UiMsg {
    Trace {
        epoch: u64,
        event: TraceEvent,
    },
    StreamDelta {
        epoch: u64,
        delta: String,
        is_thinking: bool,
    },
    TaskDone {
        epoch: u64,
        gate: GateVisual,
        model: String,
        response: String,
        summary_line: String,
        updated_session: SessionMemory,
    },
    TaskErr {
        epoch: u64,
        error: String,
        reconnect: Option<AccountProvider>,
        updated_session: SessionMemory,
    },
}

struct ChannelEventSink {
    tx: UnboundedSender<UiMsg>,
    epoch: u64,
}

impl EventSink for ChannelEventSink {
    fn on_event(&self, event: &TraceEvent) {
        let _ = self.tx.send(UiMsg::Trace {
            epoch: self.epoch,
            event: event.clone(),
        });
    }

    fn on_stream_delta(&self, _card_id: &str, delta: &str, is_thinking: bool) {
        let _ = self.tx.send(UiMsg::StreamDelta {
            epoch: self.epoch,
            delta: delta.to_string(),
            is_thinking,
        });
    }
}

#[derive(Clone, Copy)]
enum LineTone {
    Muted,
    Cyan,
    Teal,
    Magenta,
    Bone,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GateVisual {
    Armed,
    Proved,
    OpenGoals,
    Stopped,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Resume {
    #[serde(default)]
    stars: quests::Progress,
    input: String,
    history: History,
    output: Vec<(Option<String>, String)>,
    world: Option<world::Resume>,
    world_open: bool,
}

struct CockpitState {
    quests: quests::Board,
    picker: Option<Picker>,
    world: Option<world::WorldPanel>,
    world_open: bool,
    disc: DiscoveredRegistry,
    participants: Vec<String>,
    cards_dir: Option<PathBuf>,
    relay_steps: Option<Vec<String>>,
    verification: Verification,
    shell: Shell,
    busy: bool,
    live_grammar: EditGrammar,
    activity: activity::Activity,
    gate_visual: GateVisual,
    input: String,
    history: History,
    session: SessionMemory,
    session_epoch: u64,
    active_task: Option<(JoinHandle<()>, Arc<AtomicBool>)>,
    output: Transcript,
    trace: TracePane,
    show_roster: bool,
    constellation_scroll: usize,
    constellation_area: Rect,
    input_area: Rect,
    selection: Selection,
    pressed: Option<HitTarget>,
    status_flash: Option<(&'static str, Instant)>,
    mouse_pos: Option<(u16, u16)>,
    hit_boxes: Vec<(Rect, HitTarget)>,
}

fn trim_outer_blank_lines(s: &str) -> &str {
    s.trim_start_matches(['\r', '\n']).trim_end()
}

impl CockpitState {
    fn restart_snapshot(&self) -> Result<crate::restart::Snapshot> {
        let ui = Resume {
            stars: self.quests.progress,
            input: self.input.clone(),
            history: self.history.clone(),
            output: self.output.public_entries(),
            world: self.world.as_ref().map(world::WorldPanel::snapshot),
            world_open: self.world_open,
        };
        crate::restart::Snapshot::capture(&self.disc, &self.participants, &self.relay_steps,
            &self.session, &self.verification, Some(ui))
    }

    fn restore_ui(&mut self, saved: Resume) {
        self.quests.progress = saved.stars;
        self.check_crew();
        self.input = saved.input;
        self.history = saved.history;
        for (author, text) in saved.output {
            match author {
                Some(model) => self.trace.publish(&mut self.output, model, &text),
                None => self.output.prompt(&text),
            }
        }
        self.world = saved.world.map(world::WorldPanel::restore);
        if saved.world_open { self.open_world(); }
        self.trace.log.push("↻", LineTone::Cyan, "Updated and restarted. Shell off.");
        self.flash("Updated · Shell off");
    }

    fn is_hovered(&self, rect: Rect) -> bool {
        self.mouse_pos
            .is_some_and(|(col, row)| rect_contains(rect, col, row))
    }

    fn hit_at(&self, col: u16, row: u16) -> Option<HitTarget> {
        self.hit_boxes
            .iter()
            .rev()
            .find(|(rect, _)| rect_contains(*rect, col, row))
            .map(|(_, target)| target.clone())
    }

    fn clear_selection(&mut self) {
        self.selection = Selection::default();
        self.pressed = None;
    }

    fn mouse_down(&mut self, buffer: &ratatui::buffer::Buffer, x: u16, y: u16) {
        let target = self.hit_at(x, y);
        if target != Some(HitTarget::CopySelectionOrReply) {
            self.clear_selection();
        }
        self.pressed = target;
        let panes = [self.trace.log.area, self.input_area, self.output.area,
                     self.activity.area, self.constellation_area];
        for pane in panes {
            let area = panel_inner(pane);
            if rect_contains(area, x, y) {
                self.selection.start(buffer, area, x, y);
                break;
            }
        }
    }

    fn mouse_up(&mut self, x: u16, y: u16) -> Option<HitTarget> {
        let target = self.pressed.take();
        if self.selection.dragging {
            // A short drag may report only press and release, with no motion event.
            self.selection.extend(x, y);
            self.selection.dragging = false;
            if self.selection.active() {
                let text = self.selection.text();
                if text.is_empty() {
                    self.clear_selection();
                } else {
                    self.copy_text(&text, "✦ copied selection");
                }
                return None;
            }
            self.clear_selection();
        }
        target.filter(|t| self.hit_at(x, y).as_ref() == Some(t))
    }

    fn flash(&mut self, msg: &'static str) {
        self.status_flash = Some((msg, Instant::now()));
    }

    fn push_registry_warnings(&mut self) {
        let warnings = std::mem::take(&mut self.disc.warnings);
        for w in warnings {
            self.trace.log.push("!", LineTone::Magenta, w);
        }
    }

    async fn clear_conversation(&mut self) {
        self.abort_active_task().await;
        self.activity.clear();
        self.output = Transcript::default();
        self.trace.log = Transcript::default();
        self.trace.expanded = false;
        self.session.clear();
        if self.shell == Shell::Trusted {
            self.shell = Shell::Off;
        }
        self.history = History::default();
        self.input.clear();
        self.clear_selection();
        self.flash("cleared");
    }

    async fn abort_active_task(&mut self) {
        self.activity.finish("Stopped");
        if let Some((mut handle, cancel_flag)) = self.active_task.take() {
            cancel_flag.store(true, Ordering::SeqCst);
            if tokio::time::timeout(CANCEL_GRACE_PERIOD, &mut handle)
                .await
                .is_err()
            {
                handle.abort();
                // Do not start a new writer until the previous run has stopped.
                let _ = handle.await;
            }
        }
        self.busy = false;
        self.trace.thinking.clear();
        self.trace.draft.clear();
    }

    fn active_mind_ids(&self) -> Vec<String> {
        match &self.relay_steps {
            Some(steps) => steps
                .iter()
                .map(|s| s.split_once('=').map_or(s.as_str(), |(_, m)| m).to_string())
                .collect(),
            None => self.participants.clone(),
        }
    }

    fn toggle_crew(&mut self) {
        self.clear_selection();
        self.show_roster = !self.show_roster;
        self.constellation_scroll = 0;
    }

    fn toggle_trace(&mut self) {
        self.clear_selection();
        self.trace.expanded = !self.trace.expanded;
        if self.trace.expanded { self.earn(Quest::Trace); }
    }

    fn check_idle(&mut self) -> bool {
        if self.busy {
            self.trace.log.push("⧗", LineTone::Magenta, "busy — click [✕ Abort] first");
            return false;
        }
        true
    }

    fn pulse_ripple(&mut self, effects: &mut EffectManager<()>) {
        trigger_morph_ripple(effects);
        self.flash("⌬ ripple");
    }

    fn open_world(&mut self) {
        self.clear_selection();
        self.hit_boxes.clear();
        self.pressed = None;
        let models = self.picker.as_ref()
            .map(|picker| picker.selected().to_vec())
            .unwrap_or_else(|| self.active_mind_ids());
        let panel = self.world.get_or_insert_with(world::WorldPanel::new);
        panel.open(models);
        self.world_open = true;
        self.earn(Quest::Visit);
    }

    fn open_picker(&mut self) {
        if self.check_idle() {
            self.clear_selection();
            self.picker = Some(Picker::new(self.active_mind_ids(), &self.disc));
        }
    }

    fn activate_solo(&mut self, effects: &mut EffectManager<()>) {
        if !self.check_idle() {
            return;
        }
        self.relay_steps = None;
        trigger_morph_ripple(effects);
        self.participants.truncate(1);
        self.remember_models();
        self.trace.log.push("◉", LineTone::Cyan, format!("solo ↝ {}", self.participants[0]));
    }

    fn set_shell(&mut self, shell: Shell) {
        if !self.check_idle() {
            return;
        }
        self.shell = shell;
        let tone = if shell.enabled() { LineTone::Magenta } else { LineTone::Cyan };
        self.trace.log.push("⌬", tone, shell.notice());
    }

    async fn refresh_models(&mut self, cards_dir: Option<&Path>, effects: &mut EffectManager<()>) {
        if !self.check_idle() {
            return;
        }
        refresh_discovered_registry(&mut self.disc, cards_dir).await;
        self.push_registry_warnings();
        trigger_morph_ripple(effects);
        let n = ready_card_ids(&self.disc).len();
        self.trace.log.push("◉", LineTone::Cyan, format!("{n} ready"));
    }

    fn copy_text(&mut self, text: &str, success: &'static str) {
        match copy_to_system_clipboard(text) {
            Ok(()) => self.flash(success),
            Err(e) => self.trace.log.push("✗", LineTone::Magenta, format!("copy failed: {e}")),
        }
    }

    fn copy_selection_or_reply(&mut self) {
        let text = self.selection.text();
        if !text.is_empty() {
            self.copy_text(&text, "✦ copied selection");
        } else if let Some(reply) = self.output.last_reply() {
            self.copy_text(&reply, "✦ copied reply");
        } else {
            self.flash("nothing to copy");
        }
    }

    fn remember_models(&mut self) {
        if let Err(e) = crate::selection::save(self.cards_dir.as_deref(), &mut self.disc, &self.participants) {
            self.trace.log.push("!", LineTone::Magenta, format!("Could not remember models. {e}"));
        }
    }

    fn select_models(&mut self, ids: Vec<String>, effects: &mut EffectManager<()>) {
        if !self.check_idle() || ids.is_empty() {
            return;
        }
        if let Ok(c) = self.disc.registry.get(&ids[0]) {
            self.live_grammar = c.tool_projection.primary_edit_grammar;
        }
        self.participants = ids;
        self.remember_models();
        self.relay_steps = None;
        self.constellation_scroll = 0;
        self.check_crew();
        trigger_morph_ripple(effects);
        self.trace.log.push("⌬", LineTone::Cyan, self.participants.join(" + "));
    }

    fn choose_card(&mut self, id: String, toggle: bool, effects: &mut EffectManager<()>) {
        let mut ids = if toggle { self.active_mind_ids() } else { Vec::new() };
        if let Err(error) = crate::onboarding::toggle(&self.disc, &mut ids, &id) {
            self.trace.log.push("·", LineTone::Muted, error.to_string());
            return;
        }
        self.select_models(ids, effects);
    }

    fn toggle_relay(&mut self, effects: &mut EffectManager<()>) {
        if !self.check_idle() {
            return;
        }
        if self.relay_steps.is_some() {
            let ids = self.active_mind_ids();
            self.select_models(ids, effects);
        } else if self.participants.len() > 1 {
            self.relay_steps = Some(self.participants.clone());
            trigger_morph_ripple(effects);
            self.trace.log.push("✦", LineTone::Cyan, format!("relay ↝ {}", self.participants.join(" ↝ ")));
        } else {
            self.trace.log.push("·", LineTone::Muted, "Click + beside a model to add it.");
        }
    }
}

/// RAII guard guaranteeing mouse-capture + bracketed-paste disable and raw-mode restoration.
struct TerminalRestoreGuard;

impl Drop for TerminalRestoreGuard {
    fn drop(&mut self) {
        let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
        ratatui::restore();
    }
}

fn spawn_boot_coalesce(effects: &mut EffectManager<()>) {
    let boot = fx::coalesce((BOOT_DURATION_MS, Interpolation::CubicOut)).with_pattern(RadialPattern::center());
    effects.add_effect(boot);
}

fn trigger_morph_ripple(effects: &mut EffectManager<()>) {
    let shift = fx::hsl_shift_fg(RIPPLE_HSL_SHIFT, (RIPPLE_DURATION_MS, Interpolation::SineInOut))
        .with_pattern(RadialPattern::center());
    effects.add_effect(fx::ping_pong(shift));
}

pub async fn run_mycelium_cockpit(
    cards_dir: Option<&Path>,
    traces_dir: &Path,
    initial_models: Vec<String>,
    workspace: PathBuf,
    verification: Verification,
    options: ChatOptions,
    mut watcher: Option<crate::restart::Watcher>,
    mut previous: Option<crate::restart::Snapshot>,
) -> Result<()> {
    let mut disc = load_registry_with_discovery(cards_dir).await;
    let saved_ui = previous.as_mut().and_then(|snapshot| snapshot.ui.take());
    let (participants, relay_steps, start) = if let Some(snapshot) = previous {
        snapshot.restore(&mut disc)
    } else {
        let ids = crate::selection::initial(cards_dir, &mut disc, &initial_models)?;
        let start = options.load(traces_dir, &ids)?;
        (ids, None, start)
    };
    let initial_grammar = participants.first()
        .and_then(|id| disc.registry.get(id).ok())
        .map(|c| c.tool_projection.primary_edit_grammar)
        .unwrap_or(EditGrammar::Hashline);


    let mut state = CockpitState {
        quests: quests::Board::default(),
        world: None,
        world_open: false,
        picker: participants.is_empty().then(|| Picker::new(Vec::new(), &disc)),
        disc,
        participants,
        cards_dir: cards_dir.map(Path::to_owned),
        relay_steps,
        verification,
        shell: start.shell,
        busy: false,
        live_grammar: initial_grammar,
        activity: activity::Activity::default(),
        gate_visual: GateVisual::Armed,
        input: String::new(),
        history: History::default(),
        session: start.session,
        session_epoch: 0,
        active_task: None,
        output: Transcript::default(),
        trace: TracePane::default(),
        show_roster: false,
        constellation_scroll: 0,
        constellation_area: Rect::default(),
        input_area: Rect::default(),
        selection: Selection::default(),
        pressed: None,
        status_flash: None,
        mouse_pos: None,
        hit_boxes: Vec::new(),
    };

    state.trace.log.push(
        "◈",
        LineTone::Cyan,
        format!("workspace  ·  {}", workspace.display()),
    );
    state.trace.log.push(
        "·",
        LineTone::Muted,
        "F2 Models · F6 Town Square · Groups call every selected model · F5 Crew roster",
    );
    for (pair, author) in state.session.messages.chunks_exact(2).zip(start.authors) {
        state.output.prompt(&pair[0].text_summary());
        state.trace.publish(&mut state.output, author, &pair[1].text_summary());
    }
    if state.shell.enabled() {
        state.trace.log.push("⌬", LineTone::Magenta, state.shell.notice());
    }
    state.push_registry_warnings();
    if let Some(saved) = saved_ui {
        state.restore_ui(saved);
    } else {
        state.check_crew();
    }

    let (tx, mut rx) = mpsc::unbounded_channel::<UiMsg>();
    let mut terminal = ratatui::init();
    let mut restore_guard = Some(TerminalRestoreGuard);
    execute!(std::io::stdout(), EnableBracketedPaste, EnableMouseCapture)?;
    let mut effects: EffectManager<()> = EffectManager::default();
    spawn_boot_coalesce(&mut effects);

    let mut last_frame = Instant::now();

    let loop_res: Result<()> = async {
        loop {
            let elapsed = last_frame.elapsed();
            last_frame = Instant::now();
            if state
                .status_flash
                .is_some_and(|(_, t)| t.elapsed() >= STATUS_FLASH_DURATION)
            {
                state.status_flash = None;
            }

            while let Ok(msg) = rx.try_recv() {
                match msg {
                    UiMsg::Trace { epoch, event } => {
                        if epoch == state.session_epoch {
                            handle_trace_event(&mut state, &mut effects, event);
                        }
                    }
                    UiMsg::StreamDelta {
                        epoch,
                        delta,
                        is_thinking,
                    } => {
                        if epoch == state.session_epoch {
                            state.activity.streaming(is_thinking);
                            if is_thinking {
                                state.trace.thinking.push_str(&delta);
                            } else {
                                state.trace.draft.push_str(&delta);
                            }
                        }
                    }
                    UiMsg::TaskDone {
                        epoch,
                        gate,
                        model,
                        response,
                        summary_line,
                        updated_session,
                    } => {
                        if epoch != state.session_epoch {
                            continue;
                        }
                        state.active_task = None;
                        state.session = updated_session;
                        state.busy = false;
                        state.gate_visual = gate;
                        let incomplete = matches!(gate, GateVisual::OpenGoals | GateVisual::Stopped);
                        if incomplete {
                            state.activity.finish("Incomplete");
                            state.trace.commit_draft();
                        } else {
                            state.activity.finish("Done");
                            if !response.trim().is_empty() { state.earn(Quest::Reply); }
                            state.trace.publish(&mut state.output, model, &response);
                        }
                        let tone = if incomplete { LineTone::Magenta } else { LineTone::Teal };
                        state.trace.log.push("✦", tone, summary_line);
                    }
                    UiMsg::TaskErr {
                        epoch,
                        error,
                        reconnect,
                        updated_session,
                    } => {
                        if epoch != state.session_epoch {
                            continue;
                        }
                        state.active_task = None;
                        state.session = updated_session;
                        state.trace.commit_draft();
                        state.busy = false;
                        state.activity.finish("Failed");
                        if state.trace.log.last() != Some(error.as_str()) {
                            state.trace.log.push("✗", LineTone::Magenta, error);
                        }
                        if let Some(provider) = reconnect {
                            state.picker = Some(Picker::reconnect(state.active_mind_ids(), provider));
                        }
                    }
                }
            }

            if let Some(picker) = &mut state.picker {
                picker.poll_account().await;
            }
            if let Some(world) = &mut state.world {
                world.poll().await;
            }
            // Do not interrupt inference, a sign-in flow, or buffered input.
            let idle = !state.quests.open && !state.busy && state.active_task.is_none() && state.picker.is_none()
                && !state.world.as_ref().is_some_and(world::WorldPanel::busy)
                && state.pressed.is_none() && !state.selection.dragging;
            let ready = watcher.as_mut().and_then(|watch| {
                (idle && !event::poll(Duration::ZERO).unwrap_or(true) && watch.ready()).then_some(watch)
            });
            if let Some(watch) = ready {
                let result = state.restart_snapshot().and_then(|snapshot| {
                    let mut replace = || watch.replace(&snapshot, || {
                        state.activity.present_bars()?;
                        drop(restore_guard.take());
                        Ok(())
                    });
                    // Recheck under the shell admission lock right through exec.
                    match state.world.as_ref().and_then(|w| w.host.as_ref()) {
                        Some(host) => host.while_shell_idle(replace),
                        None => replace(),
                    }
                });
                // exec only returns on failure. Resume the old UI and avoid
                // retrying the same broken install on every frame.
                if restore_guard.is_none() {
                    terminal = ratatui::init();
                    restore_guard = Some(TerminalRestoreGuard);
                    execute!(std::io::stdout(), EnableBracketedPaste, EnableMouseCapture)?;
                }
                if let Err(e) = result {
                    state.trace.log.push("!", LineTone::Magenta, format!("Auto-restart skipped: {e}"));
                }
            }
            let drawn = terminal.draw(|frame| {
                let area = frame.area();
                if state.world_open {
                    if let Some(world) = &mut state.world { world.draw(frame); }
                } else if state.quests.open {
                    state.quests.draw(frame);
                } else if let Some(picker) = &mut state.picker {
                    picker.draw(frame, &state.disc);
                } else {
                    draw_cockpit(frame, area, &mut state);
                    effects.process_effects(elapsed.into(), frame.buffer_mut(), area);
                    state.selection.highlight(frame.buffer_mut());
                }
            })?;

            state.activity.present_bars()?;

            if event::poll(EVENT_POLL_INTERVAL)? {
                let mut quit_requested = false;
                loop {
                    let event = event::read()?;
                    if state.quests.open {
                        state.quest_event(event);
                        break;
                    }
                    if state.world_open {
                        if let Some(world) = &mut state.world {
                            world.handle(event);
                            world.start_requested(&state.disc, traces_dir).await;
                            if world.go_back {
                                state.world_open = false;
                                if world.pick_models && state.picker.is_none() {
                                    state.open_picker();
                                }
                            }
                        }
                        if state.world.as_mut().is_some_and(world::WorldPanel::take_saved_task) {
                            state.earn(Quest::Task);
                        }
                        break;
                    }

                    if let Some(picker) = state.picker.take() {
                        quit_requested = picker.handle(event, &mut state, &mut effects, cards_dir).await;
                        break;
                    }
                    match event {
                        Event::Resize(..) | Event::FocusLost => state.clear_selection(),
                        Event::Paste(pasted) => {
                            let normalized = pasted.replace("\r\n", "\n").replace('\r', "\n");
                            state.input.push_str(&normalized);
                        }
                        Event::Mouse(mouse) => {
                            state.mouse_pos = Some((mouse.column, mouse.row));
                            let (x, y) = (mouse.column, mouse.row);
                            match mouse.kind {
                                MouseEventKind::Down(MouseButton::Left) => state.mouse_down(drawn.buffer, x, y),
                                MouseEventKind::Drag(MouseButton::Left) => state.selection.extend(x, y),
                                MouseEventKind::Up(MouseButton::Left) => {
                                    if let Some(target) = state.mouse_up(x, y) {
                                        if handle_mouse_click(target, &mut state, &mut effects,
                                            cards_dir, traces_dir, &workspace, &tx).await {
                                            quit_requested = true;
                                            break;
                                        }
                                    }
                                }
                                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                                    state.clear_selection();
                                    let step = if mouse.kind == MouseEventKind::ScrollUp { -1 } else { 1 };
                                    if rect_contains(state.trace.log.area, mouse.column, mouse.row) {
                                        state.trace.log.scroll(WHEEL_ROWS * step);
                                    } else if state.activity.contains(mouse.column, mouse.row) {
                                        state.activity.scroll(step);
                                    } else if rect_contains(state.constellation_area, mouse.column, mouse.row) {
                                        state.constellation_scroll = state.constellation_scroll.saturating_add_signed(step);
                                    } else {
                                        state.output.scroll(WHEEL_ROWS * step);
                                    }
                                }
                                _ => {}
                            }
                        }
                        Event::Key(key) if key.kind == KeyEventKind::Press => {
                            if key.code == KeyCode::Esc {
                                if state.selection.active() {
                                    state.clear_selection();
                                    continue;
                                }
                                if state.trace.expanded {
                                    state.toggle_trace();
                                    continue;
                                }
                                quit_requested = true;
                                break;
                            }
                            if key.modifiers.contains(KeyModifiers::CONTROL)
                                && key.code == KeyCode::Char('c')
                            {
                                if state.selection.active() {
                                    state.copy_selection_or_reply();
                                    state.clear_selection();
                                    continue;
                                }
                                quit_requested = true;
                                break;
                            }
                            if key.modifiers.contains(KeyModifiers::CONTROL)
                                && key.code == KeyCode::Char('y')
                            {
                                state.copy_selection_or_reply();
                            } else if key.modifiers.contains(KeyModifiers::CONTROL)
                                && key.code == KeyCode::Char('r')
                            {
                                state.pulse_ripple(&mut effects);
                            } else {
                                match key.code {
                                    KeyCode::F(1) => state.show_quests(),
                                    KeyCode::F(6) => state.open_world(),
                                    KeyCode::F(2) => state.open_picker(),
                                    KeyCode::F(3) => state.activity.toggle(),
                                    KeyCode::F(4) => state.toggle_trace(),
                                    KeyCode::F(5) => state.toggle_crew(),
                                    KeyCode::Up | KeyCode::Down if !state.trace.expanded && key.modifiers.is_empty() => {
                                        state.history.recall(&state.output, &mut state.input, key.code == KeyCode::Up);
                                    }
                                    KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                                        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                                        state.clear_selection();
                                        let step = match key.code {
                                            KeyCode::Up => -ARROW_ROWS,
                                            KeyCode::Down => ARROW_ROWS,
                                            KeyCode::PageUp => -PAGE_ROWS,
                                            _ => PAGE_ROWS,
                                        };
                                        if !state.trace.expanded && shift && matches!(key.code, KeyCode::Up | KeyCode::Down) {
                                            state.activity.scroll(step / ARROW_ROWS);
                                        } else if state.trace.expanded || shift {
                                            state.trace.log.scroll(step);
                                        } else {
                                            state.output.scroll(step);
                                        }
                                    }
                                    KeyCode::Backspace => {
                                        state.input.pop();
                                    }
                                    KeyCode::Char(ch) => {
                                        if !key.modifiers.contains(KeyModifiers::CONTROL) {
                                            state.input.push(ch);
                                        }
                                    }
                                    KeyCode::Enter => {
                                        if submit_current_input(
                                            &mut state,
                                            &mut effects,
                                            cards_dir,
                                            traces_dir,
                                            &workspace,
                                            &tx,
                                        )
                                        .await
                                        {
                                            quit_requested = true;
                                            break;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                    if !event::poll(Duration::ZERO)? {
                        break;
                    }
                }
                if quit_requested {
                    break;
                }
            }
        }
        Ok(())
    }
    .await;

    state.abort_active_task().await;
    // Retire any remaining placements before leaving the alternate screen.
    state.activity.present_bars()?;
    loop_res
}

async fn submit_current_input(
    state: &mut CockpitState,
    effects: &mut EffectManager<()>,
    cards_dir: Option<&Path>,
    traces_dir: &Path,
    workspace: &Path,
    tx: &UnboundedSender<UiMsg>,
) -> bool {
    let submitted = state.input.trim().to_string();
    if !submitted.starts_with('/') && !submitted.is_empty() && !state.check_idle() {
        return false;
    }
    state.history = History::default();
    state.input.clear();
    if submitted.is_empty() {
        return false;
    }
    handle_submit(&submitted, state, effects, cards_dir, traces_dir, workspace, tx).await
}

async fn handle_mouse_click(
    target: HitTarget,
    state: &mut CockpitState,
    effects: &mut EffectManager<()>,
    cards_dir: Option<&Path>,
    traces_dir: &Path,
    workspace: &Path,
    tx: &UnboundedSender<UiMsg>,
) -> bool {
    match target {
        HitTarget::Quests => state.show_quests(),
        HitTarget::TownSquare => state.open_world(),
        HitTarget::Models => state.open_picker(),
        HitTarget::ToggleTrace => state.toggle_trace(),
        HitTarget::ToggleUsage => state.activity.toggle(),
        HitTarget::ToggleCrew => state.toggle_crew(),
        HitTarget::SelectModel(id) => state.choose_card(id, false, effects),
        HitTarget::ToggleParticipant(id) => state.choose_card(id, true, effects),
        HitTarget::ModeSolo => {
            if state.relay_steps.is_some() || state.participants.len() > 1 || state.busy {
                state.activate_solo(effects);
            }
        }
        HitTarget::ModeRelay => state.toggle_relay(effects),
        HitTarget::ToggleShell => state.set_shell(if state.shell.enabled() { Shell::Off } else { Shell::Trusted }),
        HitTarget::CopySelectionOrReply => state.copy_selection_or_reply(),
        HitTarget::PulseRipple => state.pulse_ripple(effects),
        HitTarget::RefreshModels => state.refresh_models(cards_dir, effects).await,
        HitTarget::ClearOrAbort => {
            state.session_epoch = state.session_epoch.wrapping_add(1);
            if state.busy {
                state.abort_active_task().await;
                state.trace.log.push("∿", LineTone::Magenta, "aborted");
            } else {
                state.clear_conversation().await;
            }
        }
        HitTarget::SendInput => {
            return submit_current_input(state, effects, cards_dir, traces_dir, workspace, tx)
                .await;
        }
    }
    false
}

fn handle_trace_event(
    state: &mut CockpitState,
    effects: &mut EffectManager<()>,
    ev: TraceEvent,
) {
    state.activity.observe(&ev);
    match ev {
        TraceEvent::RunStarted {
            edit_grammar,
            ..
        } => {
            // A new stage makes the prior stage's reply a peer contribution.
            state.trace.commit_note("Peer note");
            state.live_grammar = edit_grammar;
        }
        TraceEvent::ThinkingStarted {
            turn,
            card_id,
            edit_grammar,
            ..
        } => {
            state.live_grammar = edit_grammar;
            if !state.show_roster { state.constellation_scroll = 0; }
            state.trace.start_turn(turn, card_id, edit_grammar);
        }
        TraceEvent::ModelTurn { card_id, tool_calls, content, .. } => {
            state.trace.finish_turn(&card_id, &content, tool_calls);
        }
        TraceEvent::ToolExecuted {
            tool_name,
            ok,
            output_bytes,
            ..
        } => {
            let status = if ok { "ok" } else { "err" };
            let tone = if ok { LineTone::Teal } else { LineTone::Magenta };
            state.trace.log.push("⧗", tone, format!("{tool_name} · {status} ({output_bytes} B)"));
        }
        TraceEvent::Collaboration { from_card, to_card, action, message, .. } => {
            if action == "unavailable" {
                state.trace.draft.clear();
                state.trace.log.push("!", LineTone::Magenta, format!("{from_card} · {message}"));
            } else if action == "contribution" || action == "reply" {
                state.trace.commit_note(&format!("{from_card} → {to_card}"));
            } else {
                let detail = if message.is_empty() { String::new() } else { format!(" · {message}") };
                let target = if from_card == to_card { String::new() } else { format!(" → {to_card}") };
                state.trace.log.push("↝", LineTone::Cyan, format!("{from_card} · {action}{target}{detail}"));
            }
        }
        TraceEvent::GrammarMorphed {
            from,
            to,
            ..
        } => {
            state.live_grammar = to;
            trigger_morph_ripple(effects);
            state.trace.log.push("⌬", LineTone::Magenta, format!("morph · {from:?} ↝ {to:?}"));
        }
        TraceEvent::ModelEscalated {
            from_card,
            to_card,
            ..
        } => {
            trigger_morph_ripple(effects);
            state.trace.log.push(
                "⌬",
                LineTone::Magenta,
                format!("escalate · {from_card} ↝ {to_card}"),
            );
        }
        TraceEvent::EscalationRolledBack {
            failed_card,
            restored_card,
            ..
        } => {
            state.trace.thinking.clear();
            state.trace.draft.clear();
            state.trace.log.push(
                "↩",
                LineTone::Magenta,
                format!("rollback · {failed_card} ↝ {restored_card}"),
            );
        }
        TraceEvent::SensorChecked { verdict, .. } => {
            if !verdict.passed() { state.trace.commit_draft(); }
            if verdict.passed() {
                state.gate_visual = GateVisual::Proved;
                state.trace.log.push("✦", LineTone::Cyan, "proved (0 open goals)");
            } else {
                state.gate_visual = GateVisual::OpenGoals;
                state.trace.log.push(
                    "✗",
                    LineTone::Magenta,
                    format!("{} open goal(s)", verdict.open_goals().len()),
                );
            }
        }
        TraceEvent::SecurityBlocked {
            capability,
            reason,
            ..
        } => {
            trigger_morph_ripple(effects);
            state.trace.log.push("✗", LineTone::Magenta, format!("blocked `{capability}`: {reason}"));
        }
        TraceEvent::RunFinished { stop_reason, .. } => {
            if let Some(reason) = stop_reason {
                state.trace.commit_draft();
                state.trace.log.push("!", LineTone::Magenta, reason);
            }
        }
    }
}

async fn handle_submit(
    input: &str,
    state: &mut CockpitState,
    effects: &mut EffectManager<()>,
    cards_dir: Option<&Path>,
    traces_dir: &Path,
    workspace: &Path,
    tx: &UnboundedSender<UiMsg>,
) -> bool {
    if input.starts_with('/') {
        let mut parts = input.split_whitespace();
        let cmd = parts.next().unwrap_or("");
        if state.busy
            && matches!(
                cmd,
                "/refresh" | "/reload" | "/use" | "/relay" | "/solo" | "/verify" | "/shell"
            )
        {
            state.trace.log.push("⧗", LineTone::Magenta, "busy — click [✕ Abort] first");
            return false;
        }
        match cmd {
            "/exit" | "/quit" => {
                state.abort_active_task().await;
                return true;
            }
            "/clear" => {
                state.session_epoch = state.session_epoch.wrapping_add(1);
                state.clear_conversation().await;
            }
            "/copy" => state.copy_selection_or_reply(),
            "/quests" => state.show_quests(),
            "/world" => state.open_world(),
            "/thoughts" => if !state.trace.expanded { state.toggle_trace(); },
            "/ripple" => state.pulse_ripple(effects),
            "/help" => {
                state.trace.log.push("✦", LineTone::Cyan, "F1 or /quests  session quests");
                state.trace.log.push("·", LineTone::Bone, "F3  session / request usage   Shift+↑↓  scroll activity");
                state.trace.log.push("·", LineTone::Bone, "F4  expand trace   Shift+PgUp/PgDn  scroll trace   F5  live crew / roster");
                state.trace.log.push("·", LineTone::Bone, "F6 or /world  open Town Square   Esc  return to chat");
                state.trace.log.push("·", LineTone::Bone, "↑↓  prompt history   PgUp/PgDn  scroll output");
                state.trace.log.push("·", LineTone::Bone, "Mouse    drag to select and copy • click models/pills");
                state.trace.log.push("·", LineTone::Bone, "/models  list models         /use <model ...>  select");
                state.trace.log.push("·", LineTone::Bone, "/relay <model ...>  team        /solo  single model");
                state.trace.log.push("·", LineTone::Bone, "/verify <cmd|off> sensor     /shell on|off|trusted  shell access");
                state.trace.log.push("·", LineTone::Bone, "/copy (Ctrl+Y)   copy        /thoughts  expand trace");
                state.trace.log.push("·", LineTone::Bone, "/refresh         rescan      /clear  reset   /exit (Esc)");
            }
            "/status" => {
                let minds = state.active_mind_ids();
                state.trace.log.push(
                    "◉",
                    LineTone::Cyan,
                    format!(
                        "models: [{}] · {:?} · shell: {}",
                        minds.join(" ↝ "),
                        state.live_grammar,
                        state.shell.label()
                    ),
                );
            }
            "/models" | "/cards" => {
                let ordered = ordered_cards(
                    &state.disc.registry,
                    &state.disc.live_ollama_models,
                    &state.disc.ollama_host,
                );
                for (i, c) in ordered.iter().enumerate() {
                    let ready = card_is_ready(
                        c,
                        &state.disc.live_ollama_models,
                        &state.disc.ollama_host,
                    );
                    let tag = if ready { "ready" } else { "off" };
                    let tone = if ready { LineTone::Teal } else { LineTone::Muted };
                    state.trace.log.push(
                        if ready { "●" } else { "○" },
                        tone,
                        format!("{:>2}. {:<16} {:<22} [{}]", i + 1, c.id, c.model_name, tag),
                    );
                }
            }
            "/refresh" | "/reload" => state.refresh_models(cards_dir, effects).await,
            "/use" => {
                let specs: Vec<_> = parts.map(String::from).collect();
                if specs.is_empty() {
                    state.trace.log.push("·", LineTone::Muted, "usage: /use <model ...>");
                } else if let Some(provider) = AccountProvider::parse(&specs.join(" ")) {
                    state.open_picker();
                    if let Some(picker) = &mut state.picker {
                        picker.connect(provider, false);
                    }
                } else {
                    match select_participants(&mut state.disc, &specs) {
                        Ok(ids) => state.select_models(ids, effects),
                        Err(e) => state.trace.log.push("✗", LineTone::Magenta, e.to_string()),
                    }
                }
            }
            "/relay" => {
                let steps: Vec<String> = parts.map(ToString::to_string).collect();
                if steps.is_empty() {
                    state.trace.log.push("·", LineTone::Muted, "usage: /relay <model> <model> ...");
                } else {
                    match parse_relay_stages(&mut state.disc, &steps, "") {
                        Ok(stages) => {
                            let canonical: Vec<String> = stages
                                .iter()
                                .map(super::relay_spec)
                                .collect();
                            trigger_morph_ripple(effects);
                            state.trace.log.push("✦", LineTone::Cyan, format!("relay ↝ {}", canonical.join(" ↝ ")));
                            state.relay_steps = Some(canonical);
                            state.check_crew();
                        }
                        Err(e) => state.trace.log.push("✗", LineTone::Magenta, e.to_string()),
                    }
                }
            }
            "/solo" => state.activate_solo(effects),
            "/verify" => {
                let rest = input.strip_prefix("/verify").unwrap_or("").trim();
                match state.verification.set_host_command(rest) {
                    Ok(message) => {
                        state.gate_visual = GateVisual::Armed;
                        state.trace.log.push("✦", LineTone::Cyan, message);
                    }
                    Err(message) => state.trace.log.push("!", LineTone::Magenta, message),
                }
            }
            "/shell" => match parts.next() {
                Some("on") => state.set_shell(Shell::On),
                Some("trusted") => state.set_shell(Shell::Trusted),
                Some("off") => state.set_shell(Shell::Off),
                _ => state.trace.log.push("·", LineTone::Muted, "usage: /shell on|off|trusted"),
            },
            other => state.trace.log.push("?", LineTone::Magenta, format!("unknown `{other}` (/help)")),
        }
        return false;
    }

    state.trace.log.follow();
    state.clear_selection();
    state.output.prompt(input);
    state.busy = true;
    state.trace.thinking.clear();
    state.trace.draft.clear();
    state.activity.begin();
    state.gate_visual = GateVisual::Armed;

    let caps = state.shell.capabilities();
    let ws = workspace.to_path_buf();
    let tr = traces_dir.to_path_buf();
    let tx_clone = tx.clone();
    let task_epoch = state.session_epoch;
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let task_cancel = Arc::clone(&cancel_flag);
    let sink: Arc<dyn EventSink> = Arc::new(ChannelEventSink {
        tx: tx.clone(),
        epoch: task_epoch,
    });
    let relay_steps = state.relay_steps.clone();
    let mut disc = state.disc.clone();
    let participants = state.participants.clone();
    let prompt = input.to_string();
    let mut sess = state.session.clone();

    let sensors = state.verification.suite(&disc.registry, &task_cancel);
    let handle = tokio::spawn(async move {
        let maybe_stages = match relay_steps {
            Some(ref steps) => match parse_relay_stages(&mut disc, steps, &prompt) {
                Ok(stages) => Some(stages),
                Err(e) => {
                    let _ = tx_clone.send(UiMsg::TaskErr {
                        epoch: task_epoch,
                        error: e.to_string(),
                        reconnect: None,
                        updated_session: sess,
                    });
                    return;
                }
            },
            None => None,
        };

        let engine = PolymorphicInnerLoop::new(disc.registry, ws, tr, caps)
            .without_model_escalation()
            .with_cancel_flag(task_cancel)
            .with_event_sink(sink);

        let result = match maybe_stages {
            Some(stages) => run_relay_with_session(&engine, &mut sess, &prompt, &stages, &sensors)
                .await
                .map(|out| out.final_outcome),
            // Live events carry intermediate contributions to Trace.
            None => run_discussion(&engine, &mut sess, &prompt, &participants, &sensors, &|_, _| {})
                .await,
        };

        match result {
            Ok(outcome) => {
                let summary_line = format!("Verification {}", super::verification_status(&outcome));
                let gate = if outcome.proved.is_some() {
                    GateVisual::Proved
                } else if outcome.checks_run > 0 {
                    GateVisual::OpenGoals
                } else if !outcome.success {
                    GateVisual::Stopped
                } else {
                    GateVisual::Armed
                };
                let _ = tx_clone.send(UiMsg::TaskDone {
                    epoch: task_epoch,
                    gate,
                    model: outcome.final_card_id,
                    response: outcome.final_response,
                    summary_line,
                    updated_session: sess,
                });
            }
            Err(e) => {
                let _ = tx_clone.send(UiMsg::TaskErr {
                    epoch: task_epoch,
                    error: e.to_string(),
                    reconnect: match e {
                        clelie_router::engine::RouterError::Provider(err) => match err {
                            clelie_providers::traits::ProviderError::ChatGptSignInRequired => Some(AccountProvider::ChatGpt),
                            clelie_providers::traits::ProviderError::AgySignInRequired => Some(AccountProvider::Antigravity),
                            _ => None,
                        },
                        _ => None,
                    },
                    updated_session: sess,
                });
            }
        }
    });

    state.active_task = Some((handle, cancel_flag));
    false
}

struct PillSpec {
    label: String,
    target: HitTarget,
    active: bool,
    accent: Color,
}

fn render_pill_bar(
    state: &mut CockpitState,
    start_x: u16,
    row_y: u16,
    max_x: u16,
    pills: Vec<PillSpec>,
) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    let mut cursor_x = start_x.saturating_add(1);

    for pill in pills {
        let width = Span::raw(pill.label.as_str()).width() as u16;
        if cursor_x.saturating_add(width) > max_x {
            break;
        }
        let rect = Rect {
            x: cursor_x,
            y: row_y,
            width,
            height: 1,
        };
        let hovered = state.is_hovered(rect);
        let world_button = matches!(pill.target, HitTarget::TownSquare);
        state.hit_boxes.push((rect, pill.target));

        let bg = if hovered {
            HOVER_BG
        } else if pill.active {
            if pill.accent == NEON_MAGENTA {
                ACTIVE_PINK_BG
            } else {
                ACTIVE_BG
            }
        } else {
            PILL_BG
        };
        let fg = if hovered || pill.active || world_button {
            pill.accent
        } else {
            GHOST_MUTED
        };
        let mut style = Style::default().fg(fg).bg(bg);
        if hovered || pill.active {
            style = style.add_modifier(Modifier::BOLD);
        }
        spans.push(Span::styled(pill.label, style));
        spans.push(Span::raw(" "));
        cursor_x = cursor_x.saturating_add(width).saturating_add(1);
    }

    Line::from(spans)
}

fn draw_cockpit(frame: &mut ratatui::Frame<'_>, area: Rect, state: &mut CockpitState) {
    state.hit_boxes.clear();

    let bg_block = Block::default().style(Style::default().bg(VOID_BG).fg(BONE_WHITE));
    frame.render_widget(bg_block, area);

    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(HEADER_ROWS),
            Constraint::Min(MIN_BODY_ROWS),
            Constraint::Length(INPUT_ROWS),
        ])
        .split(area);

    draw_top_bar(frame, vertical[0], state);

    if state.trace.expanded {
        state.output.area = Rect::default();
        state.trace.draw(frame, vertical[1], &mut state.hit_boxes);
        draw_input_bar(frame, vertical[2], state);
        return;
    }

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(MIN_OUTPUT_COLUMNS),
            Constraint::Length((area.width / SIDEBAR_WIDTH_DIVISOR)
                .clamp(MIN_SIDEBAR_COLUMNS, MAX_SIDEBAR_COLUMNS)),
        ])
        .split(vertical[1]);

    draw_output_stream(frame, body[0], state);
    draw_right_sidebar(frame, body[1], state);
    draw_input_bar(frame, vertical[2], state);
}

fn draw_top_bar(frame: &mut ratatui::Frame<'_>, area: Rect, state: &mut CockpitState) {
    let active_ids = state.active_mind_ids();
    let spore = if state.busy {
        state.activity.spinner()
    } else {
        "◉"
    };
    let spore_color = if state.busy { NEON_MAGENTA } else { SPORE_CYAN };

    let models_label = if active_ids.len() == 1 {
        active_ids[0].clone()
    } else {
        if state.relay_steps.is_some() {
            format!("relay · {}", active_ids.join(" ↝ "))
        } else {
            format!("discussion · {}", active_ids.join(" + "))
        }
    };

    let gate_span = match state.gate_visual {
        GateVisual::Armed => Span::styled("armed", Style::default().fg(SUB_TEAL)),
        GateVisual::Proved => Span::styled(
            "✦ proved",
            Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD),
        ),
        GateVisual::OpenGoals => Span::styled("✗ open", Style::default().fg(NEON_MAGENTA)),
        GateVisual::Stopped => Span::styled("stopped", Style::default().fg(NEON_MAGENTA)),
    };

    let status_line = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            format!("{spore} "),
            Style::default()
                .fg(spore_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            models_label,
            Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  ", Style::default().fg(GHOST_MUTED)),
        Span::styled(
            format!("{:?}", state.live_grammar),
            Style::default().fg(LAVENDER),
        ),
        Span::styled("  ·  ", Style::default().fg(GHOST_MUTED)),
        gate_span,
    ]);

    let has_sel = state.selection.active();
    let pills = vec![
        PillSpec { label: "[F6 World]".into(), target: HitTarget::TownSquare, active: false, accent: SPORE_CYAN },
        PillSpec {
            label: "[F2 Models]".into(),
            target: HitTarget::Models,
            active: false,
            accent: SPORE_CYAN,
        },
        PillSpec {
            label: "[◉ Solo]".to_string(),
            target: HitTarget::ModeSolo,
            active: state.relay_steps.is_none() && state.participants.len() == 1,
            accent: SPORE_CYAN,
        },
        PillSpec {
            label: "[✦ Relay]".to_string(),
            target: HitTarget::ModeRelay,
            active: state.relay_steps.is_some(),
            accent: SPORE_CYAN,
        },
        PillSpec {
            label: format!("[⌬ Shell:{}]", state.shell.label()),
            target: HitTarget::ToggleShell,
            active: state.shell.enabled(),
            accent: NEON_MAGENTA,
        },
        PillSpec {
            label: "[Thoughts ON]".into(),
            target: HitTarget::ToggleTrace,
            active: true,
            accent: SUB_TEAL,
        },
        PillSpec {
            label: if has_sel {
                "[⎘ Copy Sel]".to_string()
            } else {
                "[⎘ Copy]".to_string()
            },
            target: HitTarget::CopySelectionOrReply,
            active: has_sel,
            accent: SPORE_CYAN,
        },
        PillSpec {
            label: "[∿ Ripple]".to_string(),
            target: HitTarget::PulseRipple,
            active: false,
            accent: NEON_MAGENTA,
        },
        PillSpec {
            label: "[↻ Refresh]".to_string(),
            target: HitTarget::RefreshModels,
            active: false,
            accent: SPORE_CYAN,
        },
        PillSpec {
            label: if state.busy {
                "[✕ Abort]".to_string()
            } else {
                "[✕ Clear]".to_string()
            },
            target: HitTarget::ClearOrAbort,
            active: state.busy,
            accent: NEON_MAGENTA,
        },
    ];

    const MIN_PILL_COLUMNS: u16 = 6;
    let pill_line = if area.height >= HEADER_ROWS && area.width >= MIN_PILL_COLUMNS {
        render_pill_bar(
            state,
            area.x.saturating_add(1),
            area.y.saturating_add(2),
            area.x.saturating_add(area.width.saturating_sub(1)),
            pills,
        )
    } else {
        Line::default()
    };

    let block = Block::default()
        .title(Span::styled(
            if area.width >= 48 { " ◈ clelie  /  Observatory " } else { " ◈ clelie " },
            Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_TEAL))
        .style(Style::default().bg(PANEL_BG));

    let badge = state.quests.progress.badge(area.width >= 54);
    let width = Span::raw(&badge).width() as u16;
    let block = if area.width >= width + 13 {
        let rect = Rect::new(area.right()-width-1, area.y, width, 1);
        let bg = if state.is_hovered(rect) { HOVER_BG } else { PILL_BG };
        state.hit_boxes.push((rect, HitTarget::Quests));
        block.title_top(Line::styled(badge, Style::default().fg(GOLD).bg(bg)
            .add_modifier(Modifier::BOLD)).right_aligned())
    } else { block };
    frame.render_widget(
        Paragraph::new(vec![status_line, pill_line]).block(block),
        area,
    );
}

/// Pre-wraps a single logical line (`prefix` + `text` + optional `trailing` cursor) into
/// physical `max_width`-bounded [`Line`]s using exact `ratatui` terminal column widths,
/// so `lines.len()` equals the exact rendered row count for scrolling, hit-boxes, and drag-select.
pub(crate) fn wrap_prefixed_line(
    prefix: &str,
    prefix_style: Style,
    text: &str,
    text_style: Style,
    trailing: Option<(&str, Style)>,
    max_width: usize,
) -> Vec<Line<'static>> {
    let prefix_w = Span::raw(prefix).width();
    if max_width <= prefix_w + 1 {
        let mut spans = vec![
            Span::styled(prefix.to_string(), prefix_style),
            Span::styled(text.to_string(), text_style),
        ];
        if let Some((tr, ts)) = trailing {
            spans.push(Span::styled(tr.to_string(), ts));
        }
        return vec![Line::from(spans)];
    }

    let body_max = max_width - prefix_w;
    let indent = " ".repeat(prefix_w);
    let mut rows: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;

    let mut chars = text.graphemes(true).peekable();
    while let Some(&first) = chars.peek() {
        let is_ws = first == " " || first == "\t";
        let mut token = String::new();
        let mut token_w = 0usize;
        while let Some(&c) = chars.peek() {
            if (c == " " || c == "\t") != is_ws {
                break;
            }
            chars.next();
            if c == "\t" {
                token.push_str(TAB_SPACES);
                token_w += TAB_SPACES.len();
            } else {
                token.push_str(c);
                token_w += Span::raw(c).width();
            }
        }

        if cur_w + token_w <= body_max {
            cur.push_str(&token);
            cur_w += token_w;
            continue;
        }

        if is_ws {
            rows.push(std::mem::take(&mut cur));
            cur_w = 0;
            continue;
        }

        if cur_w > 0 && token_w <= body_max {
            rows.push(std::mem::take(&mut cur));
            cur = token;
            cur_w = token_w;
            continue;
        }

        if cur_w > 0 {
            rows.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        for ch in token.graphemes(true) {
            let cw = Span::raw(ch).width();
            if cur_w > 0 && cur_w + cw > body_max {
                rows.push(std::mem::take(&mut cur));
                cur_w = 0;
            }
            cur.push_str(ch);
            cur_w += cw;
        }
    }
    rows.push(cur);

    let last_idx = rows.len() - 1;
    let mut out = Vec::with_capacity(rows.len() + 1);
    for (i, row_txt) in rows.into_iter().enumerate() {
        let lead = if i == 0 {
            Span::styled(prefix.to_string(), prefix_style)
        } else {
            Span::styled(indent.clone(), prefix_style)
        };
        if i == last_idx {
            if let Some((tr, ts)) = trailing {
                let tr_w = Span::raw(tr).width();
                let row_w = Span::raw(row_txt.as_str()).width();
                if row_w + tr_w > body_max {
                    out.push(Line::from(vec![lead, Span::styled(row_txt, text_style)]));
                    out.push(Line::from(vec![
                        Span::styled(indent.clone(), prefix_style),
                        Span::styled(tr.to_string(), ts),
                    ]));
                    continue;
                }
                out.push(Line::from(vec![
                    lead,
                    Span::styled(row_txt, text_style),
                    Span::styled(tr.to_string(), ts),
                ]));
                continue;
            }
        }
        out.push(Line::from(vec![lead, Span::styled(row_txt, text_style)]));
    }
    out
}

fn draw_output_stream(frame: &mut ratatui::Frame<'_>, area: Rect, state: &mut CockpitState) {
    let lines = state.output.conversation(area);
    let title = match state.status_flash {
        Some((message, _)) => format!(" Output · {message} "),
        None if state.busy => " Output · waiting for reply ".to_owned(),
        None => " Output ".to_owned(),
    };
    let block = Block::bordered().border_type(BorderType::Rounded)
        .title(Span::styled(title, Style::default().fg(SPORE_CYAN)))
        .border_style(Style::default().fg(BORDER_TEAL))
        .style(Style::default().bg(PANEL_BG));
    let welcome = lines.is_empty() && !state.busy;
    frame.render_widget(Paragraph::new(lines).block(block), area);
    if welcome { quests::welcome(frame, panel_inner(area), state); }
}

fn draw_right_sidebar(frame: &mut ratatui::Frame<'_>, area: Rect, state: &mut CockpitState) {
    const MODEL_HEIGHT_DIVISOR: u16 = 5;
    const MODEL_ROWS: std::ops::RangeInclusive<u16> = 4..=9;
    const TRACE_HEIGHT_DIVISOR: u16 = 4;
    const MIN_TRACE_ROWS: u16 = 5;
    const MIN_ACTIVITY_ROWS: u16 = 4;
    let active_ids = state.active_mind_ids();
    let models_height = (area.height / MODEL_HEIGHT_DIVISOR)
        .max((active_ids.len().min(7) as u16 + 2).min(area.height.saturating_sub(11)))
        .clamp(*MODEL_ROWS.start(), *MODEL_ROWS.end());
    let trace_height = (area.height / TRACE_HEIGHT_DIVISOR).max(MIN_TRACE_ROWS);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(models_height),
            Constraint::Min(MIN_ACTIVITY_ROWS),
            Constraint::Length(trace_height),
        ])
        .split(area);

    // 1) Models pane
    state.constellation_area = chunks[0];
    let const_area = chunks[0];
    let inner = panel_inner(const_area);
    state.hit_boxes.push((Rect { height: 1, ..const_area }, HitTarget::ToggleCrew));
    let (roster_title, model_lines) = if state.show_roster {
        let title = if inner.width < 24 { " Crew · F5 live ".into() }
            else { format!(" Crew · {} selected · F5 live ", active_ids.len()) };
        (title, roster_lines(inner, state, &active_ids))
    } else {
        let mut lines = state.activity.crew_lines();
        let count = lines.len();
        if count == 0 {
            lines.push(Line::styled(if state.busy { " Between turns" } else { " No models working" },
                Style::default().fg(GHOST_MUTED)));
        }
        lines.extend(state.trace.crew_preview(usize::from(inner.width)));
        if lines.len() == 1 && !state.busy {
            lines.push(Line::styled(format!(" {} selected · F2 Models", active_ids.len()),
                Style::default().fg(SUB_TEAL)));
        }
        let max = lines.len().saturating_sub(usize::from(inner.height));
        state.constellation_scroll = state.constellation_scroll.min(max);
        let arrow = if max > state.constellation_scroll { " ↓" } else if max > 0 { " ↑" } else { "" };
        let title = format!(" Crew · {count} live · F5 all{arrow} ");
        let rows = lines.into_iter().skip(state.constellation_scroll).collect();
        state.hit_boxes.push((inner, HitTarget::ToggleTrace));
        (title, rows)
    };
    let models_block = Block::default()
        .title(Span::styled(roster_title, Style::default().fg(LAVENDER)))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_TEAL))
        .style(Style::default().bg(PANEL_BG));
    frame.render_widget(Paragraph::new(model_lines).block(models_block), const_area);

    state.trace.draw(frame, chunks[2], &mut state.hit_boxes);
    state.activity.draw(frame, chunks[1], state.verification.label(), state.shell, &active_ids);
    state.hit_boxes.push((
        Rect { height: 1, ..chunks[1] },
        HitTarget::ToggleUsage,
    ));
}

fn roster_lines(inner: Rect, state: &mut CockpitState, active_ids: &[String]) -> Vec<Line<'static>> {
    let ordered = ordered_cards(
        &state.disc.registry,
        &state.disc.live_ollama_models,
        &state.disc.ollama_host,
    );

    let visible_slots = usize::from(inner.height);
    let max_const_scroll = ordered.len().saturating_sub(visible_slots);
    state.constellation_scroll = state.constellation_scroll.min(max_const_scroll);

    // Keep each model's picker number while putting the active crew in selection order.
    let mut roster: Vec<_> = ordered.iter().enumerate().collect();
    roster.sort_by_key(|(_, card)| active_ids.iter().position(|id| id == &card.id).unwrap_or(usize::MAX));
    let mut model_lines = Vec::new();
    for (vis_row, (idx, card)) in roster
        .into_iter()
        .skip(state.constellation_scroll)
        .take(visible_slots)
        .enumerate()
    {
        let row_rect = Rect {
            y: inner.y.saturating_add(vis_row as u16),
            height: 1,
            ..inner
        };
        let hovered = state.is_hovered(row_rect);
        state
            .hit_boxes
            .push((row_rect, HitTarget::SelectModel(card.id.clone())));

        let is_thinking = state.activity.active(&card.id);
        let is_awake = active_ids.iter().any(|id| id == &card.id);
        let ready = card_is_ready(
            card,
            &state.disc.live_ollama_models,
            &state.disc.ollama_host,
        );

        let (glyph, color, tag) = if is_thinking {
            (
                state.activity.spinner(),
                NEON_MAGENTA,
                "run",
            )
        } else if is_awake {
            let glyph = if active_ids.len() > 1 { "−" } else { "●" };
            (glyph, SPORE_CYAN, "active")
        } else if ready {
            ("+", SUB_TEAL, "avail")
        } else {
            ("+", GHOST_MUTED, "off")
        };

        let row_bg = if hovered {
            HOVER_BG
        } else if is_awake {
            ACTIVE_BG
        } else {
            PANEL_BG
        };
        let fg = if hovered && !is_awake { BONE_WHITE } else { color };

        let prefix = if inner.width < 18 { glyph.to_string() } else { format!(" {:>2}.{glyph}", idx + 1) };
        let toggle_width = Span::raw(&prefix).width() as u16;
        // Hit boxes are searched in reverse order. Only the prefix toggles membership.
        state.hit_boxes.push((
            Rect { width: row_rect.width.min(toggle_width), ..row_rect },
            HitTarget::ToggleParticipant(card.id.clone()),
        ));
        let tag_width = "active".len();
        let suffix = if inner.width < 24 { String::new() } else { format!(" {tag:<tag_width$}") };
        let size = usize::from(row_rect.width).saturating_sub(usize::from(toggle_width) + 1 + suffix.len());
        model_lines.push(Line::from(vec![
            Span::styled(
                format!("{prefix} "),
                Style::default().fg(fg).bg(row_bg),
            ),
            Span::styled(
                format!("{:<size$.size$}", card.id),
                Style::default()
                    .fg(fg)
                    .bg(row_bg)
                    .add_modifier(if is_awake || hovered {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(
                suffix,
                Style::default().fg(GHOST_MUTED).bg(row_bg),
            ),
        ]));
    }

    model_lines
}

fn draw_input_bar(frame: &mut ratatui::Frame<'_>, area: Rect, state: &mut CockpitState) {
    const MIN_INPUT_COLUMNS: u16 = 20;
    const SEND_BUTTON_COLUMNS: u16 = 10;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(MIN_INPUT_COLUMNS), Constraint::Length(SEND_BUTTON_COLUMNS)])
        .split(area);

    let input_area = cols[0];
    state.input_area = input_area;
    let send_area = cols[1];

    let cursor_glyph = if state.busy { "⧗" } else { "▍" };
    let cursor_color = if state.busy { NEON_MAGENTA } else { SPORE_CYAN };

    let display_input = state.input.replace('\n', " ↵ ");
    let line = Line::from(vec![
        Span::styled(
            " ↝ ",
            Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(display_input, Style::default().fg(BONE_WHITE)),
        Span::styled(cursor_glyph, Style::default().fg(cursor_color)),
    ]);

    let inner_width = usize::from(panel_inner(input_area).width.max(1));
    let h_scroll = line.width().saturating_sub(inner_width) as u16;

    let border_col = if state.busy { NEON_MAGENTA } else { SPORE_CYAN };
    let block = Block::default()
        .title(Span::styled(if state.busy { " Draft " } else { " Message " }, Style::default().fg(border_col)))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_col))
        .style(Style::default().bg(PANEL_BG));

    frame.render_widget(
        Paragraph::new(line).block(block).scroll((0, h_scroll)),
        input_area,
    );

    let send_hovered = state.is_hovered(send_area);
    state.hit_boxes.push((send_area, HitTarget::SendInput));
    let send_bg = if send_hovered {
        HOVER_BG
    } else if !state.input.trim().is_empty() && !state.busy {
        ACTIVE_BG
    } else {
        PANEL_BG
    };
    let send_fg = if state.busy {
        GHOST_MUTED
    } else if send_hovered || !state.input.trim().is_empty() {
        SPORE_CYAN
    } else {
        SUB_TEAL
    };
    let send_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if send_hovered { SPORE_CYAN } else { BORDER_TEAL }))
        .style(Style::default().bg(send_bg));
    let send_line = Line::from(Span::styled(
        " ⏎ Send ",
        Style::default().fg(send_fg).add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Paragraph::new(send_line).block(send_block), send_area);
}

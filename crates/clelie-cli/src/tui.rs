//! Midnight Mycelium — Full Surrealist TUI Cockpit for Clelie.
//!
//! Powered by `ratatui` + `tachyonfx` terminal cell shaders:
//! - Palette: Void Black (`#070A0E`), Bioluminescent Cyan (`#66FCF1`),
//!   Subdued Teal (`#45A29E`), Neon Decay Magenta (`#FF2E93`), Ghost Gray (`#7AA3A1`).
//! - Top Mind Constellation bar showing exact active model count & live thinking spores.
//! - Split Dream Stream + Constellation / Altar of Proofs panes.
//! - Radial Bioluminescent Morph Ripple shader on morphs, escalations, model switches, or `Ctrl+M`.

use crate::{
    load_registry_with_discovery, ordered_cards, parse_relay_stages, resolve_or_synthesize,
};
use anyhow::Result;
use clelie_core::capability::CapabilitySet;
use clelie_core::card::{CardRegistry, EditGrammar};
use clelie_providers::discovery::is_card_ready;
use clelie_router::engine::PolymorphicInnerLoop;
use clelie_router::team::run_relay;
use clelie_sensors::builtin::CommandSensor;
use clelie_sensors::goal::SensorSuite;
use clelie_trace::{EventSink, TraceEvent};
use ratatui::{
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tachyonfx::{fx, pattern::RadialPattern, EffectManager, Interpolation};
use tokio::sync::mpsc::{self, UnboundedSender};

// --- Midnight Mycelium Palette ---
const VOID_BG: Color = Color::Rgb(7, 10, 14);
const PANEL_BG: Color = Color::Rgb(11, 15, 20);
const BORDER_TEAL: Color = Color::Rgb(35, 87, 90);
const SPORE_CYAN: Color = Color::Rgb(102, 252, 241);
const SUB_TEAL: Color = Color::Rgb(69, 162, 158);
const NEON_MAGENTA: Color = Color::Rgb(255, 46, 147);
const BONE_WHITE: Color = Color::Rgb(228, 247, 245);
const GHOST_MUTED: Color = Color::Rgb(122, 163, 161);

const SPORE_FRAMES: [&str; 4] = ["◐", "◓", "◑", "◒"];

#[derive(Clone)]
enum UiMsg {
    Trace(TraceEvent),
    StreamDelta {
        card_id: String,
        delta: String,
        is_thinking: bool,
    },
    TaskDone {
        proved: bool,
        response: String,
        summary_line: String,
    },
    TaskErr(String),
}

struct ChannelEventSink {
    tx: UnboundedSender<UiMsg>,
}

impl EventSink for ChannelEventSink {
    fn on_event(&self, event: &TraceEvent) {
        let _ = self.tx.send(UiMsg::Trace(event.clone()));
    }

    fn on_stream_delta(&self, card_id: &str, delta: &str, is_thinking: bool) {
        let _ = self.tx.send(UiMsg::StreamDelta {
            card_id: card_id.to_string(),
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

#[derive(Clone)]
struct StreamEntry {
    sigil: &'static str,
    tone: LineTone,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GateVisual {
    Armed,
    Proved,
    OpenGoals,
}

struct CockpitState {
    registry: CardRegistry,
    active_card: String,
    relay_steps: Option<Vec<String>>,
    verify_cmd: Option<String>,
    allow_shell: bool,
    busy: bool,
    thinking_card: Option<String>,
    live_grammar: EditGrammar,
    minds_used_last_run: Vec<String>,
    gate_visual: GateVisual,
    input: String,
    stream: Vec<StreamEntry>,
    live_thinking: String,
    live_text: String,
    flushed_final_text: bool,
    scroll_from_bottom: u16,
    tick: usize,
}

impl CockpitState {
    fn flush_live_buffers(&mut self) {
        if !self.live_thinking.trim().is_empty() {
            let thought = std::mem::take(&mut self.live_thinking);
            self.push("💭", LineTone::Muted, thought);
        } else {
            self.live_thinking.clear();
        }
        if !self.live_text.trim().is_empty() {
            let txt = std::mem::take(&mut self.live_text);
            self.push("🍄", LineTone::Bone, txt);
            self.flushed_final_text = true;
        } else {
            self.live_text.clear();
        }
    }
    fn active_mind_ids(&self) -> Vec<String> {
        match &self.relay_steps {
            Some(steps) => steps
                .iter()
                .filter_map(|s| s.split_once('=').map(|(_, m)| m.to_string()))
                .collect(),
            None => vec![self.active_card.clone()],
        }
    }

    fn push(&mut self, sigil: &'static str, tone: LineTone, text: impl Into<String>) {
        for line in text.into().lines() {
            self.stream.push(StreamEntry {
                sigil,
                tone,
                text: line.to_string(),
            });
        }
        if self.stream.len() > 600 {
            let drain = self.stream.len() - 600;
            self.stream.drain(0..drain);
        }
        self.scroll_from_bottom = 0;
    }
}

/// RAII guard guaranteeing raw-mode / alternate-screen restoration even on panic or early return.
struct TerminalRestoreGuard;

impl Drop for TerminalRestoreGuard {
    fn drop(&mut self) {
        ratatui::restore();
    }
}

fn spawn_boot_coalesce(effects: &mut EffectManager<()>) {
    let boot = fx::coalesce((650, Interpolation::CubicOut)).with_pattern(RadialPattern::center());
    effects.add_effect(boot);
}

fn trigger_morph_ripple(effects: &mut EffectManager<()>) {
    let shift = fx::hsl_shift_fg([145.0, 35.0, 16.0], (420, Interpolation::SineInOut))
        .with_pattern(RadialPattern::center());
    effects.add_effect(fx::ping_pong(shift));
}

pub async fn run_mycelium_cockpit(
    cards_dir: &Path,
    traces_dir: &Path,
    initial_model: Option<String>,
    workspace: PathBuf,
) -> Result<()> {
    let mut registry = load_registry_with_discovery(cards_dir).await;
    // Prefer a snappy local model first (e.g. qwen3-8) if no explicit model was passed.
    let active_card = match initial_model {
        Some(spec) => resolve_or_synthesize(&mut registry, &spec)?,
        None => {
            if registry.get("qwen3-8").is_ok() {
                "qwen3-8".to_string()
            } else {
                ordered_cards(&registry)
                    .into_iter()
                    .next()
                    .map(|c| c.id)
                    .unwrap_or_else(|| "qwen3-8".to_string())
            }
        }
    };

    let initial_grammar = registry
        .get(&active_card)
        .map(|c| c.tool_projection.primary_edit_grammar)
        .unwrap_or(EditGrammar::Hashline);

    let ready_count = ordered_cards(&registry)
        .iter()
        .filter(|c| is_card_ready(c))
        .count();

    let mut state = CockpitState {
        registry,
        active_card,
        relay_steps: None,
        verify_cmd: None,
        allow_shell: false,
        busy: false,
        thinking_card: None,
        live_grammar: initial_grammar,
        minds_used_last_run: Vec::new(),
        gate_visual: GateVisual::Armed,
        input: String::new(),
        stream: Vec::new(),
        live_thinking: String::new(),
        live_text: String::new(),
        flushed_final_text: false,
        scroll_from_bottom: 0,
        tick: 0,
    };

    state.push(
        "〰",
        LineTone::Teal,
        "~ 〰 ~ MIDNIGHT MYCELIUM COCKPIT AWAKENED ~ 〰 ~",
    );
    state.push(
        "◉",
        LineTone::Cyan,
        format!(
            "{ready_count} local/keyed minds discovered • workspace: {}",
            workspace.display()
        ),
    );
    state.push(
        "✦",
        LineTone::Muted,
        "Keys: Enter=send • Ctrl+M=Morph Ripple • Up/Down=scroll • Esc=exit • /help=commands",
    );

    let (tx, mut rx) = mpsc::unbounded_channel::<UiMsg>();
    let mut terminal = ratatui::init();
    let _restore_guard = TerminalRestoreGuard;
    let mut effects: EffectManager<()> = EffectManager::default();
    spawn_boot_coalesce(&mut effects);

    let mut last_frame = Instant::now();
    let mut last_spin = Instant::now();

    let loop_res: Result<()> = async {
        loop {
            let elapsed = last_frame.elapsed();
            last_frame = Instant::now();
            if last_spin.elapsed() >= Duration::from_millis(120) {
                state.tick = state.tick.wrapping_add(1);
                last_spin = Instant::now();
            }

            // Drain live async engine events
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    UiMsg::Trace(ev) => handle_trace_event(&mut state, &mut effects, ev),
                    UiMsg::StreamDelta {
                        card_id,
                        delta,
                        is_thinking,
                    } => {
                        state.thinking_card = Some(card_id);
                        if is_thinking {
                            state.live_thinking.push_str(&delta);
                        } else {
                            state.live_text.push_str(&delta);
                        }
                        state.scroll_from_bottom = 0;
                    }
                    UiMsg::TaskDone {
                        proved,
                        response,
                        summary_line,
                    } => {
                        state.flush_live_buffers();
                        state.busy = false;
                        state.thinking_card = None;
                        state.gate_visual = if proved {
                            GateVisual::Proved
                        } else {
                            GateVisual::OpenGoals
                        };
                        if !state.flushed_final_text && !response.trim().is_empty() {
                            state.push("🍄", LineTone::Bone, response);
                        }
                        state.push("✦", LineTone::Cyan, summary_line);
                        state.push("〰", LineTone::Muted, "· · · 〰 · · ·");
                    }
                    UiMsg::TaskErr(err) => {
                        state.flush_live_buffers();
                        state.busy = false;
                        state.thinking_card = None;
                        state.push("✗", LineTone::Magenta, format!("error: {err}"));
                    }
                }
            }

            terminal.draw(|frame| {
                let area = frame.area();
                draw_cockpit(frame, area, &state);
                effects.process_effects(elapsed.into(), frame.buffer_mut(), area);
            })?;

            if event::poll(Duration::from_millis(24))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind != KeyEventKind::Press {
                        continue;
                    }
                    if key.code == KeyCode::Esc
                        || (key.modifiers.contains(KeyModifiers::CONTROL)
                            && key.code == KeyCode::Char('c'))
                    {
                        break;
                    }
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && key.code == KeyCode::Char('m')
                    {
                        trigger_morph_ripple(&mut effects);
                        state.push("🦎", LineTone::Magenta, "mycelium morph ripple pulsed across the grid");
                        continue;
                    }

                    match key.code {
                        KeyCode::Up => {
                            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(2);
                        }
                        KeyCode::Down => {
                            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(2);
                        }
                        KeyCode::PageUp => {
                            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(10);
                        }
                        KeyCode::PageDown => {
                            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(10);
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
                            let submitted = state.input.trim().to_string();
                            state.input.clear();
                            if submitted.is_empty() {
                                continue;
                            }
                            if handle_submit(
                                &submitted,
                                &mut state,
                                &mut effects,
                                cards_dir,
                                traces_dir,
                                &workspace,
                                &tx,
                            )
                            .await
                            {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }
    .await;

    loop_res
}

fn handle_trace_event(
    state: &mut CockpitState,
    effects: &mut EffectManager<()>,
    ev: TraceEvent,
) {
    match ev {
        TraceEvent::RunStarted {
            card_id,
            edit_grammar,
            ..
        } => {
            state.live_grammar = edit_grammar;
            if !state.minds_used_last_run.contains(&card_id) {
                state.minds_used_last_run.push(card_id);
            }
        }
        TraceEvent::ThinkingStarted {
            turn,
            card_id,
            model,
            edit_grammar,
        } => {
            state.flush_live_buffers();
            state.flushed_final_text = false;
            state.thinking_card = Some(card_id.clone());
            state.live_grammar = edit_grammar;
            if !state.minds_used_last_run.contains(&card_id) {
                state.minds_used_last_run.push(card_id.clone());
            }
            state.push(
                "👁",
                LineTone::Teal,
                format!("[turn {turn} | {card_id} ({model})] streaming ({edit_grammar:?})..."),
            );
        }
        TraceEvent::ModelTurn {
            turn,
            card_id,
            tool_calls,
            ..
        } => {
            state.flush_live_buffers();
            if tool_calls > 0 {
                state.push(
                    "⧗",
                    LineTone::Cyan,
                    format!("[turn {turn} | {card_id}] invoking {tool_calls} capability call(s)"),
                );
            }
        }
        TraceEvent::ToolExecuted {
            turn,
            tool_name,
            ok,
            output_bytes,
            ..
        } => {
            let status = if ok { "ok" } else { "err" };
            let tone = if ok { LineTone::Teal } else { LineTone::Magenta };
            state.push(
                "⧗",
                tone,
                format!("[turn {turn}] {tool_name} -> {status} ({output_bytes} B)"),
            );
        }
        TraceEvent::GrammarMorphed {
            turn,
            card_id,
            from,
            to,
            reason,
        } => {
            state.live_grammar = to;
            trigger_morph_ripple(effects);
            state.push(
                "🦎",
                LineTone::Magenta,
                format!("[MORPH @ turn {turn} | {card_id}] {from:?} ↝ {to:?} ({reason})"),
            );
        }
        TraceEvent::ModelEscalated {
            turn,
            from_card,
            to_card,
            reason,
        } => {
            if !state.minds_used_last_run.contains(&to_card) {
                state.minds_used_last_run.push(to_card.clone());
            }
            trigger_morph_ripple(effects);
            state.push(
                "🚀",
                LineTone::Magenta,
                format!("[ESCALATE @ turn {turn}] {from_card} ↝ {to_card} ({reason})"),
            );
        }
        TraceEvent::SensorChecked { turn, verdict } => {
            if verdict.passed {
                state.gate_visual = GateVisual::Proved;
                state.push(
                    "✦",
                    LineTone::Cyan,
                    format!("[PROOF GATE @ turn {turn}] ProvedGate witness crystallized (0 open goals)"),
                );
            } else {
                state.gate_visual = GateVisual::OpenGoals;
                state.push(
                    "⚖",
                    LineTone::Magenta,
                    format!(
                        "[PROOF GATE @ turn {turn}] {} open goal(s) remaining",
                        verdict.open_goals.len()
                    ),
                );
            }
        }
        TraceEvent::SecurityBlocked {
            turn,
            capability,
            reason,
        } => {
            trigger_morph_ripple(effects);
            state.push(
                "🛡",
                LineTone::Magenta,
                format!("[BOUNCER @ turn {turn}] blocked `{capability}`: {reason}"),
            );
        }
        TraceEvent::RunFinished { .. } => {}
    }
}

async fn handle_submit(
    input: &str,
    state: &mut CockpitState,
    effects: &mut EffectManager<()>,
    cards_dir: &Path,
    traces_dir: &Path,
    workspace: &Path,
    tx: &UnboundedSender<UiMsg>,
) -> bool {
    if input.starts_with('/') {
        let mut parts = input.split_whitespace();
        match parts.next().unwrap_or("") {
            "/exit" | "/quit" => return true,
            "/clear" => {
                state.stream.clear();
                state.push("〰", LineTone::Teal, "~ dream stream cleared ~");
            }
            "/ripple" => {
                trigger_morph_ripple(effects);
                state.push("🦎", LineTone::Magenta, "mycelium morph ripple pulsed!");
            }
            "/help" => {
                state.push("✦", LineTone::Cyan, "Commands:");
                state.push("·", LineTone::Bone, "/models                 list all discovered & cloud minds");
                state.push("·", LineTone::Bone, "/status                 show exact active mind count & proof state");
                state.push("·", LineTone::Bone, "/use <#|id|prov/model>  swap active mind (+ morph ripple)");
                state.push("·", LineTone::Bone, "/relay <r=m> [r=m...]   awaken multi-mind relay team");
                state.push("·", LineTone::Bone, "/solo                   return to single mind");
                state.push("·", LineTone::Bone, "/verify <cmd|off>       set deterministic proof sensor");
                state.push("·", LineTone::Bone, "/shell on|off           toggle exec:shell capability");
                state.push("·", LineTone::Bone, "/ripple (or Ctrl+M)     fire bioluminescent morph shader");
                state.push("·", LineTone::Bone, "/refresh                re-scan local Ollama models");
                state.push("·", LineTone::Bone, "/exit (or Esc)          leave cockpit");
            }
            "/status" => {
                let minds = state.active_mind_ids();
                let backup = state
                    .registry
                    .get(&state.active_card)
                    .ok()
                    .and_then(|c| c.escalation_policy.escalate_to_card.clone())
                    .unwrap_or_else(|| "none".into());
                state.push(
                    "◉",
                    LineTone::Cyan,
                    format!(
                        "Active Minds: {} -> [{}]  |  backup buddy: {}  |  hand: {:?}  |  shell: {}",
                        minds.len(),
                        minds.join(" ↝ "),
                        backup,
                        state.live_grammar,
                        if state.allow_shell { "ON" } else { "OFF" }
                    ),
                );
            }
            "/models" | "/cards" => {
                let ordered = ordered_cards(&state.registry);
                state.push("◉", LineTone::Cyan, "Constellation (use `/use <#>` or `/use provider/model`):");
                for (i, c) in ordered.iter().enumerate() {
                    let ready = is_card_ready(c);
                    let tag = if ready { "awake/ready" } else { "needs key" };
                    let tone = if ready { LineTone::Teal } else { LineTone::Muted };
                    state.push(
                        if ready { "●" } else { "○" },
                        tone,
                        format!("{:>2}. {:<16} {:<22} [{}]", i + 1, c.id, c.model_name, tag),
                    );
                }
            }
            "/refresh" | "/reload" => {
                state.registry = load_registry_with_discovery(cards_dir).await;
                trigger_morph_ripple(effects);
                let n = ordered_cards(&state.registry)
                    .iter()
                    .filter(|c| is_card_ready(c))
                    .count();
                state.push("◉", LineTone::Cyan, format!("refreshed spores: {n} ready minds"));
            }
            "/use" => {
                if let Some(spec) = parts.next() {
                    match resolve_or_synthesize(&mut state.registry, spec) {
                        Ok(id) => {
                            if let Ok(c) = state.registry.get(&id) {
                                state.live_grammar = c.tool_projection.primary_edit_grammar;
                            }
                            state.active_card = id.clone();
                            state.relay_steps = None;
                            trigger_morph_ripple(effects);
                            state.push("🦎", LineTone::Cyan, format!("morphed active mind ↝ `{id}`"));
                        }
                        Err(e) => state.push("✗", LineTone::Magenta, e.to_string()),
                    }
                } else {
                    state.push("·", LineTone::Muted, "usage: /use <#|id|provider/model>");
                }
            }
            "/relay" => {
                let steps: Vec<String> = parts.map(ToString::to_string).collect();
                if steps.is_empty() {
                    state.push("·", LineTone::Muted, "usage: /relay thinker=deepseek-r1 coder=qwen3-8");
                } else {
                    match parse_relay_stages(&mut state.registry, &steps, "") {
                        Ok(_) => {
                            trigger_morph_ripple(effects);
                            state.push(
                                "🦎",
                                LineTone::Cyan,
                                format!("awakened {} minds: {}", steps.len(), steps.join(" ↝ ")),
                            );
                            state.relay_steps = Some(steps);
                        }
                        Err(e) => state.push("✗", LineTone::Magenta, e.to_string()),
                    }
                }
            }
            "/solo" => {
                state.relay_steps = None;
                trigger_morph_ripple(effects);
                state.push("◉", LineTone::Cyan, format!("solo mind: `{}`", state.active_card));
            }
            "/verify" => {
                let rest = input.strip_prefix("/verify").unwrap_or("").trim();
                if rest.is_empty() || rest == "off" {
                    state.verify_cmd = None;
                    state.gate_visual = GateVisual::Armed;
                    state.push("⚖", LineTone::Muted, "proof sensor disarmed");
                } else {
                    state.verify_cmd = Some(rest.to_string());
                    state.gate_visual = GateVisual::Armed;
                    state.push("⚖", LineTone::Cyan, format!("proof sensor armed: `{rest}`"));
                }
            }
            "/shell" => match parts.next() {
                Some("on") => {
                    state.allow_shell = true;
                    state.push("🛡", LineTone::Magenta, "exec:shell capability GRANTED");
                }
                Some("off") => {
                    state.allow_shell = false;
                    state.push("🛡", LineTone::Cyan, "exec:shell capability REVOKED");
                }
                _ => state.push("·", LineTone::Muted, "usage: /shell on|off"),
            },
            other => state.push("?", LineTone::Magenta, format!("unknown command `{other}` (try /help)")),
        }
        return false;
    }

    if state.busy {
        state.push("⧗", LineTone::Magenta, "minds are currently weaving — wait for completion");
        return false;
    }

    state.push("↝", LineTone::Bone, format!("you: {input}"));
    state.busy = true;
    state.live_thinking.clear();
    state.live_text.clear();
    state.flushed_final_text = false;
    state.minds_used_last_run.clear();
    state.gate_visual = GateVisual::Armed;

    let mut grants = vec!["fs:list", "fs:read", "fs:write"];
    if state.allow_shell {
        grants.push("exec:shell");
    }
    let caps = CapabilitySet::new(grants);
    let verify_cmd = state.verify_cmd.clone();
    let ws = workspace.to_path_buf();
    let tr = traces_dir.to_path_buf();
    let tx_clone = tx.clone();
    let sink: Arc<dyn EventSink> = Arc::new(ChannelEventSink { tx: tx.clone() });

    if let Some(steps) = state.relay_steps.clone() {
        let mut reg = state.registry.clone();
        let prompt = input.to_string();
        tokio::spawn(async move {
            let mut sensors = SensorSuite::new();
            if let Some(cmd) = verify_cmd {
                sensors = sensors.add(CommandSensor::new("verify_cmd", cmd));
            }
            match parse_relay_stages(&mut reg, &steps, &prompt) {
                Ok(stages) => {
                    let engine = PolymorphicInnerLoop::new(reg, ws, tr, caps).with_event_sink(sink);
                    match run_relay(&engine, &stages, &sensors).await {
                        Ok(out) => {
                            let summary_line = format!(
                                "relay complete • {} minds ran {:?} • proved={}",
                                out.stages_completed.len(),
                                out.stages_completed,
                                out.final_outcome.proved.is_some()
                            );
                            let _ = tx_clone.send(UiMsg::TaskDone {
                                proved: out.final_outcome.proved.is_some(),
                                response: out.final_outcome.final_response,
                                summary_line,
                            });
                        }
                        Err(e) => {
                            let _ = tx_clone.send(UiMsg::TaskErr(e.to_string()));
                        }
                    }
                }
                Err(e) => {
                    let _ = tx_clone.send(UiMsg::TaskErr(e.to_string()));
                }
            }
        });
    } else {
        let reg = state.registry.clone();
        let card = state.active_card.clone();
        let prompt = input.to_string();
        tokio::spawn(async move {
            let mut sensors = SensorSuite::new();
            if let Some(cmd) = verify_cmd {
                sensors = sensors.add(CommandSensor::new("verify_cmd", cmd));
            }
            let engine = PolymorphicInnerLoop::new(reg, ws, tr, caps).with_event_sink(sink);
            match engine.run(&card, &prompt, &sensors).await {
                Ok(out) => {
                    let minds_count = 1 + out.model_escalations;
                    let summary_line = format!(
                        "done • minds used: {minds_count} (final: {}) • turns: {} • morphs: {} • proved={}",
                        out.final_card_id,
                        out.total_turns,
                        out.grammar_morphs,
                        out.proved.is_some()
                    );
                    let _ = tx_clone.send(UiMsg::TaskDone {
                        proved: out.proved.is_some(),
                        response: out.final_response,
                        summary_line,
                    });
                }
                Err(e) => {
                    let _ = tx_clone.send(UiMsg::TaskErr(e.to_string()));
                }
            }
        });
    }

    false
}

fn draw_cockpit(frame: &mut ratatui::Frame<'_>, area: Rect, state: &CockpitState) {
    // Paint void background
    let bg_block = Block::default().style(Style::default().bg(VOID_BG).fg(BONE_WHITE));
    frame.render_widget(bg_block, area);

    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Top Mind Constellation bar
            Constraint::Min(8),    // Split Dream Stream + Altar
            Constraint::Length(3), // Whispering Input bar
        ])
        .split(area);

    draw_top_constellation(frame, vertical[0], state);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(36), Constraint::Length(32)])
        .split(vertical[1]);

    draw_dream_stream(frame, body[0], state);
    draw_right_altar(frame, body[1], state);
    draw_input_bar(frame, vertical[2], state);
}

fn draw_top_constellation(frame: &mut ratatui::Frame<'_>, area: Rect, state: &CockpitState) {
    let active_ids = state.active_mind_ids();
    let count = active_ids.len();
    let spore = if state.busy {
        SPORE_FRAMES[state.tick % SPORE_FRAMES.len()]
    } else {
        "◉"
    };
    let spore_color = if state.busy { NEON_MAGENTA } else { SPORE_CYAN };

    let minds_label = if count == 1 {
        format!("1 MIND AWAKE: {}", active_ids[0])
    } else {
        format!("{count} MINDS AWAKE: {}", active_ids.join(" ↝ "))
    };

    let gate_span = match state.gate_visual {
        GateVisual::Armed => Span::styled("armed ⚖", Style::default().fg(SUB_TEAL)),
        GateVisual::Proved => Span::styled(
            "✦ proved",
            Style::default()
                .fg(SPORE_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        GateVisual::OpenGoals => Span::styled("✗ open goals", Style::default().fg(NEON_MAGENTA)),
    };

    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            format!("{spore} "),
            Style::default()
                .fg(spore_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            minds_label,
            Style::default()
                .fg(SPORE_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("   〰   hand: ", Style::default().fg(GHOST_MUTED)),
        Span::styled(
            format!("{:?} ⧗", state.live_grammar),
            Style::default().fg(NEON_MAGENTA).add_modifier(Modifier::BOLD),
        ),
        Span::styled("   〰   proof: ", Style::default().fg(GHOST_MUTED)),
        gate_span,
    ]);

    let block = Block::default()
        .title(Span::styled(
            " 🍄 clelie ✦ midnight mycelium ",
            Style::default().fg(SPORE_CYAN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_TEAL))
        .style(Style::default().bg(PANEL_BG));

    frame.render_widget(Paragraph::new(line).block(block), area);
}

fn draw_dream_stream(frame: &mut ratatui::Frame<'_>, area: Rect, state: &CockpitState) {
    let inner_height = area.height.saturating_sub(2) as usize;
    let mut lines: Vec<Line<'_>> = state
        .stream
        .iter()
        .map(|entry| {
            let color = match entry.tone {
                LineTone::Muted => GHOST_MUTED,
                LineTone::Cyan => SPORE_CYAN,
                LineTone::Teal => SUB_TEAL,
                LineTone::Magenta => NEON_MAGENTA,
                LineTone::Bone => BONE_WHITE,
            };
            Line::from(vec![
                Span::styled(format!(" {} ", entry.sigil), Style::default().fg(color)),
                Span::styled(entry.text.clone(), Style::default().fg(color)),
            ])
        })
        .collect();

    // Render live in-flight thinking tokens word-by-word!
    if !state.live_thinking.is_empty() {
        for l in state.live_thinking.lines() {
            lines.push(Line::from(vec![
                Span::styled(" 💭 ", Style::default().fg(GHOST_MUTED)),
                Span::styled(l.to_string(), Style::default().fg(GHOST_MUTED)),
            ]));
        }
    }

    // Render live in-flight output tokens word-by-word with glowing spore cursor!
    if !state.live_text.is_empty() {
        let live_lines: Vec<&str> = state.live_text.lines().collect();
        let last_idx = live_lines.len().saturating_sub(1);
        for (i, l) in live_lines.into_iter().enumerate() {
            let mut spans = vec![
                Span::styled(" 🍄 ", Style::default().fg(SPORE_CYAN)),
                Span::styled(l.to_string(), Style::default().fg(BONE_WHITE)),
            ];
            if i == last_idx && state.busy {
                spans.push(Span::styled("▍", Style::default().fg(SPORE_CYAN)));
            }
            lines.push(Line::from(spans));
        }
    }

    let total = lines.len();
    let max_scroll = total.saturating_sub(inner_height) as u16;
    let scroll_y = max_scroll.saturating_sub(state.scroll_from_bottom);

    let title = if state.busy {
        let s = SPORE_FRAMES[state.tick % SPORE_FRAMES.len()];
        let who = state.thinking_card.as_deref().unwrap_or("mind");
        format!(" 〰 dream stream ({s} {who} weaving...) ")
    } else {
        " 〰 dream stream ".to_string()
    };

    let block = Block::default()
        .title(Span::styled(title, Style::default().fg(SUB_TEAL)))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_TEAL))
        .style(Style::default().bg(PANEL_BG));

    let para = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false })
        .scroll((scroll_y, 0));

    frame.render_widget(para, area);
}

fn draw_right_altar(frame: &mut ratatui::Frame<'_>, area: Rect, state: &CockpitState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(8), Constraint::Length(10)])
        .split(area);

    // 1) Constellation pane (shows ALL models + exact active status!)
    let active_ids = state.active_mind_ids();
    let ordered = ordered_cards(&state.registry);
    let mut mind_lines = Vec::new();
    mind_lines.push(Line::from(vec![
        Span::styled(" Active now: ", Style::default().fg(GHOST_MUTED)),
        Span::styled(
            format!("{}", active_ids.len()),
            Style::default()
                .fg(SPORE_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    for (idx, card) in ordered.iter().enumerate() {
        let is_thinking = state.thinking_card.as_deref() == Some(card.id.as_str());
        let is_awake = active_ids.iter().any(|id| id == &card.id);
        let ready = is_card_ready(card);

        let (glyph, color, tag) = if is_thinking {
            (
                SPORE_FRAMES[state.tick % SPORE_FRAMES.len()],
                NEON_MAGENTA,
                "dreaming",
            )
        } else if is_awake {
            ("●", SPORE_CYAN, "awake")
        } else if ready {
            ("◉", SUB_TEAL, "standby")
        } else {
            ("·", GHOST_MUTED, "locked")
        };

        mind_lines.push(Line::from(vec![
            Span::styled(format!(" {:>2}.{} ", idx + 1, glyph), Style::default().fg(color)),
            Span::styled(
                format!("{:<13}", card.id),
                Style::default().fg(color).add_modifier(if is_awake {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            ),
            Span::styled(format!(" {tag}"), Style::default().fg(GHOST_MUTED)),
        ]));
    }

    let const_block = Block::default()
        .title(Span::styled(
            " ✦ mind constellation ",
            Style::default().fg(SPORE_CYAN),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_TEAL))
        .style(Style::default().bg(PANEL_BG));
    frame.render_widget(Paragraph::new(mind_lines).block(const_block), chunks[0]);

    // 2) Altar of Proofs pane
    let sensor_txt = state.verify_cmd.as_deref().unwrap_or("none");
    let gate_txt = match state.gate_visual {
        GateVisual::Armed => ("armed", SUB_TEAL),
        GateVisual::Proved => ("✦ proved", SPORE_CYAN),
        GateVisual::OpenGoals => ("✗ open", NEON_MAGENTA),
    };
    let shell_txt = if state.allow_shell {
        ("ON", NEON_MAGENTA)
    } else {
        ("OFF", SUB_TEAL)
    };
    let ran_count = if state.minds_used_last_run.is_empty() {
        "-".to_string()
    } else {
        format!("{}", state.minds_used_last_run.len())
    };

    let altar_lines = vec![
        Line::from(vec![
            Span::styled(" Clean<T>  : ", Style::default().fg(GHOST_MUTED)),
            Span::styled("locked", Style::default().fg(SPORE_CYAN)),
        ]),
        Line::from(vec![
            Span::styled(" HashSpan  : ", Style::default().fg(GHOST_MUTED)),
            Span::styled("verified", Style::default().fg(SPORE_CYAN)),
        ]),
        Line::from(vec![
            Span::styled(" ProvedGate: ", Style::default().fg(GHOST_MUTED)),
            Span::styled(gate_txt.0, Style::default().fg(gate_txt.1)),
        ]),
        Line::from(vec![
            Span::styled(" Last minds: ", Style::default().fg(GHOST_MUTED)),
            Span::styled(ran_count, Style::default().fg(BONE_WHITE)),
        ]),
        Line::from(vec![
            Span::styled(" Shell     : ", Style::default().fg(GHOST_MUTED)),
            Span::styled(shell_txt.0, Style::default().fg(shell_txt.1)),
        ]),
        Line::from(vec![
            Span::styled(" Sensor    : ", Style::default().fg(GHOST_MUTED)),
            Span::styled(
                sensor_txt.chars().take(15).collect::<String>(),
                Style::default().fg(BONE_WHITE),
            ),
        ]),
        Line::from(Span::styled(
            " Ctrl+M ripple • Esc quit",
            Style::default().fg(GHOST_MUTED),
        )),
    ];

    let altar_block = Block::default()
        .title(Span::styled(
            " ⚖ altar of proofs ",
            Style::default().fg(NEON_MAGENTA),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_TEAL))
        .style(Style::default().bg(PANEL_BG));
    frame.render_widget(Paragraph::new(altar_lines).block(altar_block), chunks[1]);
}

fn draw_input_bar(frame: &mut ratatui::Frame<'_>, area: Rect, state: &CockpitState) {
    let count = state.active_mind_ids().len();
    let cursor_glyph = if state.busy { "⧗" } else { "█" };
    let cursor_color = if state.busy { NEON_MAGENTA } else { SPORE_CYAN };

    let line = Line::from(vec![
        Span::styled(
            " ◐ ",
            Style::default()
                .fg(SPORE_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("[{count} mind{} ✦ {:?}] ", if count == 1 { "" } else { "s" }, state.live_grammar),
            Style::default().fg(GHOST_MUTED),
        ),
        Span::styled("↝ ", Style::default().fg(NEON_MAGENTA)),
        Span::styled(state.input.clone(), Style::default().fg(BONE_WHITE)),
        Span::styled(cursor_glyph, Style::default().fg(cursor_color)),
    ]);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if state.busy {
            NEON_MAGENTA
        } else {
            SPORE_CYAN
        }))
        .style(Style::default().bg(PANEL_BG));

    frame.render_widget(Paragraph::new(line).block(block), area);
}

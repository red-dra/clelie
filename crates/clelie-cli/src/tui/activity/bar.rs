//! Animate the fill independently of the reported numbers. Keep one pair
//! per model so changing scope, reordering rows and resizing preserve motion.
use super::*;
use ratatui::crossterm::style::Colored;
use tachyonfx::{ColorSpace, Interpolatable};

const FILL_DURATION: Duration = Duration::from_millis(420);
const SWEEP_PERIOD: Duration = Duration::from_millis(1_650);
// Distances are fractions of the bar. Leave the track completely before wrapping.
const SWEEP_RADIUS: f32 = 0.25;
const SWEEP_OVERSCAN: f32 = 0.30;
const TRACK_TINT: f32 = 0.36;
const TRACK_HIGHLIGHT: f32 = 0.26;
const FILL_HIGHLIGHT: f32 = 0.90;
const MONO_HIGHLIGHT_THRESHOLD: f32 = 0.25;
const SHARE_GRADIENT: (Color, Color) = (Color::Rgb(92, 122, 234), Color::Rgb(199, 163, 255));

const CONTEXT_LABEL: &str = "Context";
const SHORT_CONTEXT_LABEL: &str = "Ctx";
const SHARE_LABEL: &str = "Share";
const FULL_PERCENT: f64 = 100.0;
const OVERFLOW_LABEL: &str = ">100%";
const INLINE_PERCENT_WIDTH: usize = "100%".len();
pub(super) const INLINE_BARS: usize = 2;
// Each column needs a label, a percentage, three spaces and both end caps.
const END_CAP_CELLS: usize = 2;
const INLINE_GAPS: usize = 3;
const MIN_COLUMN_WIDTH: usize =
    SHARE_LABEL.len() + INLINE_PERCENT_WIDTH + INLINE_GAPS + END_CAP_CELLS;

#[derive(Default)]
pub(super) struct Bars {
    context: Fill,
    share: Fill,
}

#[derive(Default)]
struct Fill {
    from: f32,
    target: f32,
    changed: Option<Instant>,
}

impl Fill {
    fn sample(&mut self, target: f32, now: Instant) -> f32 {
        let current = match self.changed {
            Some(start) => {
                let t = now.duration_since(start).div_duration_f32(FILL_DURATION);
                if t >= 1.0 {
                    self.changed = None;
                    self.target
                } else {
                    self.from.tween(&self.target, t, Interpolation::CubicOut)
                }
            }
            None => self.target,
        };
        if target != self.target {
            self.from = current;
            self.target = target;
            self.changed = Some(now);
        }
        current
    }
}

/// One animation sample drives both terminal renderers.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Paint {
    pub fraction: f32,
    start: Color,
    end: Color,
    track: Color,
    sweep: Option<f32>,
}

impl Paint {
    fn new(fraction: f32, (start, end): (Color, Color), active_for: Option<Duration>) -> Self {
        let sweep = active_for.map(|elapsed| {
            let phase = elapsed.div_duration_f32(SWEEP_PERIOD).fract();
            let travel = 1.0 + 2.0 * SWEEP_OVERSCAN;
            phase * travel - SWEEP_OVERSCAN
        });
        let track = ColorSpace::Rgb.lerp(&PANEL_BG, &start, TRACK_TINT);
        Self { fraction, start, end, track, sweep }
    }

    /// Return track, fill and highlight at a normalized horizontal position.
    pub(super) fn sample(&self, x: f32) -> (Color, Color, f32) {
        let shine = self.sweep.map_or(0.0, |pos| {
            (1.0 - (pos - x).abs() / SWEEP_RADIUS).max(0.0).powi(2)
        });
        let gradient = ColorSpace::Rgb.lerp(&self.start, &self.end, x);
        let lit = ColorSpace::Rgb.lerp(&gradient, &BONE_WHITE, shine * FILL_HIGHLIGHT);
        let dim = ColorSpace::Rgb.lerp(&self.track, &self.end, shine * TRACK_HIGHLIGHT);
        (dim, lit, shine)
    }
}

pub(super) struct BarFrame<'a> {
    pub graphics: &'a mut Graphics,
    pub now: Instant,
    pub width: usize,
    pub compact: bool,
    pub active_for: Option<Duration>,
}

impl BarFrame<'_> {
    pub(super) fn render(
        &mut self,
        lines: &mut Vec<Line<'static>>,
        bars: &mut Bars,
        agent: &Meter,
        total: usize,
    ) {
        let tokens = agent.total_tokens();
        let share = total > 0 && tokens > 0;
        let inline = self.compact && agent.threshold > 0 && share
            && self.width / INLINE_BARS >= MIN_COLUMN_WIDTH;
        let metrics = [
            (&mut bars.context, if inline { SHORT_CONTEXT_LABEL } else { CONTEXT_LABEL },
             agent.context, agent.threshold, (SUB_TEAL, SPORE_CYAN)),
            (&mut bars.share, SHARE_LABEL, tokens, if share { total } else { 0 }, SHARE_GRADIENT),
        ];
        let mut row = Line::default();
        for (fill, label, used, capacity, colors) in metrics {
            if capacity == 0 {
                continue;
            }
            let ratio = used as f64 / capacity as f64;
            let (prefix, suffix, cells) = self.layout(label, ratio, inline);
            let fraction = fill.sample(ratio.min(1.0) as f32, self.now);
            let paint = Paint::new(fraction, colors, self.active_for);
            row.spans.push(Span::styled(prefix, Style::default().fg(BONE_WHITE)));
            if self.graphics.queue(row.width(), lines.len(), cells, paint) {
                row.spans.push(Span::raw(" ".repeat(cells)));
            } else {
                paint.text(&mut row.spans, cells);
            }
            row.spans.push(Span::styled(suffix, Style::default().fg(paint.end)));
            if !inline {
                lines.push(std::mem::take(&mut row));
            }
        }
        if !row.spans.is_empty() {
            lines.push(row);
        }
    }

    fn layout(&self, label: &str, ratio: f64, inline: bool) -> (String, String, usize) {
        let percent = match ratio * FULL_PERCENT {
            p if p > 0.0 && p < 1.0 => "<1%".to_owned(),
            p if p > FULL_PERCENT - 1.0 && p < FULL_PERCENT => ">99%".to_owned(),
            p if p > FULL_PERCENT => OVERFLOW_LABEL.to_owned(),
            p => format!("{p:.0}%"),
        };
        let (prefix, suffix, width) = if inline {
            (format!(" {label} "), format!(" {percent:>INLINE_PERCENT_WIDTH$}"), self.width / INLINE_BARS)
        } else {
            let label_width = CONTEXT_LABEL.len();
            let percent_width = OVERFLOW_LABEL.len();
            (format!("   {label:<label_width$} "), format!(" {percent:>percent_width$}"), self.width.saturating_sub(1))
        };
        let cells = width.saturating_sub(prefix.len() + suffix.len());
        (prefix, suffix, cells)
    }
}

impl Paint {
    fn text(&self, spans: &mut Vec<Span<'static>>, cells: usize) {
        let progress = self.fraction * cells as f32;
        let monochrome = Colored::ansi_color_disabled_memoized();
        for i in 0..cells {
            let x = (i as f32 + 0.5) / cells as f32;
            let (dim, lit, shine) = self.sample(x);
            // Taper both ends of the stroke. Keep the panel background visible
            // above and below it, including during the highlight sweep.
            let amount = (progress - i as f32).clamp(0.0, 1.0);
            let glyph = match (i == 0, i + 1 == cells) {
                (true, true) => if amount > 0.0 { "•" } else { "·" },
                (true, _) if monochrome && amount == 0.0 => "╶",
                (_, true) if monochrome && amount < 1.0 => "╴",
                (true, _) => "╼",
                (_, true) => "╾",
                _ if monochrome && amount == 0.0 => if shine > MONO_HIGHLIGHT_THRESHOLD { "╌" } else { "─" },
                _ if monochrome && amount < 1.0 => "╾",
                _ => "━",
            };
            // Blend the leading cell for smooth sub-cell motion on short bars.
            let color = ColorSpace::Rgb.lerp(&dim, &lit, amount.sqrt());
            spans.push(Span::styled(glyph, Style::default().fg(color)));
        }
    }
}

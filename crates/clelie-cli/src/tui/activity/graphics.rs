//! Activity's one-row image overlay, using the Kitty graphics protocol.
//! https://sw.kovidgoyal.net/kitty/graphics-protocol/
use super::{bar::{Paint, INLINE_BARS}, encode_base64, Color, Rect};
use miniz_oxide::deflate::{compress_to_vec_zlib, CompressionLevel};
use ratatui::crossterm::{
    cursor::{MoveTo, RestorePosition, SavePosition},
    queue, style::Colored,
};
use std::{env, io::{self, IsTerminal, Write}};

// Resolution and proportions of the approved terminal preview. Transparent
// padding keeps the bar centered without painting over adjacent rows.
const ROW_PIXELS: usize = 32;
const CELL_PIXELS: usize = ROW_PIXELS / 2;
const RADIUS: f32 = ROW_PIXELS as f32 * 0.18;
const PIXEL_CENTER: f32 = 0.5;
const RGBA_CHANNELS: usize = 4;
const KITTY_CHUNK_BYTES: usize = 4096; // Maximum base64 payload per APC.

fn supports_images() -> bool {
    let term = env::var("TERM").unwrap_or_default();
    if !io::stdout().is_terminal() || Colored::ansi_color_disabled_memoized()
        || term == "dumb" || term.starts_with("screen") || term.starts_with("tmux")
        || env::var_os("TMUX").is_some() || env::var_os("STY").is_some()
    {
        return false;
    }
    let program = env::var("TERM_PROGRAM").unwrap_or_default().to_ascii_lowercase();
    matches!(term.as_str(), "xterm-kitty" | "xterm-ghostty")
        || matches!(program.as_str(), "ghostty" | "cmux" | "wezterm" | "kitty")
        || (program.is_empty() && env::var_os("CMUX_SURFACE_ID").is_some())
}

#[derive(PartialEq)]
struct Bar {
    x: usize,
    y: usize,
    cells: usize,
    paint: Paint,
}

pub(super) struct Graphics {
    enabled: bool,
    first_id: u32,
    pending: Vec<Bar>,
    shown: Vec<Bar>,
}

impl Default for Graphics {
    fn default() -> Self {
        // Reserve consecutive nonzero IDs per session. Never erase unrelated images.
        let max_visible = u32::from(u16::MAX) * INLINE_BARS as u32;
        let first_id = uuid::Uuid::new_v4().as_fields().0.clamp(1, u32::MAX - max_visible);
        Self { enabled: supports_images(), first_id, pending: Vec::new(), shown: Vec::new() }
    }
}

impl Graphics {
    pub(super) fn queue(&mut self, x: usize, y: usize, cells: usize, paint: Paint) -> bool {
        if !self.enabled || cells == 0 {
            return false;
        }
        self.pending.push(Bar { x, y, cells, paint });
        true
    }

    // Resolve positions after the activity panel has clamped its scroll offset.
    pub(super) fn place(&mut self, area: Rect, scroll: usize) {
        self.pending.retain_mut(|bar| {
            let Some(row) = bar.y.checked_sub(scroll) else { return false };
            if row >= usize::from(area.height) || bar.x + bar.cells > usize::from(area.width) {
                return false;
            }
            bar.x += usize::from(area.x);
            bar.y = row + usize::from(area.y);
            true
        });
    }

    // Called after every text frame, including frames without the sidebar.
    // Identical bars cost no terminal traffic. A stable image/placement pair
    // lets the terminal replace a changed bar without flashing a blank frame.
    pub(super) fn present(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.pending != self.shown {
            let mut frame = Vec::new();
            queue!(frame, SavePosition)?;
            for (index, bar) in self.pending.iter().enumerate() {
                if self.shown.get(index) != Some(bar) {
                    bar.write_image(&mut frame, self.first_id + index as u32)?;
                }
            }
            for index in self.pending.len()..self.shown.len() {
                let id = self.first_id + index as u32;
                write!(frame, "\x1b_Ga=d,d=I,i={id},q=2;\x1b\\")?;
            }
            queue!(frame, RestorePosition)?;
            out.write_all(&frame)?;
            out.flush()?;
            std::mem::swap(&mut self.pending, &mut self.shown);
        }
        self.pending.clear();
        Ok(())
    }
}

// Anti-aliased distance to a horizontal capsule. Clamp very small fills
// inside their measured width so zero never produces a phantom dot.
fn coverage(x: f32, y: f32, length: f32) -> f32 {
    let radius = RADIUS.min(length / 2.0);
    let dx = (radius - x).max(x - (length - radius)).max(0.0);
    (radius + PIXEL_CENTER - dx.hypot(y)).clamp(0.0, 1.0)
}

impl Bar {
    fn pixels(&self, width: usize) -> Vec<u8> {
        let length = width as f32;
        let filled = self.paint.fraction * length;
        let mut pixels = vec![0; width * ROW_PIXELS * RGBA_CHANNELS];
        for column in 0..width {
            let x = column as f32 + PIXEL_CENTER;
            let (dim, lit, _) = self.paint.sample(x / length);
            let (Color::Rgb(r, g, b), Color::Rgb(fr, fg, fb)) = (dim, lit) else { continue };
            // Mirror the upper half, sampling the gradient just once per column.
            for row in 0..ROW_PIXELS / 2 {
                let y = (ROW_PIXELS / 2 - row) as f32 - PIXEL_CENTER;
                if y >= RADIUS + PIXEL_CENTER {
                    continue;
                }
                let alpha = coverage(x, y, length);
                let fill = coverage(x, y, filled);
                let blend = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * fill).round() as u8;
                let rgba = [blend(r, fr), blend(g, fg), blend(b, fb), (alpha * u8::MAX as f32).round() as u8];
                for line in [row, ROW_PIXELS - row - 1] {
                    let offset = (line * width + column) * RGBA_CHANNELS;
                    pixels[offset..offset + RGBA_CHANNELS].copy_from_slice(&rgba);
                }
            }
        }
        pixels
    }

    fn write_image(&self, frame: &mut Vec<u8>, id: u32) -> io::Result<()> {
        let width = self.cells * CELL_PIXELS;
        let compressed = compress_to_vec_zlib(&self.pixels(width), CompressionLevel::BestSpeed as u8);
        let encoded = encode_base64(&compressed);
        let mut chunks = encoded.as_bytes().chunks(KITTY_CHUNK_BYTES).peekable();
        queue!(frame, MoveTo(self.x as u16, self.y as u16))?;
        // One row, no cursor movement, no replies in the keyboard stream.
        write!(frame, "\x1b_Ga=T,i={id},p=1,f=32,o=z,s={width},v={ROW_PIXELS},c={},r=1,C=1,", self.cells)?;
        while let Some(data) = chunks.next() {
            let more = chunks.peek().is_some();
            write!(frame, "q=2,m={};", u8::from(more))?;
            frame.extend_from_slice(data);
            frame.extend_from_slice(b"\x1b\\");
            if more {
                frame.extend_from_slice(b"\x1b_G");
            }
        }
        Ok(())
    }
}

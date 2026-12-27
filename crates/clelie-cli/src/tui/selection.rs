//! Select what the user saw on mouse-down, even if a reply arrives mid-drag.
use super::*;
use ratatui::{buffer::Buffer, crossterm::style::Colored};

type Point = (u16, u16); // row, column in screen coordinates

#[derive(Default)]
pub(super) struct Selection {
    snapshot: Buffer,
    anchor: Point,
    head: Point,
    pub dragging: bool,
}

impl Selection {
    pub fn start(&mut self, buffer: &Buffer, area: Rect, x: u16, y: u16) {
        let area = area.intersection(buffer.area);
        if !rect_contains(area, x, y) {
            return;
        }
        self.anchor = (y, x);
        self.head = self.anchor;
        self.dragging = true;
        self.snapshot = Buffer::empty(area);
        for point in area.positions() {
            self.snapshot[point].clone_from(&buffer[point]);
        }
    }

    pub fn extend(&mut self, x: u16, y: u16) {
        if self.dragging {
            let area = self.snapshot.area;
            self.head = (y.clamp(area.y, area.bottom() - 1), x.clamp(area.x, area.right() - 1));
        }
    }

    pub fn active(&self) -> bool {
        self.anchor != self.head
    }

    fn ranges(&self) -> impl Iterator<Item = (u16, u16, u16)> + '_ {
        let (top, left) = self.anchor.min(self.head);
        let (bottom, right) = self.anchor.max(self.head);
        let area = self.snapshot.area;
        (top..=bottom).filter(|_| self.active()).map(move |row| {
            let start = if row == top { left } else { area.x };
            let end = if row == bottom { right } else { area.right() - 1 };
            (row, start, end)
        })
    }

    pub fn text(&self) -> String {
        let area = self.snapshot.area;
        let selected = self.ranges().map(|(row, start, end)| {
            let mut text = String::new();
            let mut col = area.x;
            while col <= end {
                let symbol = self.snapshot[(col, row)].symbol();
                text.push_str(symbol);
                // Skip padding cells occupied by a wide grapheme.
                col = col.saturating_add(Span::raw(symbol).width().max(1) as u16);
            }
            slice_columns(&text, usize::from(start - area.x), usize::from(end - area.x))
        });
        selected.collect::<Vec<_>>().join("\n").trim_end().to_owned()
    }

    pub fn highlight(&mut self, buffer: &mut Buffer) {
        if !self.active() && !self.dragging {
            return;
        }
        let area = self.snapshot.area;
        if area.intersection(buffer.area) != area {
            *self = Self::default();
            return;
        }
        if self.dragging {
            // Keep the pane still under the pointer while other panes update.
            for point in area.positions() {
                buffer[point].clone_from(&self.snapshot[point]);
            }
        } else if self.ranges().any(|(row, start, end)| {
            (start..=end).any(|x| buffer[(x, row)].symbol() != self.snapshot[(x, row)].symbol())
        }) {
            // Never leave the highlight on unrelated text after a scroll or new turn.
            *self = Self::default();
            return;
        }
        let style = if Colored::ansi_color_disabled_memoized() {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().bg(SEL_BG).fg(BONE_WHITE)
        };
        for (row, start, end) in self.ranges() {
            buffer.set_style(Rect::new(start, row, end - start + 1, 1), style);
        }
    }
}

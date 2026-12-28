//! Original half-block pixel art. Two square pixels share one terminal cell.
//! No image protocol, patched font or files are required.
use super::*;

const INK: Color = Color::Rgb(12, 16, 40);
const SLATE: Color = Color::Rgb(43, 46, 91);
const LILAC: Color = Color::Rgb(161, 145, 241);
const PEACH: Color = Color::Rgb(255, 152, 99);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scene { Observatory, Town, Aurora }

struct Sky {
    w: i32,
    h: i32,
    data: Vec<Color>,
}

impl Sky {
    fn dot(&mut self, x: i32, y: i32, c: Color) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.data[(y * self.w + x) as usize] = c;
        }
    }

    fn sprite(&mut self, x: i32, y: i32, rows: &[&str]) {
        for (j, row) in rows.iter().enumerate() {
            for (i, pixel) in row.bytes().enumerate() {
                let color = match pixel {
                    b'#' => INK,
                    b'+' => SLATE,
                    b'v' => LILAC,
                    b'b' => Color::Rgb(43, 132, 166),
                    b't' => SPORE_CYAN,
                    b'o' => PEACH,
                    b'*' => GOLD,
                    b'w' => BONE_WHITE,
                    _ => continue,
                };
                self.dot(x + i as i32, y + j as i32, color);
            }
        }
    }

    fn landscape(&mut self, scene: Scene) {
        let (w, h) = (self.w, self.h);
        let mid = w / 2;
        let horizon = h - 3;
        let moon = (w / 5, (h / 4).max(3));
        for y in 0..h {
            let band = y * 12 / h;
            let sky = match band {
                0..=1 => Color::Rgb(22, 25, 63),
                2..=3 => Color::Rgb(37, 37, 88),
                4..=5 => Color::Rgb(60, 52, 124),
                6 => Color::Rgb(100, 75, 156),
                7 => Color::Rgb(161, 98, 175),
                8 => Color::Rgb(227, 130, 156),
                _ => PEACH,
            };
            for x in 0..w {
                let (dx, dy) = (x - moon.0, y - moon.1);
                let noise = (x * 239 + y * 91 + x * y * 23 + 54) % 157;
                let color = if dx*dx + dy*dy <= 10 && (dx-2).pow(2) + (dy+1).pow(2) > 7 {
                    GOLD
                } else if noise < 4 && band < 7 && dx*dx + dy*dy > 17 {
                    if noise == 0 { BONE_WHITE } else { LILAC }
                } else { sky };
                self.dot(x, y, color);
            }
        }
        if scene == Scene::Aurora {
            for x in 0..w {
                let crest = h / 6 + ((x + 7) % 32 - 16).abs() / 3;
                for (k, color) in [Color::Rgb(41, 79, 124), Color::Rgb(38, 126, 153),
                    Color::Rgb(57, 206, 183), SPORE_CYAN].iter().enumerate() {
                    let y = crest + k as i32;
                    if (x-moon.0).pow(2) + (y-moon.1).pow(2) > 12 { self.dot(x, y, *color); }
                }
            }
            self.sprite(w / 3, 1, &["    vv", "  tt  ", "*w    "]);
        }
        if w >= 42 {
            self.sprite(w * 4 / 5, h / 5, &[" * ", "*w*", " * "]);
        }
        // Three ridgelines and silhouetted pines flank the hilltop.
        for x in 0..w {
            let peaks = ((x + 7) % 23 - 11).abs() / 2 + ((x + 3) % 7 - 3).abs() / 2;
            let far = h * 3 / 5 + peaks;
            let near = horizon - 2 + ((x + 8) % 15 - 7).abs() / 2;
            let hill = (horizon - 1 + (x - mid).abs() / 8).min(h - 1);
            for y in far..h { self.dot(x, y, Color::Rgb(94, 76, 148)); }
            for y in near..h { self.dot(x, y, SLATE); }
            for y in hill..h { self.dot(x, y, INK); }
            if hill < h - 1 && x % 4 != 0 { self.dot(x, hill, SLATE); }
        }
        for x in (0..w).step_by(4) {
            if (x - mid).abs() < 12 { continue; }
            let height = (3 + (x * 13 % 7)).min(h / 2);
            for j in 0..height {
                let radius = (j + 1) / 3 - i32::from(j > 0 && j % 3 == 0);
                for k in -radius..=radius {
                    self.dot(x + k, h - height + j, INK);
                }
            }
        }
        let cabin = &["   o   ", "  oo#  ", " oo### ", "o######", " #*+#*#", " ######"];
        if scene == Scene::Town {
            for x in [-16, 0, 16] {
                self.sprite(mid + x - 3, horizon - 5, cabin);
            }
            self.sprite(mid - 10, horizon - 9, &[
                "  *  ", "  o  ", " o## ", "o####", " #*# ", " #+# ", " #*# ", " #+# ", " ### ", " ### ",
            ]);
            self.sprite(mid + 4, horizon - 7, cabin);
        } else if h >= 15 {
            self.sprite(mid - 8, horizon - 12, &[
                "             **# ",
                "           *tww# ",
                "         *tb##   ",
                "      ##tb##     ",
                "    #wtt###      ",
                "   #wttbb++#     ",
                "  #wtbbbb+++#    ",
                "  #tbbb+++++#    ",
                " #############   ",
                "  v++*++*+++#    ",
                "  +++*++*+++#    ",
                "  +#+++#++#+#    ",
                " #############   ",
            ]);
            self.sprite(mid + 5, horizon - 5, cabin);
        } else {
            self.sprite(mid - 4, horizon - 6, &[
                "      *t", "   #tb# ", "  wtt#  ", " tbbb+# ", "########", " #*++*# ", " ###### ",
            ]);
        }
    }
}

pub(super) fn draw(frame: &mut ratatui::Frame<'_>, area: Rect, scene: Scene) {
    if area.width < 28 || area.height < 5 { return; }
    let w = i32::from(area.width);
    let h = i32::from(area.height) * 2;
    let mut sky = Sky { w, h, data: vec![INK; (w * h) as usize] };
    sky.landscape(scene);
    let buf = frame.buffer_mut();
    for y in 0..area.height {
        for x in 0..area.width {
            let i = usize::from(y) * 2 * w as usize + usize::from(x);
            buf[(area.x + x, area.y + y)].set_char('▀')
                .set_fg(sky.data[i]).set_bg(sky.data[i + w as usize]);
        }
    }
}

/// A deterministic portrait for each model. Never changes group order or priority.
pub(super) fn crew(frame: &mut ratatui::Frame<'_>, area: Rect, ids: &[String]) {
    if area.height < 4 || area.width < 10 || ids.is_empty() { return; }
    let slots = usize::from(area.width / 10).min(ids.len());
    let step = (area.width / slots as u16).min(18);
    let start = area.x + (area.width - step * slots as u16) / 2;
    for (i, id) in ids.iter().take(slots).enumerate() {
        let seed = id.bytes().fold(0u32, |s, b| s.wrapping_mul(31).wrapping_add(u32::from(b)));
        let color = [GOLD, NEON_MAGENTA, SPORE_CYAN, LAVENDER, PEACH][seed as usize % 5];
        let ears = match (seed / 5) % 3 {
            0 => ["   *   ", "   #   "],
            1 => [" #   # ", "  # #  "],
            _ => ["       ", "  ###  "],
        };
        let rows = [ears[0], ears[1], " ##### ", "##...##", "#.*.*.#", " ##### ", "  #+#  ", " ## ## "];
        let pixel = |b| match b {
            b'#' => color, b'*' => BONE_WHITE, b'+' => SLATE, b'.' => INK, _ => PANEL_BG,
        };
        let x = start + i as u16 * step;
        for (y, pair) in rows.chunks_exact(2).enumerate() {
            for j in 0..7 {
                frame.buffer_mut()[(x + (step-7)/2 + j as u16, area.y + y as u16)]
                    .set_char('▀').set_fg(pixel(pair[0].as_bytes()[j])).set_bg(pixel(pair[1].as_bytes()[j]));
            }
        }
        if area.height > 4 {
            let label = super::slice_columns(id, 0, usize::from(step)-2);
            frame.render_widget(Paragraph::new(label).centered().style(Style::default().fg(color)),
                Rect::new(x, area.y+4, step, 1));
        }
    }
}

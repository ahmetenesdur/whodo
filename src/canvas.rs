//! A grid of cells to draw on, and small drawings made of text.

use crate::lang::percent;
use crate::text::{cells, clip, printable, steady, width_of};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Color {
    #[default]
    Plain,
    Ok,
    Wait,
    Bad,
    /// What is less important.
    Dim,
    Head,
    /// Only rules and base lines, never text.
    Line,
    /// The windows of the agents: a dark one, its upper edge, words about a light, the cat before the light, its eyes or a
    /// question mark in the dark.
    Window,
    Edge,
    Lamp,
    Cat,
    Eyes,
    /// The one filled button of a phone's screen: its upper and lower edge, and its words.
    Rim,
    Button,
    /// The window with a faint light: the cat before it, a question mark, and the eyes in the face of the cat.
    Dusk,
    Glow,
    Glint,
    /// A ball of yarn in a dark window, a strand on it, and words about it.
    Yarn,
    Strand,
    Thread,
    /// The upper edge of the window of the selected agent.
    Roof,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub color: Color,
    pub bold: bool,
    pub underline: bool,
    /// On the selected row.
    pub lit: bool,
}

/// A character with what combines with it; `'\0'` where there is nothing more, and first behind a double-width one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub sign: [char; 3],
    pub style: Style,
}

const BLANK: Cell = Cell { sign: [' ', '\0', '\0'], style: Style { color: Color::Plain, bold: false, underline: false, lit: false } };

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub h: i32,
    pub w: i32,
    pub cells: Vec<Cell>,
    /// Where the terminal shows its own cursor: line and column. Only where text is typed.
    pub cursor: Option<(i32, i32)>,
    /// Where it has it otherwise, unseen: at what is selected, for whoever has the screen read or magnified.
    pub focus: Option<(i32, i32)>,
}

impl Grid {
    pub fn new(h: i32, w: i32) -> Grid {
        Grid { h, w, cells: vec![BLANK; (h.max(0) * w.max(0)) as usize], cursor: None, focus: None }
    }

    pub fn row(&self, y: i32) -> &[Cell] {
        &self.cells[(y * self.w) as usize..((y + 1) * self.w) as usize]
    }

    /// A row as text.
    pub fn text(&self, y: i32) -> String {
        self.row(y).iter().flat_map(|c| c.sign).filter(|c| *c != '\0').collect()
    }

    pub fn clear_row(&mut self, y: i32) {
        self.cells[(y * self.w) as usize..((y + 1) * self.w) as usize].fill(BLANK);
    }
}

/// A piece of a line: where it begins and how it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub x: i32,
    pub text: String,
    pub color: Color,
    pub bold: bool,
}

pub type Parts = Vec<Part>;

pub fn part(x: i32, text: impl Into<String>, color: Color) -> Part {
    Part { x, text: text.into(), color, bold: false }
}

pub fn bold(x: i32, text: impl Into<String>, color: Color) -> Part {
    Part { x, text: text.into(), color, bold: true }
}

/// How many cells a text takes.
pub fn wide(text: &str) -> i32 {
    cells(text) as i32
}

pub struct Canvas {
    pub grid: Grid,
    /// Draw on the selected row.
    pub lit: bool,
    /// The columns drawn between; None is the window's own edge.
    pub left: i32,
    pub edge: Option<i32>,
}

impl Canvas {
    pub fn new(h: i32, w: i32) -> Canvas {
        Canvas { grid: Grid::new(h, w), lit: false, left: 0, edge: None }
    }

    /// The next letter that is typed goes here. Terminals show what letters are composed of at their own cursor.
    pub fn cursor(&mut self, y: i32, x: i32) {
        if (0..self.grid.h).contains(&y) && (0..self.grid.w).contains(&x) {
            self.grid.cursor = Some((y, x));
        }
    }

    pub fn put(&mut self, y: i32, x: i32, text: &str, color: Color) {
        self.draw(y, x, text, Style { color, ..Style::default() }, None);
    }

    pub fn put_bold(&mut self, y: i32, x: i32, text: &str, color: Color) {
        self.draw(y, x, text, Style { color, bold: true, ..Style::default() }, None);
    }

    /// So that it ends before column `end`.
    pub fn put_right(&mut self, y: i32, end: i32, text: &str, color: Color) {
        self.put(y, end - wide(text), text, color);
    }

    pub fn put_right_bold(&mut self, y: i32, end: i32, text: &str, color: Color) {
        self.put_bold(y, end - wide(text), text, color);
    }

    pub fn parts(&mut self, y: i32, parts: &[Part]) {
        for p in parts {
            self.draw(y, p.x, &p.text, Style { color: p.color, bold: p.bold, ..Style::default() }, None);
        }
    }

    /// Text that does not reach the last column, nor take more than `width`.
    pub fn draw(&mut self, y: i32, x: i32, text: &str, style: Style, width: Option<i32>) {
        let x = x + self.left;
        let room = (self.edge.unwrap_or(self.grid.w) - x - 1).min(width.unwrap_or(self.grid.w));
        if !(0..self.grid.h).contains(&y) || x < 0 || room <= 0 {
            return;
        }
        let text: String = steady(text).chars().filter(|c| printable(*c)).collect();
        let style = Style { lit: self.lit, ..style };
        let mut at = (y * self.grid.w + x) as usize;
        let end = ((y + 1) * self.grid.w) as usize;
        for c in clip(&text, room as usize).chars() {
            match width_of(c) {
                0 => {
                    let Some(cell) = self.grid.cells[..at].iter_mut().rfind(|cell| cell.sign[0] != '\0') else { continue };
                    if let Some(free) = cell.sign[1..].iter_mut().find(|c| **c == '\0') {
                        *free = c;
                    }
                }
                width if at + width <= end => {
                    // Half of a double-width character does not stay behind.
                    if self.grid.cells[at].sign[0] == '\0' && at > 0 {
                        self.grid.cells[at - 1].sign = BLANK.sign;
                    }
                    if at + width < end && self.grid.cells[at + width].sign[0] == '\0' {
                        self.grid.cells[at + width].sign = BLANK.sign;
                    }
                    self.grid.cells[at] = Cell { sign: [c, '\0', '\0'], style };
                    if width == 2 {
                        self.grid.cells[at + 1] = Cell { sign: ['\0'; 3], style };
                    }
                    at += width;
                }
                _ => return,
            }
        }
    }
}

/// Parts of a section title with a thin line to the right edge.
pub fn heading(text: &str, color: Color, more: &str, width: i32) -> Parts {
    let mut parts = vec![bold(2, text, color)];
    let mut x = 3 + wide(text);
    let more = clip(more, (width - 2 - x).max(0) as usize); // another part may stand beside this one
    if !more.is_empty() {
        x += wide(&more) + 1;
        parts.push(part(x - wide(&more) - 1, more, Color::Dim));
    }
    parts.push(part(x, "─".repeat((width - 2 - x).max(0) as usize), Color::Line));
    parts
}

/// The color of a share that is better low.
pub fn alarm(share: f64, wait: f64, bad: f64, fine: Color) -> Color {
    if share >= bad {
        Color::Bad
    } else if share >= wait {
        Color::Wait
    } else {
        fine
    }
}

/// The color of one load. It is worth a look only on a computer that is busy: there it tells who makes it slow.
pub fn load_color(cpu: f64, slow: bool) -> Color {
    match cpu {
        ..0.5 => Color::Dim,
        _ if slow => alarm(cpu, 8.0, 20.0, Color::Ok),
        _ => Color::Ok,
    }
}

/// One load: its last half minute, if there is a history, then the number ending at 15. `slow`: the computer is busy.
pub fn load(x: i32, cpu: f64, history: &[f64], peak: f64, slow: bool) -> Parts {
    let color = load_color(cpu, slow);
    let number = percent(cpu);
    let mut parts = vec![];
    if !history.is_empty() {
        parts.push(part(x, trail(history, peak), color));
    }
    parts.push(part(x + 15 - wide(&number), number, color));
    parts
}

const BARS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// The last 10 values as small bars, latest at the right; quiet moments stay empty. None is so high that it touches the row above.
pub fn trail(values: &[f64], peak: f64) -> String {
    const WIDTH: usize = 10;
    let bar = |v: &f64| if *v < 1.0 { ' ' } else { BARS[1 + ((v / peak * 7.0) as usize).min(6)] };
    let bars: String = values[values.len().saturating_sub(WIDTH)..].iter().map(bar).collect();
    format!("{bars:>WIDTH$}")
}

/// A filled curve in braille dots, two values per cell, latest at the right. The time before the first value is a plain
/// base line.
pub fn curve(values: &[f64], peak: f64, x: i32, width: usize, height: usize, color: Color) -> Vec<Parts> {
    const DOTS: [[u32; 4]; 2] = [[0x40, 0x04, 0x02, 0x01], [0x80, 0x20, 0x10, 0x08]]; // left and right half, bottom up
    let values = &values[values.len().saturating_sub(2 * width)..];
    let values = &values[values.len() % 2..];
    let empty = width - values.len() / 2;
    let top = 4 * height;
    let levels: Vec<usize> = values.iter().map(|v| (v / peak * top as f64).round_ties_even().clamp(1.0, top as f64) as usize).collect();
    let cell = |pair: &[usize], row: usize| {
        let dots = (0..2).flat_map(|side| (0..4).map(move |n| (side, n))).filter(|(side, n)| pair[*side] > 4 * row + n);
        char::from_u32(0x2800 + dots.map(|(side, n)| DOTS[side][n]).sum::<u32>()).unwrap_or(' ')
    };
    let line = |row| levels.as_chunks::<2>().0.iter().map(|pair| cell(pair, row)).collect::<String>();
    let mut lines: Vec<Parts> = (0..height).rev().map(|row| vec![part(x + empty as i32, line(row), color)]).collect();
    if let Some(base) = lines.last_mut() {
        base.push(part(x, "⣀".repeat(empty), Color::Line));
    }
    lines
}

/// Upright bars, two cells wide with a gap, as lines from the top.
pub fn columns(values: &[f64], height: usize) -> Vec<String> {
    let peak = values.iter().copied().fold(0.0, f64::max);
    let peak = if peak > 0.0 { peak } else { 1.0 };
    let levels: Vec<i64> = values.iter().map(|v| (v / peak * 8.0 * height as f64).round_ties_even() as i64).collect();
    let bar = |level: i64, row: usize| BARS[(level - 8 * row as i64).clamp(0, 8) as usize].to_string().repeat(2);
    (0..height).rev().map(|row| levels.iter().map(|level| bar(*level, row)).collect::<Vec<_>>().join(" ")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_width_letters_and_marks() {
        let mut c = Canvas::new(1, 8);
        c.put(0, 0, "店e\u{301}舗abc", Color::Plain);
        assert_eq!(c.grid.text(0), "店e\u{301}舗a… ");
        c.put(0, 1, "x", Color::Plain);
        assert_eq!(c.grid.text(0), " xe\u{301}舗a… ");
        c.put(0, 3, "yz", Color::Plain);
        assert_eq!(c.grid.text(0), " xe\u{301}yza… ");
        for (y, x) in [(-1, 0), (1, 0), (0, -1), (0, 7), (0, 99)] {
            c.put(y, x, "no", Color::Plain);
        }
        assert_eq!(c.grid.text(0), " xe\u{301}yza… ");
    }

    #[test]
    fn small_drawings() {
        assert_eq!(trail(&[0.0, 25.0, 1.0], 25.0), "        ▇▁");
        assert_eq!(columns(&[1.0, 2.0], 1), ["▄▄ ██"]);
        assert_eq!(columns(&[0.0], 1), ["  "]);
        let lines = curve(&[1.0, 100.0], 100.0, 0, 3, 2, Color::Ok);
        assert_eq!((lines[0][0].x, lines[0][0].text.as_str(), lines[1][1].text.as_str()), (2, "⢸", "⣀⣀"));
    }
}

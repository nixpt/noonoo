//! The cell grid.

use noonoo_css::Color;
use std::collections::HashMap;

/// One terminal cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    /// The character. `'\0'` marks the right half of a wide (two-cell)
    /// character in the cell before it.
    pub ch: char,
    /// Foreground colour; `None` is the terminal default.
    pub fg: Option<Color>,
    /// Background colour; `None` is the terminal default.
    pub bg: Option<Color>,
    /// Bold.
    pub bold: bool,
    /// Underlined.
    pub underline: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            ch: ' ',
            fg: None,
            bg: None,
            bold: false,
            underline: false,
        }
    }
}

/// A `cols` x `rows` grid of [`Cell`]s, row-major.
///
/// Combining marks do not take a cell of their own: they are kept beside the
/// cell of the character they follow (see [`CellGrid::marks`]).
#[derive(Clone, Debug, PartialEq)]
pub struct CellGrid {
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
    marks: HashMap<usize, String>,
}

impl CellGrid {
    /// A blank grid of default cells.
    pub fn new(cols: usize, rows: usize) -> Self {
        CellGrid {
            cols,
            rows,
            cells: vec![Cell::default(); cols * rows],
            marks: HashMap::new(),
        }
    }

    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// All cells, row-major (`cols * rows` of them).
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The cell at `(col, row)`, or `None` outside the grid.
    pub fn get(&self, col: usize, row: usize) -> Option<&Cell> {
        (col < self.cols && row < self.rows).then(|| &self.cells[row * self.cols + col])
    }

    /// The combining marks attached to the cell at `(col, row)`, in order
    /// (empty for most cells). Draw them straight after the cell's `ch`.
    pub fn marks(&self, col: usize, row: usize) -> &str {
        if col >= self.cols || row >= self.rows {
            return "";
        }
        self.marks
            .get(&(row * self.cols + col))
            .map_or("", String::as_str)
    }

    /// Mutable access for the painter. Writing a cell drops the marks that
    /// belonged to its old character.
    pub(crate) fn at(&mut self, col: i32, row: i32) -> Option<&mut Cell> {
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            return None;
        }
        let index = row as usize * self.cols + col as usize;
        if !self.marks.is_empty() {
            self.marks.remove(&index);
        }
        // Overwriting either half of a wide character blanks the other half,
        // so no tail is left without a head (which would shift the row).
        if self.cells[index].ch == '\0' {
            if col > 0 {
                self.blank(index - 1);
            }
        } else if (col as usize) + 1 < self.cols && self.cells[index + 1].ch == '\0' {
            self.blank(index + 1);
        }
        Some(&mut self.cells[index])
    }

    fn blank(&mut self, index: usize) {
        self.cells[index].ch = ' ';
        self.marks.remove(&index);
    }

    /// Attach a combining mark to the cell at `(col, row)`.
    pub(crate) fn push_mark(&mut self, col: i32, row: i32, mark: char) {
        if col >= 0 && row >= 0 && (col as usize) < self.cols && (row as usize) < self.rows {
            self.marks
                .entry(row as usize * self.cols + col as usize)
                .or_default()
                .push(mark);
        }
    }

    /// The grid as plain text: one line per row, marks included, wide-char
    /// tails skipped and trailing spaces trimmed. Colour and weight are lost.
    pub fn to_plain(&self) -> String {
        let mut out = String::new();
        for r in 0..self.rows {
            let mut line = String::new();
            for c in 0..self.cols {
                let cell = &self.cells[r * self.cols + c];
                if cell.ch != '\0' {
                    line.push(cell.ch);
                    line.push_str(self.marks(c, r));
                }
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }

    /// The grid as text with 24-bit ANSI colour and weight escapes, one line
    /// per row, each ending with a reset.
    pub fn to_ansi(&self) -> String {
        let mut out = String::new();
        for r in 0..self.rows {
            let mut last = None;
            for c in 0..self.cols {
                let cell = &self.cells[r * self.cols + c];
                if cell.ch == '\0' {
                    continue;
                }
                let key = (cell.fg, cell.bg, cell.bold, cell.underline);
                if last != Some(key) {
                    out.push_str("\x1b[0m");
                    if cell.bold {
                        out.push_str("\x1b[1m");
                    }
                    if cell.underline {
                        out.push_str("\x1b[4m");
                    }
                    if let Some(f) = cell.fg {
                        out.push_str(&format!("\x1b[38;2;{};{};{}m", f.r, f.g, f.b));
                    }
                    if let Some(b) = cell.bg {
                        out.push_str(&format!("\x1b[48;2;{};{};{}m", b.r, b.g, b.b));
                    }
                    last = Some(key);
                }
                out.push(cell.ch);
                out.push_str(self.marks(c, r));
            }
            out.push_str("\x1b[0m\n");
        }
        out
    }
}

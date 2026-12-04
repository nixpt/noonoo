//! Cell metrics and the monospace [`Shaper`].

use noonoo_text::{FontRequest, Shaper};

/// Width of one terminal cell in CSS px.
pub const CELL_W: f32 = 8.0;
/// Height of one terminal cell in CSS px.
pub const CELL_H: f32 = 16.0;

/// Whether `c` is zero-width and should be dropped, not attached to the
/// cell before it: zero-width space, joiners and direction marks.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c as u32, 0x200B..=0x200F | 0x2060)
}

/// The display width of one character in cells: 0 for combining marks and
/// zero-width characters, 2 for East Asian wide and fullwidth characters
/// and emoji, 1 for everything else.
///
/// This is a compact table, not a full UAX #11 implementation (the engine
/// has no dependencies). Ambiguous-width characters count as 1.
pub fn char_cells(c: char) -> usize {
    match c as u32 {
        0x0300..=0x036F
        | 0x0483..=0x0489
        | 0x0591..=0x05BD
        | 0x0610..=0x061A
        | 0x064B..=0x065F
        | 0x0E31
        | 0x0E34..=0x0E3A
        | 0x1AB0..=0x1AFF
        | 0x1DC0..=0x1DFF
        | 0x200B..=0x200F
        | 0x20D0..=0x20FF
        | 0x2060
        | 0xFE00..=0xFE0F
        | 0xFE20..=0xFE2F => 0,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F
        | 0x1F680..=0x1F6FF
        | 0x1F900..=0x1F9FF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

/// The display width of a string in cells: the sum of [`char_cells`].
pub fn str_cells(s: &str) -> usize {
    s.chars().map(char_cells).sum()
}

/// A [`Shaper`] for a character-cell device.
///
/// Every character advances a whole number of cells ([`char_cells`] of them,
/// [`CELL_W`] px each) whatever the font and size, and every line is one cell
/// ([`CELL_H`] px) tall. Pass it to `noonoo_layout::layout` and the layout
/// comes out on the cell grid horizontally; [`snap_styles`](crate::snap_styles)
/// puts the box edges on it too.
#[derive(Debug, Default, Clone, Copy)]
pub struct CellShaper;

impl Shaper for CellShaper {
    fn advance(&self, text: &str, _request: FontRequest, _font_size: f32) -> f32 {
        str_cells(text) as f32 * CELL_W
    }
    fn line_height(&self, _request: FontRequest, _font_size: f32) -> f32 {
        CELL_H
    }
    fn metrics(&self, _request: FontRequest, _font_size: f32) -> (f32, f32) {
        (CELL_H * 0.75, CELL_H * 0.25)
    }
    fn char_widths(&self, _request: FontRequest, _font_size: f32) -> (f32, f32) {
        (CELL_W, CELL_W)
    }
    fn x_height(&self, _request: FontRequest, _font_size: f32) -> f32 {
        CELL_H * 0.5
    }
}

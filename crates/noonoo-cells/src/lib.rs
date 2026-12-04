//! # noonoo-cells (spike)
//!
//! Lay a document out and paint it into a grid of terminal character cells.
//!
//! Layout stays in CSS px: a cell is a fixed `CELL_W` x `CELL_H` px box, the
//! viewport is `cols * CELL_W` x `rows * CELL_H`, and text is measured by
//! [`CellShaper`] — every glyph one cell wide (two for wide CJK, zero for
//! combining marks), every line one cell tall, whatever the font size. The
//! painter walks the layout tree (not the paint command list: it needs to know
//! a band is a *border*, to draw it with box-drawing characters) and rounds
//! each rect to cells.

use noonoo_css::Color;
use noonoo_dom::{Document, NodeId};
use noonoo_geometry::{Point, Rect, Size};
use noonoo_layout::{BoxKind, LayoutTree};
use noonoo_style::{BorderStyle, Dimension, Display, Length, Styles, TextDecoration};
use noonoo_text::{FontRequest, Shaper};

/// Cell width in CSS px.
pub const CELL_W: f32 = 8.0;
/// Cell height in CSS px.
pub const CELL_H: f32 = 16.0;

/// Display width of one char in cells: 0 for combining marks / zero-width,
/// 2 for East Asian wide/fullwidth, else 1. A rough table, not UAX #11.
pub fn char_cells(c: char) -> usize {
    let u = c as u32;
    match u {
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x0610..=0x061A
        | 0x064B..=0x065F | 0x0E31 | 0x0E34..=0x0E3A | 0x1AB0..=0x1AFF
        | 0x1DC0..=0x1DFF | 0x200B..=0x200F | 0x20D0..=0x20FF | 0xFE00..=0xFE0F
        | 0xFE20..=0xFE2F => 0,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F
        | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

/// Display width of a string in cells.
pub fn str_cells(s: &str) -> usize {
    s.chars().map(char_cells).sum()
}

/// A monospace measurer: advances in whole cells, one cell per line.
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

/// Snap styles to what a terminal can draw: any border side becomes exactly
/// one cell (CELL_W wide on left/right, CELL_H tall on top/bottom), px
/// padding/margins round to whole cells, and `line-height` is one cell.
pub fn snap_styles(styles: &mut Styles) {
    let snap_w = |v: f32| (v / CELL_W).round() * CELL_W;
    // Vertical space is expensive (a row is 16px): a gap needs 12px to earn
    // a row, so the 8px body margin or a .5rem padding costs nothing.
    let snap_h = |v: f32| (v / CELL_H + 0.25).floor() * CELL_H;
    styles.adjust(|s| {
        let has = |w: f32, st: BorderStyle, c: Color| w > 0.0 && c.a > 0 && !matches!(st, BorderStyle::None | BorderStyle::Hidden);
        s.border_width.top = if has(s.border_width.top, s.border_style.top, s.border_color.top) { CELL_H } else { 0.0 };
        s.border_width.bottom = if has(s.border_width.bottom, s.border_style.bottom, s.border_color.bottom) { CELL_H } else { 0.0 };
        s.border_width.left = if has(s.border_width.left, s.border_style.left, s.border_color.left) { CELL_W } else { 0.0 };
        s.border_width.right = if has(s.border_width.right, s.border_style.right, s.border_color.right) { CELL_W } else { 0.0 };
        let lw = |l: &mut Length, f: &dyn Fn(f32) -> f32| {
            if let Length::Px(v) = l {
                *v = f(*v);
            }
        };
        lw(&mut s.padding.top, &snap_h);
        lw(&mut s.padding.bottom, &snap_h);
        lw(&mut s.padding.left, &snap_w);
        lw(&mut s.padding.right, &snap_w);
        let dw = |d: &mut Dimension, f: &dyn Fn(f32) -> f32| {
            if let Dimension::Px(v) = d {
                *v = f(*v);
            }
        };
        dw(&mut s.margin.top, &snap_h);
        dw(&mut s.margin.bottom, &snap_h);
        dw(&mut s.margin.left, &snap_w);
        dw(&mut s.margin.right, &snap_w);
        dw(&mut s.width, &snap_w);
        dw(&mut s.height, &snap_h);
        s.border_spacing = (snap_w(s.border_spacing.0), snap_h(s.border_spacing.1));
        s.column_gap = snap_w(s.column_gap);
        s.row_gap = snap_h(s.row_gap);
        s.line_height = None;
    });
}

/// One terminal cell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell {
    /// The character (`'\0'` marks the right half of a wide char).
    pub ch: char,
    /// Foreground colour.
    pub fg: Option<Color>,
    /// Background colour.
    pub bg: Option<Color>,
    /// Bold.
    pub bold: bool,
    /// Underline.
    pub underline: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Cell { ch: ' ', fg: None, bg: None, bold: false, underline: false }
    }
}

/// A grid of cells.
pub struct Grid {
    /// Columns.
    pub cols: usize,
    /// Rows.
    pub rows: usize,
    /// Row-major cells.
    pub cells: Vec<Cell>,
}

impl Grid {
    /// A blank grid.
    pub fn new(cols: usize, rows: usize) -> Self {
        Grid { cols, rows, cells: vec![Cell::default(); cols * rows] }
    }
    fn at(&mut self, col: i32, row: i32) -> Option<&mut Cell> {
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            return None;
        }
        Some(&mut self.cells[row as usize * self.cols + col as usize])
    }

    /// The grid as plain text, trailing spaces trimmed.
    pub fn to_plain(&self) -> String {
        let mut out = String::new();
        for r in 0..self.rows {
            let line: String = self.cells[r * self.cols..(r + 1) * self.cols]
                .iter()
                .filter(|c| c.ch != '\0')
                .map(|c| c.ch)
                .collect();
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }

    /// The grid as 24-bit ANSI.
    pub fn to_ansi(&self) -> String {
        let mut out = String::new();
        for r in 0..self.rows {
            let mut last: Option<(Option<Color>, Option<Color>, bool, bool)> = None;
            for c in &self.cells[r * self.cols..(r + 1) * self.cols] {
                if c.ch == '\0' {
                    continue;
                }
                let key = (c.fg, c.bg, c.bold, c.underline);
                if last != Some(key) {
                    out.push_str("\x1b[0m");
                    if c.bold {
                        out.push_str("\x1b[1m");
                    }
                    if c.underline {
                        out.push_str("\x1b[4m");
                    }
                    if let Some(f) = c.fg {
                        out.push_str(&format!("\x1b[38;2;{};{};{}m", f.r, f.g, f.b));
                    }
                    if let Some(b) = c.bg {
                        out.push_str(&format!("\x1b[48;2;{};{};{}m", b.r, b.g, b.b));
                    }
                    last = Some(key);
                }
                out.push(c.ch);
            }
            out.push_str("\x1b[0m\n");
        }
        out
    }
}

/// px x -> column (nearest cell edge).
fn col_of(x: f32) -> i32 {
    (x / CELL_W).round() as i32
}
/// px y -> row (nearest cell edge).
fn row_of(y: f32) -> i32 {
    (y / CELL_H).round() as i32
}

/// The cell range a rect covers: `[c0, c1) x [r0, r1)`, edges rounded to the
/// nearest cell boundary, never empty for a non-empty rect.
fn cell_span(rect: Rect) -> (i32, i32, i32, i32) {
    let c0 = col_of(rect.x);
    let r0 = row_of(rect.y);
    let mut c1 = col_of(rect.x + rect.width);
    let mut r1 = row_of(rect.y + rect.height);
    if rect.width > 0.0 && c1 <= c0 {
        c1 = c0 + 1;
    }
    if rect.height > 0.0 && r1 <= r0 {
        r1 = r0 + 1;
    }
    (c0, r0, c1, r1)
}

fn opaque(c: Color) -> Option<Color> {
    (c.a > 0).then_some(c)
}

/// Paint `layout` into a `cols` x `rows` grid.
pub fn paint_cells(doc: &Document, styles: &Styles, layout: &LayoutTree, cols: usize, rows: usize) -> Grid {
    let mut grid = Grid::new(cols, rows);
    let boxes = layout.boxes();
    let mut roots = layout.root_indices().to_vec();
    roots.sort_by_key(|&r| (boxes[r].z_tier, boxes[r].z_index));
    for r in roots {
        paint_box(r, doc, styles, layout, (0.0, 0.0), None, &mut grid);
    }
    grid
}

fn from_bits(bits: u8) -> char {
    match bits {
        0b0101 | 0b0001 | 0b0100 => '─',
        0b1010 | 0b1000 | 0b0010 => '│',
        0b0110 => '┌',
        0b0011 => '┐',
        0b1100 => '└',
        0b1001 => '┘',
        0b1110 => '├',
        0b1011 => '┤',
        0b0111 => '┬',
        0b1101 => '┴',
        0 => '·',
        _ => '┼',
    }
}

fn junction(existing: char, new: char) -> char {
    // Merge two box-drawing chars where borders meet (tables).
    let bits = |c: char| -> Option<u8> {
        // up, right, down, left
        Some(match c {
            '─' => 0b0101,
            '│' => 0b1010,
            '┌' => 0b0110,
            '┐' => 0b0011,
            '└' => 0b1100,
            '┘' => 0b1001,
            '├' => 0b1110,
            '┤' => 0b1011,
            '┬' => 0b0111,
            '┴' => 0b1101,
            '┼' => 0b1111,
            _ => return None,
        })
    };
    let (Some(a), Some(b)) = (bits(existing), bits(new)) else { return new };
    match a | b {
        0b0101 => '─',
        0b1010 => '│',
        0b0110 => '┌',
        0b0011 => '┐',
        0b1100 => '└',
        0b1001 => '┘',
        0b1110 => '├',
        0b1011 => '┤',
        0b0111 => '┬',
        0b1101 => '┴',
        _ => '┼',
    }
}

fn paint_box(
    index: usize,
    doc: &Document,
    styles: &Styles,
    layout: &LayoutTree,
    (tx, ty): (f32, f32),
    clip: Option<(i32, i32, i32, i32)>,
    grid: &mut Grid,
) {
    let boxes = layout.boxes();
    let b = &boxes[index];
    if b.kind == BoxKind::Split {
        return;
    }
    let style = styles.get(b.style_node);
    let rect = Rect::new(b.rect.x - tx, b.rect.y - ty, b.rect.width, b.rect.height);
    let inside = |c: i32, r: i32| clip.is_none_or(|(c0, r0, c1, r1)| c >= c0 && c < c1 && r >= r0 && r < r1);

    if b.kind != BoxKind::Text
        && let Some(s) = style
    {
        let (c0, r0, c1, r1) = cell_span(rect);
        if let Some(bg) = opaque(s.background_color) {
            for r in r0..r1 {
                for c in c0..c1 {
                    if inside(c, r)
                        && let Some(cell) = grid.at(c, r)
                    {
                        *cell = Cell { ch: ' ', fg: cell.fg, bg: Some(bg), bold: false, underline: false };
                    }
                }
            }
        }
        // Borders: any side with width draws on the outermost cell row/col.
        let (t, rt, bt, l) = (b.border.top > 0.0, b.border.right > 0.0, b.border.bottom > 0.0, b.border.left > 0.0);
        let collapsed = b.node.is_some_and(|n| layout.collapsed_borders(n).is_some());
        if !collapsed && (t || rt || bt || l) {
            // A transparent border keeps its cell of space but draws nothing.
            let visible = |w: bool, c: Color| w && c.a > 0;
            let (t, rt, bt, l) = (
                visible(t, s.border_color.top),
                visible(rt, s.border_color.right),
                visible(bt, s.border_color.bottom),
                visible(l, s.border_color.left),
            );
            let rounded = s.border_radius.top_left != Length::Px(0.0);
            let fg = [s.border_color.top, s.border_color.left, s.border_color.bottom, s.border_color.right]
                .into_iter()
                .find_map(opaque);
            let mut put = |c: i32, r: i32, ch: char| {
                if inside(c, r)
                    && let Some(cell) = grid.at(c, r)
                {
                    cell.ch = junction(cell.ch, ch);
                    cell.fg = fg;
                    cell.bold = false;
                    cell.underline = false;
                }
            };
            let (x1, y1) = (c1 - 1, r1 - 1);
            // Compose this box's own border chars first (bits: up, right,
            // down, left), then merge each with what is already there.
            let mut own: std::collections::HashMap<(i32, i32), u8> = Default::default();
            if t {
                for c in c0..=x1 {
                    *own.entry((c, r0)).or_default() |= (if c > c0 { 0b0001 } else { 0 }) | (if c < x1 { 0b0100 } else { 0 });
                }
            }
            if bt {
                for c in c0..=x1 {
                    *own.entry((c, y1)).or_default() |= (if c > c0 { 0b0001 } else { 0 }) | (if c < x1 { 0b0100 } else { 0 });
                }
            }
            if l {
                for r in r0..=y1 {
                    *own.entry((c0, r)).or_default() |= 0x10 | (if r > r0 { 0b1000 } else { 0 }) | (if r < y1 { 0b0010 } else { 0 });
                }
            }
            if rt {
                for r in r0..=y1 {
                    *own.entry((x1, r)).or_default() |= 0x10 | (if r > r0 { 0b1000 } else { 0 }) | (if r < y1 { 0b0010 } else { 0 });
                }
            }
            for ((c, r), bits) in own {
                let base = match bits & 0xF {
                    0 if bits & 0x10 != 0 => '│',
                    0 => '─',
                    b => from_bits(b),
                };
                let ch = match (rounded, base) {
                    (true, '┌') => '╭',
                    (true, '┐') => '╮',
                    (true, '└') => '╰',
                    (true, '┘') => '╯',
                    (_, ch) => ch,
                };
                put(c, r, ch);
            }
            // A one-row box with side borders (an input/button without
            // vertical room): show brackets instead of bars.
            if r0 == y1 && l && rt && !t {
                put(c0, r0, '[');
                put(x1, r0, ']');
            }
        }
        // List marker: noonoo paints none, so draw a bullet in the gutter.
        if s.display == Display::ListItem {
            let ordered = b.node.and_then(|n| doc.tree().parent(n)).and_then(|p| doc.element(p)).is_some_and(|e| e.name == "ol");
            let marker = if ordered {
                let n = b.node.and_then(|n| doc.tree().parent(n).map(|p| (n, p))).map(|(n, p)| {
                    doc.tree().children(p).iter().filter(|&&k| doc.element(k).is_some_and(|e| e.name == "li")).position(|&k| k == n).unwrap_or(0) + 1
                });
                format!("{}.", n.unwrap_or(1))
            } else {
                "•".to_string()
            };
            let cb = b.content_box();
            let mc = col_of(cb.x - tx) - str_cells(&marker) as i32 - 1;
            let mr = row_of(cb.y - ty);
            for (i, ch) in marker.chars().enumerate() {
                if let Some(cell) = grid.at(mc + i as i32, mr) {
                    cell.ch = ch;
                    cell.fg = opaque(s.color);
                }
            }
        }
    }

    if let Some(text) = &b.text
        && !text.is_empty()
    {
        let s = style;
        let fg = s.and_then(|s| opaque(s.color));
        let bold = s.is_some_and(|s| s.font_weight >= 600);
        let underline = s.is_some_and(|s| s.text_decoration.contains(TextDecoration::UNDERLINE));
        let shown = match s {
            Some(s) => s.transformed_text(text).into_owned(),
            None => text.clone(),
        };
        // A text line sits in the row its vertical centre falls in.
        let row = ((rect.y + rect.height / 2.0) / CELL_H).floor() as i32;
        let mut col = col_of(rect.x);
        for ch in shown.chars() {
            let w = char_cells(ch) as i32;
            if w == 0 {
                continue; // combining mark: dropped in the spike
            }
            if inside(col, row)
                && let Some(cell) = grid.at(col, row)
            {
                cell.ch = if ch == '\n' { ' ' } else { ch };
                cell.fg = fg;
                cell.bold = bold;
                cell.underline = underline;
            }
            if w == 2
                && let Some(cell) = grid.at(col + 1, row)
            {
                cell.ch = '\0';
            }
            col += w;
        }
    }

    let child_clip = if b.clips {
        let pb = b.padding_box();
        let span = cell_span(Rect::new(pb.x - tx, pb.y - ty, pb.width, pb.height));
        Some(match clip {
            Some((a, bb, c, d)) => (span.0.max(a), span.1.max(bb), span.2.min(c), span.3.min(d)),
            None => span,
        })
    } else {
        clip
    };
    let (ctx, cty) = (tx + b.scroll_x, ty + b.scroll_y);
    let mut children = b.children.clone();
    children.sort_by_key(|&c| (boxes[c].z_tier, boxes[c].z_index));
    for c in children {
        paint_box(c, doc, styles, layout, (ctx, cty), child_clip, grid);
    }
    // Collapsed table borders: segments relative to the table's border box.
    // Mark each covered cell with its line direction, then keep only the
    // arms that meet a neighbour, so edges get corners and tees.
    if let Some(segs) = b.node.and_then(|n| layout.collapsed_borders(n)) {
        let mut own: std::collections::HashMap<(i32, i32), u8> = Default::default();
        let mut fg = None;
        for seg in segs {
            let r = Rect::new(seg.rect.x + rect.x, seg.rect.y + rect.y, seg.rect.width, seg.rect.height);
            let (c0, r0, c1, r1) = cell_span(r);
            let horizontal = (c1 - c0) > 1 || r.width / CELL_W > r.height / CELL_H;
            fg = fg.or(opaque(seg.color));
            for rr in r0..r1 {
                for cc in c0..c1 {
                    *own.entry((cc, rr)).or_default() |= if horizontal { 0b0101 } else { 0b1010 };
                }
            }
        }
        let has = |own: &std::collections::HashMap<(i32, i32), u8>, k: (i32, i32), bit: u8| own.get(&k).is_some_and(|b| b & bit != 0);
        let mut out = Vec::new();
        for (&(c, r), _) in &own {
            let mut bits = 0;
            if has(&own, (c, r - 1), 0b1010) { bits |= 0b1000; }
            if has(&own, (c + 1, r), 0b0101) { bits |= 0b0100; }
            if has(&own, (c, r + 1), 0b1010) { bits |= 0b0010; }
            if has(&own, (c - 1, r), 0b0101) { bits |= 0b0001; }
            out.push(((c, r), bits));
        }
        for ((c, r), bits) in out {
            if let Some(cell) = grid.at(c, r) {
                cell.ch = from_bits(bits);
                cell.fg = fg;
                cell.bold = false;
                cell.underline = false;
            }
        }
    }
}

/// The element at cell `(col, row)`: hit-test the cell's centre, then walk
/// up to the nearest element with an `id` (a `ui.*` handle).
pub fn hit_cell(doc: &Document, layout: &LayoutTree, col: usize, row: usize) -> Option<(NodeId, Option<String>)> {
    let p = Point::new(col as f32 * CELL_W + CELL_W / 2.0, row as f32 * CELL_H + CELL_H / 2.0);
    let node = layout.hit_test(p)?;
    let mut cur = Some(node);
    while let Some(n) = cur {
        if let Some(id) = doc.element(n).and_then(|e| e.attr("id")) {
            return Some((n, Some(id.to_string())));
        }
        cur = doc.tree().parent(n);
    }
    Some((node, None))
}

/// Parse, style, (optionally snap,) lay out and paint `html` at `cols x rows`.
pub struct Rendered {
    /// The document.
    pub doc: Document,
    /// The styles.
    pub styles: Styles,
    /// The layout.
    pub layout: LayoutTree,
    /// The cells.
    pub grid: Grid,
}

/// Render `html` into cells.
pub fn render(html: &str, cols: usize, rows: usize, snap: bool) -> Rendered {
    let doc = noonoo_html::parse(html);
    let sheets: Vec<noonoo_css::Stylesheet> = doc
        .get_elements_by_tag_name("style")
        .into_iter()
        .filter_map(|n| noonoo_css::Stylesheet::parse(&doc.text_content(n)).ok())
        .collect();
    let mut styles = noonoo_style::compute_with(
        &doc,
        &sheets,
        noonoo_style::Viewport { width: cols as f32 * CELL_W, height: rows as f32 * CELL_H },
    );
    if snap {
        snap_styles(&mut styles);
    }
    let layout = noonoo_layout::layout(&doc, &styles, Size::new(cols as f32 * CELL_W, rows as f32 * CELL_H), &CellShaper);
    let grid = paint_cells(&doc, &styles, &layout, cols, rows);
    Rendered { doc, styles, layout, grid }
}

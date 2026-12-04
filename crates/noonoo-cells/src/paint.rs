//! Painting a layout tree into a [`CellGrid`].

use crate::grid::{Cell, CellGrid};
use crate::shaper::{CELL_H, CELL_W, char_cells, is_invisible, str_cells};
use noonoo_css::Color;
use noonoo_dom::{Document, NodeId};
use noonoo_geometry::Rect;
use noonoo_layout::{BoxKind, LayoutTree};
use noonoo_style::{Display, Length, Styles, TextDecoration};
use std::collections::BTreeMap;

/// Text colour of an `<input>`'s `placeholder`.
const PLACEHOLDER: Color = Color {
    r: 128,
    g: 128,
    b: 128,
    a: 255,
};

/// A clip region in cells: `(col0, row0, col1, row1)`, end-exclusive.
type Clip = (i32, i32, i32, i32);

/// px x -> column (nearest cell edge).
fn col_of(x: f32) -> i32 {
    (x / CELL_W).round() as i32
}

/// px y -> row (nearest cell edge).
fn row_of(y: f32) -> i32 {
    (y / CELL_H).round() as i32
}

/// The cell range a rect covers, `(c0, r0, c1, r1)` end-exclusive, edges
/// rounded to the nearest cell boundary and never empty for a non-empty rect.
fn cell_span(rect: Rect) -> Clip {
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

/// The row a line box of height `rect.height` at `rect.y` is drawn on: the
/// row its vertical centre falls in.
pub(crate) fn row_of_line(rect: Rect) -> i32 {
    ((rect.y + rect.height / 2.0) / CELL_H).floor() as i32
}

fn opaque(c: Color) -> Option<Color> {
    (c.a > 0).then_some(c)
}

// Border arms, as a bit set: up, right, down, left.
const UP: u8 = 0b1000;
const RIGHT: u8 = 0b0100;
const DOWN: u8 = 0b0010;
const LEFT: u8 = 0b0001;
/// Marks a cell on a vertical border that has no arm along the border (a
/// one-cell-wide box); it draws `│`.
const VERTICAL: u8 = 0x10;

/// The box-drawing character for a set of arms.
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

/// The arms of a box-drawing character, `None` for any other character.
fn to_bits(c: char) -> Option<u8> {
    Some(match c {
        '─' => 0b0101,
        '│' => 0b1010,
        '┌' | '╭' => 0b0110,
        '┐' | '╮' => 0b0011,
        '└' | '╰' => 0b1100,
        '┘' | '╯' => 0b1001,
        '├' => 0b1110,
        '┤' => 0b1011,
        '┬' => 0b0111,
        '┴' => 0b1101,
        '┼' => 0b1111,
        _ => return None,
    })
}

/// Merge two box-drawing characters where borders meet; `new` wins over
/// anything that is not a box-drawing character.
fn junction(existing: char, new: char) -> char {
    match (to_bits(existing), to_bits(new)) {
        (Some(a), Some(b)) => from_bits(a | b),
        _ => new,
    }
}

/// Paint `layout` into a new `cols` x `rows` grid.
///
/// The painter walks the layout tree rather than the paint command list:
/// it has to know that a band is a *border*, so as to draw it with
/// box-drawing characters, and the command list only has anonymous rects.
/// It follows the paint order of `noonoo-paint` (z-order, clips, scroll
/// offsets, collapsed table borders last), with these results:
///
/// - **Backgrounds** fill the cells a box covers, its edges rounded to the
///   nearest cell boundary.
/// - **Borders** are drawn on the outermost cells with `─ │ ┌ ┐ └ ┘`
///   (`╭ ╮ ╰ ╯` for a corner with a border radius) and merge with what is
///   already there, so neighbours join with `├ ┬ ┼`. A transparent border
///   keeps its cell but draws nothing. Collapsed table borders are drawn as
///   one grid.
/// - **Text** goes on the row its line box's centre falls in, bold from
///   `font-weight >= 600`, underlined from `text-decoration`. Wide
///   characters take two cells; combining marks are attached to the cell of
///   their base.
/// - **List markers** (`•`, `◦`, `▪`, `1.`) are drawn in the gutter of a
///   `display: list-item` box: noonoo itself paints none.
/// - An empty text `<input>` with a `placeholder` shows it in grey.
///
/// Not drawn: box shadows, gradients, images, opacity and outlines.
/// `doc`, `styles` and `layout` must come from the same document.
pub fn paint_cells(
    doc: &Document,
    styles: &Styles,
    layout: &LayoutTree,
    cols: usize,
    rows: usize,
) -> CellGrid {
    let mut grid = CellGrid::new(cols, rows);
    let boxes = layout.boxes();
    let mut roots = layout.root_indices().to_vec();
    roots.sort_by_key(|&r| (boxes[r].z_tier, boxes[r].z_index));
    for r in roots {
        paint_box(r, doc, styles, layout, (0.0, 0.0), None, &mut grid);
    }
    grid
}

fn paint_box(
    index: usize,
    doc: &Document,
    styles: &Styles,
    layout: &LayoutTree,
    (tx, ty): (f32, f32),
    clip: Option<Clip>,
    grid: &mut CellGrid,
) {
    let boxes = layout.boxes();
    let b = &boxes[index];
    if b.kind == BoxKind::Split {
        return;
    }
    let style = styles.get(b.style_node);
    let rect = Rect::new(b.rect.x - tx, b.rect.y - ty, b.rect.width, b.rect.height);
    let inside =
        |c: i32, r: i32| clip.is_none_or(|(c0, r0, c1, r1)| c >= c0 && c < c1 && r >= r0 && r < r1);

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
                        *cell = Cell {
                            ch: ' ',
                            fg: cell.fg,
                            bg: Some(bg),
                            bold: false,
                            underline: false,
                        };
                    }
                }
            }
        }
        let (t, rt, bt, l) = (
            b.border.top > 0.0,
            b.border.right > 0.0,
            b.border.bottom > 0.0,
            b.border.left > 0.0,
        );
        let collapsed = b
            .node
            .is_some_and(|n| layout.collapsed_borders(n).is_some());
        if !collapsed && (t || rt || bt || l) {
            // A transparent border keeps its cell of space but draws nothing.
            let visible = |w: bool, c: Color| w && c.a > 0;
            let (t, rt, bt, l) = (
                visible(t, s.border_color.top),
                visible(rt, s.border_color.right),
                visible(bt, s.border_color.bottom),
                visible(l, s.border_color.left),
            );
            let r = &s.border_radius;
            let square = Length::Px(0.0);
            let (tl, tr, br, bl) = (
                r.top_left != square,
                r.top_right != square,
                r.bottom_right != square,
                r.bottom_left != square,
            );
            let fg = [
                s.border_color.top,
                s.border_color.left,
                s.border_color.bottom,
                s.border_color.right,
            ]
            .into_iter()
            .find_map(opaque);
            let (x1, y1) = (c1 - 1, r1 - 1);
            // Compose this box's own border first, then merge each cell
            // with what is already there.
            let mut own: BTreeMap<(i32, i32), u8> = BTreeMap::new();
            let mut horizontal = |row: i32| {
                for c in c0..=x1 {
                    let arms = (if c > c0 { LEFT } else { 0 }) | (if c < x1 { RIGHT } else { 0 });
                    *own.entry((c, row)).or_default() |= arms;
                }
            };
            if t {
                horizontal(r0);
            }
            if bt {
                horizontal(y1);
            }
            let mut vertical = |col: i32| {
                for r in r0..=y1 {
                    let arms =
                        VERTICAL | (if r > r0 { UP } else { 0 }) | (if r < y1 { DOWN } else { 0 });
                    *own.entry((col, r)).or_default() |= arms;
                }
            };
            if l {
                vertical(c0);
            }
            if rt {
                vertical(x1);
            }
            for ((c, r), bits) in own {
                let base = match bits & 0xF {
                    0 if bits & VERTICAL != 0 => '│',
                    0 => '─',
                    arms => from_bits(arms),
                };
                let ch = match base {
                    '┌' if tl => '╭',
                    '┐' if tr => '╮',
                    '└' if bl => '╰',
                    '┘' if br => '╯',
                    ch => ch,
                };
                put_border(grid, &inside, c, r, ch, fg);
            }
            // A one-row box with side borders (an input or button without
            // vertical room) shows brackets instead of bars.
            if r0 == y1 && l && rt && !t {
                put_border(grid, &inside, c0, r0, '[', fg);
                put_border(grid, &inside, x1, r0, ']', fg);
            }
        }
        if s.display == Display::ListItem
            && let Some(node) = b.node
        {
            let marker = list_marker(doc, node);
            let cb = b.content_box();
            let mc = col_of(cb.x - tx) - str_cells(&marker) as i32 - 1;
            let mr = row_of(cb.y - ty);
            for (i, ch) in marker.chars().enumerate() {
                let c = mc + i as i32;
                if inside(c, mr)
                    && let Some(cell) = grid.at(c, mr)
                {
                    cell.ch = ch;
                    cell.fg = opaque(s.color);
                }
            }
        }
        if let Some(node) = b.node
            && let Some(placeholder) = placeholder_of(doc, node)
        {
            let cb = b.content_box();
            let (c0, row) = (
                col_of(cb.x - tx),
                row_of_line(Rect::new(cb.x, cb.y - ty, cb.width, cb.height)),
            );
            let c1 = col_of(cb.x - tx + cb.width);
            put_text(
                grid,
                &inside,
                placeholder,
                c0,
                row,
                c1,
                Some(PLACEHOLDER),
                false,
                false,
            );
        }
    }

    if let Some(text) = &b.text
        && !text.is_empty()
    {
        let fg = style.and_then(|s| opaque(s.color));
        let bold = style.is_some_and(|s| s.font_weight >= 600);
        let underline =
            style.is_some_and(|s| s.text_decoration.contains(TextDecoration::UNDERLINE));
        let shown = match style {
            Some(s) => s.transformed_text(text).into_owned(),
            None => text.clone(),
        };
        put_text(
            grid,
            &inside,
            &shown,
            col_of(rect.x),
            row_of_line(rect),
            i32::MAX,
            fg,
            bold,
            underline,
        );
    }

    // A text field never shows its value outside its box.
    let field = b
        .node
        .and_then(|n| doc.element(n))
        .is_some_and(|e| e.name == "input");
    let child_clip = if b.clips || field {
        // A field clips at its content box, any other box at its padding box.
        let pb = if field {
            b.content_box()
        } else {
            b.padding_box()
        };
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
    if let Some(segs) = b.node.and_then(|n| layout.collapsed_borders(n)) {
        paint_collapsed(segs, rect, grid);
    }
}

/// Draw one border character, keeping the cell's background.
fn put_border(
    grid: &mut CellGrid,
    inside: &dyn Fn(i32, i32) -> bool,
    c: i32,
    r: i32,
    ch: char,
    fg: Option<Color>,
) {
    if inside(c, r)
        && let Some(cell) = grid.at(c, r)
    {
        cell.ch = junction(cell.ch, ch);
        cell.fg = fg;
        cell.bold = false;
        cell.underline = false;
    }
}

/// Write `text` from column `col` on `row`, stopping before column `end`.
/// Zero-width characters attach to the cell before them (and are dropped
/// when there is none, or when they are invisible).
#[allow(clippy::too_many_arguments)]
fn put_text(
    grid: &mut CellGrid,
    inside: &dyn Fn(i32, i32) -> bool,
    text: &str,
    mut col: i32,
    row: i32,
    end: i32,
    fg: Option<Color>,
    bold: bool,
    underline: bool,
) {
    let mut last: Option<i32> = None;
    for ch in text.chars() {
        let w = char_cells(ch) as i32;
        if w == 0 {
            if !is_invisible(ch)
                && let Some(base) = last
            {
                grid.push_mark(base, row, ch);
            }
            continue;
        }
        if col + w > end {
            break;
        }
        last = None;
        // A wide character is drawn only if both its cells are inside the
        // clip and the grid; otherwise its head cell shows a space.
        let fits = w == 1 || (inside(col + 1, row) && col + 1 < grid.cols() as i32);
        if inside(col, row)
            && let Some(cell) = grid.at(col, row)
        {
            // Controls (C0, DEL, C1) never reach the terminal: a page could
            // otherwise send escape sequences. They show as a space, the
            // width `char_cells` gave them.
            cell.ch = if ch.is_control() || !fits { ' ' } else { ch };
            cell.fg = fg;
            cell.bold = bold;
            cell.underline = underline;
            last = fits.then_some(col);
            if w == 2
                && fits
                && let Some(tail) = grid.at(col + 1, row)
            {
                tail.ch = '\0';
            }
        }
        col += w;
    }
}

/// Collapsed table borders: segments are relative to the table's border box.
/// Mark each cell a segment covers with its line direction, then keep only the
/// arms that meet a neighbour, so the edges get corners and tees.
fn paint_collapsed(segs: &[noonoo_layout::BorderSegment], rect: Rect, grid: &mut CellGrid) {
    let mut own: BTreeMap<(i32, i32), u8> = BTreeMap::new();
    let mut fg = None;
    for seg in segs {
        let r = Rect::new(
            seg.rect.x + rect.x,
            seg.rect.y + rect.y,
            seg.rect.width,
            seg.rect.height,
        );
        let (c0, r0, c1, r1) = cell_span(r);
        let horizontal = (c1 - c0) > 1 || r.width / CELL_W > r.height / CELL_H;
        fg = fg.or(opaque(seg.color));
        for rr in r0..r1 {
            for cc in c0..c1 {
                *own.entry((cc, rr)).or_default() |= if horizontal { 0b0101 } else { 0b1010 };
            }
        }
    }
    let has = |k: (i32, i32), bit: u8| own.get(&k).is_some_and(|b| b & bit != 0);
    let drawn: Vec<((i32, i32), u8)> = own
        .keys()
        .map(|&(c, r)| {
            let mut bits = 0;
            if has((c, r - 1), 0b1010) {
                bits |= UP;
            }
            if has((c + 1, r), 0b0101) {
                bits |= RIGHT;
            }
            if has((c, r + 1), 0b1010) {
                bits |= DOWN;
            }
            if has((c - 1, r), 0b0101) {
                bits |= LEFT;
            }
            ((c, r), bits)
        })
        .collect();
    for ((c, r), bits) in drawn {
        if let Some(cell) = grid.at(c, r) {
            cell.ch = from_bits(bits);
            cell.fg = fg;
            cell.bold = false;
            cell.underline = false;
        }
    }
}

/// The `placeholder` to show in `node`, if it is an `<input>` (of a type that
/// takes text) with no value.
fn placeholder_of(doc: &Document, node: NodeId) -> Option<&str> {
    let e = doc.element(node)?;
    if e.name != "input" || e.attr("value").is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let textual = matches!(
        e.attr("type").map(str::to_ascii_lowercase).as_deref(),
        None | Some("" | "text" | "search" | "email" | "url" | "tel" | "password" | "number")
    );
    e.attr("placeholder").filter(|p| textual && !p.is_empty())
}

/// The marker text of a list item: a bullet for `<ul>` (`•`, then `◦` and
/// `▪` for nested lists) or its number in an `<ol>`, honouring the `start`
/// and `reversed` attributes of the list and the `value` of items.
fn list_marker(doc: &Document, li: NodeId) -> String {
    let tree = doc.tree();
    let parent = tree.parent(li).and_then(|p| doc.element(p).map(|e| (p, e)));
    let Some((parent, list)) = parent.filter(|(_, e)| e.name == "ol") else {
        let depth = std::iter::successors(tree.parent(li), |&n| tree.parent(n))
            .filter(|&n| {
                doc.element(n)
                    .is_some_and(|e| e.name == "ul" || e.name == "ol")
            })
            .count();
        return match depth {
            0 | 1 => "•",
            2 => "◦",
            _ => "▪",
        }
        .to_string();
    };
    let items: Vec<NodeId> = tree
        .children(parent)
        .iter()
        .copied()
        .filter(|&k| doc.element(k).is_some_and(|e| e.name == "li"))
        .collect();
    let reversed = list.attr("reversed").is_some();
    let step: i64 = if reversed { -1 } else { 1 };
    let mut n: i64 = list
        .attr("start")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(if reversed { items.len() as i64 } else { 1 });
    for &item in &items {
        if let Some(v) = doc
            .element(item)
            .and_then(|e| e.attr("value"))
            .and_then(|v| v.trim().parse().ok())
        {
            n = v;
        }
        if item == li {
            break;
        }
        n += step;
    }
    format!("{n}.")
}

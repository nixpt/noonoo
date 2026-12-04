//! The cell-snapping style pass.

use crate::shaper::{CELL_H, CELL_W};
use noonoo_css::Color;
use noonoo_style::{BorderStyle, Dimension, Length, Styles};

/// Round computed styles to what a character-cell device can draw. Run it
/// after the cascade and before layout (it uses [`Styles::adjust_computed`]).
///
/// - A visible border side becomes exactly one cell: [`CELL_W`] px on the
///   left and right, [`CELL_H`] px on the top and bottom. A side that is
///   `none`, `hidden`, zero-width or transparent becomes 0.
/// - `px` padding, margins, `width`, `height` and the gaps
///   (`column-gap`, `row-gap`, `border-spacing`) round to whole cells.
///   Horizontally that is the nearest cell. Vertical space is dearer, since
///   a row is 16 px, so it uses `floor(v / 16 + 0.25)`: a gap needs 12 px to
///   earn a row, and a `.5rem` padding or the 8 px body margin costs none.
/// - `line-height` goes back to `normal`, which asks [`CellShaper`](crate::CellShaper)
///   for one row.
///
/// Only `px` values are rounded; percentages, `auto` and `calc()` are left
/// alone.
pub fn snap_styles(styles: &mut Styles) {
    let snap_w = |v: f32| (v / CELL_W).round() * CELL_W;
    let snap_h = |v: f32| {
        // Symmetric around zero: -8 px costs no row, like +8 px.
        let rows = ((v.abs() / CELL_H) + 0.25).floor() * CELL_H;
        if v < 0.0 { -rows } else { rows }
    };
    let visible = |w: f32, style: BorderStyle, color: Color| {
        w > 0.0 && color.a > 0 && !matches!(style, BorderStyle::None | BorderStyle::Hidden)
    };
    let length = |l: &mut Length, f: &dyn Fn(f32) -> f32| {
        if let Length::Px(v) = l {
            *v = f(*v);
        }
    };
    let dimension = |d: &mut Dimension, f: &dyn Fn(f32) -> f32| {
        if let Dimension::Px(v) = d {
            *v = f(*v);
        }
    };
    styles.adjust_computed(|s| {
        let (w, st, c) = (&mut s.border_width, &s.border_style, &s.border_color);
        w.top = if visible(w.top, st.top, c.top) {
            CELL_H
        } else {
            0.0
        };
        w.bottom = if visible(w.bottom, st.bottom, c.bottom) {
            CELL_H
        } else {
            0.0
        };
        w.left = if visible(w.left, st.left, c.left) {
            CELL_W
        } else {
            0.0
        };
        w.right = if visible(w.right, st.right, c.right) {
            CELL_W
        } else {
            0.0
        };
        length(&mut s.padding.top, &snap_h);
        length(&mut s.padding.bottom, &snap_h);
        length(&mut s.padding.left, &snap_w);
        length(&mut s.padding.right, &snap_w);
        dimension(&mut s.margin.top, &snap_h);
        dimension(&mut s.margin.bottom, &snap_h);
        dimension(&mut s.margin.left, &snap_w);
        dimension(&mut s.margin.right, &snap_w);
        dimension(&mut s.width, &snap_w);
        dimension(&mut s.height, &snap_h);
        s.border_spacing = (snap_w(s.border_spacing.0), snap_h(s.border_spacing.1));
        s.column_gap = snap_w(s.column_gap);
        s.row_gap = snap_h(s.row_gap);
        s.line_height = None;
    });
}

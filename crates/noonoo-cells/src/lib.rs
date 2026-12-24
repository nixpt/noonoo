//! # noonoo-cells
//!
//! Lay an HTML document out and paint it into a grid of terminal character
//! cells, with the same engine that draws it in a window.
//!
//! Layout stays in CSS px: a cell is a fixed [`CELL_W`] x [`CELL_H`] (8 x 16)
//! px box, the viewport is `cols * CELL_W` by `rows * CELL_H`, and text is
//! measured by [`CellShaper`]. Because a border is 1 px wide in CSS and a
//! cell is 8 x 16, the styles are first rounded to whole cells by
//! [`snap_styles`]. The pieces:
//!
//! - [`CellShaper`], the monospace `Shaper` for `noonoo_layout::layout`;
//! - [`snap_styles`], the style pass (after the cascade, before layout);
//! - [`TERMINAL_CSS`], default styles for a terminal (bold headings, tight
//!   margins);
//! - [`paint_cells`], a layout tree into a [`CellGrid`];
//! - [`hit_cell`], the element under a cell, and [`focus_cursor`], where the
//!   cursor goes for the focused element;
//! - [`render`], all of the above for one HTML string.
//!
//! ```
//! let page = noonoo_cells::render("<h1>Hi</h1><p>there</p>", 20, 4, &Default::default());
//! assert_eq!(page.grid.to_plain().lines().next(), Some("Hi"));
//! ```
//!
//! A terminal cannot show font sizes, shadows, gradients or images; see
//! [`paint_cells`] for what is drawn.

#![warn(missing_docs)]

mod grid;
mod hit;
mod paint;
mod shaper;
mod sheet;
mod snap;

pub use grid::{Cell, CellGrid};
pub use hit::{CellHit, focus_cursor, hit_cell};
pub use paint::paint_cells;
pub use shaper::{CELL_H, CELL_W, CellShaper, char_cells, str_cells};
pub use sheet::{TERMINAL_CSS, terminal_stylesheet};
pub use snap::snap_styles;

use noonoo_dom::Document;
use noonoo_geometry::Size;
use noonoo_layout::LayoutTree;
use noonoo_style::Styles;

/// What [`render`] does besides parse, style, lay out and paint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderOptions {
    /// Apply [`snap_styles`]. Without it borders are 1 px and share a row
    /// with the text next to them; this is only useful to see the problem.
    pub snap: bool,
    /// Put [`TERMINAL_CSS`] before the page's own stylesheets.
    pub terminal_css: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            snap: true,
            terminal_css: true,
        }
    }
}

/// A document rendered by [`render`], with everything needed to hit-test it
/// or paint it again.
pub struct Rendered {
    /// The parsed document.
    pub doc: Document,
    /// The computed (and snapped) styles.
    pub styles: Styles,
    /// The layout, in px.
    pub layout: LayoutTree,
    /// The painted cells.
    pub grid: CellGrid,
}

/// Parse `html`, style it with the page's `<style>` sheets, lay it out in a
/// `cols` x `rows` viewport and paint it into cells.
pub fn render(html: &str, cols: usize, rows: usize, options: &RenderOptions) -> Rendered {
    let doc = noonoo_html::parse(html);
    let mut sheets = Vec::new();
    if options.terminal_css {
        sheets.push(terminal_stylesheet());
    }
    sheets.extend(
        doc.get_elements_by_tag_name("style")
            .into_iter()
            .filter_map(|n| noonoo_css::Stylesheet::parse(&doc.text_content(n)).ok()),
    );
    let (w, h) = (cols as f32 * CELL_W, rows as f32 * CELL_H);
    let mut styles = noonoo_style::compute_with(
        &doc,
        &sheets,
        noonoo_style::Viewport {
            width: w,
            height: h,
        },
    );
    if options.snap {
        snap_styles(&mut styles);
    }
    let layout = noonoo_layout::layout(&doc, &styles, Size::new(w, h), &CellShaper);
    let grid = paint_cells(&doc, &styles, &layout, cols, rows);
    Rendered {
        doc,
        styles,
        layout,
        grid,
    }
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

//! Mapping between cells and elements: hit testing and the text cursor.

use crate::paint::row_of_line;
use crate::shaper::{CELL_H, CELL_W, str_cells};
use noonoo_dom::{Document, NodeId};
use noonoo_geometry::{Point, Rect};
use noonoo_layout::LayoutTree;

/// What is under a cell, from [`hit_cell`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellHit {
    /// The deepest node under the cell (a text node when the cell is on
    /// text).
    pub node: NodeId,
    /// The nearest element, `node` or an ancestor, that has an `id`
    /// attribute: the handle a UI event is routed to.
    pub target: Option<NodeId>,
    /// The `id` of [`CellHit::target`].
    pub id: Option<String>,
}

/// The node at cell `(col, row)`.
///
/// Hit-tests the centre of the cell with `LayoutTree::hit_test`, so z-order,
/// clipping and scroll offsets behave as they do in a window, then walks up
/// to the nearest element with an `id`. `None` if no box covers the cell.
pub fn hit_cell(doc: &Document, layout: &LayoutTree, col: usize, row: usize) -> Option<CellHit> {
    let p = Point::new(
        col as f32 * CELL_W + CELL_W / 2.0,
        row as f32 * CELL_H + CELL_H / 2.0,
    );
    let node = layout.hit_test(p)?;
    let mut cur = Some(node);
    while let Some(n) = cur {
        if let Some(id) = doc.element(n).and_then(|e| e.attr("id")) {
            return Some(CellHit {
                node,
                target: Some(n),
                id: Some(id.to_string()),
            });
        }
        cur = doc.tree().parent(n);
    }
    Some(CellHit {
        node,
        target: None,
        id: None,
    })
}

/// Where the terminal cursor goes for the focused element `node`: the
/// `(col, row)` of the cell where typing would land.
///
/// For an `<input>` that is just after its `value` (clamped to the last cell
/// of its content box); for any other element, the first cell of its content
/// box. The position follows scroll offsets, like [`hit_cell`]. `None` if the
/// element has no box, or the cursor cell is off the grid (`cols`, `rows` bound the grid you
/// paint into), clipped out by an ancestor's `overflow`, or covered by another
/// box.
///
/// The cursor sits at the end of the value because noonoo has no text
/// selection or caret model: a host that tracks one adds its own offset.
pub fn focus_cursor(
    doc: &Document,
    layout: &LayoutTree,
    node: NodeId,
    cols: usize,
    rows: usize,
) -> Option<(usize, usize)> {
    let b = layout.get(node)?;
    let outer = layout.bounding_client_rect(node)?;
    // The content box, in the same (scroll-adjusted) space as `outer`.
    let content = Rect::new(
        outer.x + b.border.left + b.padding.left,
        outer.y + b.border.top + b.padding.top,
        (outer.width - b.border.left - b.border.right - b.padding.left - b.padding.right).max(0.0),
        (outer.height - b.border.top - b.border.bottom - b.padding.top - b.padding.bottom).max(0.0),
    );
    let first = (content.x / CELL_W).round() as i64;
    let last = (((content.x + content.width) / CELL_W).round() as i64 - 1).max(first);
    let typed = doc
        .element(node)
        .filter(|e| e.name == "input")
        .and_then(|e| e.attr("value"))
        .map_or(0, str_cells) as i64;
    let col = (first + typed).min(last);
    let row = i64::from(row_of_line(content));
    if !((0..cols as i64).contains(&col) && (0..rows as i64).contains(&row)) {
        return None;
    }
    // Not where the element is hidden: clipped out by an ancestor, or
    // covered by another box. The cell has to hit the element or a node in it.
    let at = hit_cell(doc, layout, col as usize, row as usize)?.node;
    std::iter::successors(Some(at), |&n| doc.tree().parent(n))
        .any(|n| n == node)
        .then_some((col as usize, row as usize))
}

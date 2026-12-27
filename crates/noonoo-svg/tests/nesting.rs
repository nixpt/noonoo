//! How deeply elements may nest.

use noonoo_geometry::Size;
use noonoo_paint::CommandList;

/// A red square inside `levels` nested groups, then a square after them.
fn nested(levels: usize) -> CommandList {
    let source = format!(
        r#"<svg width="10" height="10">{}<rect width="10" height="10" fill="red"/>{}<rect width="1" height="1"/></svg>"#,
        "<g>".repeat(levels),
        "</g>".repeat(levels),
    );
    noonoo_svg::render(&source, Size::new(10.0, 10.0))
}

#[test]
fn a_shape_inside_fifty_groups_is_drawn() {
    assert_eq!(nested(50).len(), 2);
}

#[test]
fn a_shape_is_read_down_to_the_nesting_limit() {
    assert_eq!(nested(511).len(), 2);
    assert_eq!(nested(512).len(), 1);
}

#[test]
fn what_lies_past_the_limit_is_skipped_and_the_rest_drawn() {
    assert_eq!(nested(100_000).len(), 1);
}

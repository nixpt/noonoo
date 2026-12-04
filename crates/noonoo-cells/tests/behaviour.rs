//! Unit-level checks of the pieces: shaper, snap pass, stylesheet, marks,
//! placeholders, list markers and the cursor.

use noonoo_cells::{CELL_H, CELL_W, RenderOptions, Rendered, char_cells, render, str_cells};
use noonoo_dom::Document;
use noonoo_style::{Dimension, Length};

fn page(html: &str, cols: usize, rows: usize) -> Rendered {
    render(html, cols, rows, &RenderOptions::default())
}

fn plain(html: &str) -> String {
    page(html, 40, 12).grid.to_plain()
}

fn by_id(doc: &Document, id: &str) -> noonoo_dom::NodeId {
    doc.get_element_by_id(id).unwrap()
}

#[test]
fn widths_of_ascii_cjk_combining_and_emoji() {
    assert_eq!(str_cells("abc"), 3);
    assert_eq!(str_cells("日本"), 4);
    assert_eq!(str_cells("e\u{301}"), 1, "a combining mark has no width");
    assert_eq!(char_cells('\u{200B}'), 0);
    assert_eq!(str_cells("🚀"), 2);
    assert_eq!(
        str_cells("👨\u{200D}👩"),
        4,
        "a ZWJ is zero width but sequences are not merged"
    );
}

#[test]
fn the_shaper_ignores_font_size() {
    use noonoo_text::{FontRequest, Shaper};
    let (s, req) = (noonoo_cells::CellShaper, FontRequest::any());
    assert_eq!(s.advance("ab日", req, 12.0), 4.0 * CELL_W);
    assert_eq!(s.advance("ab日", req, 40.0), 4.0 * CELL_W);
    assert_eq!(s.line_height(req, 40.0), CELL_H);
}

#[test]
fn snap_makes_borders_one_cell_and_rounds_edges_to_cells() {
    let html = r#"<div id="a" style="border: 1px solid red; padding: 3px 5px; margin: 7px 13px; width: 51px"></div>
        <div id="b" style="border: 2px solid transparent; border-bottom: none"></div>
        <div id="c" style="padding: 12px 0; line-height: 40px; width: 50%"></div>"#;
    let r = page(html, 40, 12);
    let a = r.styles.get(by_id(&r.doc, "a")).unwrap();
    assert_eq!((a.border_width.top, a.border_width.left), (CELL_H, CELL_W));
    assert_eq!(
        a.padding.top,
        Length::Px(0.0),
        "3px of padding is under a quarter row"
    );
    assert_eq!(a.padding.left, Length::Px(8.0), "5px rounds to one column");
    assert_eq!(a.margin.top, Dimension::Px(0.0), "7px is under 12px");
    assert_eq!(a.margin.left, Dimension::Px(16.0), "13px is two columns");
    assert_eq!(a.width, Dimension::Px(48.0));
    let b = r.styles.get(by_id(&r.doc, "b")).unwrap();
    assert_eq!(
        b.border_width.top, 0.0,
        "a transparent border takes no cell"
    );
    let c = r.styles.get(by_id(&r.doc, "c")).unwrap();
    assert_eq!(c.padding.top, Length::Px(16.0), "12px earns a row");
    assert_eq!(c.line_height, None);
    assert_eq!(
        c.width,
        Dimension::Percent(50.0),
        "percentages are left alone"
    );
}

#[test]
fn the_terminal_sheet_gives_headings_bold_and_no_extra_height() {
    let r = page("<h1 id=h>One</h1><h2 id=i>Two</h2><p>p</p>", 40, 12);
    let h = r.styles.get(by_id(&r.doc, "h")).unwrap();
    assert!(h.font_weight >= 700);
    assert!(
        h.text_decoration
            .contains(noonoo_style::TextDecoration::UNDERLINE)
    );
    assert_eq!(h.font_size, 16.0);
    assert_eq!(
        plain("<h1>One</h1><h2>Two</h2><p>p</p>"),
        "One\nTwo\n\np\n\n\n\n\n\n\n\n\n"
    );
    // The page still wins over the sheet.
    let r = page("<style>body{margin:16px}</style>x", 40, 12);
    assert_eq!(r.grid.get(2, 1).unwrap().ch, 'x');
}

#[test]
fn combining_marks_ride_on_the_cell_of_their_base() {
    let r = page("<p>e\u{301}x\u{0303}\u{0323}y</p>", 10, 2);
    let g = &r.grid;
    assert_eq!((g.get(0, 0).unwrap().ch, g.marks(0, 0)), ('e', "\u{301}"));
    assert_eq!(
        (g.get(1, 0).unwrap().ch, g.marks(1, 0)),
        ('x', "\u{0303}\u{0323}")
    );
    assert_eq!((g.get(2, 0).unwrap().ch, g.marks(2, 0)), ('y', ""));
    assert_eq!(
        g.to_plain().lines().next().unwrap(),
        "e\u{301}x\u{0303}\u{0323}y"
    );
}

#[test]
fn a_zero_width_space_is_dropped_not_attached() {
    let r = page("<p>a\u{200B}b</p>", 10, 2);
    assert_eq!(r.grid.marks(0, 0), "");
    assert_eq!(r.grid.to_plain().lines().next().unwrap(), "ab");
}

#[test]
fn wide_characters_fill_two_cells() {
    let r = page("<p>日a</p>", 10, 2);
    assert_eq!(r.grid.get(0, 0).unwrap().ch, '日');
    assert_eq!(r.grid.get(1, 0).unwrap().ch, '\0');
    assert_eq!(r.grid.get(2, 0).unwrap().ch, 'a');
}

#[test]
fn a_placeholder_shows_in_an_empty_input_only() {
    let empty = plain(r#"<input placeholder="your name">"#);
    assert!(empty.contains("│your name"), "{empty}");
    let filled = plain(r#"<input value="Ada" placeholder="your name">"#);
    assert!(
        filled.contains("│Ada") && !filled.contains("your name"),
        "{filled}"
    );
    let checkbox = plain(r#"<input type="checkbox" placeholder="x">"#);
    assert!(!checkbox.contains('x'), "{checkbox}");
    // Too long for the field: cut at the content edge, not over the border.
    let long = plain(r#"<input size="4" placeholder="abcdefghij">"#);
    assert!(long.contains("│abcd│"), "{long}");
}

#[test]
fn list_markers_follow_start_value_reversed_and_depth() {
    let t = plain(r#"<ol start="3"><li>a<li>b<li value="10">c<li>d</ol>"#);
    for m in ["3. a", "4. b", "10. c", "11. d"] {
        assert!(t.contains(m), "{m} in\n{t}");
    }
    let t = plain(r#"<ol reversed><li>a<li>b<li>c</ol>"#);
    for m in ["3. a", "2. b", "1. c"] {
        assert!(t.contains(m), "{m} in\n{t}");
    }
    let t = plain(r#"<ul><li>a<ul><li>b<ul><li>c</ul></ul></ul>"#);
    for m in ["• a", "◦ b", "▪ c"] {
        assert!(t.contains(m), "{m} in\n{t}");
    }
}

#[test]
fn the_cursor_goes_after_the_value_of_an_input() {
    let r = page(
        r#"<input id="i" value="Ada"><input id="e"><button id="b">Go</button>"#,
        60,
        6,
    );
    let cur = |id: &str| noonoo_cells::focus_cursor(&r.doc, &r.layout, by_id(&r.doc, id), 60, 6);
    let (c, row) = cur("i").unwrap();
    assert_eq!(
        r.grid.get(c - 3, row).unwrap().ch,
        'A',
        "three cells in, after Ada"
    );
    assert_eq!(r.grid.get(c - 1, row).unwrap().ch, 'a');
    let (ec, erow) = cur("e").unwrap();
    assert_eq!(
        r.grid.get(ec - 1, erow).unwrap().ch,
        '│',
        "an empty input: its first content cell"
    );
    let (bc, brow) = cur("b").unwrap();
    assert_eq!(r.grid.get(bc, brow).unwrap().ch, 'G');
    // Off the grid there is no cursor.
    assert!(noonoo_cells::focus_cursor(&r.doc, &r.layout, by_id(&r.doc, "b"), 4, 6).is_none());
}

#[test]
fn a_long_value_keeps_the_cursor_in_the_field() {
    let r = page(r#"<input id="i" size="4" value="abcdefghij">"#, 30, 4);
    let (c, row) =
        noonoo_cells::focus_cursor(&r.doc, &r.layout, by_id(&r.doc, "i"), 30, 4).unwrap();
    assert_eq!(
        r.grid.get(c + 1, row).unwrap().ch,
        '│',
        "the last content cell is next to the right border"
    );
}

#[test]
fn nothing_panics_on_a_grid_smaller_than_the_page() {
    let r = page(
        "<table><tr><td>a<td>b</table><ul><li>x</ul><input placeholder=p>",
        3,
        2,
    );
    assert_eq!((r.grid.cols(), r.grid.rows()), (3, 2));
    let r = page("<p>x</p>", 0, 0);
    assert_eq!(r.grid.to_plain(), "");
}

#[test]
fn the_readme_example_holds() {
    let page = render(
        r#"<h1>Sign in</h1><input id="name" value="Ada"> <button id="ok">OK</button>"#,
        40,
        6,
        &RenderOptions::default(),
    );
    let hit = noonoo_cells::hit_cell(&page.doc, &page.layout, 3, 1);
    assert_eq!(hit.unwrap().id.as_deref(), Some("name"));
}

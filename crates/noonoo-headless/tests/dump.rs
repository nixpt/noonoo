//! Integration tests for the headless dumps: `tree_json` and `a11y_json`
//! through the public API, on parsed documents.

use noonoo_geometry::Size;
use noonoo_headless::{a11y_json, tree_json};

const PAGE: &str = r#"<!DOCTYPE html>
<!-- a note -->
<html><body>
  <h1 id="t">AT&T</h1>
  <button id="b" disabled>Save</button>
</body></html>"#;

#[test]
fn tree_json_is_byte_identical_across_runs() {
    let doc = noonoo_html::parse(PAGE);
    let first = tree_json(&doc);
    let second = tree_json(&doc);
    assert_eq!(first, second, "the dump must be deterministic");
    assert!(
        first.starts_with("{\"kind\":\"document\",\"children\":"),
        "document form and fixed key order: {}",
        &first[..first.len().min(60)]
    );
}

#[test]
fn tree_json_keeps_forms_and_document_order() {
    let doc =
        noonoo_html::parse(r#"<ul id="list"><li id="one">one</li><li id="two">two</li></ul>"#);
    let json = tree_json(&doc);

    for form in ["{\"kind\":\"element\"", "{\"kind\":\"text\""] {
        assert!(json.contains(form), "missing {form} in {json}");
    }

    // Children come out in document order: "one" before "two".
    let one_at = json.find("\"one\"").expect("the first item");
    let two_at = json.find("\"two\"").expect("the second item");
    assert!(one_at < two_at, "document order broken: {json}");

    // Element objects keep their fixed key order: kind, name, attrs, children.
    let kind_at = json
        .find("{\"kind\":\"element\",\"name\":\"ul\"")
        .expect("ul");
    let attrs_at = json[kind_at..].find("\"attrs\":").expect("attrs");
    let children_at = json[kind_at..].find("\"children\":").expect("children");
    assert!(attrs_at < children_at, "key order broken: {json}");
}

#[test]
fn tree_json_reports_doctype_comments_and_decoded_text() {
    let doc = noonoo_html::parse(PAGE);
    let json = tree_json(&doc);
    assert!(
        json.contains("{\"kind\":\"doctype\",\"name\":\"html\"}"),
        "{json}"
    );
    assert!(
        json.contains("{\"kind\":\"comment\",\"text\":\" a note \"}"),
        "{json}"
    );
    // Character references are decoded by the parser, and the dump shows the
    // text as parsed.
    assert!(json.contains("AT&T"), "{json}");
}

#[test]
fn a11y_json_carries_roles_names_states_and_bounds() {
    let doc = noonoo_html::parse(PAGE);
    let styles = noonoo_style::compute(&doc, &[]);
    let layout = noonoo_layout::layout(
        &doc,
        &styles,
        Size::new(800.0, 600.0),
        &noonoo_layout::MetricShaper,
    );

    let with_layout = a11y_json(&doc, &styles, Some(&layout));
    assert!(
        with_layout.starts_with("{\"root\":{\"id\":"),
        "{with_layout}"
    );
    assert!(
        with_layout.contains("\"role\":\"heading\""),
        "{with_layout}"
    );
    assert!(with_layout.contains("\"level\":1.0"), "{with_layout}");
    assert!(with_layout.contains("\"name\":\"Save\""), "{with_layout}");
    assert!(with_layout.contains("\"disabled\":true"), "{with_layout}");
    assert!(with_layout.contains("\"focus\":null"), "{with_layout}");
    assert!(
        with_layout.contains("\"bounds\":{\"x\":"),
        "a layout tree must yield bounds: {with_layout}"
    );
}

#[test]
fn a11y_json_without_a_layout_has_null_bounds() {
    let doc = noonoo_html::parse(PAGE);
    let styles = noonoo_style::compute(&doc, &[]);
    let json = a11y_json(&doc, &styles, None);
    assert!(
        json.contains("\"bounds\":null"),
        "no layout, no bounds: {json}"
    );
    // The rest of the shape is unaffected.
    assert!(json.contains("\"role\":\"heading\""), "{json}");
}

#[test]
fn a11y_json_is_byte_identical_across_runs() {
    let doc = noonoo_html::parse(PAGE);
    let styles = noonoo_style::compute(&doc, &[]);
    assert_eq!(
        a11y_json(&doc, &styles, None),
        a11y_json(&doc, &styles, None)
    );
}

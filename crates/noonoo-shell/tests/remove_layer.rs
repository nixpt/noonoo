//! `Host::remove_layer`, through the public API: a dialog layer opened over
//! a page and closed again, sub-documents going with their parent, and
//! focus, hover and anchors following the layers that move down.

use noonoo_engine::Engine;
use noonoo_geometry::{Point, Rect, Size};
use noonoo_layout::MetricShaper;
use noonoo_shell::Host;

fn engine(html: &str, css: &str) -> Engine {
    Engine::from_html(&format!("<style>body {{ margin: 0 }} {css}</style>{html}"))
}

fn id_of(host: &Host, layer: usize, id: &str) -> noonoo_dom::NodeId {
    host.layer(layer)
        .unwrap()
        .engine()
        .dom()
        .get_element_by_id(id)
        .unwrap()
}

fn has(host: &Host, layer: usize, id: &str) -> bool {
    host.layer(layer)
        .is_some_and(|l| l.engine().dom().get_element_by_id(id).is_some())
}

/// A chrome bar, a page, and a full-window dialog over both.
fn with_dialog() -> Host {
    let mut host = Host::new(Size::new(400.0, 300.0));
    host.add_chrome(
        engine(r#"<div id="bar">bar</div>"#, "#bar { height: 24px }"),
        Rect::new(0.0, 0.0, 400.0, 24.0),
    );
    host.add_content(
        engine(r#"<button id="open">Open</button>"#, ""),
        Rect::new(0.0, 24.0, 400.0, 276.0),
    );
    host.add_content(
        engine(
            r#"<div id="dialog"><button id="ok">OK</button></div>"#,
            "#dialog { height: 300px }",
        ),
        Rect::new(0.0, 0.0, 400.0, 300.0),
    );
    host.layout(&MetricShaper);
    host
}

#[test]
fn closing_a_dialog_gives_the_page_its_input_back() {
    let mut host = with_dialog();
    let inside = Point::new(10.0, 40.0);
    assert_eq!(host.route(inside), Some(2));

    let dialog = host.remove_layer(2).expect("a layer at 2");
    assert!(dialog.engine().dom().get_element_by_id("ok").is_some());
    assert_eq!(host.layers().len(), 2);
    assert_eq!(host.route(inside), Some(1));
    host.layout(&MetricShaper);
    assert_eq!(host.route(inside), Some(1));
}

#[test]
fn focus_and_hover_on_the_removed_layer_are_cleared() {
    let mut host = with_dialog();
    let ok = id_of(&host, 2, "ok");
    host.set_focus(2, ok);
    assert!(host.hover(Point::new(5.0, 5.0)));
    assert_eq!(host.hovered().unwrap().0, 2);

    host.remove_layer(2).unwrap();
    assert_eq!(host.focus(), None);
    assert_eq!(host.hovered(), None);
    assert_eq!(host.active(), None);
}

#[test]
fn focus_on_a_later_layer_follows_it_down() {
    let mut host = with_dialog();
    let ok = id_of(&host, 2, "ok");
    host.set_focus(2, ok);

    // Remove the page under the dialog: the dialog moves from 2 to 1.
    host.remove_layer(1).unwrap();
    assert_eq!(host.layers().len(), 2);
    assert!(has(&host, 1, "dialog"));
    assert_eq!(host.focus(), Some((1, ok)));
}

#[test]
fn sub_documents_go_with_their_parent_and_the_rest_keep_their_anchors() {
    let mut host = Host::new(Size::new(400.0, 300.0));
    let slot_css = "#slot { width: 200px; height: 100px; margin-top: 20px }";
    let first = host.add_content(
        engine(r#"<div id="slot"></div>"#, slot_css),
        Rect::new(0.0, 0.0, 400.0, 150.0),
    );
    let second = host.add_content(
        engine(r#"<div id="slot"></div>"#, slot_css),
        Rect::new(0.0, 150.0, 400.0, 150.0),
    );
    let slot1 = id_of(&host, first, "slot");
    let slot2 = id_of(&host, second, "slot");
    let inner = host.add_sub_document(first, slot1, engine(r#"<div id="slot"></div>"#, slot_css));
    let inner_slot = id_of(&host, inner, "slot");
    host.add_sub_document(inner, inner_slot, engine(r#"<p id="nested">a</p>"#, ""));
    let kept = host.add_sub_document(second, slot2, engine(r#"<p id="kept">b</p>"#, ""));
    host.layout(&MetricShaper);
    let before = host.layer(kept).unwrap().rect;
    assert_eq!(host.layers().len(), 5);
    assert!(before.width > 0.0);

    host.remove_layer(first).unwrap();
    // The first page, its sub-document and the one nested in that are gone.
    assert_eq!(host.layers().len(), 2);
    assert!(has(&host, 0, "slot"));
    assert!(has(&host, 1, "kept"));
    let anchor = host.layer(1).unwrap().anchor().unwrap();
    assert_eq!(anchor.parent, 0);
    assert_eq!(anchor.host, slot2);

    host.layout(&MetricShaper);
    assert_eq!(host.layer(1).unwrap().rect, before);
}

#[test]
fn removing_a_missing_layer_changes_nothing() {
    let mut host = with_dialog();
    let ok = id_of(&host, 2, "ok");
    host.set_focus(2, ok);
    assert!(host.remove_layer(3).is_none());
    assert_eq!(host.layers().len(), 3);
    assert_eq!(host.focus(), Some((2, ok)));
}

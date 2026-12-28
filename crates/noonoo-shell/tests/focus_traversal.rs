//! Tab and Shift+Tab through `Host::focus_next` / `Host::focus_previous`,
//! and `Host::trap_focus` for a modal layer, through the public API.

use noonoo_engine::Engine;
use noonoo_geometry::{Rect, Size};
use noonoo_layout::MetricShaper;
use noonoo_shell::Host;

fn engine(html: &str) -> Engine {
    Engine::from_html(&format!("<style>body {{ margin: 0 }}</style>{html}"))
}

/// The `id` of the focused element.
fn focused(host: &Host) -> Option<String> {
    let (layer, node) = host.focus()?;
    let dom = host.layer(layer)?.engine().dom();
    dom.element(node)?.id().map(str::to_owned)
}

fn tabs(host: &mut Host, n: usize) -> Vec<String> {
    (0..n)
        .map(|_| {
            host.focus_next();
            focused(host).unwrap_or_default()
        })
        .collect()
}

fn shift_tabs(host: &mut Host, n: usize) -> Vec<String> {
    (0..n)
        .map(|_| {
            host.focus_previous();
            focused(host).unwrap_or_default()
        })
        .collect()
}

/// A chrome bar and a page with every kind of element Tab should and
/// should not stop at.
fn browser() -> Host {
    let mut host = Host::new(Size::new(400.0, 300.0));
    host.add_chrome(
        engine(
            r##"<a id="home" href="#">Home</a> <a id="anchor">no href</a>
                <button id="menu">Menu</button>"##,
        ),
        Rect::new(0.0, 0.0, 400.0, 40.0),
    );
    host.add_content(
        engine(
            r#"<input type="hidden" id="secret">
               <input type="hidden" id="shown" style="display: inline-block">
               <input id="name">
               <button id="off" disabled>Off</button>
               <div id="card" tabindex="0">Card</div>
               <span id="skip" tabindex="-1">Skip</span>
               <p id="plain">Plain</p>
               <button id="gone" style="display: none">Gone</button>
               <button id="unseen" style="visibility: hidden">Unseen</button>
               <div id="edit" contenteditable>Edit</div>
               <textarea id="notes"></textarea>"#,
        ),
        Rect::new(0.0, 40.0, 400.0, 260.0),
    );
    host.layout(&MetricShaper);
    host
}

#[test]
fn tab_walks_every_layer_in_order_and_wraps() {
    let mut host = browser();
    assert_eq!(
        tabs(&mut host, 7),
        ["home", "menu", "name", "card", "edit", "notes", "home"]
    );
    assert_eq!(host.focus().unwrap().0, 0);
}

#[test]
fn shift_tab_walks_back_and_starts_at_the_end() {
    let mut host = browser();
    assert_eq!(shift_tabs(&mut host, 3), ["notes", "edit", "card"]);
    host.focus_next();
    assert_eq!(focused(&host).as_deref(), Some("edit"));
    let mut host = browser();
    assert_eq!(shift_tabs(&mut host, 6)[5], "home");
    assert_eq!(shift_tabs(&mut host, 1), ["notes"]);
}

#[test]
fn positive_tabindex_comes_first_lowest_first_then_tree_order() {
    let mut host = Host::new(Size::new(400.0, 300.0));
    host.add_content(
        engine(
            r#"<button id="a">a</button>
               <button id="b" tabindex="2">b</button>
               <button id="c" tabindex="1">c</button>
               <button id="d" tabindex="1">d</button>
               <button id="e" tabindex="0">e</button>"#,
        ),
        Rect::new(0.0, 0.0, 400.0, 300.0),
    );
    host.layout(&MetricShaper);
    assert_eq!(tabs(&mut host, 6), ["c", "d", "b", "a", "e", "c"]);
}

#[test]
fn focus_off_the_order_tabs_to_the_first() {
    let mut host = browser();
    let plain = host
        .layer(1)
        .unwrap()
        .engine()
        .dom()
        .get_element_by_id("plain")
        .unwrap();
    host.set_focus(1, plain);
    assert_eq!(tabs(&mut host, 1), ["home"]);
}

#[test]
fn a_trapped_dialog_keeps_tab_inside_until_it_is_removed() {
    let mut host = browser();
    let dialog = host.add_content(
        engine(r#"<div id="box"><button id="ok">OK</button> <div id="slot"></div></div>"#),
        Rect::new(100.0, 100.0, 200.0, 100.0),
    );
    let slot = host
        .layer(dialog)
        .unwrap()
        .engine()
        .dom()
        .get_element_by_id("slot")
        .unwrap();
    // A sub-document inside the dialog belongs to the trap too.
    host.add_sub_document(
        dialog,
        slot,
        engine(r#"<button id="cancel">Cancel</button>"#),
    );
    host.layout(&MetricShaper);

    host.trap_focus(Some(dialog));
    assert_eq!(host.focus_trap(), Some(dialog));
    assert_eq!(tabs(&mut host, 3), ["ok", "cancel", "ok"]);
    assert_eq!(shift_tabs(&mut host, 2), ["cancel", "ok"]);

    host.remove_layer(dialog).unwrap();
    assert_eq!(host.focus_trap(), None);
    assert_eq!(host.layers().len(), 2);
    assert_eq!(tabs(&mut host, 2), ["home", "menu"]);
}

#[test]
fn trap_lifted_with_none_crosses_layers_again() {
    let mut host = browser();
    host.trap_focus(Some(0));
    assert_eq!(tabs(&mut host, 3), ["home", "menu", "home"]);
    host.trap_focus(None);
    assert_eq!(tabs(&mut host, 2), ["menu", "name"]);
}

#[test]
fn nothing_to_focus_leaves_focus_alone() {
    let mut host = Host::new(Size::new(400.0, 300.0));
    host.add_content(
        engine(r#"<p id="text">Just text</p>"#),
        Rect::new(0.0, 0.0, 400.0, 300.0),
    );
    host.layout(&MetricShaper);
    let text = host
        .layer(0)
        .unwrap()
        .engine()
        .dom()
        .get_element_by_id("text")
        .unwrap();
    host.set_focus(0, text);
    assert_eq!(host.focus_next(), None);
    assert_eq!(host.focus_previous(), None);
    assert_eq!(host.focus(), Some((0, text)));
}

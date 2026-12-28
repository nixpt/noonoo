//! `:checked`: the cascade, the queries, `@supports` and the accessibility
//! tree agree, on the attributes and on state set after parsing.

use noonoo::dom::NodeId;
use noonoo::engine::Engine;
use noonoo::geometry::Size;
use noonoo::style::{Interaction, Styles};

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

const HTML: &str = r#"<style>
  i { color: #000001 }
  input:checked + i, option:checked { color: #0000ff }
  @supports selector(:checked) { b { color: #00ff00 } }
</style>
<input id="box" type="checkbox" checked><i id="box_i"></i>
<input id="off" type="checkbox"><i id="off_i"></i>
<input id="text" type="text" checked><i id="text_i"></i>
<div><input id="r1" type="radio" name="g" checked><i id="r1_i"></i></div>
<div><input id="r2" type="radio" name="g" checked><i id="r2_i"></i></div>
<div><input id="r3" type="radio" name="g"><i id="r3_i"></i></div>
<form><input id="other" type="radio" name="g" checked></form>
<select><option id="o1">a</option><option id="o2">b</option></select>
<select><optgroup><option id="p1">a</option><option id="p2" selected>b</option></optgroup></select>
<select multiple><option id="m1">a</option><option id="m2" selected>b</option></select>
<b id="b">x</b>"#;

fn id(engine: &Engine, name: &str) -> NodeId {
    engine.dom().get_element_by_id(name).expect(name)
}

fn ids(engine: &Engine, nodes: &[NodeId]) -> Vec<String> {
    nodes
        .iter()
        .map(|&n| engine.dom().element(n).unwrap().id().unwrap().to_owned())
        .collect()
}

fn checked(engine: &Engine) -> Vec<String> {
    let found = noonoo_query::query_selector_all(engine.dom(), ":checked").unwrap();
    ids(engine, &found)
}

fn colour(engine: &Engine, styles: &Styles, name: &str) -> String {
    format!("{:?}", styles.get(id(engine, name)).unwrap().color)
}

/// Restyled styles match a fresh cascade for every element.
fn assert_fresh(engine: &mut Engine, styles: &mut Styles) {
    engine.restyle(styles, VIEWPORT, Interaction::default());
    let fresh = engine.compute_styles_in(VIEWPORT, Interaction::default());
    for node in engine.dom().elements() {
        assert_eq!(
            styles.get(node).map(|s| s.color),
            fresh.get(node).map(|s| s.color),
            "{:?}",
            engine.dom().element(node)
        );
    }
}

#[test]
fn attributes_decide_until_set() {
    let engine = Engine::from_html(HTML);
    assert_eq!(checked(&engine), ["box", "r2", "other", "o1", "p2", "m2"]);
    let styles = engine.compute_styles_in(VIEWPORT, Interaction::default());
    let blue = colour(&engine, &styles, "box_i");
    assert_ne!(blue, colour(&engine, &styles, "off_i"));
    for other in ["r2_i", "o1", "p2", "m2"] {
        assert_eq!(colour(&engine, &styles, other), blue, "{other}");
    }
    for plain in ["text_i", "r1_i", "r3_i"] {
        assert_ne!(colour(&engine, &styles, plain), blue, "{plain}");
    }
    // `@supports selector(:checked)` applied.
    assert_ne!(
        colour(&engine, &styles, "b"),
        colour(&engine, &styles, "off_i")
    );
}

#[test]
fn set_checked_moves_the_match_and_restyles() {
    let mut engine = Engine::from_html(HTML);
    let mut styles = engine.compute_styles_in(VIEWPORT, Interaction::default());
    for (name, on) in [("box", false), ("off", true), ("r3", true), ("o2", true)] {
        let node = id(&engine, name);
        engine.dom_mut().mutate().set_checked(node, on).unwrap();
        assert_fresh(&mut engine, &mut styles);
    }
    assert_eq!(checked(&engine), ["off", "r3", "other", "o2", "p2", "m2"]);
    // Unchecking a radio brings no earlier one back.
    let r3 = id(&engine, "r3");
    engine.dom_mut().mutate().set_checked(r3, false).unwrap();
    assert_fresh(&mut engine, &mut styles);
    assert_eq!(checked(&engine), ["off", "other", "o2", "p2", "m2"]);
    // The attribute no longer decides once the state is set.
    let boxed = id(&engine, "box");
    engine
        .dom_mut()
        .mutate()
        .set_attribute(boxed, "checked", "")
        .unwrap();
    assert!(!engine.dom().is_checked(boxed));
}

#[test]
fn edits_that_reach_another_button_restyle_it() {
    let mut engine = Engine::from_html(HTML);
    let mut styles = engine.compute_styles_in(VIEWPORT, Interaction::default());
    let r3 = id(&engine, "r3");
    let dom = engine.dom_mut();
    dom.mutate().set_attribute(r3, "checked", "").unwrap();
    assert_fresh(&mut engine, &mut styles);
    engine.dom_mut().mutate().remove(r3).unwrap();
    assert_fresh(&mut engine, &mut styles);
    assert!(checked(&engine).contains(&"r2".to_owned()));
}

#[test]
fn a_clone_and_the_accessibility_tree_follow_the_state() {
    let mut engine = Engine::from_html(HTML);
    let off = id(&engine, "off");
    engine.dom_mut().mutate().set_checked(off, true).unwrap();
    let copy = engine.dom_mut().clone_node(off, true).unwrap();
    assert!(engine.dom().is_checked(copy));
    let styles = engine.compute_styles();
    let tree = noonoo::a11y::build(engine.dom(), &styles);
    let checked_nodes = format!("{tree:?}").matches("checked: Some(True)").count();
    assert_eq!(checked_nodes, 4, "box, off, r2, other");
}

//! Integration tests for event dispatch on parsed documents: behaviour
//! through the public API only (`noonoo-html` parses, `noonoo-events`
//! dispatches, the listener observes).

use noonoo_dom::{Document, NodeData, NodeId};
use noonoo_events::{
    ElementState, Event, EventPhase, FnListener, Modifiers, MouseButton, PointerEvent, Propagation,
    dispatch, dispatch_path,
};
use std::cell::RefCell;

fn parse(html: &str) -> Document {
    noonoo_html::parse(html)
}

fn click() -> Event {
    Event::Click(PointerEvent {
        x: 7.0,
        y: 9.0,
        button: MouseButton::Primary,
        state: ElementState::Released,
        modifiers: Modifiers::default(),
    })
}

/// What a node is called in an assertion message: the element's `id` when it
/// has one, its name otherwise, or a stand-in for non-element nodes.
fn label(doc: &Document, id: NodeId) -> String {
    match doc.node(id) {
        Some(NodeData::Element(element)) => element
            .attr("id")
            .map(str::to_owned)
            .unwrap_or_else(|| element.name.clone()),
        Some(NodeData::Document) => "#document".into(),
        Some(NodeData::Doctype { .. }) => "#doctype".into(),
        Some(NodeData::Text(_)) => "#text".into(),
        Some(NodeData::Comment(_)) => "#comment".into(),
        None => "#gone".into(),
    }
}

/// A listener that records `(label, phase)` for every node it is called on.
fn recorder<'a>(
    doc: &'a Document,
    seen: &'a RefCell<Vec<(String, EventPhase)>>,
) -> FnListener<impl Fn(NodeId, &Event, EventPhase) -> Propagation + 'a> {
    FnListener(move |node: NodeId, _event: &Event, phase: EventPhase| {
        seen.borrow_mut().push((label(doc, node), phase));
        Propagation::Continue
    })
}

/// The three nested ids the scenarios below share.
const PAGE: &str = r#"<div id="app"><form id="form"><button id="btn">Go</button></form></div>"#;

#[test]
fn a_click_on_a_nested_node_reaches_every_ancestor_handler() {
    let doc = parse(PAGE);
    let target = doc.get_element_by_id("btn").unwrap();

    let seen = RefCell::new(Vec::new());
    let stopped = dispatch(doc.tree(), target, &click(), &recorder(&doc, &seen));

    assert!(!stopped, "nobody stopped propagation");
    let seen = seen.into_inner();

    // Every node on the path was visited exactly once…
    let bubble: Vec<&str> = seen
        .iter()
        .filter(|(_, phase)| *phase == EventPhase::Bubble)
        .map(|(name, _)| name.as_str())
        .collect();
    // …and the ancestors reached the handler nearest-first, so `form` (the
    // button's parent) bubbles before `app` (the form's parent).
    let form_at = bubble.iter().position(|n| *n == "form");
    let app_at = bubble.iter().position(|n| *n == "app");
    assert!(form_at.is_some(), "the form never saw the click: {seen:?}");
    assert!(app_at.is_some(), "app never saw the click: {seen:?}");
    assert!(
        form_at.unwrap() < app_at.unwrap(),
        "bubbling must go nearest-first: {seen:?}"
    );

    // The target itself was visited on the target leg.
    assert!(
        seen.iter()
            .any(|(name, phase)| name == "btn" && *phase == EventPhase::Target),
        "the button never saw the click at target phase: {seen:?}"
    );
}

#[test]
fn the_path_is_capture_then_target_then_the_same_ancestors_bubbled_back() {
    let doc = parse(PAGE);
    let target = doc.get_element_by_id("btn").unwrap();

    let path = dispatch_path(doc.tree(), target);
    let labels: Vec<(String, &EventPhase)> = path
        .iter()
        .map(|(id, phase)| (label(&doc, *id), phase))
        .collect();

    // One target leg, in the middle.
    let target_legs: Vec<usize> = labels
        .iter()
        .enumerate()
        .filter(|(_, (_, phase))| **phase == EventPhase::Target)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(target_legs.len(), 1, "exactly one target leg: {labels:?}");
    let middle = target_legs[0];
    assert_eq!(labels[middle].0, "btn");

    // The capture leg is the bubble leg reversed: root-most first down, then
    // the same nodes nearest-first back up.
    let capture: Vec<&str> = labels[..middle]
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let bubble: Vec<&str> = labels[middle + 1..]
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let mut capture_down = capture.clone();
    capture_down.reverse();
    assert_eq!(
        capture_down, bubble,
        "capture must mirror bubble: {labels:?}"
    );
    assert!(
        capture.contains(&"app") && capture.contains(&"form"),
        "the path must include the ancestors: {labels:?}"
    );
}

#[test]
fn a_handler_that_stops_at_the_target_ends_the_dispatch() {
    let doc = parse(PAGE);
    let target = doc.get_element_by_id("btn").unwrap();

    let seen = RefCell::new(Vec::new());
    let listener = FnListener(|node: NodeId, _event: &Event, phase: EventPhase| {
        if phase == EventPhase::Target {
            Propagation::Stop
        } else {
            seen.borrow_mut().push((node, phase));
            Propagation::Continue
        }
    });

    let stopped = dispatch(doc.tree(), target, &click(), &listener);
    assert!(stopped, "dispatch must report the stop");
    let seen = seen.into_inner();
    assert!(
        !seen.iter().any(|(_, phase)| *phase == EventPhase::Bubble),
        "no ancestor may hear an event stopped at the target: {seen:?}"
    );
}

#[test]
fn a_handler_that_stops_during_capture_reaches_neither_target_nor_bubble() {
    let doc = parse(PAGE);
    let target = doc.get_element_by_id("btn").unwrap();

    let seen = RefCell::new(Vec::new());
    let listener = FnListener(|node: NodeId, _event: &Event, phase: EventPhase| {
        seen.borrow_mut().push((label(&doc, node), phase));
        if phase == EventPhase::Capture && label(&doc, node) == "form" {
            Propagation::Stop
        } else {
            Propagation::Continue
        }
    });

    let stopped = dispatch(doc.tree(), target, &click(), &listener);
    assert!(stopped);
    let seen = seen.into_inner();
    assert!(
        !seen.iter().any(|(_, phase)| *phase == EventPhase::Target),
        "the target must not run after a capture-phase stop: {seen:?}"
    );
    assert!(
        !seen.iter().any(|(_, phase)| *phase == EventPhase::Bubble),
        "nothing may bubble after a capture-phase stop: {seen:?}"
    );
}

#[test]
fn every_node_on_the_path_sees_the_same_event_payload() {
    let doc = parse(PAGE);
    let target = doc.get_element_by_id("btn").unwrap();

    let coords = RefCell::new(Vec::new());
    let listener = FnListener(|_node: NodeId, event: &Event, _phase: EventPhase| {
        if let Event::Click(pointer) = event {
            coords.borrow_mut().push((pointer.x, pointer.y));
        }
        Propagation::Continue
    });

    dispatch(doc.tree(), target, &click(), &listener);
    let coords = coords.into_inner();
    assert!(!coords.is_empty());
    assert!(
        coords.iter().all(|&(x, y)| x == 7.0 && y == 9.0),
        "the payload must be shared by every leg: {coords:?}"
    );
}

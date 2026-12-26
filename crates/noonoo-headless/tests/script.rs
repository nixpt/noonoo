//! Integration tests for the virtual clock and input scripts: time moves
//! only when told, and a scripted scenario replays identically.

use noonoo_dom::NodeId;
use noonoo_events::{
    ElementState, Event, EventPhase, FnListener, KeyEvent, Modifiers, MouseButton, PointerEvent,
    Propagation,
};
use noonoo_headless::{Clock, Script};

fn click() -> Event {
    Event::Click(PointerEvent {
        x: 1.0,
        y: 2.0,
        button: MouseButton::Primary,
        state: ElementState::Released,
        modifiers: Modifiers::default(),
    })
}

fn key(k: &str) -> Event {
    Event::KeyDown(KeyEvent {
        key: k.into(),
        state: ElementState::Pressed,
        modifiers: Modifiers::default(),
    })
}

/// A page with a handler-observable structure: a button inside a form.
const PAGE: &str = r#"<div id="app"><form id="form"><button id="btn">Go</button></form></div>"#;

/// Run `script` on a fresh clock, recording `(label, phase, payload)` per
/// target-phase visit. Labels are element names resolved from the document.
fn replay(doc: &noonoo_dom::Document, script: &Script) -> (Vec<String>, f64) {
    let target_labels = |id: NodeId| -> String {
        match doc.node(id) {
            Some(noonoo_dom::NodeData::Element(element)) => element
                .attr("id")
                .map(str::to_owned)
                .unwrap_or_else(|| element.name.clone()),
            _ => "#other".into(),
        }
    };
    let seen: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
    let listener = FnListener(|node: NodeId, event: &Event, phase: EventPhase| {
        if phase == EventPhase::Target {
            let payload = match event {
                Event::Click(pointer) => format!("click@{},{}", pointer.x, pointer.y),
                Event::KeyDown(key) => format!("key:{}", key.key),
                other => format!("other:{other:?}"),
            };
            seen.borrow_mut()
                .push(format!("{}->{payload}", target_labels(node)));
        }
        Propagation::Continue
    });
    let mut clock = Clock::new();
    script.run(doc, &mut clock, &listener);
    (seen.into_inner(), clock.now_ms())
}

#[test]
fn the_clock_only_moves_when_told() {
    let mut clock = Clock::new();
    assert_eq!(clock.now_ms(), 0.0);
    assert_eq!(clock.advance(16.0), 16.0);
    assert_eq!(clock.advance(8.0), 24.0);
    clock.seek(5.0);
    assert_eq!(clock.now_ms(), 5.0);
    assert_eq!(clock.advance(10.0), 15.0);
    clock.reset();
    assert_eq!(clock.now_ms(), 0.0);
}

#[test]
fn a_step_in_the_past_never_runs_time_backwards() {
    let doc = noonoo_html::parse(PAGE);
    let btn = doc.get_element_by_id("btn").unwrap();
    let mut script = Script::new();
    script.at(50.0, btn, click());

    let mut clock = Clock::new();
    clock.seek(100.0);
    let listener = FnListener(|_: NodeId, _: &Event, _: EventPhase| Propagation::Continue);
    script.run(&doc, &mut clock, &listener);
    assert_eq!(clock.now_ms(), 100.0, "time must not run backwards");
}

#[test]
fn steps_are_reported_in_insertion_order() {
    let doc = noonoo_html::parse(PAGE);
    let btn = doc.get_element_by_id("btn").unwrap();
    let form = doc.get_element_by_id("form").unwrap();

    let mut script = Script::new();
    script.at(30.0, btn, click());
    script.at(10.0, form, key("Enter"));
    script.at(20.0, btn, key("a"));

    assert_eq!(script.len(), 3);
    assert!(!script.is_empty());
    let times: Vec<f64> = script.steps().iter().map(|step| step.at_ms).collect();
    assert_eq!(times, vec![30.0, 10.0, 20.0], "insertion order, not sorted");
    let targets: Vec<NodeId> = script.steps().iter().map(|step| step.target).collect();
    assert_eq!(targets, vec![btn, form, btn]);
}

#[test]
fn a_scripted_scenario_replays_identically() {
    let doc = noonoo_html::parse(PAGE);
    let btn = doc.get_element_by_id("btn").unwrap();
    let form = doc.get_element_by_id("form").unwrap();

    let mut script = Script::new();
    script.at(10.0, btn, click());
    script.at(25.0, form, key("Enter"));
    script.at(25.0, btn, key("a"));

    let first = replay(&doc, &script);
    let second = replay(&doc, &script);
    assert_eq!(first, second, "a scenario must replay identically");
    assert_eq!(
        first.0,
        vec!["btn->click@1,2", "form->key:Enter", "btn->key:a"],
        "events land on their targets, in time order"
    );
    assert_eq!(first.1, 25.0, "the clock stops at the last step");
}

#[test]
fn scripted_input_reaches_ancestor_handlers_on_a_parsed_document() {
    let doc = noonoo_html::parse(PAGE);
    let btn = doc.get_element_by_id("btn").unwrap();

    let mut script = Script::new();
    script.at(10.0, btn, click());

    let bubbled: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
    let listener = FnListener(|node: NodeId, _event: &Event, phase: EventPhase| {
        if phase == EventPhase::Bubble {
            let name = match doc.node(node) {
                Some(noonoo_dom::NodeData::Element(element)) => element
                    .attr("id")
                    .map(str::to_owned)
                    .unwrap_or_else(|| element.name.clone()),
                _ => "#other".into(),
            };
            bubbled.borrow_mut().push(name);
        }
        Propagation::Continue
    });
    let mut clock = Clock::new();
    script.run(&doc, &mut clock, &listener);

    let bubbled = bubbled.into_inner();
    let form_at = bubbled.iter().position(|n| n == "form");
    let app_at = bubbled.iter().position(|n| n == "app");
    assert!(form_at.is_some(), "the form never saw it: {bubbled:?}");
    assert!(
        app_at.is_some() && form_at.unwrap() < app_at.unwrap(),
        "{bubbled:?}"
    );
    assert_eq!(clock.now_ms(), 10.0, "one step, one advance");
}

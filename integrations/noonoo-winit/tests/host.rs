//! The host API driven by real winit events, with no display: layout, hit
//! testing, key handling and typing are the code a window runs.

use std::time::Duration;

use noonoo_geometry::Size;
use noonoo_winit::Flow;
use noonoo_winit::host::{HostEvent, HostHandle, HostWindow, channel};
use winit::dpi::PhysicalPosition;
use winit::event::{ButtonSource, ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};

const PAGE: &str = r#"<div style="height: 40px"><button id="inc"><b>add</b></button></div>
<div style="height: 40px"><input id="name" value="ab"></div>
<div id="plain" style="height: 40px">text</div>"#;

fn open(markup: &str) -> (HostHandle, HostWindow) {
    let (ui, mut window) = channel("test", Size::new(300.0, 200.0));
    ui.render(markup);
    assert_eq!(window.pump(), Flow::Continue);
    (ui, window)
}

fn drain(ui: &HostHandle) -> Vec<HostEvent> {
    std::iter::from_fn(|| ui.next_event_timeout(Duration::ZERO)).collect()
}

fn center(window: &HostWindow, id: &str) -> PhysicalPosition<f64> {
    let rect = window.element_rect(id).expect("element is laid out");
    PhysicalPosition::new(
        f64::from(rect.x + rect.width / 2.0),
        f64::from(rect.y + rect.height / 2.0),
    )
}

fn button(window: &mut HostWindow, at: PhysicalPosition<f64>, state: ElementState) {
    window.window_event(WindowEvent::PointerButton {
        device_id: None,
        state,
        position: at,
        primary: true,
        button: ButtonSource::Mouse(MouseButton::Left),
    });
}

fn click(window: &mut HostWindow, id: &str) {
    let at = center(window, id);
    button(window, at, ElementState::Pressed);
    button(window, at, ElementState::Released);
}

fn key(window: &mut HostWindow, code: KeyCode, logical: Key, state: ElementState, repeat: bool) {
    window.window_event(WindowEvent::KeyboardInput {
        device_id: None,
        event: KeyEvent {
            physical_key: PhysicalKey::Code(code),
            logical_key: logical.clone(),
            text: None,
            location: KeyLocation::Standard,
            state,
            repeat,
            text_with_all_modifiers: None,
            key_without_modifiers: logical,
        },
        is_synthetic: false,
    });
}

fn down(window: &mut HostWindow, code: KeyCode, logical: Key) {
    key(window, code, logical, ElementState::Pressed, false);
}

fn up(window: &mut HostWindow, code: KeyCode, logical: Key) {
    key(window, code, logical, ElementState::Released, false);
}

fn names(events: &[HostEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            HostEvent::KeyDown { key, .. } => format!("+{key}"),
            HostEvent::KeyUp { key, .. } => format!("-{key}"),
            HostEvent::Input { id, value } => format!("{id}={value}"),
            HostEvent::Submit { id, value } => format!("{id}!{value}"),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_click_names_the_enclosing_id() {
    let (ui, mut window) = open(PAGE);
    click(&mut window, "inc");
    assert_eq!(drain(&ui), [HostEvent::Click { id: "inc".into() }]);
}

#[test]
fn a_release_elsewhere_is_not_a_click() {
    let (ui, mut window) = open(PAGE);
    let (from, to) = (center(&window, "inc"), center(&window, "plain"));
    button(&mut window, from, ElementState::Pressed);
    button(&mut window, to, ElementState::Released);
    assert_eq!(drain(&ui), []);
}

/// A program that redraws every frame replaces the page between a press and
/// its release.
#[test]
fn a_render_between_press_and_release_keeps_the_click() {
    let (ui, mut window) = open(PAGE);
    let at = center(&window, "inc");
    button(&mut window, at, ElementState::Pressed);
    ui.render(&PAGE.replace("add", "again"));
    window.pump();
    button(&mut window, at, ElementState::Released);
    assert_eq!(drain(&ui), [HostEvent::Click { id: "inc".into() }]);
}

/// The old page's nodes are gone, down to their ids.
#[test]
fn a_smaller_page_replaces_a_larger_one_under_the_pointer() {
    let (ui, mut window) = open(PAGE);
    click(&mut window, "name");
    drain(&ui);
    let at = center(&window, "plain");
    ui.render("x");
    window.pump();
    button(&mut window, at, ElementState::Pressed);
    button(&mut window, at, ElementState::Released);
    down(&mut window, KeyCode::KeyA, Key::Character("a".into()));
    assert_eq!(names(&drain(&ui)), ["+a"]);
}

#[test]
fn a_key_is_reported_once_down_and_once_up_under_one_name() {
    let (ui, mut window) = open(PAGE);
    let (a, shifted) = (Key::Character("a".into()), Key::Character("A".into()));
    down(&mut window, KeyCode::KeyA, a.clone());
    key(&mut window, KeyCode::KeyA, a, ElementState::Pressed, true);
    // Shift went down meanwhile: the release still says "a".
    up(&mut window, KeyCode::KeyA, shifted);
    up(&mut window, KeyCode::KeyB, Key::Character("b".into()));
    assert_eq!(names(&drain(&ui)), ["+a", "-a"]);
}

#[test]
fn losing_focus_releases_held_keys() {
    let (ui, mut window) = open(PAGE);
    down(&mut window, KeyCode::ArrowUp, Key::Named(NamedKey::ArrowUp));
    window.window_event(WindowEvent::Focused(false));
    up(&mut window, KeyCode::ArrowUp, Key::Named(NamedKey::ArrowUp));
    assert_eq!(names(&drain(&ui)), ["+ArrowUp", "-ArrowUp"]);
}

#[test]
fn a_clicked_input_takes_typing() {
    let (ui, mut window) = open(PAGE);
    click(&mut window, "name");
    drain(&ui);
    down(&mut window, KeyCode::KeyC, Key::Character("c".into()));
    down(
        &mut window,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
    );
    key(
        &mut window,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
        ElementState::Pressed,
        true,
    );
    down(&mut window, KeyCode::Enter, Key::Named(NamedKey::Enter));
    assert_eq!(
        names(&drain(&ui)),
        [
            "+c",
            "name=abc",
            "+Backspace",
            "name=ab",
            "name=a",
            "+Enter",
            "name!a"
        ]
    );
}

#[test]
fn an_input_keeps_focus_across_a_render() {
    let (ui, mut window) = open(PAGE);
    click(&mut window, "name");
    ui.render(&format!("<p>new</p>{PAGE}"));
    window.pump();
    drain(&ui);
    down(&mut window, KeyCode::KeyC, Key::Character("c".into()));
    assert_eq!(names(&drain(&ui)), ["+c", "name=abc"]);
}

#[test]
fn next_event_timeout_returns_none_then_the_event() {
    let (ui, mut window) = open(PAGE);
    assert_eq!(ui.next_event_timeout(Duration::from_millis(5)), None);
    let program = std::thread::spawn(move || {
        let first = ui.next_event_timeout(Duration::from_secs(10));
        (first, ui)
    });
    click(&mut window, "inc");
    let (first, _ui) = program.join().expect("program");
    assert_eq!(first, Some(HostEvent::Click { id: "inc".into() }));
}

#[test]
fn close_repeats_once_the_window_is_gone() {
    let (ui, mut window) = open(PAGE);
    assert_eq!(
        window.window_event(WindowEvent::CloseRequested),
        Flow::Close
    );
    drop(window);
    for _ in 0..2 {
        assert_eq!(ui.next_event(), HostEvent::Close);
        assert_eq!(
            ui.next_event_timeout(Duration::ZERO),
            Some(HostEvent::Close)
        );
    }
}

#[test]
fn a_program_can_close_or_finish_without_a_window() {
    let (ui, mut window) = channel("test", Size::new(100.0, 100.0));
    ui.close();
    assert_eq!(window.pump(), Flow::Close);
    let (ui, window) = channel("test", Size::new(100.0, 100.0));
    drop(ui);
    window.run().expect("nothing to open");
}

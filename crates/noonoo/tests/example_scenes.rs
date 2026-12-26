//! The scenes example (`examples/scenes.rs`) keeps working: hover restyles,
//! the list scrolls under a fixed chrome, a click opens a modal dialog layer
//! that takes the pointer and the focus, and a key reaches the focused button.

#[path = "../examples/scenes.rs"]
#[allow(dead_code)]
mod scenes;

#[test]
fn every_step_does_what_it_says() {
    let run = scenes::run(None);
    let names: Vec<_> = run.frames.iter().map(|frame| frame.name).collect();
    assert_eq!(names, ["open", "hover", "scroll", "dialog", "key"]);
    assert_ne!(run.new_button.0, run.new_button.1, "hover restyles New");
    assert_eq!(run.list_scroll, 240.0);
    assert_eq!(run.clicked, "delete-8");
    assert_eq!(run.dialog_layer, 2);
    assert_eq!(run.routed_under_dialog, Some(2), "the dialog is modal");
    assert!(run.dialog_in_tree);
    assert_eq!(run.focused_name, "Delete");
    assert_eq!(run.key, ("Enter".to_owned(), "confirm".to_owned()));
}

#[test]
fn each_frame_is_valid_deterministic_svg() {
    let first = scenes::run(None);
    let again = scenes::run(None);
    for (frame, same) in first.frames.iter().zip(&again.frames) {
        let doc = noonoo::xml::parse(&frame.svg).expect("valid XML");
        assert_eq!(doc.get_elements_by_tag_name("svg").len(), 1);
        assert_eq!(frame.svg, same.svg, "{} is deterministic", frame.name);
    }
    // The scroll moved the list's pixels; the dialog added a layer's.
    assert_ne!(first.frames[1].svg, first.frames[2].svg);
    assert!(!first.frames[2].svg.contains(">undone.</text>"));
    assert!(first.frames[3].svg.contains(">undone.</text>"));
}

#[test]
fn a_font_paints_glyph_outlines_instead_of_text() {
    let Ok(font) = std::fs::read("/usr/share/fonts/TTF/DejaVuSans.ttf") else {
        return;
    };
    let run = scenes::run(Some(font));
    assert!(run.frames.iter().all(|frame| !frame.svg.contains("<text")));
    assert_eq!(run.key, ("Enter".to_owned(), "confirm".to_owned()));
}

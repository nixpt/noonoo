//! The root element's background paints the whole canvas (CSS Backgrounds 3,
//! section 2.11.2), and `light-dark()` resolves for it.

use noonoo_engine::Engine;
use noonoo_geometry::Size;
use noonoo_layout::MetricShaper;
use noonoo_paint::Command;

const VIEWPORT: Size = Size::new(1024.0, 768.0);

/// The `FillRect`s, as `(x, y, w, h, [r, g, b])`.
fn fills(engine: &Engine) -> Vec<(f32, f32, f32, f32, [u8; 3])> {
    engine
        .paint(VIEWPORT, &MetricShaper)
        .commands()
        .iter()
        .filter_map(|command| match command {
            Command::FillRect { rect, color, .. } => Some((
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                [color.r, color.g, color.b],
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn the_root_background_fills_the_viewport_not_just_the_page() {
    let engine = Engine::from_html(
        "<!DOCTYPE html><style>html { background: #f0f0f2 } body { margin: 0 }</style><p>short</p>",
    );
    let fills = fills(&engine);
    assert_eq!(fills[0], (0.0, 0.0, 1024.0, 768.0, [0xf0, 0xf0, 0xf2]));
    assert_eq!(fills.len(), 1, "the root does not paint it a second time");
}

#[test]
fn the_body_background_fills_the_canvas_when_the_root_has_none() {
    let engine =
        Engine::from_html("<!DOCTYPE html><style>body { background: #f6f6ef }</style><p>short</p>");
    let fills = fills(&engine);
    assert_eq!(fills[0], (0.0, 0.0, 1024.0, 768.0, [0xf6, 0xf6, 0xef]));
    assert_eq!(fills.len(), 1);
}

#[test]
fn a_root_background_wins_over_the_body_and_the_body_keeps_its_own() {
    let engine = Engine::from_html(
        "<!DOCTYPE html><style>html { background: #111111 } body { background: #222222; margin: 8px }</style><p>x</p>",
    );
    let fills = fills(&engine);
    assert_eq!(fills[0], (0.0, 0.0, 1024.0, 768.0, [0x11, 0x11, 0x11]));
    assert!(fills[1..].iter().any(|f| f.4 == [0x22, 0x22, 0x22]));
}

#[test]
fn the_canvas_reaches_past_the_viewport_on_a_tall_page() {
    let engine = Engine::from_html(
        "<!DOCTYPE html><style>html { background: #f0f0f2 } body { margin: 0 }</style><div style=\"height: 2000px\"></div>",
    );
    assert_eq!(fills(&engine)[0].3, 2000.0);
}

/// The example-page shape: a root `light-dark()` background.
#[test]
fn a_light_dark_root_background_paints_in_the_light_scheme() {
    let html = "<!DOCTYPE html><style>html { color-scheme: light dark; background: light-dark(#eee, #222) } body { margin: 0 }</style><p>x</p>";
    let engine = Engine::from_html(html);
    assert_eq!(fills(&engine)[0], (0.0, 0.0, 1024.0, 768.0, [0xee; 3]));
}

#[test]
fn the_host_can_ask_for_the_dark_scheme() {
    let html = "<!DOCTYPE html><style>html { color-scheme: light dark; background: light-dark(#eee, #222) } body { margin: 0 }</style><p>x</p>";
    let mut engine = Engine::from_html(html);
    engine.set_prefers_dark(true);
    assert_eq!(fills(&engine)[0], (0.0, 0.0, 1024.0, 768.0, [0x22; 3]));
}

/// CSS Backgrounds 3, section 2.11.2: the body's background propagates only
/// when the root has neither a colour nor an image.
#[test]
fn a_root_background_image_stops_the_body_colour_propagating() {
    let engine = Engine::from_html(
        "<!DOCTYPE html><style>html { background-image: linear-gradient(#fff, #000) } \
         body { background: #222222; margin: 8px }</style><p>x</p>",
    );
    let fills = fills(&engine);
    assert!(
        fills
            .iter()
            .all(|f| !(f.4 == [0x22, 0x22, 0x22] && f.2 == 1024.0 && f.3 == 768.0)),
        "the body colour must not fill the canvas: {fills:?}"
    );
    // The body still paints its own box.
    assert!(
        fills
            .iter()
            .any(|f| f.4 == [0x22, 0x22, 0x22] && f.0 == 8.0)
    );
}

#[test]
fn a_root_image_with_no_colour_gives_the_canvas_no_colour() {
    let engine = Engine::from_html(
        "<!DOCTYPE html><style>html { background-image: linear-gradient(#fff, #000) } \
         body { background: #222222 }</style><p>x</p>",
    );
    let styles = engine.compute_styles_for(VIEWPORT);
    assert!(engine.canvas(&styles).is_none());
}

#[test]
fn a_body_image_with_a_root_colour_still_uses_the_root_colour() {
    let engine = Engine::from_html(
        "<!DOCTYPE html><style>html { background: #111111 } \
         body { background-image: linear-gradient(#fff, #000) }</style><p>x</p>",
    );
    let styles = engine.compute_styles_for(VIEWPORT);
    assert_eq!(engine.canvas(&styles).unwrap().color.r, 0x11);
}

fn canvas_red(css: &str) -> Option<u8> {
    let html = format!("<!DOCTYPE html><style>{css}</style><p>x</p>");
    let engine = Engine::from_html(&html);
    let styles = engine.compute_styles_for(VIEWPORT);
    engine.canvas(&styles).map(|canvas| canvas.color.r)
}

#[test]
fn a_root_url_image_blocks_the_body_colour_even_when_it_never_loads() {
    // No loader is set, so the image cannot load; the computed value still
    // is not `none`.
    for root in [
        "html { background: url(missing.png) }",
        "html { background-image: url(missing.png) }",
        "html { background: url(missing.png) no-repeat }",
    ] {
        assert_eq!(
            canvas_red(&format!("{root} body {{ background: #222222 }}")),
            None,
            "{root}"
        );
    }
}

#[test]
fn a_root_url_image_with_a_colour_still_paints_the_root_colour() {
    assert_eq!(
        canvas_red("html { background: #111111 url(x.png) } body { background: #222222 }"),
        Some(0x11)
    );
}

#[test]
fn an_explicit_none_on_the_root_lets_the_body_colour_propagate() {
    for root in [
        "html { background-image: none }",
        "html { background: none }",
    ] {
        assert_eq!(
            canvas_red(&format!("{root} body {{ background: #222222 }}")),
            Some(0x22),
            "{root}"
        );
    }
}

//! `@media (prefers-color-scheme)` follows `Engine::set_prefers_dark`, and
//! changing it restyles.

use noonoo_css::value::Color;
use noonoo_engine::Engine;
use noonoo_geometry::Size;

const HTML: &str = "<!DOCTYPE html><style>p { color: #ff0000 } \
    @media (prefers-color-scheme: dark) { p { color: #0000ff } }</style><p id=a>x</p>";

fn colour(engine: &Engine) -> Color {
    let styles = engine.compute_styles_for(Size::new(800.0, 600.0));
    let id = engine.dom().get_element_by_id("a").unwrap();
    styles.get(id).unwrap().color
}

#[test]
fn the_media_query_follows_the_host_preference_both_ways() {
    let mut engine = Engine::from_html(HTML);
    assert_eq!(colour(&engine).b, 0);
    engine.set_prefers_dark(true);
    assert_eq!(colour(&engine).b, 255);
    engine.set_prefers_dark(false);
    assert_eq!(colour(&engine).b, 0);
}

#[test]
fn changing_the_preference_restyles_an_existing_style_set() {
    let mut engine = Engine::from_html(HTML);
    let viewport = Size::new(800.0, 600.0);
    let mut styles = engine.compute_styles_for(viewport);
    let id = engine.dom().get_element_by_id("a").unwrap();
    assert_eq!(styles.get(id).unwrap().color.b, 0);
    engine.restyle(&mut styles, viewport, Default::default());
    engine.set_prefers_dark(true);
    engine.restyle(&mut styles, viewport, Default::default());
    assert_eq!(styles.get(id).unwrap().color.b, 255);
}

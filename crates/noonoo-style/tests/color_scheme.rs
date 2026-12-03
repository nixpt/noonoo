//! `light-dark()` colours and the `color-scheme` that picks between them
//! (CSS Color 5, section 6.6; CSS Color Adjustment 1).

use noonoo_css::Stylesheet;
use noonoo_css::value::Color;
use noonoo_style::{Cascade, Interaction, Viewport};

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b, a: 255 }
}

/// `(color, background-color)` of `#a` after the cascade.
fn colours(html: &str, css: &str, prefers_dark: bool) -> (Color, Color) {
    let doc = noonoo_html::parse(html);
    let sheets = vec![Stylesheet::parse(css).unwrap()];
    let styles = Cascade::new(&sheets, Viewport::DEFAULT)
        .with_prefers_dark(prefers_dark)
        .compute(&doc, Interaction::default());
    let style = styles.get(doc.get_element_by_id("a").unwrap()).unwrap();
    (style.color, style.background_color)
}

const PAGE: &str = r#"<p id="a">x</p>"#;
const PICK: &str =
    "p { color: light-dark(#ff0000, #0000ff); background: light-dark(#eeeeee, #222222) }";

#[test]
fn light_dark_is_the_light_colour_by_default() {
    assert_eq!(
        colours(PAGE, PICK, false),
        (rgb(255, 0, 0), rgb(0xee, 0xee, 0xee))
    );
}

#[test]
fn light_dark_works_in_the_longhand_and_with_names() {
    let css = "p { background-color: light-dark(white, black); color: light-dark(red, blue) }";
    assert_eq!(
        colours(PAGE, css, false),
        (rgb(255, 0, 0), rgb(255, 255, 255))
    );
}

#[test]
fn a_page_that_does_not_opt_in_stays_light_even_if_the_host_prefers_dark() {
    assert_eq!(colours(PAGE, PICK, true).0, rgb(255, 0, 0));
}

#[test]
fn a_page_that_supports_both_follows_the_host() {
    let css = format!("html {{ color-scheme: light dark }} {PICK}");
    assert_eq!(colours(PAGE, &css, false).0, rgb(255, 0, 0));
    assert_eq!(
        colours(PAGE, &css, true),
        (rgb(0, 0, 255), rgb(0x22, 0x22, 0x22))
    );
}

#[test]
fn a_dark_only_page_is_dark_and_a_light_only_page_light() {
    let dark = format!("html {{ color-scheme: dark }} {PICK}");
    let light = format!("html {{ color-scheme: only light }} {PICK}");
    assert_eq!(colours(PAGE, &dark, false).0, rgb(0, 0, 255));
    assert_eq!(colours(PAGE, &light, true).0, rgb(255, 0, 0));
}

#[test]
fn color_scheme_inherits_and_an_element_can_override_it() {
    let css = format!("body {{ color-scheme: dark }} {PICK}");
    assert_eq!(colours(PAGE, &css, false).0, rgb(0, 0, 255));
    let css = format!("body {{ color-scheme: dark }} p {{ color-scheme: light }} {PICK}");
    assert_eq!(colours(PAGE, &css, false).0, rgb(255, 0, 0));
}

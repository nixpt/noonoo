//! The widget gallery example (`examples/widgets.rs`) keeps working: every
//! widget has the role and name it claims, and the picture is valid SVG.

#[path = "../examples/widgets.rs"]
#[allow(dead_code)]
mod widgets;

#[test]
fn every_widget_has_its_role_and_name() {
    let gallery = widgets::render(None);
    assert_eq!(widgets::mismatches(&gallery), Vec::<String>::new());
    assert_eq!(gallery.widgets.len(), widgets::EXPECTED.len());
}

#[test]
fn states_and_values_reach_the_tree() {
    let gallery = widgets::render(None);
    let seen = |name: &str| {
        gallery
            .widgets
            .iter()
            .find(|seen| seen.widget == name)
            .unwrap_or_else(|| panic!("{name} missing"))
    };
    assert_eq!(seen("button-disabled").states, ["disabled"]);
    assert_eq!(seen("checkbox").states, ["checked"]);
    assert_eq!(seen("switch").states, ["checked"]);
    assert_eq!(seen("tab-selected").states, ["selected"]);
    assert!(seen("tab").states.is_empty());
    assert_eq!(seen("text-field").value.as_deref(), Some("Asha"));
    assert_eq!(seen("slider").value.as_deref(), Some("40"));
    assert_eq!(seen("progress").value.as_deref(), Some("70"));
}

#[test]
fn the_picture_is_valid_deterministic_svg() {
    let svg = widgets::render(None).svg;
    let doc = noonoo::xml::parse(&svg).expect("valid XML");
    assert_eq!(doc.get_elements_by_tag_name("svg").len(), 1);
    assert!(svg.contains(">Noonoo</text>"), "{svg}");
    assert_eq!(svg, widgets::render(None).svg);
}

#[test]
fn a_font_paints_glyph_outlines_instead_of_text() {
    let path = "/usr/share/fonts/TTF/DejaVuSans.ttf";
    let Ok(font) = std::fs::read(path) else {
        return;
    };
    let svg = widgets::render(Some(&font)).svg;
    noonoo::xml::parse(&svg).expect("valid XML");
    assert!(!svg.contains("<text"), "text should be outlines");
    assert!(svg.contains("<path"), "{svg}");
    assert_eq!(
        widgets::mismatches(&widgets::render(Some(&font))),
        Vec::<String>::new()
    );
}

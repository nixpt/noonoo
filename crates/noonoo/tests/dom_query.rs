//! `Document`'s own query methods against `noonoo::query`, the full engine:
//! whatever both accept, they answer alike.

use noonoo::dom::SelectorError;

const HTML: &str = r#"<div data-widget="a" class="card wide" id="one" lang="en-US">x</div>
<div data-widget="" title="Hello World" lang="en">y</div>
<input type="CheckBox" name="a.b#c d" checked>
<p data-x="A" rel="NOFOLLOW">z</p>
<svg viewBox="0 0 1 1"><rect data-widget="a"/></svg>"#;

const SELECTORS: &[&str] = &[
    "[data-widget]",
    "[DATA-WIDGET]",
    "div[data-widget]",
    "[data-widget=a]",
    "[data-widget = 'a' ]",
    "[data-widget=\"\"]",
    "[title~=World]",
    "[title~=\"\"]",
    "[lang|=en]",
    "[title^=He]",
    "[title$=ld]",
    "[title*=\"lo W\"]",
    "[title^=\"\"]",
    "[title$=\"\"]",
    "[title*=\"\"]",
    "[type=checkbox]",
    "input[type=checkbox][checked]",
    "[name=\"a.b#c d\"]",
    "[data-x=a]",
    "[rel=nofollow]",
    "[viewBox]",
    "[viewbox]",
    "div.card[data-widget=a]#one",
    "[data-widget].wide",
    "#one[lang]",
    ".card[lang].wide",
    "span[data-widget]",
];

#[test]
fn attribute_selectors_agree_with_the_full_engine() {
    let engine = noonoo::engine::Engine::from_html(HTML);
    let doc = engine.dom();
    for &selector in SELECTORS {
        let own = doc.query_selector_all(selector).expect(selector);
        let full = noonoo::query::query_selector_all(doc, selector).expect(selector);
        assert_eq!(own, full, "{selector}");
        assert_eq!(
            doc.query_selector(selector).expect(selector),
            full.first().copied(),
            "{selector}"
        );
    }
    let widgets = doc.query_selector_all("[data-widget]").unwrap();
    assert_eq!(widgets.len(), 3);
}

#[test]
fn what_the_dom_cannot_read_is_still_refused() {
    let engine = noonoo::engine::Engine::from_html(HTML);
    for selector in [
        "[",
        "[]",
        "[a",
        "[a=]",
        "[a=1]",
        "[a='x]",
        "[a b]",
        "[a]b",
        "div [a]",
        "[a] p",
        "[a],p",
        "[a]:hover",
        "#x[a]#y",
    ] {
        assert_eq!(
            engine.dom().query_selector_all(selector),
            Err(SelectorError::Unsupported(selector.into())),
        );
    }
}

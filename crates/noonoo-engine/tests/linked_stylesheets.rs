//! `<link rel=stylesheet>` and `@import`, loaded through the host's loader
//! and applied in document order.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use noonoo_css::value::Color;
use noonoo_engine::Engine;
use noonoo_geometry::Size;
use noonoo_net::{Completion, LoadError, Loader, Request};
use noonoo_style::Styles;

const BASE: &str = "http://h/dir/";

/// A loader over an in-memory site. With `hold`, requests wait until the
/// test releases them (in any order).
#[derive(Clone, Default)]
struct Site {
    files: Arc<Mutex<HashMap<String, String>>>,
    asked: Arc<Mutex<Vec<String>>>,
    held: Arc<Mutex<Vec<(Request, Completion)>>>,
    hold: bool,
}

impl Site {
    fn with(files: &[(&str, &str)]) -> Self {
        let site = Site::default();
        for (url, body) in files {
            site.files
                .lock()
                .unwrap()
                .insert((*url).to_owned(), (*body).to_owned());
        }
        site
    }

    fn holding(files: &[(&str, &str)]) -> Self {
        Site {
            hold: true,
            ..Site::with(files)
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn answer(&self, request: Request, completion: Completion) {
        let body = self.files.lock().unwrap().get(&request.url).cloned();
        completion.complete(match body {
            Some(body) => Ok(body.into_bytes()),
            None => Err(LoadError::Io("404".into())),
        });
    }

    /// Answer the held request for `url`.
    fn release(&self, url: &str) {
        let mut held = self.held.lock().unwrap();
        let at = held.iter().position(|(r, _)| r.url == url).unwrap();
        let (request, completion) = held.remove(at);
        drop(held);
        self.answer(request, completion);
    }
}

impl Loader for Site {
    fn start(&self, request: Request, completion: Completion) {
        self.asked.lock().unwrap().push(request.url.clone());
        if self.hold {
            self.held.lock().unwrap().push((request, completion));
        } else {
            self.answer(request, completion);
        }
    }
}

fn page(html: &str, site: &Site) -> Engine {
    let mut engine = Engine::from_html(html);
    engine.set_base_url(BASE);
    engine.set_loader(site.clone());
    engine
}

/// Load everything, answering as requests come, until nothing is pending.
fn settle(engine: &mut Engine) {
    engine.load_resources();
    for _ in 0..40 {
        if engine.poll_resources() {
            engine.load_resources();
        }
    }
}

fn color(engine: &Engine, id: &str) -> Color {
    let styles = engine.compute_styles_for(Size::new(800.0, 600.0));
    styles
        .get(engine.dom().get_element_by_id(id).unwrap())
        .unwrap()
        .color
}

fn background(engine: &Engine, id: &str) -> Color {
    let styles = engine.compute_styles_for(Size::new(800.0, 600.0));
    styles
        .get(engine.dom().get_element_by_id(id).unwrap())
        .unwrap()
        .background_color
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b, a: 255 }
}

const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 255,
};

#[test]
fn a_linked_stylesheet_is_loaded_through_the_loader_and_applied() {
    let site = Site::with(&[("http://h/dir/s.css", "p { color: #ff0000 }")]);
    let mut engine = page(
        r#"<link rel="stylesheet" href="s.css"><p id="a">x</p>"#,
        &site,
    );
    assert_eq!(engine.load_resources(), 1);
    assert_eq!(site.asked(), ["http://h/dir/s.css"]);
    assert!(engine.poll_resources(), "a sheet arriving is a change");
    assert_eq!(color(&engine, "a"), RED);
}

#[test]
fn without_a_loader_nothing_is_fetched() {
    let mut engine = Engine::from_html(r#"<link rel="stylesheet" href="s.css"><p id="a">x</p>"#);
    assert_eq!(engine.load_resources(), 0);
    assert!(!engine.poll_resources());
}

#[test]
fn a_late_sheet_asks_for_a_restyle_and_the_restyle_shows_it() {
    let site = Site::holding(&[("http://h/dir/s.css", "p { color: #ff0000 }")]);
    let mut engine = page(
        r#"<link rel="stylesheet" href="s.css"><p id="a">x</p>"#,
        &site,
    );
    let view = Size::new(800.0, 600.0);
    let mut styles = Styles::default();
    engine.load_resources();
    engine.restyle(&mut styles, view, Default::default());
    let node = engine.dom().get_element_by_id("a").unwrap();
    assert_ne!(styles.get(node).unwrap().color, RED);
    assert!(!engine.poll_resources(), "nothing has arrived yet");
    site.release("http://h/dir/s.css");
    assert!(engine.poll_resources());
    engine.restyle(&mut styles, view, Default::default());
    assert_eq!(styles.get(node).unwrap().color, RED);
}

#[test]
fn cascade_order_is_document_order_not_arrival_order() {
    let html = r#"<link rel="stylesheet" href="a.css"><style>p { color: #0000ff }</style><link rel="stylesheet" href="b.css"><p id="a">x</p>"#;
    let files = [
        ("http://h/dir/a.css", "p { color: #ff0000 }"),
        ("http://h/dir/b.css", "p { color: #00ff00 }"),
    ];
    for order in [["a.css", "b.css"], ["b.css", "a.css"]] {
        let site = Site::holding(&files);
        let mut engine = page(html, &site);
        engine.load_resources();
        for name in order {
            site.release(&format!("http://h/dir/{name}"));
            engine.poll_resources();
        }
        // b.css is last in the document, so it wins however it arrived.
        assert_eq!(color(&engine, "a"), rgb(0, 255, 0), "{order:?}");
    }
    // With only the first sheet in, the inline style outranks it.
    let site = Site::holding(&files);
    let mut engine = page(html, &site);
    engine.load_resources();
    site.release("http://h/dir/a.css");
    engine.poll_resources();
    assert_eq!(color(&engine, "a"), rgb(0, 0, 255));
}

#[test]
fn links_that_are_not_screen_stylesheets_are_not_fetched() {
    let site = Site::with(&[]);
    let mut engine = page(
        r#"<link rel="stylesheet" href="print.css" media="print">
           <link rel="stylesheet" href="off.css" disabled>
           <link rel="stylesheet" href="text.css" type="text/plain">
           <link rel="alternate stylesheet" href="alt.css" title="Dark">
           <link rel="stylesheet alternate" href="alt2.css">
           <link rel="preload" href="pre.css" as="style">
           <link rel="icon" href="i.png">
           <link rel="stylesheet" href="">"#,
        &site,
    );
    assert_eq!(engine.load_resources(), 0);
    assert!(site.asked().is_empty(), "{:?}", site.asked());
}

#[test]
fn screen_all_and_conditional_media_are_fetched_and_honoured() {
    let site = Site::with(&[
        ("http://h/dir/screen.css", "p { color: #ff0000 }"),
        ("http://h/dir/narrow.css", "p { background: #00ff00 }"),
        ("http://h/dir/css.css", "i { color: #0000ff }"),
    ]);
    let mut engine = page(
        r#"<link rel="STYLESHEET" href="screen.css" media="screen">
           <link rel="stylesheet" href="narrow.css" media="(max-width: 100px)">
           <link rel="stylesheet" href="css.css" type="text/css; charset=utf-8" media="all">
           <p id="a">x</p>"#,
        &site,
    );
    settle(&mut engine);
    assert_eq!(site.asked().len(), 3);
    assert_eq!(color(&engine, "a"), RED);
    // 800 px wide: the narrow sheet does not apply.
    assert_eq!(background(&engine, "a"), Color::TRANSPARENT);
}

#[test]
fn a_failed_load_leaves_the_page_as_it_was() {
    let site = Site::with(&[]);
    let mut engine = page(
        r#"<link rel="stylesheet" href="gone.css"><p id="a">x</p>"#,
        &site,
    );
    engine.load_resources();
    assert!(!engine.poll_resources(), "a 404 changes nothing");
    assert_eq!(color(&engine, "a"), Color::BLACK);
}

#[test]
fn import_resolves_against_the_sheet_and_applies_before_its_own_rules() {
    let site = Site::with(&[
        (
            "http://h/dir/css/s.css",
            "@import \"b.css\";\n@import url(c.css) screen;\n@import url(\"d.css\") print;\np { color: #ff0000 }",
        ),
        ("http://h/dir/css/b.css", "p { color: #0000ff }"),
        ("http://h/dir/css/c.css", "p { background: #00ff00 }"),
        ("http://h/dir/css/d.css", "p { background: #ff00ff }"),
    ]);
    let mut engine = page(
        r#"<link rel="stylesheet" href="css/s.css"><p id="a">x</p>"#,
        &site,
    );
    settle(&mut engine);
    // b.css (imported) is overridden by s.css's own rule.
    assert_eq!(color(&engine, "a"), RED);
    assert_eq!(background(&engine, "a"), rgb(0, 255, 0));
    // The print import was never fetched.
    assert!(!site.asked().iter().any(|u| u.ends_with("d.css")));
}

#[test]
fn an_import_after_other_rules_is_ignored() {
    let site = Site::with(&[
        (
            "http://h/dir/s.css",
            "p { color: #ff0000 } @import \"b.css\";",
        ),
        ("http://h/dir/b.css", "p { color: #0000ff }"),
    ]);
    let mut engine = page(
        r#"<link rel="stylesheet" href="s.css"><p id="a">x</p>"#,
        &site,
    );
    settle(&mut engine);
    assert_eq!(site.asked(), ["http://h/dir/s.css"]);
}

#[test]
fn import_cycles_and_deep_chains_terminate() {
    let site = Site::with(&[
        (
            "http://h/dir/a.css",
            "@import \"b.css\"; p { color: #ff0000 }",
        ),
        (
            "http://h/dir/b.css",
            "@import \"a.css\"; i { color: #0000ff }",
        ),
    ]);
    let mut engine = page(
        r#"<link rel="stylesheet" href="a.css"><p id="a">x</p>"#,
        &site,
    );
    settle(&mut engine);
    assert_eq!(site.asked(), ["http://h/dir/a.css", "http://h/dir/b.css"]);
    assert_eq!(color(&engine, "a"), RED);

    let mut files = Vec::new();
    for n in 0..30 {
        files.push((
            format!("http://h/dir/c{n}.css"),
            format!("@import \"c{}.css\"; p {{ color: #ff0000 }}", n + 1),
        ));
    }
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(u, b)| (u.as_str(), b.as_str()))
        .collect();
    let site = Site::with(&refs);
    let mut engine = page(
        r#"<link rel="stylesheet" href="c0.css"><p id="a">x</p>"#,
        &site,
    );
    settle(&mut engine);
    let asked = site.asked().len();
    assert!(
        (2..=12).contains(&asked),
        "the depth limit stopped it at {asked}"
    );
}

#[test]
fn url_in_a_fetched_sheet_resolves_against_the_sheet() {
    let site = Site::with(&[(
        "http://h/dir/css/s.css",
        "@font-face { font-family: F; src: url(f.ttf) }\n@font-face { font-family: G; src: url(\"../g.ttf\") }\n@font-face { font-family: H; src: url(http://o/h.ttf) }",
    )]);
    let mut engine = page(r#"<link rel="stylesheet" href="css/s.css">"#, &site);
    settle(&mut engine);
    let faces = engine.font_faces();
    let src = |family: &str| {
        faces
            .iter()
            .find(|f| f.family == family)
            .map(|f| f.src.clone())
    };
    assert_eq!(src("F"), Some(vec!["http://h/dir/css/f.ttf".to_owned()]));
    assert_eq!(src("G"), Some(vec!["http://h/dir/g.ttf".to_owned()]));
    assert_eq!(src("H"), Some(vec!["http://o/h.ttf".to_owned()]));
}

#[test]
fn url_in_an_inline_style_resolves_against_the_document() {
    let site = Site::with(&[]);
    let engine = page(
        "<style>@font-face { font-family: F; src: url(f.ttf) }</style>",
        &site,
    );
    assert_eq!(engine.font_faces()[0].src, ["http://h/dir/f.ttf"]);
}

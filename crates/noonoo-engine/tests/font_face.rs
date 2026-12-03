//! `@font-face`: faces are fetched through the host's loader and handed to
//! the host to register, under the declared family, weight and style.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use noonoo_engine::{Engine, FontData};
use noonoo_net::{Completion, LoadError, Loader, Request};

const BASE: &str = "http://h/dir/";
const FONT: &[u8] = include_bytes!("fixtures/mini.ttf");

#[derive(Clone, Default)]
struct Site {
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    asked: Arc<Mutex<Vec<String>>>,
    held: Arc<Mutex<Vec<(Request, Completion)>>>,
    hold: bool,
}

impl Site {
    fn with(files: &[(&str, &[u8])]) -> Self {
        let site = Site::default();
        for (url, body) in files {
            site.files
                .lock()
                .unwrap()
                .insert((*url).to_owned(), body.to_vec());
        }
        site
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
    fn answer(&self, request: Request, completion: Completion) {
        let body = self.files.lock().unwrap().get(&request.url).cloned();
        completion.complete(body.ok_or_else(|| LoadError::Io("404".into())));
    }
    fn release_all(&self) {
        let held: Vec<_> = self.held.lock().unwrap().drain(..).collect();
        for (request, completion) in held {
            self.answer(request, completion);
        }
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

fn settle(engine: &mut Engine) {
    engine.load_resources();
    for _ in 0..20 {
        if engine.poll_resources() {
            engine.load_resources();
        }
    }
}

fn family(engine: &Engine) -> Vec<(String, u16, bool)> {
    engine
        .loaded_fonts()
        .iter()
        .map(|f| (f.family.clone(), f.weight, f.italic))
        .collect()
}

#[test]
fn a_face_is_fetched_and_registered_under_its_descriptors() {
    let site = Site::with(&[("http://h/dir/f/a.ttf", FONT)]);
    let mut engine = page(
        "<style>@font-face { font-family: Demo; src: url(f/a.ttf); font-weight: 700; font-style: italic }</style><p>x</p>",
        &site,
    );
    settle(&mut engine);
    assert_eq!(family(&engine), vec![("Demo".to_owned(), 700, true)]);
    let FontData::Bytes(bytes) = &engine.loaded_fonts()[0].data else {
        panic!("bytes expected");
    };
    assert_eq!(&bytes[..], FONT);
}

#[test]
fn a_late_face_reports_a_change_and_text_uses_fallback_until_then() {
    let mut site = Site::with(&[("http://h/dir/a.ttf", FONT)]);
    site.hold = true;
    let mut engine = page(
        "<style>@font-face { font-family: Demo; src: url(a.ttf) }</style><p>x</p>",
        &site,
    );
    engine.load_resources();
    assert!(!engine.poll_resources());
    assert!(engine.loaded_fonts().is_empty());
    site.release_all();
    assert!(engine.poll_resources(), "the host must relayout");
    assert_eq!(engine.loaded_fonts().len(), 1);
}

#[test]
fn unsupported_formats_are_skipped_without_a_fetch() {
    let site = Site::with(&[("http://h/dir/b.ttf", FONT)]);
    let mut engine = page(
        "<style>@font-face { font-family: D; src: url(a.woff2) format(\"woff2\"), url(a.woff) format(\"woff\"), url(b.ttf) format(\"truetype\") }</style>",
        &site,
    );
    settle(&mut engine);
    assert_eq!(site.asked(), vec!["http://h/dir/b.ttf".to_owned()]);
    assert_eq!(engine.loaded_fonts().len(), 1);
}

#[test]
fn a_src_that_fails_or_is_not_a_font_falls_to_the_next() {
    let site = Site::with(&[
        ("http://h/dir/junk.ttf", b"not a font"),
        ("http://h/dir/ok.ttf", FONT),
    ]);
    let mut engine = page(
        "<style>@font-face { font-family: D; src: url(missing.ttf), url(junk.ttf), url(ok.ttf) }</style>",
        &site,
    );
    settle(&mut engine);
    assert_eq!(engine.loaded_fonts().len(), 1);
    assert_eq!(site.asked().len(), 3);
}

#[test]
fn local_resolves_through_the_host_and_fetches_nothing() {
    let site = Site::with(&[("http://h/dir/a.ttf", FONT)]);
    let mut engine = page(
        "<style>@font-face { font-family: D; src: local(\"Host Face\"), url(a.ttf) }</style>",
        &site,
    );
    engine.set_local_fonts(|name| name == "Host Face");
    settle(&mut engine);
    assert!(site.asked().is_empty());
    assert_eq!(
        engine.loaded_fonts()[0].data,
        FontData::Local("Host Face".to_owned())
    );
}

#[test]
fn a_local_name_the_host_lacks_falls_to_the_url() {
    let site = Site::with(&[("http://h/dir/a.ttf", FONT)]);
    let mut engine = page(
        "<style>@font-face { font-family: D; src: local(Nope), url(a.ttf) }</style>",
        &site,
    );
    engine.set_local_fonts(|_| false);
    settle(&mut engine);
    assert!(matches!(engine.loaded_fonts()[0].data, FontData::Bytes(_)));
}

#[test]
fn a_face_from_a_linked_sheet_resolves_against_that_sheet() {
    let site = Site::with(&[
        (
            "http://h/dir/css/s.css",
            b"@font-face { font-family: L; src: url(../fonts/l.ttf) }",
        ),
        ("http://h/dir/fonts/l.ttf", FONT),
    ]);
    let mut engine = page("<link rel=stylesheet href=css/s.css><p>x</p>", &site);
    settle(&mut engine);
    assert_eq!(family(&engine), vec![("L".to_owned(), 400, false)]);
}

#[test]
fn each_face_is_fetched_once_and_the_count_is_capped() {
    let site = Site::with(&[("http://h/dir/a.ttf", FONT)]);
    let mut css = String::from("@font-face { font-family: D; src: url(a.ttf) }");
    for i in 0..100 {
        css.push_str(&format!(
            "@font-face {{ font-family: F{i}; src: url(a.ttf) }}"
        ));
    }
    let mut engine = page(&format!("<style>{css}</style>"), &site);
    settle(&mut engine);
    settle(&mut engine);
    assert!(engine.loaded_fonts().len() <= 64);
    assert!(!engine.loaded_fonts().is_empty());
    let asked = site.asked().len();
    settle(&mut engine);
    assert_eq!(site.asked().len(), asked, "no re-fetch");
}

#[test]
fn no_loader_means_no_faces() {
    let mut engine =
        Engine::from_html("<style>@font-face { font-family: D; src: url(a.ttf) }</style>");
    assert_eq!(engine.load_resources(), 0);
    assert!(engine.loaded_fonts().is_empty());
}

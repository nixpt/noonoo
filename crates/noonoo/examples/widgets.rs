//! A widget gallery: common controls in plain HTML and CSS, painted to an SVG
//! picture, each checked against the accessibility tree. Run with:
//!
//! ```sh
//! cargo run -p noonoo --example widgets -- widgets.svg
//! ```
//!
//! Add `--font <file.ttf>` to paint text as that font's glyph outlines.
//! Without a path the picture is not written; the table of widgets is printed
//! either way. Each widget carries `data-widget="<name>"` and the role and name
//! assistive technology should see; the example fails if the tree disagrees.

use noonoo::a11y::{A11yTree, Role};
use noonoo::engine::Engine;
use noonoo::geometry::Size;
use noonoo::layout::MetricShaper;
use noonoo::svg::{WriteOptions, to_svg};

/// The gallery page. Everything is inline, so the example needs no files.
pub const PAGE: &str = r##"<!doctype html>
<html><head><style>
  body { margin: 0; padding: 24px; background: #f4f5f7; color: #1d2330;
         font-family: sans-serif; font-size: 14px }
  h1 { font-size: 22px; margin: 0 0 16px }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 16px }
  .cell { background: #ffffff; border: 1px solid #d6d9e0; border-radius: 8px; padding: 14px }
  .cell h2 { font-size: 13px; color: #5a6275; margin: 0 0 10px; text-transform: uppercase }
  button { background: #2f5bd3; color: #ffffff; border: 0; border-radius: 6px;
           padding: 8px 14px; margin-right: 8px }
  button.ghost { background: #ffffff; color: #2f5bd3; border: 1px solid #2f5bd3 }
  button:disabled { background: #c3c8d4; color: #ffffff }
  .switch { width: 44px; height: 24px; border-radius: 12px; background: #2f5bd3; padding: 0 }
  .switch span { display: block; width: 20px; height: 20px; margin: 2px 2px 2px 22px;
                 border-radius: 10px; background: #ffffff }
  label { display: block; margin-bottom: 6px }
  input[type=checkbox], input[type=radio] { appearance: none; width: 16px; height: 16px;
           border: 2px solid #8a92a6; background: #ffffff; margin: 0 8px 0 0; vertical-align: middle }
  input[type=checkbox] { border-radius: 4px }
  input[type=radio] { border-radius: 8px }
  input[type=checkbox][checked] { background: #2f5bd3; border-color: #2f5bd3 }
  input[type=radio][checked] { border: 5px solid #2f5bd3 }
  input[type=range] { appearance: none; width: 180px; height: 6px; border-radius: 3px; padding: 0;
           border: 0; background: linear-gradient(to right, #2f5bd3 40%, #e2e5ec 40%); color: transparent }
  input[type=text] { border: 1px solid #b7bdca; border-radius: 4px; padding: 6px; width: 180px;
                     margin-bottom: 10px }
  .track { height: 8px; background: #e2e5ec; border-radius: 4px }
  .fill { height: 8px; width: 70%; background: #2a9d67; border-radius: 4px }
  [role=tablist] { display: flex; border-bottom: 1px solid #d6d9e0 }
  [role=tab] { padding: 6px 12px; color: #5a6275 }
  [role=tab][aria-selected=true] { color: #2f5bd3; border-bottom: 2px solid #2f5bd3 }
  [role=tabpanel] { padding: 10px 0 0 }
  article { border-left: 4px solid #2f5bd3; padding-left: 10px }
  article h3 { margin: 0 0 4px; font-size: 15px }
  table { border-collapse: collapse; width: 100% }
  th, td { border-bottom: 1px solid #e2e5ec; padding: 4px 6px; text-align: left }
  [role=dialog] { background: #ffffff; border: 1px solid #b7bdca; border-radius: 8px;
                  padding: 12px; box-shadow: 0 4px 12px rgba(0,0,0,0.15) }
  [role=status] { background: #1d2330; color: #ffffff; border-radius: 6px; padding: 8px 12px }
</style></head>
<body>
<h1>Noonoo widgets</h1>
<div class="grid">

  <div class="cell"><h2>Buttons</h2>
    <button data-widget="button">Save</button>
    <button class="ghost" data-widget="button-secondary">Cancel</button>
    <button disabled data-widget="button-disabled">Publish</button>
  </div>

  <div class="cell"><h2>Toggles</h2>
    <label><input type="checkbox" checked data-widget="checkbox"> Email me updates</label>
    <label><input type="radio" name="size" checked data-widget="radio"> Large</label>
    <button class="switch" role="switch" aria-checked="true" aria-label="Wi-Fi"
            data-widget="switch"><span></span></button>
  </div>

  <div class="cell"><h2>Fields</h2>
    <label for="who">Display name</label>
    <input type="text" id="who" value="Asha" data-widget="text-field">
    <label for="vol">Volume</label>
    <input type="range" id="vol" min="0" max="100" value="40" data-widget="slider">
  </div>

  <div class="cell"><h2>Progress</h2>
    <div role="progressbar" aria-label="Upload" aria-valuemin="0" aria-valuemax="100"
         aria-valuenow="70" class="track" data-widget="progress"><div class="fill"></div></div>
    <div role="status" aria-label="Notifications" data-widget="toast" style="margin-top:12px">Saved 3 files</div>
  </div>

  <div class="cell"><h2>Tabs</h2>
    <div role="tablist" aria-label="Settings" data-widget="tabs">
      <div role="tab" aria-selected="true" data-widget="tab-selected">General</div>
      <div role="tab" aria-selected="false" data-widget="tab">Sound</div>
      <div role="tab" aria-selected="false">Display</div>
    </div>
    <div role="tabpanel" aria-label="General" data-widget="tab-panel">Language: English</div>
  </div>

  <div class="cell"><h2>Card</h2>
    <article aria-label="Release notes" data-widget="card">
      <h3>Release notes</h3>
      <p>Offscreen rendering, PNG output and faster layout.</p>
    </article>
  </div>

  <div class="cell"><h2>Table</h2>
    <table aria-label="Builds" data-widget="table">
      <thead><tr><th>Target</th><th>Status</th></tr></thead>
      <tbody><tr><td>linux</td><td>passed</td></tr><tr><td>macos</td><td>passed</td></tr></tbody>
    </table>
  </div>

  <div class="cell"><h2>Dialog</h2>
    <div role="dialog" aria-label="Delete file?" data-widget="dialog">
      <p>This cannot be undone.</p>
      <button data-widget="dialog-confirm">Delete</button>
      <button class="ghost">Keep</button>
    </div>
  </div>

</div>
</body></html>"##;

/// What each widget should be to assistive technology:
/// (`data-widget`, role, accessible name).
pub const EXPECTED: &[(&str, Role, &str)] = &[
    ("button", Role::Button, "Save"),
    ("button-secondary", Role::Button, "Cancel"),
    ("button-disabled", Role::Button, "Publish"),
    ("checkbox", Role::CheckBox, "Email me updates"),
    ("radio", Role::RadioButton, "Large"),
    ("switch", Role::Switch, "Wi-Fi"),
    ("text-field", Role::TextBox, "Display name"),
    ("slider", Role::Slider, "Volume"),
    ("progress", Role::ProgressBar, "Upload"),
    ("toast", Role::Status, "Notifications"),
    ("tabs", Role::TabList, "Settings"),
    ("tab-selected", Role::Tab, "General"),
    ("tab", Role::Tab, "Sound"),
    ("tab-panel", Role::TabPanel, "General"),
    ("card", Role::Article, "Release notes"),
    ("table", Role::Table, "Builds"),
    ("dialog", Role::Dialog, "Delete file?"),
    ("dialog-confirm", Role::Button, "Delete"),
];

/// One widget as the accessibility tree sees it.
#[derive(Debug)]
pub struct Seen {
    /// The `data-widget` name.
    pub widget: String,
    /// The role in the tree.
    pub role: Role,
    /// The accessible name.
    pub name: String,
    /// The value, for controls that have one.
    pub value: Option<String>,
    /// Disabled, checked or selected, in words.
    pub states: Vec<&'static str>,
}

/// The rendered gallery.
pub struct Gallery {
    /// The picture.
    pub svg: String,
    /// Every widget, in document order.
    pub widgets: Vec<Seen>,
}

/// Lay out and paint the gallery, and read each widget out of the a11y tree.
///
/// With `font` (TrueType or OpenType bytes), text is shaped with that face and
/// painted as glyph outlines, so the picture looks the same in every viewer.
/// Without it, text is laid out by fixed metrics and written as SVG `<text>`,
/// which a viewer draws in its own font (spacing may then look off).
pub fn render(font: Option<&[u8]>) -> Gallery {
    let engine = Engine::from_html(PAGE);
    let viewport = Size::new(800.0, 600.0);
    let styles = engine.compute_styles_for(viewport);

    let parsed = font.map(|bytes| noonoo::ttf::Font::parse(bytes).expect("a TrueType font"));
    let mut set = noonoo::ttf::FontSet::new();
    if let Some(face) = &parsed {
        // The empty family matches every request: one face for the whole page.
        set.add(String::new(), 400, false, face);
    }
    let (list, layout) = if parsed.is_some() {
        let shaper = noonoo::ttf::FontSetShaper::new(&set);
        let glyphs = noonoo::ttf::OutlineGlyphs::new(&set);
        (
            engine.paint_with(viewport, &shaper, &glyphs),
            engine.layout(viewport, &shaper),
        )
    } else {
        (
            engine.paint(viewport, &MetricShaper),
            engine.layout(viewport, &MetricShaper),
        )
    };
    let tree = noonoo::a11y::build_in(engine.dom(), &styles, Some(&layout), None);

    // The picture is as tall as the page's content.
    let height = layout
        .boxes()
        .iter()
        .map(|b| b.rect.y + b.rect.height + b.margin.bottom)
        .fold(viewport.height, f32::max);
    let svg = to_svg(
        &list,
        Size::new(viewport.width, height.ceil()),
        &WriteOptions::default(),
    );

    Gallery {
        svg,
        widgets: widgets(&engine, &tree),
    }
}

fn widgets(engine: &Engine, tree: &A11yTree) -> Vec<Seen> {
    let doc = engine.dom();
    let nodes = noonoo_query::query_selector_all(doc, "[data-widget]").unwrap_or_default();
    nodes
        .into_iter()
        .map(|node| {
            let widget = doc
                .element(node)
                .and_then(|e| e.attr("data-widget"))
                .unwrap_or_default()
                .to_owned();
            match tree.find(node) {
                Some(seen) => {
                    let mut states = Vec::new();
                    if seen.states.disabled {
                        states.push("disabled");
                    }
                    if seen.states.selected {
                        states.push("selected");
                    }
                    if let Some(checked) = seen.states.checked {
                        states.push(match checked.as_str() {
                            "true" => "checked",
                            "mixed" => "mixed",
                            _ => "unchecked",
                        });
                    }
                    Seen {
                        widget,
                        role: seen.role,
                        name: seen.name.clone(),
                        value: seen.value.clone(),
                        states,
                    }
                }
                None => Seen {
                    widget,
                    role: Role::Generic,
                    name: String::from("(not in the tree)"),
                    value: None,
                    states: Vec::new(),
                },
            }
        })
        .collect()
}

/// Every widget whose role or name differs from [`EXPECTED`], as messages.
pub fn mismatches(gallery: &Gallery) -> Vec<String> {
    let mut out = Vec::new();
    for &(widget, role, name) in EXPECTED {
        match gallery.widgets.iter().find(|seen| seen.widget == widget) {
            None => out.push(format!("{widget}: not on the page")),
            Some(seen) if seen.role != role || seen.name != name => out.push(format!(
                "{widget}: expected {} {name:?}, saw {} {:?}",
                role.as_str(),
                seen.role.as_str(),
                seen.name
            )),
            Some(_) => {}
        }
    }
    out
}

#[allow(dead_code)] // the gallery test includes this file without calling main
fn main() {
    // Arguments: [picture.svg] [--font path.ttf]
    let mut args = std::env::args().skip(1);
    let (mut out, mut font) = (None, None);
    while let Some(arg) = args.next() {
        if arg == "--font" {
            let path = args.next().expect("--font takes a path");
            font = Some(std::fs::read(&path).expect("read the font"));
        } else {
            out = Some(arg);
        }
    }
    let gallery = render(font.as_deref());
    println!("{:<18} {:<16} {:<20} state", "widget", "role", "name");
    for seen in &gallery.widgets {
        let mut state = seen.states.join(", ");
        if let Some(value) = &seen.value {
            if !state.is_empty() {
                state.push_str(", ");
            }
            state.push_str(&format!("value {value}"));
        }
        println!(
            "{:<18} {:<16} {:<20} {state}",
            seen.widget,
            seen.role.as_str(),
            seen.name
        );
    }

    if let Some(path) = out {
        std::fs::write(&path, &gallery.svg).expect("write the picture");
        println!("\npicture: {path} ({} bytes)", gallery.svg.len());
    }

    let wrong = mismatches(&gallery);
    if !wrong.is_empty() {
        for line in &wrong {
            eprintln!("a11y: {line}");
        }
        std::process::exit(1);
    }
}

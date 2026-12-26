//! Scenes: a small app built from several documents in one window, driven by
//! synthetic input, one picture per step. Run with:
//!
//! ```sh
//! cargo run -p noonoo --example scenes -- out/ [--font DejaVuSans.ttf]
//! ```
//!
//! The window holds a chrome bar, a scrolling list of files and, once a file's
//! Delete button is clicked, a modal dialog on its own layer. Each step prints
//! what happened (hover, scroll, click, focus, a key) and, given a directory,
//! writes the composed window as `NN-step.svg`. The run fails if a step does
//! not do what it says.

use std::cell::RefCell;

use noonoo::dom::NodeId;
use noonoo::engine::Engine;
use noonoo::events::{
    ElementState, Event, EventPhase, FnListener, KeyEvent, Modifiers, MouseButton, PointerEvent,
    Propagation,
};
use noonoo::geometry::{Point, Rect, Size};
use noonoo::layout::MetricShaper;
use noonoo::paint::{Command, CommandList};
use noonoo::shell::Host;
use noonoo::svg::{WriteOptions, to_svg};

/// The window size.
pub const WINDOW: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// The chrome bar's height.
const BAR: f32 = 48.0;

const CHROME: &str = r##"<!doctype html><html><head><style>
  body { margin: 0; background: #22335f; color: #ffffff; font-family: sans-serif; font-size: 14px }
  header { display: flex; align-items: center; height: 48px; padding: 0 16px }
  h1 { font-size: 16px; margin: 0; flex: 1 }
  button { background: #22335f; color: #ffffff; border: 1px solid #8fa3d9;
           border-radius: 6px; padding: 6px 12px; margin-left: 8px }
  button:hover { background: #3a4f8a }
</style></head><body>
<header role="banner"><h1>Files</h1>
  <button id="new">New</button><button id="settings">Settings</button></header>
</body></html>"##;

/// The list page: `rows` files, each with a Delete button.
fn list_page(rows: usize) -> String {
    let mut page = String::from(
        r##"<!doctype html><html><head><style>
  body { margin: 0; background: #f4f5f7; color: #1d2330; font-family: sans-serif; font-size: 14px }
  ul { list-style: none; margin: 0; padding: 8px 16px }
  li { display: flex; align-items: center; height: 40px; border-bottom: 1px solid #d6d9e0 }
  li span { flex: 1 }
  button { background: #ffffff; color: #b3261e; border: 1px solid #b3261e;
           border-radius: 6px; padding: 4px 10px }
</style></head><body><main aria-label="Files"><ul>"##,
    );
    for n in 1..=rows {
        page.push_str(&format!(
            r##"<li><span>report-{n:02}.txt</span><button id="delete-{n}" aria-label="Delete report-{n:02}.txt">Delete</button></li>"##
        ));
    }
    page.push_str("</ul></main></body></html>");
    page
}

/// The modal dialog: a backdrop over the whole window, a box in the middle.
fn dialog_page(file: &str) -> String {
    format!(
        r##"<!doctype html><html><head><style>
  body {{ margin: 0; background: rgba(15, 20, 35, 0.45); font-family: sans-serif; font-size: 14px }}
  [role=dialog] {{ width: 320px; margin: 120px auto 0; background: #ffffff; color: #1d2330;
                  border-radius: 10px; padding: 16px; box-shadow: 0 8px 24px rgba(0,0,0,0.3) }}
  h2 {{ font-size: 16px; margin: 0 0 8px }}
  p {{ margin: 0 0 16px }}
  button {{ border-radius: 6px; padding: 6px 14px; margin-right: 8px; border: 1px solid #2f5bd3;
           background: #ffffff; color: #2f5bd3 }}
  button:focus {{ background: #b3261e; border-color: #b3261e; color: #ffffff }}
</style></head><body>
<div role="dialog" aria-label="Delete {file}?">
  <h2>Delete {file}?</h2><p>This cannot be undone.</p>
  <button id="confirm">Delete</button><button id="keep">Keep</button>
</div></body></html>"##
    )
}

/// One step of the run.
pub struct Frame {
    /// A short name, used in the file name.
    pub name: &'static str,
    /// What the step did and what it saw.
    pub note: String,
    /// The composed window.
    pub svg: String,
}

/// What the whole run saw, for the test to hold it to.
pub struct Run {
    /// Every step, in order.
    pub frames: Vec<Frame>,
    /// The chrome's New button background before and while hovered.
    pub new_button: (String, String),
    /// How far the list scrolled after the wheel.
    pub list_scroll: f32,
    /// The element the click landed on (its `id`).
    pub clicked: String,
    /// The layer a point over the list routes to once the dialog is open.
    pub routed_under_dialog: Option<usize>,
    /// The dialog's layer index.
    pub dialog_layer: usize,
    /// The focused node's accessible name in the window's a11y tree.
    pub focused_name: String,
    /// Whether the window's a11y tree holds the dialog.
    pub dialog_in_tree: bool,
    /// The key and the element it reached.
    pub key: (String, String),
}

/// Compose every layer into one command list for the window: each layer
/// clipped to its rectangle and moved by its position less its scroll.
pub fn compose(host: &Host) -> CommandList {
    let mut out = Vec::new();
    for layer in host.layers() {
        let rect = layer.rect;
        let scroll = layer.scroll();
        out.push(Command::PushLayer {
            clip: Some(rect),
            alpha: 1.0,
        });
        out.push(Command::PushTransform {
            matrix: [1.0, 0.0, 0.0, 1.0, rect.x - scroll.x, rect.y - scroll.y],
        });
        out.extend(layer.commands().commands().iter().cloned());
        out.push(Command::PopTransform);
        out.push(Command::PopLayer);
    }
    CommandList(out)
}

fn picture(host: &Host) -> String {
    to_svg(&compose(host), WINDOW, &WriteOptions::default())
}

/// The window point at the centre of `id` in `layer`.
fn centre(host: &Host, layer: usize, id: &str) -> Point {
    let layer = host.layer(layer).expect("layer");
    let node = layer.engine().dom().get_element_by_id(id).expect(id);
    let rect = layer.layout().get(node).expect("laid out").rect;
    let scroll = layer.scroll();
    Point::new(
        layer.rect.x + rect.x - scroll.x + rect.width / 2.0,
        layer.rect.y + rect.y - scroll.y + rect.height / 2.0,
    )
}

fn element_id(host: &Host, layer: usize, node: NodeId) -> String {
    host.layer(layer)
        .and_then(|l| l.engine().dom().element(node))
        .and_then(|e| e.attr("id"))
        .unwrap_or("")
        .to_owned()
}

fn background(host: &Host, layer: usize, id: &str) -> String {
    let layer = host.layer(layer).expect("layer");
    let node = layer.engine().dom().get_element_by_id(id).expect(id);
    let c = layer.styles().get(node).expect("styled").background_color;
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn click(at: Point) -> Event {
    Event::Click(PointerEvent {
        x: f64::from(at.x),
        y: f64::from(at.y),
        button: MouseButton::Primary,
        state: ElementState::Released,
        modifiers: Modifiers::default(),
    })
}

/// Run the scene from start to end.
///
/// With `font` (TrueType or OpenType bytes), text is shaped with that face and
/// painted as glyph outlines; without it, by fixed metrics as SVG `<text>`.
pub fn run(font: Option<Vec<u8>>) -> Run {
    let mut host = Host::new(WINDOW);
    let shaper: Box<dyn noonoo::layout::Shaper> = match font {
        Some(bytes) => {
            // The host keeps its glyph painter for the whole run, so the font
            // lives as long as the program.
            let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            let face: &'static noonoo::ttf::Font = Box::leak(Box::new(
                noonoo::ttf::Font::parse(bytes).expect("a TrueType font"),
            ));
            let mut set = noonoo::ttf::FontSet::new();
            set.add(String::new(), 400, false, face);
            let set: &'static noonoo::ttf::FontSet<'static> = Box::leak(Box::new(set));
            host.set_glyphs(Box::new(noonoo::ttf::OutlineGlyphs::new(set)));
            Box::new(noonoo::ttf::FontSetShaper::new(set))
        }
        None => Box::new(MetricShaper),
    };
    let shaper = shaper.as_ref();
    let chrome = host.add_chrome(
        Engine::from_html(CHROME),
        Rect::new(0.0, 0.0, WINDOW.width, BAR),
    );
    let list = host.add_content(
        Engine::from_html(&list_page(24)),
        Rect::new(0.0, BAR, WINDOW.width, WINDOW.height - BAR),
    );
    host.layout(shaper);
    let mut frames = Vec::new();

    // 1. The window as it opens.
    frames.push(Frame {
        name: "open",
        note: format!(
            "{} layers; the list can scroll {} px",
            host.layers().len(),
            host.layer(list).unwrap().max_scroll_y()
        ),
        svg: picture(&host),
    });

    // 2. Hover the chrome's New button: `:hover` restyles it.
    let before = background(&host, chrome, "new");
    host.hover(centre(&host, chrome, "new"));
    host.layout(shaper);
    let during = background(&host, chrome, "new");
    frames.push(Frame {
        name: "hover",
        note: format!("New button background {before} -> {during}"),
        svg: picture(&host),
    });

    // 3. Wheel over the list: the content layer scrolls, the chrome stays.
    let over_list = Point::new(320.0, 200.0);
    host.hover(over_list);
    host.wheel(over_list, 240.0);
    host.layout(shaper);
    let list_scroll = host.layer(list).unwrap().scroll().y;
    frames.push(Frame {
        name: "scroll",
        note: format!("list scrolled to {list_scroll} px"),
        svg: picture(&host),
    });

    // 4. Click a Delete button now in view; the app opens a dialog layer
    //    over the whole window and moves focus to its Delete button.
    let target = centre(&host, list, "delete-8");
    let listener = FnListener(|_: NodeId, _: &Event, _: EventPhase| Propagation::Continue);
    let hit = host.dispatch_pointer(target, &click(target), &listener);
    let clicked = hit
        .map(|(layer, node)| element_id(&host, layer, node))
        .unwrap_or_default();
    let number: u32 = clicked
        .trim_start_matches("delete-")
        .parse()
        .unwrap_or_default();
    let file = format!("report-{number:02}.txt");
    let dialog = host.add_content(
        Engine::from_html(&dialog_page(&file)),
        Rect::new(0.0, 0.0, WINDOW.width, WINDOW.height),
    );
    host.layout(shaper);
    let confirm = host
        .layer(dialog)
        .unwrap()
        .engine()
        .dom()
        .get_element_by_id("confirm")
        .unwrap();
    host.set_focus(dialog, confirm);
    host.layout(shaper);
    let a11y = host.a11y();
    let focused_name = a11y
        .focus
        .and_then(|id| a11y.find_by_id(id))
        .map(|node| node.name.clone())
        .unwrap_or_default();
    let dialog_in_tree = a11y.root.children.iter().any(|layer| {
        fn has_dialog(node: &noonoo::a11y::A11yNode) -> bool {
            node.role == noonoo::a11y::Role::Dialog || node.children.iter().any(has_dialog)
        }
        has_dialog(layer)
    });
    frames.push(Frame {
        name: "dialog",
        note: format!("clicked #{clicked}; dialog on layer {dialog}; focus on {focused_name:?}"),
        svg: picture(&host),
    });

    // 5. The dialog is modal: a point over the list now routes to it.
    let routed_under_dialog = host.route(over_list);

    // 6. A key goes to the focused node, in the dialog's layer.
    let reached = RefCell::new(String::new());
    let key_listener = FnListener(|_: NodeId, event: &Event, phase: EventPhase| {
        if phase == EventPhase::Target
            && let Event::KeyDown(key) = event
        {
            *reached.borrow_mut() = key.key.clone();
        }
        Propagation::Continue
    });
    host.dispatch_key(
        &Event::KeyDown(KeyEvent {
            key: "Enter".into(),
            state: ElementState::Pressed,
            modifiers: Modifiers::default(),
        }),
        &key_listener,
    );
    let key_target = host
        .focus()
        .map(|(layer, node)| element_id(&host, layer, node))
        .unwrap_or_default();
    let key = (reached.borrow().clone(), key_target);
    frames.push(Frame {
        name: "key",
        note: format!(
            "a point over the list routes to layer {routed_under_dialog:?}; {} reached #{}",
            key.0, key.1
        ),
        svg: picture(&host),
    });

    Run {
        frames,
        new_button: (before, during),
        list_scroll,
        clicked,
        routed_under_dialog,
        dialog_layer: dialog,
        focused_name,
        dialog_in_tree,
        key,
    }
}

#[allow(dead_code)] // the scenes test includes this file without calling main
fn main() {
    // Arguments: [out-dir] [--font path.ttf]
    let mut args = std::env::args().skip(1);
    let (mut out, mut font) = (None, None);
    while let Some(arg) = args.next() {
        if arg == "--font" {
            let path = args.next().expect("--font takes a path");
            font = Some(std::fs::read(&path).expect("read the font"));
        } else {
            out = Some(std::path::PathBuf::from(arg));
        }
    }
    let run = run(font);
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir).expect("create the output directory");
    }
    for (n, frame) in run.frames.iter().enumerate() {
        println!("{}. {:<7} {}", n + 1, frame.name, frame.note);
        if let Some(dir) = &out {
            let path = dir.join(format!("{:02}-{}.svg", n + 1, frame.name));
            std::fs::write(&path, &frame.svg).expect("write the picture");
        }
    }

    let mut wrong = Vec::new();
    if run.new_button.0 == run.new_button.1 {
        wrong.push("hover did not restyle the New button".to_owned());
    }
    if run.list_scroll <= 0.0 {
        wrong.push("the list did not scroll".to_owned());
    }
    if run.clicked != "delete-8" {
        wrong.push(format!("the click landed on #{}", run.clicked));
    }
    if run.routed_under_dialog != Some(run.dialog_layer) {
        wrong.push("the dialog does not catch the pointer".to_owned());
    }
    if !run.dialog_in_tree || run.focused_name != "Delete" {
        wrong.push(format!("a11y: focus on {:?}", run.focused_name));
    }
    if run.key != ("Enter".to_owned(), "confirm".to_owned()) {
        wrong.push(format!("the key reached {:?}", run.key));
    }
    if !wrong.is_empty() {
        for line in &wrong {
            eprintln!("scenes: {line}");
        }
        std::process::exit(1);
    }
}

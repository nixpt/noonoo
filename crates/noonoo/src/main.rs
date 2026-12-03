//! The `noonoo` command line.

use std::io::Read;
use std::process::ExitCode;

use noonoo::cli::{Command, SvgFlags, parse};

const USAGE: &str = "\
noonoo — a modular HTML/CSS rendering engine

USAGE:
    noonoo [COMMAND]

COMMANDS:
    -h, --help          Show this help
    -V, --version       Show the version
    --tree <file|->     Parse HTML and print the DOM tree as JSON
    --a11y <file|->     Parse, lay out, and print the accessibility tree as JSON
    --paint <file|->    Parse HTML, lay out, and print paint commands as JSON
                        (add `--font <file>` to draw text as glyph outlines)
    --paint-svg <file|-> Like --paint, but print an SVG picture (use `--font <file>`)
                        flags: --rows (id each line of text), --blink (blink
                        elements with class `blink`), --radius <px> (round
                        the corners), --dark (prefers-color-scheme: dark)
    --md <file|->       Convert Markdown to HTML
    --md-paint <file|-> View Markdown: convert, lay out, and print paint commands
    --csv <file|->      Convert CSV/TSV to an HTML table
    --csv-paint <file|-> View CSV/TSV: convert, lay out, print paint commands
    --txt <file|->      Convert plain text to HTML
    --txt-paint <file|-> View plain text: convert, lay out, print paint commands
    --ini <file|->      Parse INI and print its JSON projection
    --toml <file|->     Parse TOML and print its JSON projection
    --xml <file|->      Parse XML and print the DOM tree as JSON
    --svg <file|->      Render SVG (subset) to paint commands
    --caison <file|->   Parse CAISON and print its JSON projection
";

/// A stylesheet that keeps plain text preformatted and monospaced.
const PRE_STYLESHEET: &str =
    "pre { display: block; white-space: pre; font-family: monospace; margin: 16px }";

fn main() -> ExitCode {
    match parse(std::env::args()) {
        Ok(Command::Version) => {
            println!("noonoo {}", noonoo::VERSION);
            ExitCode::SUCCESS
        }
        Ok(Command::Help) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Tree { path }) => run_tree(&path),
        Ok(Command::A11y { path }) => run_a11y(&path),
        Ok(Command::Caison { path }) => run_caison(&path),
        Ok(Command::Paint { path, font }) => run_paint(&path, font.as_deref()),
        Ok(Command::PaintSvg { path, font, flags }) => {
            run_paint_svg(&path, font.as_deref(), &flags)
        }
        Ok(Command::Markdown { path }) => run_markdown(&path),
        Ok(Command::MarkdownPaint { path }) => run_markdown_paint(&path),
        Ok(Command::Csv { path }) => run_csv(&path),
        Ok(Command::CsvPaint { path }) => run_csv_paint(&path),
        Ok(Command::Text { path }) => run_text(&path),
        Ok(Command::TextPaint { path }) => run_text_paint(&path),
        Ok(Command::Ini { path }) => run_ini(&path),
        Ok(Command::Xml { path }) => run_xml(&path),
        Ok(Command::Toml { path }) => run_toml(&path),
        Ok(Command::Svg { path }) => run_svg(&path),
        Err(error) => {
            eprintln!("noonoo: {error}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Read a source file, or stdin when `path` is `-`.
fn read_source(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|error| format!("stdin: {error}"))?;
        Ok(buffer)
    } else {
        std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
    }
}

fn run_tree(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(html) => {
            let engine = noonoo::engine::Engine::from_html(&html);
            println!("{}", noonoo::headless::tree_json(engine.dom()));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_a11y(path: &str) -> ExitCode {
    let html = match read_source(path) {
        Ok(html) => html,
        Err(error) => {
            eprintln!("noonoo: {error}");
            return ExitCode::from(1);
        }
    };
    let engine = noonoo::engine::Engine::from_html(&html);
    let viewport = noonoo::geometry::Size::new(800.0, 600.0);
    let styles = engine.compute_styles_for(viewport);
    let layout = noonoo::layout::layout(
        engine.dom(),
        &styles,
        viewport,
        &noonoo::layout::MetricShaper,
    );
    println!(
        "{}",
        noonoo::headless::a11y_json(engine.dom(), &styles, Some(&layout))
    );
    ExitCode::SUCCESS
}

fn run_caison(path: &str) -> ExitCode {
    let source = match read_source(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("noonoo: {error}");
            return ExitCode::from(1);
        }
    };
    match noonoo::caison::Document::parse(&source).and_then(|doc| doc.to_json()) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

/// A laid-out and painted page.
struct Painted {
    list: noonoo::paint::CommandList,
    /// The page's height: where its last box ends.
    height: f32,
    /// The painted rectangles of the elements `blink` selected.
    blink: Vec<noonoo::geometry::Rect>,
}

/// Lay out and paint a page; `blink` is a selector for the elements whose
/// boxes to report, `dark` the colour scheme the page sees.
fn paint_page(
    path: &str,
    font_path: Option<&str>,
    dark: bool,
    blink: Option<&str>,
) -> Result<Painted, ExitCode> {
    let html = match read_source(path) {
        Ok(html) => html,
        Err(error) => {
            eprintln!("noonoo: {error}");
            return Err(ExitCode::from(1));
        }
    };
    let mut engine = noonoo::engine::Engine::from_html(&html);
    engine.set_prefers_dark(dark);
    let viewport = noonoo::geometry::Size::new(800.0, 600.0);
    // Images load from beside the page (from the current directory for
    // stdin), all at once: the file loader answers before returning.
    if path != "-" {
        engine.set_base_url(path);
    }
    engine.set_loader(noonoo::net::FileLoader);
    engine.load_resources();
    engine.poll_resources();

    // Collect font bytes: `--font` is the universal fallback (registered under
    // the empty family name, which matches every request); each `@font-face`
    // loads its first resolvable `src` and registers its own family/weight/
    // style, resolved relative to the document for `file:` pages.
    let mut data: Vec<Vec<u8>> = Vec::new();
    let mut faces: Vec<(String, u16, bool)> = Vec::new();
    if let Some(font_path) = font_path {
        match std::fs::read(font_path) {
            Ok(bytes) => {
                data.push(bytes);
                faces.push((String::new(), 400, false));
            }
            Err(error) => {
                eprintln!("noonoo: {font_path}: {error}");
                return Err(ExitCode::from(1));
            }
        }
    }
    let base = std::path::Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_path_buf());
    if path != "-" {
        // The engine fetched each `@font-face` through the loader above.
        for font in engine.loaded_fonts() {
            if let noonoo::engine::FontData::Bytes(bytes) = &font.data {
                data.push(bytes.to_vec());
                faces.push((font.family.clone(), font.weight, font.italic));
            }
        }
    } else {
        for face in engine.font_faces() {
            for src in &face.src {
                if noonoo::net::load(&resolve_url(src, base.as_deref()))
                    .inspect(|bytes| {
                        data.push(bytes.clone());
                        faces.push((face.family.clone(), face.weight, face.italic));
                    })
                    .is_ok()
                {
                    break;
                }
            }
        }
    }

    let (list, layout) = if data.is_empty() {
        let shaper = noonoo::layout::MetricShaper;
        (
            engine.paint(viewport, &shaper),
            engine.layout(viewport, &shaper),
        )
    } else {
        let fonts: Result<Vec<_>, _> = data
            .iter()
            .map(|bytes| noonoo::ttf::Font::parse(bytes))
            .collect();
        match fonts {
            Ok(fonts) => {
                let mut set = noonoo::ttf::FontSet::new();
                for (font, (family, weight, italic)) in fonts.iter().zip(&faces) {
                    set.add(family.clone(), *weight, *italic, font);
                }
                // Shape with the set's metrics and paint with its outlines, so
                // each run's advances and glyph shapes come from the same face.
                let shaper = noonoo::ttf::FontSetShaper::new(&set);
                let glyphs = noonoo::ttf::OutlineGlyphs::new(&set);
                (
                    engine.paint_with(viewport, &shaper, &glyphs),
                    engine.layout(viewport, &shaper),
                )
            }
            Err(error) => {
                eprintln!("noonoo: font: {error}");
                return Err(ExitCode::from(1));
            }
        }
    };

    // Where the content ends: `html` and `body` fill the viewport whatever
    // they hold, so measure the boxes inside them.
    let outer: Vec<_> = ["html", "body"]
        .iter()
        .flat_map(|name| engine.dom().get_elements_by_tag_name(name))
        .collect();
    let height = layout
        .boxes()
        .iter()
        .filter(|b| !b.node.is_some_and(|node| outer.contains(&node)))
        .map(|b| b.rect.y + b.rect.height + b.margin.bottom)
        .fold(0.0, f32::max);
    let mut rects = Vec::new();
    if let Some(selector) = blink
        && let Ok(nodes) = noonoo_query::query_selector_all(engine.dom(), selector)
    {
        for node in nodes {
            if let Some(found) = layout.get(node) {
                rects.push(found.rect);
            }
        }
    }
    Ok(Painted {
        list,
        height,
        blink: rects,
    })
}

fn run_paint(path: &str, font_path: Option<&str>) -> ExitCode {
    match paint_page(path, font_path, false, None) {
        Ok(painted) => {
            println!("{}", painted.list.to_json().to_string_pretty());
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

/// `--paint-svg`: the page as an SVG picture, text as glyph outlines.
fn run_paint_svg(path: &str, font_path: Option<&str>, options: &SvgFlags) -> ExitCode {
    let blink = options.blink.then_some(".blink");
    match paint_page(path, font_path, options.dark, blink) {
        Ok(painted) => {
            let size = noonoo::geometry::Size::new(800.0, painted.height.ceil());
            let write = noonoo::svg::WriteOptions::default()
                .rows(options.rows)
                .blink(painted.blink)
                .corner_radius(options.radius as f32);
            println!("{}", noonoo::svg::to_svg(&painted.list, size, &write));
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

/// Resolve a `@font-face` `src`: `file:`/`data:` URLs pass through, a bare
/// path joins the document's directory (the current directory for stdin).
fn resolve_url(src: &str, base: Option<&std::path::Path>) -> String {
    if src.contains("://") || src.starts_with("data:") {
        src.to_owned()
    } else {
        match base {
            Some(base) => base.join(src).to_string_lossy().into_owned(),
            None => src.to_owned(),
        }
    }
}

fn run_markdown(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            let (_, body) = noonoo::markdown::split_front_matter(&source);
            println!("{}", noonoo::markdown::markdown_to_html(body));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_markdown_paint(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            // Strip front matter, then convert with a default stylesheet.
            let (_, body) = noonoo::markdown::split_front_matter(&source);
            let html = format!(
                "<style>{}</style>{}",
                noonoo::markdown::DEFAULT_STYLESHEET,
                noonoo::markdown::markdown_to_html(body)
            );
            paint_html(&html)
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_csv(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            println!("{}", noonoo::csv::to_html(&source));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_csv_paint(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            let html = format!(
                "<style>{}</style>{}",
                noonoo::csv::DEFAULT_STYLESHEET,
                noonoo::csv::to_html(&source)
            );
            paint_html(&html)
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_text(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            println!("{}", noonoo::html::plain_text_to_html(&source));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_text_paint(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            let html = format!(
                "<style>{PRE_STYLESHEET}</style>{}",
                noonoo::html::plain_text_to_html(&source)
            );
            paint_html(&html)
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_ini(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            println!("{}", noonoo::ini::to_json(&source).to_string_pretty());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_xml(path: &str) -> ExitCode {
    let source = match read_source(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("noonoo: {error}");
            return ExitCode::from(1);
        }
    };
    match noonoo::xml::parse(&source) {
        Ok(document) => {
            println!("{}", noonoo::headless::tree_json(&document));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_toml(path: &str) -> ExitCode {
    let source = match read_source(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("noonoo: {error}");
            return ExitCode::from(1);
        }
    };
    match noonoo::toml::to_json(&source) {
        Ok(json) => {
            println!("{}", json.to_string_pretty());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_svg(path: &str) -> ExitCode {
    match read_source(path) {
        Ok(source) => {
            let list = noonoo::svg::render(&source, noonoo::geometry::Size::new(400.0, 400.0));
            println!("{}", list.to_json().to_string_pretty());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("noonoo: {error}");
            ExitCode::from(1)
        }
    }
}

/// Lay out and paint an HTML string, printing the command JSON.
fn paint_html(html: &str) -> ExitCode {
    let engine = noonoo::engine::Engine::from_html(html);
    let list = engine.paint(
        noonoo::geometry::Size::new(800.0, 600.0),
        &noonoo::layout::MetricShaper,
    );
    println!("{}", list.to_json().to_string_pretty());
    ExitCode::SUCCESS
}

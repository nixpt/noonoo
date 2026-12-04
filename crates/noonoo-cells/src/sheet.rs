//! The terminal default stylesheet.

use noonoo_css::Stylesheet;

/// Defaults for rendering to character cells, applied before the page's own
/// stylesheets (so the page still wins).
///
/// A terminal has one text size, so headings are told apart by weight and
/// underline instead of `font-size`, and the browser's roomy margins and
/// padding shrink to what a 16 px row can afford. `em` and `rem` lengths in
/// the page still work: 1 em is one row.
pub const TERMINAL_CSS: &str = "\
html, body { margin: 0; padding: 0 }
h1, h2, h3, h4, h5, h6 { font-size: 1em; font-weight: bold; margin: 0 }
h1 { text-decoration: underline }
small, big, sub, sup { font-size: 1em }
ul, ol { padding-left: 32px }
blockquote { margin: 1em 0 1em 16px }
td, th { padding: 0 8px }
th { font-weight: bold }
";

/// [`TERMINAL_CSS`] parsed.
pub fn terminal_stylesheet() -> Stylesheet {
    Stylesheet::parse(TERMINAL_CSS).unwrap_or_default()
}

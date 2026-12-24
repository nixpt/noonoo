# noonoo-cells

Lay an HTML document out and paint it into a grid of terminal character cells, with the same engine that draws it in a window. Flex, floats, tables, wrapping, borders and hit testing all come from `noonoo-layout`; this crate supplies the cell metrics, a style pass that puts boxes on the cell grid, and a painter.

## Where it sits

Depends on these noonoo crates: `noonoo-css`, `noonoo-dom`, `noonoo-geometry`, `noonoo-html`, `noonoo-layout`, `noonoo-style`, `noonoo-text`. It has no third-party dependencies. It is a peer of `noonoo-paint`: that crate turns a layout into render commands for a pixel backend, this one turns it into cells for a terminal.

## Usage

```rust
use noonoo_cells::{RenderOptions, hit_cell, render};

let page = render(
    r#"<h1>Sign in</h1><input id="name" value="Ada"> <button id="ok">OK</button>"#,
    40, 6, &RenderOptions::default(),
);
print!("{}", page.grid.to_ansi());                 // colour and weight as ANSI
let hit = hit_cell(&page.doc, &page.layout, 3, 1); // the cell under a click
assert_eq!(hit.unwrap().id.as_deref(), Some("name"));
```

`render` does these steps, which you can call yourself to keep the `Document` or restyle between renders:

1. `noonoo_style::compute_with` with `TERMINAL_CSS` first, then the page's sheets, in a viewport of `cols * 8` by `rows * 16` px;
2. `snap_styles`: borders become one cell, `px` padding, margins, sizes and gaps round to cells (vertical space needs 12 px to earn a row), `line-height` goes back to `normal`;
3. `noonoo_layout::layout` with `CellShaper`, which measures every character in whole cells (2 for CJK and emoji, 0 for combining marks) and every line as one row;
4. `paint_cells` into a `CellGrid`.

`hit_cell(doc, layout, col, row)` gives the element under a cell and the nearest ancestor with an `id`. `focus_cursor(doc, layout, node, cols, rows)` gives the cell where the terminal cursor goes for the focused element, after the value of an `<input>`.

## What is drawn

Backgrounds, borders (`┌─┐`, `╭─╮` with a radius, joined where boxes meet, one grid for `border-collapse` tables), text (bold, underline, colour, wide characters, combining marks), list markers (`•`, `◦`, `▪`, `1.` with `start`, `reversed` and `value`) and an `<input>`'s `placeholder`. A terminal has one text size, so `font-size` has no effect (headings are bold in `TERMINAL_CSS`), and box shadows, gradients, images and opacity are not drawn.

```text
cargo run -p noonoo-cells --example cells -- --plain crates/noonoo-cells/samples/b_calendar.html
```

The example prints a page with timings, takes `--cols`, `--rows` and `--hit COL,ROW`, and `--raw` skips the snap pass to show why it exists.

## Tests

The seven pages in `samples/` are rendered at 120 x 40 and compared with `tests/snapshots/*.txt`. After a deliberate change, regenerate them with `NOONOO_BLESS=1 cargo test -p noonoo-cells --test samples` and read the diff.

## Licence

MIT OR Apache-2.0.

# Changelog

Notable changes to noonoo, newest first. Versions follow semver for a
pre-1.0 crate: a minor bump (0.x) may break the API, a patch bump does not.
Numbers in parentheses are pull requests.

## [0.21.3] - 2026-12-28

- Merge origin/main into task/CRUSH-680-NOONOO-CRUSH-PY (merge-bump, before the version bump)
- perf(python): convert shared arrays once
- Merge remote-tracking branch 'origin/agent/makalu/NOONOO-CLIPPY-101' into task/CRUSH-680-NOONOO-CRUSH-PY
- feat(python): noonoo-crush-py, the noonoo_crush wheel, on crush-vm 0.15 (crush-ast#680)


## [0.21.2] - 2026-12-27

- Merge origin/main into task/NOONOO-DEPS-AUDIT (merge-bump, before the version bump)
- Merge remote-tracking branch 'origin/agent/makalu/NOONOO-CLIPPY-101' into task/NOONOO-DEPS-AUDIT
- chore(deps): fixed serde_json and url releases; port noonoo-xip to xip-core 0.1.0


## [0.21.1] - 2026-12-27

- fix: satisfy clippy 1.101's unnecessary_lazy_evaluations
- Merge pull request #73 from nixpt/dependabot/github_actions/actions/checkout-7
- Merge pull request #74 from nixpt/agent/monalisa/NOONOO-CELLS
- fix(cells): review fixes for controls, wide characters, clips and corners
- feat(cells): noonoo-cells, lay out and paint HTML into terminal cells
- feat(style): Styles::adjust_computed, a hook after the cascade
- spike(cells): lay out and paint into terminal character cells
- chore(deps): Bump actions/checkout from 4 to 7


## Unreleased

### Changed

- **`noonoo-xip` builds against `xip-core` 0.1.0 again.** Signed tokens now carry only `Global`, `Service` and `Resource` scopes, so a new token grants a named resource, not a path subtree. `noonoo.actions` is read as a comma-separated string (the array form is still read). A scope kind the adapter does not know grants nothing.
- Lockfiles of `noonoo-xip`, `api-snapshot` and `bliss-diff` move to fixed `serde_json` and `url` releases.

### Added

- **SVG paints.** An `<img>` whose source is an SVG, and an inline `<svg>`, are drawn as shapes by `Engine` and the shell; `noonoo_svg::expand_images` does the same for a command list painted by hand. `Engine::paint_layout` paints a layout you made yourself.
- **`noonoo-svg` draws more**: curves and arcs (they were straight lines), several subpaths with holes, `fill-rule`, inherited `fill`/`stroke`, `style` attributes, `matrix()` without skew, and `preserveAspectRatio` (a `viewBox` is now scaled evenly and centred, not stretched). `ImageFormat` and `Geometry` have new variants (`Svg`, `Subpaths`) and `Svg` a new field (`stretch`).
- **SVG element nesting is capped**: elements more than 512 levels below the root `<svg>` are skipped.
- **`noonoo-crush-py`, the `noonoo_crush` Python wheel** (`crates/noonoo-crush-py`, outside the workspace). `run_with_dom(blob, html)` runs a CVM1 Crush program (crush-vm 0.15) against a noonoo document with `dom.*` capabilities and returns the changed HTML. Moved from crush-ast#680.
- **`noonoo-cells`, a new crate that lays out and paints HTML into terminal character cells.** `CellShaper` measures text in whole cells, `snap_styles` rounds borders, padding, margins and sizes to the cell grid, `paint_cells` draws a layout into a `CellGrid` (box-drawing borders, backgrounds, bold, underline, wide characters, combining marks, list markers, `placeholder`), `hit_cell` finds the element under a cell, and `focus_cursor` finds where the cursor goes. `TERMINAL_CSS` holds the terminal defaults, and `render` runs the whole pipeline on an HTML string. It has no third-party dependencies and is published with the other crates.
- **`noonoo-style`: `Styles::adjust_computed`**, a hook that rewrites every computed style after the cascade and before layout, for a device that can only draw some values.

## 0.21.0

This release brings HTML parsing up to the WHATWG standard, adds `:has()`, loads stylesheets and web fonts through the host's `Loader`, supports `light-dark()` and `color-scheme`, and adds an SVG writer. The API is still pre-alpha. Some changes break existing code; see **Upgrading** below.

The 30 workspace crates and the `noonoo-vello`, `noonoo-accesskit` and `noonoo-winit` integrations are all at 0.21.0. Minimum Rust is 1.89.

### Upgrading from 0.20

- **`PseudoClass` has a new variant, `Has`.** The enum is not `non_exhaustive`, so an exhaustive `match` on it outside noonoo no longer compiles. Add an arm for `PseudoClass::Has`.
- **`noonoo-query` returns an error for pseudo-classes it does not evaluate**, where it used to return a result. This includes them inside `:not()`, `:is()` and selector lists. `input:not(:checked)`, `a:not(:visited)` and `li:not(:empty)` used to match every `input`, `a` and `li`, and now return an error. Stylesheets behave as before.
- **`Document::query_selector` returns an error** for selectors beyond its simple subset (anything with `:`, `[`, `*` and the like), where it used to find nothing. Use `noonoo-query` for full selectors; `get_element_by_id` takes any id.
- **Parsing follows the standard** (#28), so some trees change:
  - `<div/>` no longer closes itself on an HTML element.
  - `</br>` makes a `<br>`.
  - A stray `</p>` inside a `<table>` now lands before the table, not inside it.
  - Processing instructions and `<!x>` become comments.
  - `outerHTML` of `title` and `textarea` is escaped.
  - `outerHTML` of `iframe`, `noembed`, `noframes`, `plaintext` and `xmp` is written raw, not escaped, and `basefont`, `bgsound`, `frame` and `keygen` have no end tag.
- **Serialization round trips are not always stable.** As in browsers, serializing a parsed document and parsing it again can give a different tree.
- **The default font is serif** (#50). With no `font-family`, text used to match any face. It now resolves `serif` through a built-in table of common installed fonts. `FontSet::set_generic` replaces an entry.
- **New variants and public fields.** None of these types is `non_exhaustive`, so an exhaustive `match`, or a struct literal, outside noonoo stops compiling:
  - `noonoo-css`: `Property::ColorScheme`, and the field `FontFace::sources`;
  - `noonoo-style`: the fields `ComputedStyle::dark_scheme` and `ComputedStyle::background_url`;
  - `noonoo` (the command-line crate): `cli::Command::PaintSvg`.
- **XML end tags must match the start tag exactly** (#64). `</clippath>` no longer closes `<clipPath>`.
- **Parsing is slower**, by roughly 20% to 40% on the pages we measured, and more on some.

### New

- **HTML tree construction by the standard** (#28):
  - adoption agency, foster parenting, templates, foreign content (SVG and MathML) and character references;
  - web-platform-tests `html/syntax/parsing` now pass 1874 of 1878 run, up from 878;
  - the parser bounds stack depth, formatting entries and the copies misnesting makes.
- **`:has()`** (#28) in stylesheets, `noonoo-query` and `noonoo-hx`, with all four combinators. Nested functions such as `:not(:is(a))` now parse. `hx-target` and `hx-include` take full selectors.
- **`:has()` has a work budget** (#28). `DEFAULT_MATCH_STEPS` bounds the work the `:has()` arguments do in one restyle pass, query or match, and `with_match_budget` sets another. When it runs out, that `:has()` stops matching, and so does any selector that depends on it, including under `:not()`.
- **Linked stylesheets and `@import`** load through the host's `Loader`, in document order. `media` lists are respected (#44).
- **`@font-face`** loads through the `Loader` (#57). The engine keeps the font bytes and the host builds its `FontSet` from `Engine::loaded_fonts()`.
- **`light-dark()` and `color-scheme`** (#38). `@media (prefers-color-scheme)` follows the host preference, set with `Engine::set_prefers_dark` or `Cascade::with_preferences` (#51).
- **The root background paints the canvas**, with the body's background propagating as the CSS spec says (#38, #54).
- **`bgcolor` and `<body text>`** presentational hints (#37).
- **An SVG writer** (#64):
  - in code: `noonoo_svg::to_svg` and `WriteOptions`;
  - on the command line: `noonoo --paint-svg page.html --font F.ttf`, with `--rows`, `--blink`, `--radius` and `--dark`;
  - each glyph is defined once and reused, and the output is deterministic.
- **READMEs** for every workspace crate, with tested examples (#26).

### Fixes

- Inline backgrounds and borders cover spaces under `white-space: pre` and `pre-wrap`, so an element holding only a space (such as a block cursor) paints (#63).
- noonoo-ttf bounds the memory and work its parsing takes for every table it reads (#59). This also shipped in 0.20.2. When a glyph lookup runs out of its budget, `Font::outline` and `Font::color_bitmap` return `None` for that glyph.

### Releases

Publishing is now automated: pushing a version tag publishes all crates through crates.io trusted publishing (#69, #70). 0.20.x continues on `release/0.20` for fixes only.

## 0.20.2 (2026-12-02)

- noonoo-ttf bounds the memory and work its parsing takes for every table it
  reads (#59, #65). Released on `release/0.20` from 0.20.1 with only this
  change; the integrations were not republished; the 0.20.1 releases accept it.

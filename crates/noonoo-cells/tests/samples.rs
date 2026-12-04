//! Snapshot tests: each sample page is rendered at 120x40 and the cell grid
//! compared with `tests/snapshots/<name>.txt`. Regenerate the files with
//! `NOONOO_BLESS=1 cargo test -p noonoo-cells --test samples`, then read the
//! diff: a snapshot has to look right, not just be stable.

use noonoo_cells::{CellGrid, RenderOptions, Rendered, render};

const COLS: usize = 120;
const ROWS: usize = 40;

fn sample(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/samples/{name}.html",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|e| panic!("sample {name}: {e}"))
}

fn page(name: &str) -> Rendered {
    render(&sample(name), COLS, ROWS, &RenderOptions::default())
}

/// The grid as text for a snapshot: the plain rows (trailing spaces trimmed),
/// without the blank rows at the bottom.
fn text_of(grid: &CellGrid) -> String {
    let plain = grid.to_plain();
    let mut lines: Vec<&str> = plain.lines().collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.iter().map(|l| format!("{l}\n")).collect()
}

fn check(name: &str) {
    let actual = text_of(&page(name).grid);
    let path = format!("{}/tests/snapshots/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("NOONOO_BLESS").is_some() {
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}; run with NOONOO_BLESS=1 to create it"));
    assert!(
        expected == actual,
        "snapshot {name} differs (NOONOO_BLESS=1 to accept)\n--- expected\n{expected}--- actual\n{actual}"
    );
}

/// The `(col, row)` of the first cell of `needle` in the plain text.
fn find(grid: &CellGrid, needle: &str) -> (usize, usize) {
    for (row, line) in grid.to_plain().lines().enumerate() {
        if let Some(byte) = line.find(needle) {
            return (line[..byte].chars().count(), row);
        }
    }
    panic!("{needle:?} not on the page:\n{}", grid.to_plain());
}

fn id_at(r: &Rendered, needle: &str) -> Option<String> {
    let (c, row) = find(&r.grid, needle);
    noonoo_cells::hit_cell(&r.doc, &r.layout, c, row).and_then(|h| h.id)
}

#[test]
fn snapshot_a_form() {
    check("a_form");
}
#[test]
fn snapshot_b_calendar() {
    check("b_calendar");
}
#[test]
fn snapshot_c_twocol() {
    check("c_twocol");
}
#[test]
fn snapshot_d_list() {
    check("d_list");
}
#[test]
fn snapshot_e_narrow() {
    check("e_narrow");
}
#[test]
fn snapshot_f_oddpx() {
    check("f_oddpx");
}
#[test]
fn snapshot_g_card() {
    check("g_card");
}

#[test]
fn hit_cell_finds_the_element_under_each_control() {
    let form = page("a_form");
    assert_eq!(id_at(&form, "Ada").as_deref(), Some("name"));
    assert_eq!(id_at(&form, "OK").as_deref(), Some("ok"));
    assert_eq!(id_at(&form, "Cancel").as_deref(), Some("cancel"));
    let cal = page("b_calendar");
    let (c, row) = find(&cal.grid, "│  3 │");
    let hit = noonoo_cells::hit_cell(&cal.doc, &cal.layout, c + 3, row).unwrap();
    assert_eq!(hit.id.as_deref(), Some("d3"));
    assert_eq!(cal.doc.element(hit.target.unwrap()).unwrap().name, "td");
    assert_eq!(cal.grid.get(c + 3, row).unwrap().ch, '3');
    let card = page("g_card");
    assert_eq!(id_at(&card, "+1").as_deref(), Some("inc"));
    assert_eq!(id_at(&card, "Reset").as_deref(), Some("reset"));
    assert_eq!(id_at(&card, "step").as_deref(), Some("step"));
    assert_eq!(id_at(&card, "Counter").as_deref(), Some("card"));
}

#[test]
fn hit_cell_is_none_outside_the_page_and_has_no_id_on_bare_text() {
    let r = page("a_form");
    let hit = noonoo_cells::hit_cell(&r.doc, &r.layout, 0, 0).unwrap();
    assert_eq!(hit.id, None, "the heading has no id");
    assert!(hit.target.is_none());
    assert!(noonoo_cells::hit_cell(&r.doc, &r.layout, 5000, 5000).is_none());
}

#[test]
fn snapped_boxes_never_put_text_on_a_border_row() {
    // The odd-px page: after the snap, no row mixes box-drawing runs with text.
    let plain = page("f_oddpx").grid.to_plain();
    for line in plain.lines() {
        let has_border_run = line.contains("──");
        let has_text = line.chars().any(char::is_alphanumeric);
        assert!(
            !(has_border_run && has_text),
            "text on a border row: {line:?}"
        );
    }
    // Without the snap the same page is broken, which is why the pass exists.
    let raw = render(
        &sample("f_oddpx"),
        COLS,
        ROWS,
        &RenderOptions {
            snap: false,
            terminal_css: false,
        },
    );
    let broken = raw
        .grid
        .to_plain()
        .lines()
        .any(|l| l.contains("──") && l.chars().any(char::is_alphanumeric));
    assert!(
        broken,
        "the raw render should show borders and text sharing a row"
    );
}

#[test]
fn ansi_output_carries_background_bold_and_resets_each_row() {
    let cal = page("b_calendar");
    let ansi = cal.grid.to_ansi();
    assert!(ansi.contains("\x1b[48;2;51;51;85m"), "th background #335");
    assert!(
        ansi.contains("\x1b[48;2;204;51;51m"),
        "today background #c33"
    );
    assert!(ansi.contains("\x1b[1m"), "bold");
    assert_eq!(ansi.lines().count(), ROWS);
    assert!(ansi.lines().all(|l| l.ends_with("\x1b[0m")));
}

#[test]
fn every_sample_has_a_snapshot_and_vice_versa() {
    let dir = |d: &str| {
        let mut v: Vec<String> = std::fs::read_dir(format!("{}/{d}", env!("CARGO_MANIFEST_DIR")))
            .unwrap()
            .map(|e| {
                e.unwrap()
                    .path()
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        v.sort();
        v
    };
    assert_eq!(dir("samples"), dir("tests/snapshots"));
}

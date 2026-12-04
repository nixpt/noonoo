fn sample(name: &str) -> String {
    std::fs::read_to_string(format!("{}/samples/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn a_calendar_table_draws_a_grid_and_hits_a_day() {
    let r = noonoo_cells::render(&sample("b_calendar.html"), 120, 40, true);
    let text = r.grid.to_plain();
    assert!(text.contains(" ┌────┬────┬────┬────┬────┬────┬────┐"), "{text}");
    assert!(text.contains(" │ Mo │ Tu │ We │ Th │ Fr │ Sa │ Su │"), "{text}");
    let row = text.lines().position(|l| l.contains("│  1 │")).unwrap();
    let col = text.lines().nth(row).unwrap().chars().position(|c| c == '3').unwrap();
    let (_, id) = noonoo_cells::hit_cell(&r.doc, &r.layout, col, row).unwrap();
    assert_eq!(id.as_deref(), Some("d3"));
}

#[test]
fn a_form_boxes_its_input_and_buttons() {
    let r = noonoo_cells::render(&sample("a_form.html"), 120, 40, true);
    let text = r.grid.to_plain();
    assert!(text.contains(" Name │Ada                 │"), "{text}");
    assert!(text.contains(" │ OK │ │ Cancel │"), "{text}");
}

#[test]
fn wide_and_combining_characters_take_two_and_zero_cells() {
    assert_eq!(noonoo_cells::str_cells("日本"), 4);
    assert_eq!(noonoo_cells::str_cells("e\u{301}"), 1);
}

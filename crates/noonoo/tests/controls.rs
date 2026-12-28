//! The default look of checkboxes, radio buttons and ranges.

use std::io::Write;
use std::process::{Command, Stdio};

/// The `--paint` command list of `body`, one command per line.
fn paint(body: &str) -> Vec<String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_noonoo"))
        .args(["--paint", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn noonoo");
    write!(
        child.stdin.take().unwrap(),
        r#"<body style="margin:0">{body}"#
    )
    .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let mut text = String::from_utf8(out.stdout).unwrap();
    // No string here holds white space, so the pretty printing can go.
    text.retain(|c| !c.is_whitespace());
    // One object per command, each starting with its `op`.
    text.split(r#""op""#).skip(1).map(str::to_owned).collect()
}

fn count(list: &[String], needle: &str) -> usize {
    list.iter().filter(|c| c.contains(needle)).count()
}

/// The left edge of the range thumb, the one 16px square.
fn thumb_x(body: &str) -> f64 {
    let list = paint(body);
    let thumb = list
        .iter()
        .find(|c| c.contains(r#""width":16.0,"height":16.0"#))
        .unwrap_or_else(|| panic!("no thumb: {list:?}"));
    let x = thumb.split(r#""x":"#).nth(1).unwrap();
    x.split(',').next().unwrap().parse().unwrap()
}

#[test]
fn a_checkbox_is_a_box_and_a_mark_when_checked() {
    let off = paint(r#"<input type="checkbox" value="yes">"#);
    assert_eq!(count(&off, r#""fill-ring""#), 1, "{off:?}");
    assert_eq!(count(&off, r#""fill-polygon""#), 0, "{off:?}");
    assert_eq!(count(&off, r#""draw-text""#), 0, "{off:?}");
    let on = paint(r#"<input type="CHECKBOX" checked>"#);
    assert_eq!(count(&on, r#""fill-polygon""#), 1, "{on:?}");
    assert_eq!(count(&on, "#0075ff"), 1, "{on:?}");
}

#[test]
fn a_checked_radio_has_a_dot_and_only_one_in_its_group() {
    let list =
        paint(r#"<input type="radio" name="g" checked><input type="radio" name="g" checked>"#);
    assert_eq!(count(&list, r#""fill-ring""#), 2, "{list:?}");
    // The ring and dot of the second button only.
    assert_eq!(count(&list, "#0075ff"), 2, "{list:?}");
}

#[test]
fn a_range_thumb_follows_its_value() {
    let range = |attrs: &str| thumb_x(&format!(r#"<input type="range" {attrs}>"#));
    // 2px margin; the 16px thumb travels the 129px track.
    assert_eq!(range(r#"value="0""#), 2.0);
    assert_eq!(range(r#"value="50""#), 58.5);
    assert_eq!(range(""), 58.5);
    assert_eq!(range(r#"value="100""#), 115.0);
    assert_eq!(range(r#"value="900""#), 115.0);
    assert_eq!(range(r#"min="10" max="20" value="15""#), 58.5);
    // A step rounds the value: 30 to the nearest of 0, 50 and 100.
    assert_eq!(range(r#"min="0" step="50" value="30""#), 58.5);
    assert_eq!(range(r#"min="5" max="5""#), 2.0);
    let list = paint(r#"<input type="range" value="40">"#);
    assert_eq!(count(&list, r#""draw-text""#), 0, "{list:?}");
}

#[test]
fn a_range_sits_on_the_baseline_by_its_border_box() {
    // As a checkbox does: both bottoms are the baseline, margins aside.
    let list = paint(r#"<input type="checkbox"><input type="range">"#);
    // The checkbox fills 13px at y=5, the track is centred on 2..18.
    assert!(list[0].contains(r#""y":5.0,"width":13.0"#), "{list:?}");
    assert_eq!(
        count(&list, r#""y":6.0,"width":127.0,"height":8.0"#),
        2,
        "{list:?}"
    );
}

#[test]
fn appearance_none_leaves_the_box_to_the_page() {
    let list = paint(
        r#"<input type="checkbox" checked style="appearance:none;background:#123456">
<input type="range" style="appearance:none">"#,
    );
    assert_eq!(count(&list, "#123456"), 1, "{list:?}");
    assert_eq!(list.len(), 1, "{list:?}");
}

#[test]
fn a_toggle_ignores_the_pages_background_and_border() {
    let list =
        paint(r#"<input type="checkbox" style="background:#123456;border:2px solid #654321">"#);
    assert_eq!(count(&list, "#123456"), 0, "{list:?}");
    assert_eq!(count(&list, "#654321"), 0, "{list:?}");
}

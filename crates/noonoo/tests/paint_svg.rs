//! `noonoo --paint-svg`: a page as an SVG picture.

use std::io::Write;
use std::process::{Command, Stdio};

const PAGE: &str = r#"<html><body style="margin:0;background:#101010">
<div style="height:30px;color:#fff">hi</div>
<div style="height:20px"><span class="blink" style="display:inline-block;width:9px;height:17px;background:#e0e0e0"></span></div>
</body></html>"#;

fn run(args: &[&str], page: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_noonoo"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn noonoo");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(page.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn the_picture_is_valid_svg_sized_to_the_content() {
    let svg = run(&["--paint-svg", "-"], PAGE);
    let doc = noonoo::xml::parse(&svg).expect("valid XML");
    assert_eq!(doc.get_elements_by_tag_name("svg").len(), 1);
    assert!(
        svg.contains(r#"width="800" height="50" viewBox="0 0 800 50""#),
        "{svg}"
    );
    assert!(svg.contains(">hi</text>"), "{svg}");
    // Deterministic.
    assert_eq!(svg, run(&["--paint-svg", "-"], PAGE));
    // Nothing blinks or rounds unless asked.
    assert!(!svg.contains("<animate"));
    assert!(!svg.contains("frame"));
}

#[test]
fn blink_marks_the_elements_with_the_class() {
    let svg = run(&["--paint-svg", "-", "--blink", "--radius", "12"], PAGE);
    assert_eq!(svg.matches("<animate ").count(), 1, "{svg}");
    assert!(svg.contains(r#"rx="12""#), "{svg}");
    noonoo::xml::parse(&svg).expect("valid XML");
}

#[test]
fn text_becomes_shared_glyph_outlines_with_a_font() {
    let font = "/usr/share/fonts/TTF/DejaVuSansMono.ttf";
    if !std::path::Path::new(font).exists() {
        return;
    }
    let page = r#"<body style="margin:0;font-family:monospace"><div style="white-space:pre">aaa</div><div>aa</div>"#;
    let svg = run(&["--paint-svg", "-", "--font", font, "--rows"], page);
    assert_eq!(svg.matches("<path id=").count(), 1, "{svg}");
    assert_eq!(svg.matches("<use ").count(), 5, "{svg}");
    assert!(
        svg.contains(r#"id="row-0""#) && svg.contains(r#"id="row-1""#),
        "{svg}"
    );
    noonoo::xml::parse(&svg).expect("valid XML");
}

#[test]
fn control_characters_in_the_page_do_not_break_the_xml() {
    let svg = run(&["--paint-svg", "-"], "<body>a&#1;b&#31;c</body>");
    assert!(
        svg.chars()
            .all(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')),
        "{svg:?}"
    );
    // A strict reader too, when one is installed.
    let path = std::env::temp_dir().join(format!("noonoo-ctrl-{}.svg", std::process::id()));
    std::fs::write(&path, &svg).unwrap();
    if let Ok(status) = Command::new("xmllint").arg("--noout").arg(&path).status() {
        assert!(status.success(), "{svg}");
    }
    let _ = std::fs::remove_file(path);
}

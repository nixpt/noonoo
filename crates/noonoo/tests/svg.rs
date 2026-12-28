//! SVG paints, as an `<img>` and inline.

use noonoo::engine::Engine;
use noonoo::geometry::{Point, Rect, Size};
use noonoo::paint::{Command, CommandList};
use noonoo::text::MetricShaper;

/// Is `at` inside the shape, by the non-zero rule?
fn inside(contours: &[Vec<Point>], at: Point) -> bool {
    let mut winding = 0;
    for contour in contours {
        for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
            let side = (b.x - a.x) * (at.y - a.y) - (at.x - a.x) * (b.y - a.y);
            if a.y <= at.y && b.y > at.y && side > 0.0 {
                winding += 1;
            } else if a.y > at.y && b.y <= at.y && side < 0.0 {
                winding -= 1;
            }
        }
    }
    winding != 0
}

/// The colour on top at `at` in page coordinates, through the translations
/// an SVG image is drawn under.
fn color_at(list: &CommandList, at: Point) -> Option<(u8, u8, u8)> {
    let mut offsets = vec![(0.0, 0.0)];
    let mut top = None;
    for command in list.commands() {
        let (dx, dy) = offsets[offsets.len() - 1];
        let local = Point::new(at.x - dx, at.y - dy);
        match command {
            Command::PushTransform { matrix } => offsets.push((dx + matrix[4], dy + matrix[5])),
            Command::PopTransform => {
                offsets.pop();
            }
            Command::FillPolygon { points, color }
                if inside(std::slice::from_ref(points), local) =>
            {
                top = Some((color.r, color.g, color.b));
            }
            Command::FillContours { contours, color } if inside(contours, local) => {
                top = Some((color.r, color.g, color.b));
            }
            _ => {}
        }
    }
    top
}

fn paint(engine: &Engine) -> CommandList {
    let list = engine.paint(Size::new(400.0, 300.0), &MetricShaper);
    assert!(
        !list
            .commands()
            .iter()
            .any(|c| matches!(c, Command::DrawImage { .. })),
        "an SVG was left for the renderer to decode"
    );
    list
}

fn clip(list: &CommandList) -> Vec<Rect> {
    list.commands()
        .iter()
        .filter_map(|c| match c {
            Command::PushLayer { clip, .. } => *clip,
            _ => None,
        })
        .collect()
}

#[test]
fn an_inline_svg_paints_its_shapes_in_its_box() {
    // A ring: two circles in one even-odd path, so the middle is a hole.
    let engine = Engine::from_html(
        r#"<body style="margin:0;color:#00f"><svg width="100" height="100" viewBox="0 0 10 10">
<path fill="currentColor" fill-rule="evenodd" d="M5 0a5 5 0 1 1 0 10a5 5 0 1 1 0-10zM5 2.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5z"/>
</svg></body>"#,
    );
    let list = paint(&engine);
    assert_eq!(clip(&list), [Rect::new(0.0, 0.0, 100.0, 100.0)]);
    let blue = Some((0, 0, 255));
    assert_eq!(color_at(&list, Point::new(50.0, 10.0)), blue);
    assert_eq!(color_at(&list, Point::new(50.0, 50.0)), None, "the hole");
    // On the curve's side of the chord from the top to the right: a curve
    // flattened to its end points would miss it.
    assert_eq!(color_at(&list, Point::new(82.0, 18.0)), blue);
}

#[test]
fn an_img_svg_is_sized_from_its_root_and_scales_with_its_box() {
    let dir = std::env::temp_dir().join(format!("noonoo-svg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // No `viewBox`: the width and height stand in for one in an image.
    std::fs::write(
        dir.join("a.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect x="20" width="20" height="20" fill="#f00"/></svg>"##,
    )
    .unwrap();
    let mut engine = Engine::from_html(
        r#"<body style="margin:0"><img src="a.svg"><br><img src="a.svg" width="80">"#,
    );
    engine.set_base_url(format!("{}/index.html", dir.display()));
    engine.set_loader(noonoo::net::FileLoader);
    engine.load_resources();
    assert!(engine.poll_resources());
    let list = paint(&engine);
    std::fs::remove_dir_all(&dir).unwrap();

    let boxes = clip(&list);
    let sizes: Vec<(f32, f32)> = boxes.iter().map(|r| (r.width, r.height)).collect();
    assert_eq!(sizes, [(40.0, 20.0), (80.0, 40.0)]);
    let red = Some((255, 0, 0));
    for (at, expected) in [((10.0, 10.0), None), ((30.0, 10.0), red)] {
        assert_eq!(color_at(&list, Point::new(at.0, at.1)), expected);
    }
    // The second image is twice the size, on its own line.
    let top = second_top(&list);
    assert_eq!(color_at(&list, Point::new(20.0, top + 20.0)), None);
    assert_eq!(color_at(&list, Point::new(60.0, top + 20.0)), red);
}

/// The page `y` of the second image drawn.
fn second_top(list: &CommandList) -> f32 {
    list.commands()
        .iter()
        .filter_map(|c| match c {
            Command::PushTransform { matrix } => Some(matrix[5]),
            _ => None,
        })
        .nth(1)
        .unwrap()
}

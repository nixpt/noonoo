//! `fill-rule="evenodd"` on paths of many subpaths.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use noonoo_svg::{Geometry, Svg};

/// One even-odd path of `d`, parsed, as its subpaths' points.
fn subpaths(d: &str) -> Vec<Vec<(f32, f32)>> {
    let svg = Svg::parse(&format!(
        r#"<svg><path fill-rule="evenodd" d="{d}"/></svg>"#
    ));
    let Geometry::Subpaths(subpaths) = &svg.shapes[0].geometry else {
        panic!("expected subpaths");
    };
    subpaths.iter().map(|(points, _)| points.clone()).collect()
}

/// Which way a contour winds.
fn winding(points: &[(f32, f32)]) -> f32 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum::<f32>()
        .signum()
}

/// `count` concentric circles, each two arcs, all wound the same way.
fn rings(count: usize) -> String {
    let mut d = String::new();
    for r in 1..=count {
        let across = 2 * r;
        let _ = write!(
            d,
            "M-{r} 0a{r} {r} 0 1 0 {across} 0a{r} {r} 0 1 0 -{across} 0Z"
        );
    }
    d
}

#[test]
fn nested_rings_alternate() {
    let rings = subpaths(&rings(20));
    for pair in rings.windows(2) {
        assert_ne!(winding(&pair[0]), winding(&pair[1]));
    }
}

#[test]
fn many_separate_contours_keep_their_holes() {
    let mut d = String::new();
    for i in 0..1000 {
        let x = i * 20;
        let _ = write!(d, "M{x} 0h10v10h-10ZM{} 2h6v6h-6Z", x + 2);
    }
    for pair in subpaths(&d).chunks(2) {
        assert_ne!(winding(&pair[0]), winding(&pair[1]));
    }
}

#[test]
fn a_very_large_path_parses_quickly() {
    let d = rings(2000);
    let began = Instant::now();
    let rings = subpaths(&d);
    let took = began.elapsed();
    assert!(took < Duration::from_secs(1), "took {took:?}");
    // Past the limit every contour keeps the winding it was written with.
    assert_eq!(rings.len(), 2000);
    assert!(
        rings
            .windows(2)
            .all(|pair| winding(&pair[0]) == winding(&pair[1]))
    );
}

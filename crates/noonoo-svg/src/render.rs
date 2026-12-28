//! Rendering the shape model to paint commands.

use noonoo_css::Color;
use noonoo_geometry::{Point, Size};
use noonoo_paint::{Command, CommandList};

use crate::{Geometry, Svg};

pub(crate) fn to_commands(svg: &Svg, viewport: Size) -> CommandList {
    let (scale_x, scale_y, offset_x, offset_y) = fit(svg, viewport);
    let mut out = CommandList::default();

    for shape in &svg.shapes {
        let map = |(x, y): (f32, f32)| {
            let (x, y) = shape.transform.apply(x, y);
            Point::new(x * scale_x + offset_x, y * scale_y + offset_y)
        };
        let subpaths: Vec<(Vec<Point>, bool)> = subpaths(&shape.geometry)
            .into_iter()
            .map(|(points, closed)| (points.into_iter().map(map).collect(), closed))
            .collect();

        if let Some(color) = shape.fill {
            let contours: Vec<Vec<Point>> = subpaths
                .iter()
                .filter(|(points, _)| points.len() >= 3)
                .map(|(points, _)| points.clone())
                .collect();
            fill(&mut out, contours, color);
        }

        if let Some((color, width)) = shape.stroke {
            let width = (width * scale_x.abs().max(scale_y.abs())).max(0.5);
            fill(&mut out, stroke(&subpaths, width), color);
        }
    }

    out
}

fn fill(out: &mut CommandList, mut contours: Vec<Vec<Point>>, color: Color) {
    if contours.len() > 1 {
        out.0.push(Command::FillContours { contours, color });
    } else if let Some(points) = contours.pop() {
        out.0.push(Command::FillPolygon { points, color });
    }
}

/// The outline of a stroke: a quad per edge and, where the line is wide
/// enough to show them, a disc per joint (round joins). All wind the same
/// way, so one non-zero fill is their union and a translucent stroke is not
/// painted twice where they overlap.
fn stroke(subpaths: &[(Vec<Point>, bool)], width: f32) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    for (points, closed) in subpaths {
        let count = points.len();
        if count < 2 {
            continue;
        }
        let edges = if *closed { count } else { count - 1 };
        for i in 0..edges {
            if let Some(quad) = segment_quad(points[i], points[(i + 1) % count], width) {
                out.push(quad.to_vec());
            }
        }
        if width >= 1.5 {
            let joints = if *closed {
                &points[..]
            } else {
                &points[1..count - 1]
            };
            out.extend(joints.iter().map(|&at| disc(at, width / 2.0)));
        }
    }
    out
}

fn disc(at: Point, radius: f32) -> Vec<Point> {
    let mut points: Vec<Point> = ellipse_points(at.x, at.y, radius, radius)
        .into_iter()
        .step_by(4)
        .map(|(x, y)| Point::new(x, y))
        .collect();
    // Wound as `segment_quad` winds.
    points.reverse();
    points
}

/// Fit the SVG (via `viewBox`, else 1:1) into the viewport.
fn fit(svg: &Svg, viewport: Size) -> (f32, f32, f32, f32) {
    match svg.view_box {
        Some([min_x, min_y, width, height]) if width > 0.0 && height > 0.0 => {
            let mut scale_x = viewport.width / width;
            let mut scale_y = viewport.height / height;
            if !svg.stretch {
                // `xMidYMid meet`, the default: one scale, centred.
                scale_x = scale_x.min(scale_y);
                scale_y = scale_x;
            }
            (
                scale_x,
                scale_y,
                (viewport.width - width * scale_x) / 2.0 - min_x * scale_x,
                (viewport.height - height * scale_y) / 2.0 - min_y * scale_y,
            )
        }
        _ => (1.0, 1.0, 0.0, 0.0),
    }
}

/// The geometry as polylines, each with whether it is closed.
fn subpaths(geometry: &Geometry) -> Vec<(Vec<(f32, f32)>, bool)> {
    let one = match geometry {
        Geometry::Rect {
            x,
            y,
            width,
            height,
        } => (
            vec![
                (*x, *y),
                (*x + width, *y),
                (*x + width, *y + height),
                (*x, *y + height),
            ],
            true,
        ),
        Geometry::Circle { cx, cy, r } => (ellipse_points(*cx, *cy, *r, *r), true),
        Geometry::Ellipse { cx, cy, rx, ry } => (ellipse_points(*cx, *cy, *rx, *ry), true),
        Geometry::Line { x1, y1, x2, y2 } => (vec![(*x1, *y1), (*x2, *y2)], false),
        Geometry::Polygon(vertices) => (vertices.clone(), true),
        Geometry::Polyline(vertices) => (vertices.clone(), false),
        Geometry::Path { points, closed } => (points.clone(), *closed),
        Geometry::Subpaths(subpaths) => return subpaths.clone(),
    };
    vec![one]
}

fn ellipse_points(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<(f32, f32)> {
    const SEGMENTS: usize = 48;
    (0..SEGMENTS)
        .map(|k| {
            let angle = std::f32::consts::TAU * k as f32 / SEGMENTS as f32;
            (cx + rx * angle.cos(), cy + ry * angle.sin())
        })
        .collect()
}

/// A stroke quad around the segment `a → b`, `width` wide.
fn segment_quad(a: Point, b: Point, width: f32) -> Option<[Point; 4]> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = (dx * dx + dy * dy).sqrt();
    if length == 0.0 {
        return None;
    }
    let half = width / 2.0;
    let (nx, ny) = (-dy / length * half, dx / length * half);
    Some([
        Point::new(a.x + nx, a.y + ny),
        Point::new(b.x + nx, b.y + ny),
        Point::new(b.x - nx, b.y - ny),
        Point::new(a.x - nx, a.y - ny),
    ])
}

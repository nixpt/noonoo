//! Parsing SVG into the shape model, reusing the XML parser and DOM.

use noonoo_css::Color;
use noonoo_dom::{Document, NodeId};

use crate::{Geometry, Shape, Svg, Transform};

pub(crate) fn parse(source: &str) -> Svg {
    read(source, false)
}

/// Parse an SVG used as an image: with no `viewBox`, an absolute `width` and
/// `height` stand in for one, so the picture scales with the image's box.
pub(crate) fn parse_image(source: &str) -> Svg {
    read(source, true)
}

fn read(source: &str, as_image: bool) -> Svg {
    // SVG is XML: parse it strictly. A file that is not well-formed yields no
    // shapes rather than a best-effort tree.
    let Ok(document) = noonoo_xml::parse(source) else {
        return Svg::default();
    };
    let Some(root) = document.get_elements_by_tag_name("svg").into_iter().next() else {
        return Svg::default();
    };

    let size = |name: &str| {
        attr(&document, root, name)
            .filter(|value| !value.trim().ends_with('%'))
            .and_then(|value| number(&value))
    };
    let (width, height) = (size("width"), size("height"));
    let mut view_box = attr(&document, root, "viewBox").and_then(|value| parse_view_box(&value));
    if as_image && view_box.is_none() {
        view_box = width.zip(height).map(|(w, h)| [0.0, 0.0, w, h]);
    }
    let stretch = attr(&document, root, "preserveAspectRatio")
        .is_some_and(|value| value.trim().starts_with("none"));

    let mut shapes = Vec::new();
    let style = Style::default().with(&document, root);
    walk(&document, root, Transform::IDENTITY, style, 1, &mut shapes);
    Svg {
        width: width.unwrap_or(300.0),
        height: height.unwrap_or(150.0),
        view_box,
        stretch,
        shapes,
    }
}

/// The paint properties an element hands down to its children.
#[derive(Clone, Copy)]
struct Style {
    fill: Option<Color>,
    stroke: Option<Color>,
    stroke_width: f32,
    opacity: f32,
    even_odd: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: Some(Color::BLACK),
            stroke: None,
            stroke_width: 1.0,
            opacity: 1.0,
            even_odd: false,
        }
    }
}

impl Style {
    /// This style with `node`'s own properties over it. A `style` attribute
    /// wins over the presentation attribute of the same name.
    fn with(mut self, document: &Document, node: NodeId) -> Self {
        let inline = attr(document, node, "style").unwrap_or_default();
        let property = |name: &str| {
            inline
                .split(';')
                .filter_map(|declaration| declaration.split_once(':'))
                .find(|(key, _)| key.trim() == name)
                .map(|(_, value)| value.trim().to_owned())
                .or_else(|| attr(document, node, name))
                .filter(|value| value.trim() != "inherit")
        };
        let paint = |value: String| match value.trim() {
            "none" => None,
            spec => color(spec),
        };
        if let Some(value) = property("fill") {
            self.fill = paint(value);
        }
        if let Some(value) = property("stroke") {
            self.stroke = paint(value);
        }
        if let Some(width) = property("stroke-width").and_then(|value| number(&value)) {
            self.stroke_width = width;
        }
        // Group opacity is applied to each shape, not to the group as one.
        if let Some(opacity) = property("opacity").and_then(|value| number(&value)) {
            self.opacity *= opacity.clamp(0.0, 1.0);
        }
        if let Some(rule) = property("fill-rule") {
            self.even_odd = rule.trim() == "evenodd";
        }
        self
    }
}

/// Levels of elements below the root `<svg>` that are read; anything nested
/// deeper is skipped.
const MAX_NESTING: usize = 512;

/// Read the children of `node`, which are `depth` levels below the root.
fn walk(
    document: &Document,
    node: NodeId,
    transform: Transform,
    style: Style,
    depth: usize,
    out: &mut Vec<Shape>,
) {
    if depth > MAX_NESTING {
        return;
    }
    for child in document.tree().children(node).to_vec() {
        let Some(element) = document.element(child) else {
            continue;
        };
        let local = attr(document, child, "transform")
            .map(|value| parse_transform(&value))
            .unwrap_or(Transform::IDENTITY);
        let transform = Transform::compose(transform, local);
        match element.name.as_str() {
            "g" | "a" => {
                let style = style.with(document, child);
                walk(document, child, transform, style, depth + 1, out);
            }
            "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "path" => {
                let style = style.with(document, child);
                if let Some(shape) = shape(document, child, transform, style) {
                    out.push(shape);
                }
            }
            _ => {}
        }
    }
}

fn shape(document: &Document, node: NodeId, transform: Transform, style: Style) -> Option<Shape> {
    let name = document.element(node)?.name.clone();
    let mut geometry = geometry(document, node, &name)?;
    if style.even_odd
        && let Geometry::Subpaths(subpaths) = &mut geometry
    {
        wind_by_depth(subpaths);
    }
    Some(Shape {
        geometry,
        fill: style.fill.map(|color| with_opacity(color, style.opacity)),
        stroke: style
            .stroke
            .map(|color| (with_opacity(color, style.opacity), style.stroke_width)),
        transform,
    })
}

/// Subpaths beyond which an even-odd path is not re-wound.
const MAX_SUBPATHS: usize = 4096;

/// Outline edges tested, over one path, beyond which it is not re-wound.
const MAX_EDGE_TESTS: usize = 2_000_000;

/// Points of a contour, evenly spaced, that stand for it.
const SAMPLES: usize = 9;

/// Turn an even-odd fill into the non-zero one paint has: wind each contour
/// by how many larger ones enclose most of it, so holes stay holes. Exact for
/// contours that nest, and close for two that cross (a gear's teeth over its
/// hub). A path past the limits above is left as it is, filled as non-zero.
fn wind_by_depth(subpaths: &mut [(Vec<(f32, f32)>, bool)]) {
    if let Some(reverse) = reversals(subpaths) {
        for ((points, _), reverse) in subpaths.iter_mut().zip(reverse) {
            if reverse {
                points.reverse();
            }
        }
    }
}

/// Which contours to reverse, or `None` when the path is past the limits.
fn reversals(subpaths: &[(Vec<(f32, f32)>, bool)]) -> Option<Vec<bool>> {
    if subpaths.len() > MAX_SUBPATHS {
        return None;
    }
    let areas: Vec<f32> = subpaths
        .iter()
        .map(|(points, _)| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
                .sum()
        })
        .collect();
    // Each contour's bounding box, as its least and greatest corners.
    let bounds: Vec<((f32, f32), (f32, f32))> = subpaths
        .iter()
        .map(|(points, _)| {
            let empty = (
                (f32::INFINITY, f32::INFINITY),
                (f32::NEG_INFINITY, f32::NEG_INFINITY),
            );
            points.iter().fold(empty, |(low, high), &(x, y)| {
                ((low.0.min(x), low.1.min(y)), (high.0.max(x), high.1.max(y)))
            })
        })
        .collect();
    let mut budget = MAX_EDGE_TESTS;
    subpaths
        .iter()
        .enumerate()
        .map(|(index, (points, _))| {
            let count = points.len().min(SAMPLES);
            let samples: Vec<(f32, f32)> = (0..count)
                .map(|i| points[i * points.len() / count])
                .collect();
            let mut depth = 0;
            for (other, (outline, _)) in subpaths.iter().enumerate() {
                if areas[other].abs() <= areas[index].abs() {
                    continue;
                }
                // A point outside the box is outside the outline.
                let (low, high) = bounds[other];
                let near = samples.iter().copied().filter(|&(x, y)| {
                    (low.0..=high.0).contains(&x) && (low.1..=high.1).contains(&y)
                });
                let candidates = near.clone().count();
                if candidates * 2 <= count {
                    continue;
                }
                budget = budget.checked_sub(candidates * outline.len())?;
                if near.filter(|&at| contains(outline, at)).count() * 2 > count {
                    depth += 1;
                }
            }
            Some((areas[index] < 0.0) != (depth % 2 == 1))
        })
        .collect()
}

fn contains(outline: &[(f32, f32)], (x, y): (f32, f32)) -> bool {
    let mut inside = false;
    for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            inside = !inside;
        }
    }
    inside
}

fn geometry(document: &Document, node: NodeId, name: &str) -> Option<Geometry> {
    let n = |key: &str| attr(document, node, key).and_then(|value| number(&value));
    match name {
        "rect" => Some(Geometry::Rect {
            x: n("x").unwrap_or(0.0),
            y: n("y").unwrap_or(0.0),
            width: n("width").unwrap_or(0.0),
            height: n("height").unwrap_or(0.0),
        }),
        "circle" => Some(Geometry::Circle {
            cx: n("cx").unwrap_or(0.0),
            cy: n("cy").unwrap_or(0.0),
            r: n("r").unwrap_or(0.0),
        }),
        "ellipse" => Some(Geometry::Ellipse {
            cx: n("cx").unwrap_or(0.0),
            cy: n("cy").unwrap_or(0.0),
            rx: n("rx").unwrap_or(0.0),
            ry: n("ry").unwrap_or(0.0),
        }),
        "line" => Some(Geometry::Line {
            x1: n("x1").unwrap_or(0.0),
            y1: n("y1").unwrap_or(0.0),
            x2: n("x2").unwrap_or(0.0),
            y2: n("y2").unwrap_or(0.0),
        }),
        "polygon" => Some(Geometry::Polygon(point_pairs(
            &attr(document, node, "points").unwrap_or_default(),
        ))),
        "polyline" => Some(Geometry::Polyline(point_pairs(
            &attr(document, node, "points").unwrap_or_default(),
        ))),
        "path" => {
            let mut subpaths = crate::path::parse(&attr(document, node, "d").unwrap_or_default());
            Some(if subpaths.len() > 1 {
                Geometry::Subpaths(subpaths)
            } else {
                let (points, closed) = subpaths.pop().unwrap_or_default();
                Geometry::Path { points, closed }
            })
        }
        _ => None,
    }
}

fn attr(document: &Document, node: NodeId, name: &str) -> Option<String> {
    document.element(node)?.attr(name).map(str::to_owned)
}

/// Parse a leading number, ignoring any CSS unit suffix (`10px`, `50%`).
fn number(text: &str) -> Option<f32> {
    let numeric: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
        .collect();
    numeric.parse().ok()
}

fn numbers(text: &str) -> Vec<f32> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn point_pairs(text: &str) -> Vec<(f32, f32)> {
    numbers(text)
        .chunks(2)
        .filter(|chunk| chunk.len() == 2)
        .map(|chunk| (chunk[0], chunk[1]))
        .collect()
}

fn parse_view_box(text: &str) -> Option<[f32; 4]> {
    let values = numbers(text);
    (values.len() == 4).then(|| [values[0], values[1], values[2], values[3]])
}

fn color(spec: &str) -> Option<Color> {
    let spec = spec.trim();
    if let Some(hex) = spec.strip_prefix('#') {
        return Color::from_hex(hex);
    }
    Color::named(spec).or(Some(Color::BLACK))
}

fn with_opacity(color: Color, opacity: f32) -> Color {
    let alpha = (color.a as f32 * opacity.clamp(0.0, 1.0)).round() as u8;
    Color::rgba(color.r, color.g, color.b, alpha)
}

fn parse_transform(text: &str) -> Transform {
    let mut transform = Transform::IDENTITY;
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let name = rest[..open]
            .split(|c: char| !c.is_ascii_alphabetic())
            .next_back()
            .unwrap_or("");
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let args = numbers(&rest[open + 1..open + close]);
        let step = match name {
            "translate" => Transform {
                sx: 1.0,
                sy: 1.0,
                tx: args.first().copied().unwrap_or(0.0),
                ty: args.get(1).copied().unwrap_or(0.0),
            },
            "scale" => {
                let sx = args.first().copied().unwrap_or(1.0);
                let sy = args.get(1).copied().unwrap_or(sx);
                Transform {
                    sx,
                    sy,
                    tx: 0.0,
                    ty: 0.0,
                }
            }
            // A skew or rotation has no place in `Transform`: it is dropped.
            "matrix" if args.len() == 6 && args[1] == 0.0 && args[2] == 0.0 => Transform {
                sx: args[0],
                sy: args[3],
                tx: args[4],
                ty: args[5],
            },
            _ => Transform::IDENTITY,
        };
        transform = Transform::compose(transform, step);
        rest = &rest[open + close + 1..];
    }
    transform
}

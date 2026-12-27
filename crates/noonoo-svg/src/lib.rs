//! # noonoo-svg
//!
//! An SVG **subset** — parse shapes and render them to [`noonoo_paint`]
//! commands. This is the Phase E remainder (`docs/DEPENDENCY-EXIT.md`).
//!
//! SVG is XML, so the parser reuses `noonoo-xml` and `noonoo-dom`, then walks
//! the tree into a small shape model and flattens it to polygons and stroke
//! quads for the command stream. A file that is not well-formed XML parses to an
//! empty document — strict, and honest about it.
//!
//! Supported: `<svg>` / `<g>`, `<rect>`, `<circle>`, `<ellipse>`, `<line>`,
//! `<polygon>`, `<polyline>`, `<path>` (every command; curves and arcs are
//! flattened), `fill` / `fill-rule` / `stroke` / `stroke-width` / `opacity`
//! (inherited, as attributes or in `style`), `transform` (`translate` +
//! `scale`), and `viewBox` fit with `preserveAspectRatio`. Elements more
//! than 512 levels below the root are skipped. Not yet: stylesheets, `<use>`, rotation, gradients, clips, masks and text.
//!
//! The other way round, [`to_svg`] writes a paint command list as SVG
//! (glyph outlines shared through `<defs>`; see [`WriteOptions`]).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod parse;
mod path;
mod render;
mod write;

pub use write::{WriteOptions, to_svg};

use noonoo_css::Color;
use noonoo_geometry::{Rect, Size};
use noonoo_paint::{Command, CommandList, ImageFormat};

/// An affine transform limited to independent axis scaling and translation.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Transform {
    /// Horizontal scale.
    pub sx: f32,
    /// Vertical scale.
    pub sy: f32,
    /// Horizontal translation.
    pub tx: f32,
    /// Vertical translation.
    pub ty: f32,
}

impl Transform {
    /// The identity transform.
    pub const IDENTITY: Transform = Transform {
        sx: 1.0,
        sy: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Apply to a point.
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.sx + self.tx, y * self.sy + self.ty)
    }

    /// Compose `parent ∘ child`.
    pub fn compose(parent: Transform, child: Transform) -> Transform {
        Transform {
            sx: child.sx * parent.sx,
            sy: child.sy * parent.sy,
            tx: child.tx * parent.sx + parent.tx,
            ty: child.ty * parent.sy + parent.ty,
        }
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// A shape's geometry, in user units (before transform).
#[derive(Clone, PartialEq, Debug)]
pub enum Geometry {
    /// A rectangle.
    Rect {
        /// Left.
        x: f32,
        /// Top.
        y: f32,
        /// Width.
        width: f32,
        /// Height.
        height: f32,
    },
    /// A circle.
    Circle {
        /// Centre x.
        cx: f32,
        /// Centre y.
        cy: f32,
        /// Radius.
        r: f32,
    },
    /// An ellipse.
    Ellipse {
        /// Centre x.
        cx: f32,
        /// Centre y.
        cy: f32,
        /// Radius x.
        rx: f32,
        /// Radius y.
        ry: f32,
    },
    /// A line segment.
    Line {
        /// Start x.
        x1: f32,
        /// Start y.
        y1: f32,
        /// End x.
        x2: f32,
        /// End y.
        y2: f32,
    },
    /// A closed polygon.
    Polygon(Vec<(f32, f32)>),
    /// An open polyline.
    Polyline(Vec<(f32, f32)>),
    /// A flattened path.
    Path {
        /// The vertices.
        points: Vec<(f32, f32)>,
        /// Whether the path was closed with `Z`.
        closed: bool,
    },
    /// A path of several subpaths, filled as one shape so inner ones can cut
    /// holes: each one's vertices, and whether `Z` closed it.
    Subpaths(Vec<(Vec<(f32, f32)>, bool)>),
}

/// A drawable shape.
#[derive(Clone, PartialEq, Debug)]
pub struct Shape {
    /// The geometry.
    pub geometry: Geometry,
    /// The fill colour (`None` when `fill="none"`).
    pub fill: Option<Color>,
    /// The stroke colour and width (`None` when stroking is off).
    pub stroke: Option<(Color, f32)>,
    /// The accumulated transform.
    pub transform: Transform,
}

/// A parsed SVG document.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Svg {
    /// Intrinsic width.
    pub width: f32,
    /// Intrinsic height.
    pub height: f32,
    /// The `viewBox` (min-x, min-y, width, height), if given.
    pub view_box: Option<[f32; 4]>,
    /// `preserveAspectRatio="none"`: fit the `viewBox` to each axis on its
    /// own, rather than scaled evenly and centred.
    pub stretch: bool,
    /// The flattened shapes.
    pub shapes: Vec<Shape>,
}

impl Svg {
    /// Parse SVG text.
    pub fn parse(source: &str) -> Svg {
        parse::parse(source)
    }

    /// Render to paint commands, fit to `viewport`.
    pub fn to_commands(&self, viewport: Size) -> CommandList {
        render::to_commands(self, viewport)
    }
}

/// Parse SVG text and render it to paint commands.
pub fn render(source: &str, viewport: Size) -> CommandList {
    Svg::parse(source).to_commands(viewport)
}

/// Replace each SVG [`Command::DrawImage`] in `list` (an `<img>` or an inline
/// `<svg>`) with the commands that draw it, clipped to its rectangle, so a
/// renderer needs no SVG support of its own.
pub fn expand_images(list: &mut CommandList) {
    let is_svg = |command: &Command| matches!(command, Command::DrawImage { image, .. } if image.format == ImageFormat::Svg);
    if !list.0.iter().any(is_svg) {
        return;
    }
    let mut out = Vec::with_capacity(list.0.len());
    for command in std::mem::take(&mut list.0) {
        match command {
            Command::DrawImage { rect, image } if image.format == ImageFormat::Svg => {
                let source = std::str::from_utf8(&image.data).unwrap_or_default();
                let inner = parse::parse_image(source).to_commands(rect.size());
                if inner.is_empty() {
                    continue;
                }
                out.push(Command::PushTransform {
                    matrix: [1.0, 0.0, 0.0, 1.0, rect.x, rect.y],
                });
                out.push(Command::PushLayer {
                    clip: Some(Rect::new(0.0, 0.0, rect.width, rect.height)),
                    alpha: 1.0,
                });
                out.extend(inner.0);
                out.push(Command::PopLayer);
                out.push(Command::PopTransform);
            }
            other => out.push(other),
        }
    }
    list.0 = out;
}

/// The version of this crate, taken from the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;
    use noonoo_paint::Command;

    fn commands(source: &str) -> CommandList {
        render(source, Size::new(100.0, 100.0))
    }

    #[test]
    fn renders_a_filled_rect() {
        let list = commands(
            r#"<svg width="10" height="10"><rect x="0" y="0" width="10" height="10" fill="red"/></svg>"#,
        );
        assert!(matches!(
            &list.commands()[0],
            Command::FillPolygon { points, color } if points.len() == 4 && *color == Color::rgb(255, 0, 0)
        ));
    }

    /// A character that is not a command, separator or number is skipped.
    /// It used to stall the path tokenizer forever, so the render runs on a
    /// thread with a deadline.
    #[test]
    fn a_stray_character_in_a_path_is_skipped() {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let list = commands("<svg><path d=\"M0 0 L10 0 \u{1714}L10 10 # Z\"/></svg>");
            let _ = done.send(list);
        });
        let list = wait
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the path parser hung");
        let Command::FillPolygon { points, .. } = &list.commands()[0] else {
            panic!("expected a polygon");
        };
        assert_eq!(points.len(), 3);
    }

    /// A number after `Z` is an error: the path stops there, as a browser
    /// renders up to the first error. It used to repeat `Z` forever.
    #[test]
    fn a_number_after_close_path_ends_the_path() {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(commands(
                "<svg><path d=\"M0 0 L10 0 L10 10 Z5 M50 50\"/></svg>",
            ));
        });
        let list = wait
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the path parser hung");
        let Command::FillPolygon { points, .. } = &list.commands()[0] else {
            panic!("expected a polygon");
        };
        assert_eq!(points.len(), 3);
    }

    #[test]
    fn tessellates_a_circle() {
        let list = commands(r#"<svg><circle cx="5" cy="5" r="5"/></svg>"#);
        let Command::FillPolygon { points, .. } = &list.commands()[0] else {
            panic!("expected a polygon");
        };
        assert_eq!(points.len(), 48);
    }

    #[test]
    fn view_box_scales_to_the_viewport() {
        let list = render(
            r#"<svg viewBox="0 0 10 10"><rect width="10" height="10"/></svg>"#,
            Size::new(100.0, 100.0),
        );
        let Command::FillPolygon { points, .. } = &list.commands()[0] else {
            panic!();
        };
        // 10 user units across a 100px viewport -> the far corner is at 100.
        assert!((points[2].x - 100.0).abs() < 0.001);
        assert!((points[2].y - 100.0).abs() < 0.001);
    }

    #[test]
    fn strokes_a_line() {
        let list = commands(
            r#"<svg><line x1="0" y1="0" x2="10" y2="0" stroke="black" stroke-width="2"/></svg>"#,
        );
        // A stroked line becomes a quad; fill="none" by default for <line>.
        assert!(
            matches!(&list.commands()[0], Command::FillPolygon { points, .. } if points.len() == 4)
        );
    }

    #[test]
    fn fills_are_none_by_default_on_open_shapes() {
        let list =
            commands(r#"<svg><polyline points="0,0 10,0 10,10" fill="none" stroke="red"/></svg>"#);
        // Two stroked edges → two quads in one fill, and no fill of its own.
        assert!(
            matches!(list.commands(), [Command::FillContours { contours, .. }] if contours.len() == 2)
        );
    }

    #[test]
    fn tolerates_an_xml_prolog_and_comments() {
        let list = commands(
            r#"<?xml version="1.0"?><!-- icon --><svg width="10" height="10"><rect width="10" height="10" fill="red"/></svg>"#,
        );
        assert!(matches!(&list.commands()[0], Command::FillPolygon { .. }));
    }

    #[test]
    fn a_malformed_document_renders_nothing() {
        // `<rect>` is never closed, so the XML parser refuses the document and
        // there is nothing to draw — rather than a guessed tree.
        let list = commands(r#"<svg><rect width="10" height="10"></svg>"#);
        assert_eq!(list.len(), 0);
    }
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

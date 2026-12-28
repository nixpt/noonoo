//! The writer: paint commands to SVG text, the inverse of [`crate::render`].
//!
//! It lives in `noonoo-svg` because that crate already owns the SVG side of
//! the command stream, and `noonoo-paint` stays free of any one output
//! format. The output needs no font: text painted as glyph outlines
//! ([`Command::FillContours`]) becomes one `<path>` per *distinct* glyph in
//! `<defs>`, drawn wherever it occurs with a `<use>`.
//!
//! Text is written with characters XML 1.0 forbids replaced by U+FFFD, and a
//! command holding a non-finite number (NaN, infinity) is skipped, so the
//! output is always well-formed XML with valid numbers. A skipped push opens a
//! plain `<g>` instead, keeping its pop balanced.
//!
//! The text is deterministic: the same commands and options give the same
//! bytes (numbers are rounded to two decimals; ids count up in order of first
//! use).
//!
//! Options ([`WriteOptions`]) are opt-in extras for pictures that animate:
//!
//! * [`rows`](WriteOptions::rows) wraps each line of glyphs in a
//!   `<g id="row-N">`, so a stylesheet or script can address it (a typing
//!   animation, say);
//! * [`blink`](WriteOptions::blink) makes the fills painted at the given
//!   rectangles blink, with an SVG `<animate>` (works in `<img>`; it does not
//!   follow `prefers-reduced-motion`, which SMIL cannot see);
//! * [`corner_radius`](WriteOptions::corner_radius) rounds the picture's
//!   corners.

use std::collections::HashMap;
use std::fmt::Write as _;

use noonoo_css::Color;
use noonoo_geometry::{Point, Rect, Size};
use noonoo_paint::{Command, CommandList, GradientGeometry, ImageFormat};

/// Options for [`to_svg`].
#[derive(Clone, Default, PartialEq, Debug)]
#[non_exhaustive]
pub struct WriteOptions {
    /// Wrap each line of glyph outlines in `<g class="row" id="row-N">`
    /// (N counts from 0 in paint order). A line is a run of glyphs with no
    /// other command between them; a new line starts where a glyph does not
    /// overlap the previous glyphs vertically.
    pub rows: bool,
    /// Fills painted at one of these rectangles blink (opacity 1 then 0,
    /// every second or so).
    pub blink: Vec<Rect>,
    /// Round the picture's corners with this radius, in user units.
    pub corner_radius: f32,
}

impl WriteOptions {
    /// Group lines of glyphs, see [`rows`](Self::rows).
    pub fn rows(mut self, rows: bool) -> Self {
        self.rows = rows;
        self
    }

    /// Blink the fills at `rects`, see [`blink`](Self::blink).
    pub fn blink(mut self, rects: Vec<Rect>) -> Self {
        self.blink = rects;
        self
    }

    /// Round the corners, see [`corner_radius`](Self::corner_radius).
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.corner_radius = radius;
        self
    }
}

/// Write `list` as an SVG document of `size` (the `viewBox` starts at the
/// origin; what the commands paint outside it is cropped).
pub fn to_svg(list: &CommandList, size: Size, options: &WriteOptions) -> String {
    let mut writer = Writer {
        options,
        size,
        defs: String::new(),
        body: String::new(),
        glyphs: HashMap::new(),
        glyph_count: 0,
        ids: 0,
        open: Vec::new(),
        row: None,
        rows: 0,
    };
    for command in list.commands() {
        writer.command(command);
    }
    writer.finish()
}

/// What is open on the group stack.
enum Open {
    Layer,
    Transform,
}

struct Writer<'a> {
    options: &'a WriteOptions,
    size: Size,
    defs: String,
    body: String,
    /// Glyph path data (at the origin) to its id.
    glyphs: HashMap<String, usize>,
    glyph_count: usize,
    /// Ids handed out to clips, gradients and filters.
    ids: usize,
    open: Vec<Open>,
    /// The vertical extent of the line of glyphs open now.
    row: Option<(f32, f32)>,
    rows: usize,
}

impl Writer<'_> {
    fn command(&mut self, command: &Command) {
        if !matches!(command, Command::FillContours { .. }) {
            self.close_row();
        }
        if !finite(command) {
            if matches!(
                command,
                Command::PushLayer { .. } | Command::PushTransform { .. }
            ) {
                self.body.push_str("<g>");
                self.open.push(Open::Layer);
            }
            return;
        }
        match command {
            Command::FillRect {
                rect,
                color,
                radius,
            } => {
                let shape = self.rounded(*rect, *radius);
                self.fill_shape(*rect, &shape, *color, "");
            }
            Command::FillGradient {
                rect,
                geometry,
                stops,
                repeating,
            } => {
                let id = self.next_id("gr");
                let spread = if *repeating {
                    r#" spreadMethod="repeat""#
                } else {
                    ""
                };
                let mut stop_list = String::new();
                for stop in stops {
                    let _ = write!(
                        stop_list,
                        r#"<stop offset="{}" stop-color="{}"{}/>"#,
                        num(stop.offset),
                        hex(stop.color),
                        opacity_attr("stop-opacity", stop.color)
                    );
                }
                match geometry {
                    GradientGeometry::Linear { from, to } => {
                        let _ = write!(
                            self.defs,
                            r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" x1="{}" y1="{}" x2="{}" y2="{}"{spread}>{stop_list}</linearGradient>"#,
                            num(from.x),
                            num(from.y),
                            num(to.x),
                            num(to.y)
                        );
                    }
                    GradientGeometry::Radial { center, radius } => {
                        // SVG's radial gradient is a circle: an ellipse is
                        // the circle of the larger radius scaled to fit.
                        let (rx, ry) = *radius;
                        let r = rx.max(ry);
                        let transform = if r > 0.0 && (rx - ry).abs() > f32::EPSILON {
                            format!(
                                r#" gradientTransform="translate({} {}) scale({} {}) translate({} {})""#,
                                num(center.x),
                                num(center.y),
                                num(rx / r),
                                num(ry / r),
                                num(-center.x),
                                num(-center.y)
                            )
                        } else {
                            String::new()
                        };
                        let _ = write!(
                            self.defs,
                            r#"<radialGradient id="{id}" gradientUnits="userSpaceOnUse" cx="{}" cy="{}" r="{}"{transform}{spread}>{stop_list}</radialGradient>"#,
                            num(center.x),
                            num(center.y),
                            num(r)
                        );
                    }
                }
                let _ = write!(
                    self.body,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" fill="url(#{id})"/>"#,
                    num(rect.x),
                    num(rect.y),
                    num(rect.width),
                    num(rect.height)
                );
            }
            Command::FillPolygon { points, color } => {
                let list: Vec<String> = points
                    .iter()
                    .map(|p| format!("{},{}", num(p.x), num(p.y)))
                    .collect();
                let _ = write!(
                    self.body,
                    r#"<polygon points="{}"{}/>"#,
                    list.join(" "),
                    fill_attrs(*color)
                );
            }
            Command::FillContours { contours, color } => self.glyph(contours, *color),
            Command::DrawImage { rect, image } => {
                let mime = match image.format {
                    ImageFormat::Png => "image/png",
                    ImageFormat::Jpeg => "image/jpeg",
                    ImageFormat::Gif => "image/gif",
                    ImageFormat::Webp => "image/webp",
                    ImageFormat::Svg => "image/svg+xml",
                };
                let _ = write!(
                    self.body,
                    r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" href="data:{mime};base64,{}"/>"#,
                    num(rect.x),
                    num(rect.y),
                    num(rect.width),
                    num(rect.height),
                    base64(&image.data)
                );
            }
            Command::DrawText {
                text,
                x,
                y,
                font_size,
                color,
            } => {
                let _ = write!(
                    self.body,
                    r#"<text x="{}" y="{}" font-size="{}" font-family="monospace"{}>{}</text>"#,
                    num(*x),
                    num(*y),
                    num(*font_size),
                    fill_attrs(*color),
                    escape(text)
                );
            }
            Command::PushLayer { clip, alpha } => {
                let mut attrs = String::new();
                if *alpha < 1.0 {
                    let _ = write!(attrs, r#" opacity="{}""#, num(*alpha));
                }
                if let Some(clip) = clip {
                    let id = self.next_id("cl");
                    let _ = write!(
                        self.defs,
                        r#"<clipPath id="{id}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath>"#,
                        num(clip.x),
                        num(clip.y),
                        num(clip.width),
                        num(clip.height)
                    );
                    let _ = write!(attrs, r#" clip-path="url(#{id})""#);
                }
                let _ = write!(self.body, "<g{attrs}>");
                self.open.push(Open::Layer);
            }
            Command::PushTransform { matrix } => {
                let values: Vec<String> = matrix.iter().map(|v| num6(*v)).collect();
                let _ = write!(self.body, r#"<g transform="matrix({})">"#, values.join(" "));
                self.open.push(Open::Transform);
            }
            Command::PopLayer | Command::PopTransform => {
                if self.open.pop().is_some() {
                    self.body.push_str("</g>");
                }
            }
            Command::FillRing {
                outer,
                outer_radius,
                inner,
                inner_radius,
                color,
            } => {
                let d = format!(
                    "{}{}",
                    self.rounded(*outer, *outer_radius),
                    self.rounded(*inner, *inner_radius)
                );
                let _ = write!(
                    self.body,
                    r#"<path d="{d}" fill-rule="evenodd"{}/>"#,
                    fill_attrs(*color)
                );
            }
            Command::BoxShadow {
                rect,
                radius,
                blur,
                color,
                element,
                element_radius,
            } => {
                // Never inside the element's own box: clip to everything
                // but it.
                let clip = self.next_id("cl");
                let everywhere = Rect::new(
                    -1.0e4,
                    -1.0e4,
                    self.size.width + 2.0e4,
                    self.size.height + 2.0e4,
                );
                let _ = write!(
                    self.defs,
                    r#"<clipPath id="{clip}"><path clip-rule="evenodd" d="{}{}"/></clipPath>"#,
                    self.rounded(everywhere, (0.0, 0.0, 0.0, 0.0)),
                    self.rounded(*element, *element_radius)
                );
                let shape = self.rounded(*rect, *radius);
                if *blur > 0.0 {
                    let filter = self.next_id("sh");
                    let _ = write!(
                        self.defs,
                        r#"<filter id="{filter}" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="{}"/></filter>"#,
                        num(*blur / 2.0)
                    );
                    let _ = write!(
                        self.body,
                        r#"<g clip-path="url(#{clip})"><path d="{shape}"{} filter="url(#{filter})"/></g>"#,
                        fill_attrs(*color)
                    );
                } else {
                    let _ = write!(
                        self.body,
                        r#"<g clip-path="url(#{clip})"><path d="{shape}"{}/></g>"#,
                        fill_attrs(*color)
                    );
                }
            }
        }
    }

    /// A filled shape, blinking if `rect` is one of the blink rectangles.
    fn fill_shape(&mut self, rect: Rect, shape: &str, color: Color, extra: &str) {
        let blinks = self.options.blink.iter().any(|b| same_rect(*b, rect));
        let attrs = fill_attrs(color);
        // A plain rectangle stays a `<rect>`.
        let element = if shape.starts_with('M') && shape.ends_with('Z') && shape.contains('A') {
            format!(r#"<path d="{shape}"{attrs}{extra}"#)
        } else {
            format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}"{attrs}{extra}"#,
                num(rect.x),
                num(rect.y),
                num(rect.width),
                num(rect.height)
            )
        };
        self.body.push_str(&element);
        if blinks {
            self.body.push_str(concat!(
                r#"><animate attributeName="opacity" values="1;0" keyTimes="0;0.5" "#,
                r#"calcMode="discrete" dur="1.1s" repeatCount="indefinite"/>"#,
            ));
            self.body.push_str(if element.starts_with("<path") {
                "</path>"
            } else {
                "</rect>"
            });
        } else {
            self.body.push_str("/>");
        }
    }

    /// One glyph: its outline once in `<defs>`, then a `<use>` of it.
    fn glyph(&mut self, contours: &[Vec<Point>], color: Color) {
        let points = || contours.iter().flatten();
        let Some(first) = points().next() else {
            return;
        };
        let (mut x0, mut y0, mut y1) = (first.x, first.y, first.y);
        for p in points() {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            y1 = y1.max(p.y);
        }
        // Rows: a glyph that doesn't overlap the open line vertically
        // starts the next one.
        if self.options.rows {
            match self.row {
                Some((lo, hi)) if y0 <= hi && y1 >= lo => self.row = Some((lo.min(y0), hi.max(y1))),
                _ => {
                    self.close_row();
                    let _ = write!(self.body, r#"<g class="row" id="row-{}">"#, self.rows);
                    self.rows += 1;
                    self.row = Some((y0, y1));
                }
            }
        }
        let mut d = String::new();
        for contour in contours {
            for (k, p) in contour.iter().enumerate() {
                d.push(if k == 0 { 'M' } else { 'L' });
                let _ = write!(d, "{} {}", num(p.x - x0), num(p.y - y0));
            }
            d.push('Z');
        }
        let id = match self.glyphs.get(&d) {
            Some(&id) => id,
            None => {
                let id = self.glyph_count;
                self.glyph_count += 1;
                let _ = write!(self.defs, r#"<path id="g{id}" d="{d}"/>"#);
                self.glyphs.insert(d, id);
                id
            }
        };
        let _ = write!(
            self.body,
            r##"<use href="#g{id}" x="{}" y="{}"{}/>"##,
            num(x0),
            num(y0),
            fill_attrs(color)
        );
    }

    fn close_row(&mut self) {
        if self.row.take().is_some() {
            self.body.push_str("</g>");
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}{}", self.ids);
        self.ids += 1;
        id
    }

    /// Path data for `rect` with corner radii (top-left, top-right,
    /// bottom-right, bottom-left).
    fn rounded(&self, rect: Rect, radius: (f32, f32, f32, f32)) -> String {
        rounded_path(rect, radius)
    }

    fn finish(mut self) -> String {
        self.close_row();
        while self.open.pop().is_some() {
            self.body.push_str("</g>");
        }
        let clean = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let (w, h) = (num(clean(self.size.width)), num(clean(self.size.height)));
        let mut out = String::new();
        let _ = write!(
            out,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
        );
        let rounded = self.options.corner_radius > 0.0;
        if rounded {
            let _ = write!(
                self.defs,
                r#"<clipPath id="frame"><rect width="{w}" height="{h}" rx="{}"/></clipPath>"#,
                num(self.options.corner_radius)
            );
        }
        if !self.defs.is_empty() {
            let _ = write!(out, "<defs>{}</defs>", self.defs);
        }
        if rounded {
            let _ = write!(out, r#"<g clip-path="url(#frame)">{}</g>"#, self.body);
        } else {
            out.push_str(&self.body);
        }
        out.push_str("</svg>");
        out
    }
}

/// Whether every number in `command` is finite.
fn finite(command: &Command) -> bool {
    let rect = |r: &Rect| [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite());
    let radius = |r: &(f32, f32, f32, f32)| [r.0, r.1, r.2, r.3].iter().all(|v| v.is_finite());
    match command {
        Command::FillRect {
            rect: r, radius: q, ..
        } => rect(r) && radius(q),
        Command::FillGradient {
            rect: r,
            geometry,
            stops,
            ..
        } => {
            rect(r)
                && stops.iter().all(|s| s.offset.is_finite())
                && match geometry {
                    GradientGeometry::Linear { from, to } => {
                        [from.x, from.y, to.x, to.y].iter().all(|v| v.is_finite())
                    }
                    GradientGeometry::Radial { center, radius } => {
                        [center.x, center.y, radius.0, radius.1]
                            .iter()
                            .all(|v| v.is_finite())
                    }
                }
        }
        Command::FillPolygon { points, .. } => {
            points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
        }
        Command::FillContours { contours, .. } => contours
            .iter()
            .flatten()
            .all(|p| p.x.is_finite() && p.y.is_finite()),
        Command::DrawImage { rect: r, .. } => rect(r),
        Command::DrawText {
            x, y, font_size, ..
        } => x.is_finite() && y.is_finite() && font_size.is_finite(),
        Command::PushLayer { clip, alpha } => alpha.is_finite() && clip.as_ref().is_none_or(rect),
        Command::PushTransform { matrix } => matrix.iter().all(|v| v.is_finite()),
        Command::PopLayer | Command::PopTransform => true,
        Command::FillRing {
            outer,
            outer_radius,
            inner,
            inner_radius,
            ..
        } => rect(outer) && rect(inner) && radius(outer_radius) && radius(inner_radius),
        Command::BoxShadow {
            rect: r,
            radius: q,
            blur,
            element,
            element_radius,
            ..
        } => rect(r) && radius(q) && blur.is_finite() && rect(element) && radius(element_radius),
    }
}

fn same_rect(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() < 0.01
        && (a.y - b.y).abs() < 0.01
        && (a.width - b.width).abs() < 0.01
        && (a.height - b.height).abs() < 0.01
}

fn rounded_path(rect: Rect, radius: (f32, f32, f32, f32)) -> String {
    let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
    let (tl, tr, br, bl) = radius;
    if tl <= 0.0 && tr <= 0.0 && br <= 0.0 && bl <= 0.0 {
        return format!("M{} {}h{}v{}h{}Z", num(x), num(y), num(w), num(h), num(-w));
    }
    format!(
        "M{} {}H{}A{} {} 0 0 1 {} {}V{}A{} {} 0 0 1 {} {}H{}A{} {} 0 0 1 {} {}V{}A{} {} 0 0 1 {} {}Z",
        num(x + tl),
        num(y),
        num(x + w - tr),
        num(tr),
        num(tr),
        num(x + w),
        num(y + tr),
        num(y + h - br),
        num(br),
        num(br),
        num(x + w - br),
        num(y + h),
        num(x + bl),
        num(bl),
        num(bl),
        num(x),
        num(y + h - bl),
        num(y + tl),
        num(tl),
        num(tl),
        num(x + tl),
        num(y)
    )
}

/// A number to two decimals, without trailing zeros.
fn num(value: f32) -> String {
    trim(format!("{value:.2}"))
}

/// A matrix entry: more digits, since scale and skew are small.
fn num6(value: f32) -> String {
    trim(format!("{value:.6}"))
}

fn trim(mut text: String) -> String {
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" { "0".to_owned() } else { text }
}

fn hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn opacity_attr(name: &str, color: Color) -> String {
    if color.a == 255 {
        String::new()
    } else {
        format!(r#" {name}="{}""#, num(f32::from(color.a) / 255.0))
    }
}

fn fill_attrs(color: Color) -> String {
    format!(
        r#" fill="{}"{}"#,
        hex(color),
        opacity_attr("fill-opacity", color)
    )
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            // Outside XML 1.0's Char set (controls other than tab, LF and
            // CR, U+FFFE, U+FFFF): replaced, or no XML reader takes the file.
            '\u{0}'..='\u{8}'
            | '\u{B}'
            | '\u{C}'
            | '\u{E}'..='\u{1F}'
            | '\u{FFFE}'
            | '\u{FFFF}' => out.push('\u{FFFD}'),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use noonoo_paint::{GradientStop, ImageFormat};

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(x, y, w, h)
    }

    fn red() -> Color {
        Color::rgb(255, 0, 0)
    }

    fn list(commands: Vec<Command>) -> CommandList {
        CommandList(commands)
    }

    /// A glyph-like triangle at (x, y), `h` tall.
    fn glyph(x: f32, y: f32, h: f32) -> Command {
        Command::FillContours {
            contours: vec![vec![
                Point::new(x, y + h),
                Point::new(x + 3.0, y),
                Point::new(x + 6.0, y + h),
            ]],
            color: Color::rgb(255, 255, 255),
        }
    }

    fn svg(commands: Vec<Command>, options: &WriteOptions) -> String {
        to_svg(&list(commands), Size::new(100.0, 50.0), options)
    }

    /// The output parses back as XML, and the SVG reader draws it.
    fn assert_valid(text: &str) {
        let doc = noonoo_xml::parse(text).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        let roots = doc.get_elements_by_tag_name("svg");
        assert_eq!(roots.len(), 1, "{text}");
    }

    #[test]
    fn an_empty_list_is_an_empty_picture() {
        assert_eq!(
            svg(vec![], &WriteOptions::default()),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50" viewBox="0 0 100 50"></svg>"#
        );
    }

    #[test]
    fn golden_rects_polygons_and_text() {
        let out = svg(
            vec![
                Command::FillRect {
                    rect: rect(1.0, 2.0, 30.0, 10.5),
                    color: red(),
                    radius: (0.0, 0.0, 0.0, 0.0),
                },
                Command::FillRect {
                    rect: rect(0.0, 0.0, 10.0, 10.0),
                    color: Color::rgba(0, 0, 255, 128),
                    radius: (2.0, 2.0, 2.0, 2.0),
                },
                Command::FillPolygon {
                    points: vec![
                        Point::new(0.0, 0.0),
                        Point::new(4.0, 0.0),
                        Point::new(2.0, 3.0),
                    ],
                    color: Color::rgb(0, 128, 0),
                },
                Command::DrawText {
                    text: "a<b & \"c\"".into(),
                    x: 5.0,
                    y: 12.5,
                    font_size: 16.0,
                    color: Color::rgb(0, 0, 0),
                },
            ],
            &WriteOptions::default(),
        );
        assert_eq!(
            out,
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50" viewBox="0 0 100 50">"#,
                r##"<rect x="1" y="2" width="30" height="10.5" fill="#ff0000"/>"##,
                r##"<path d="M2 0H8A2 2 0 0 1 10 2V8A2 2 0 0 1 8 10H2A2 2 0 0 1 0 8V2A2 2 0 0 1 2 0Z" fill="#0000ff" fill-opacity="0.5"/>"##,
                r##"<polygon points="0,0 4,0 2,3" fill="#008000"/>"##,
                r##"<text x="5" y="12.5" font-size="16" font-family="monospace" fill="#000000">a&lt;b &amp; &quot;c&quot;</text>"##,
                "</svg>"
            )
        );
        assert_valid(&out);
    }

    #[test]
    fn each_distinct_glyph_is_defined_once() {
        let out = svg(
            vec![
                glyph(1.0, 5.0, 8.0),
                glyph(20.0, 5.0, 8.0),
                glyph(40.0, 5.0, 12.0),
            ],
            &WriteOptions::default(),
        );
        assert_eq!(out.matches("<path id=").count(), 2, "{out}");
        assert_eq!(out.matches("<use ").count(), 3, "{out}");
        assert!(out.contains(r##"<use href="#g0" x="1" y="5""##), "{out}");
        assert!(out.contains(r##"<use href="#g0" x="20" y="5""##), "{out}");
        assert!(out.contains(r##"<use href="#g1" x="40" y="5""##), "{out}");
        assert_valid(&out);
    }

    #[test]
    fn rows_group_runs_of_glyphs_and_split_at_a_line_break() {
        let out = svg(
            vec![
                glyph(1.0, 2.0, 8.0),
                glyph(9.0, 2.0, 8.0),
                // The next line: no vertical overlap.
                glyph(1.0, 20.0, 8.0),
                Command::FillRect {
                    rect: rect(0.0, 0.0, 5.0, 5.0),
                    color: red(),
                    radius: (0.0, 0.0, 0.0, 0.0),
                },
                glyph(1.0, 20.0, 8.0),
            ],
            &WriteOptions::default().rows(true),
        );
        assert_eq!(
            out.matches(r#"<g class="row" id="row-"#).count(),
            3,
            "{out}"
        );
        for id in ["row-0", "row-1", "row-2"] {
            assert!(out.contains(&format!(r#"id="{id}""#)), "{out}");
        }
        assert_eq!(out.matches("<g ").count(), out.matches("</g>").count());
        // Off by default.
        assert!(!svg(vec![glyph(1.0, 2.0, 8.0)], &WriteOptions::default()).contains("<g"));
        assert_valid(&out);
    }

    #[test]
    fn a_marked_rect_blinks_and_others_do_not() {
        let cursor = rect(10.0, 10.0, 5.0, 9.0);
        let out = svg(
            vec![
                Command::FillRect {
                    rect: cursor,
                    color: red(),
                    radius: (0.0, 0.0, 0.0, 0.0),
                },
                Command::FillRect {
                    rect: rect(0.0, 0.0, 5.0, 9.0),
                    color: red(),
                    radius: (0.0, 0.0, 0.0, 0.0),
                },
            ],
            &WriteOptions::default().blink(vec![cursor]),
        );
        assert_eq!(out.matches("<animate ").count(), 1, "{out}");
        assert!(
            out.contains(r##"<rect x="10" y="10" width="5" height="9" fill="#ff0000"><animate"##)
        );
        assert_valid(&out);
    }

    #[test]
    fn layers_transforms_clips_and_gradients_balance_and_parse() {
        let out = svg(
            vec![
                Command::PushLayer {
                    clip: Some(rect(0.0, 0.0, 20.0, 20.0)),
                    alpha: 0.5,
                },
                Command::PushTransform {
                    matrix: [1.0, 0.0, 0.0, 1.0, 5.0, 5.0],
                },
                Command::FillGradient {
                    rect: rect(0.0, 0.0, 10.0, 10.0),
                    geometry: GradientGeometry::Linear {
                        from: Point::new(0.0, 0.0),
                        to: Point::new(10.0, 0.0),
                    },
                    stops: vec![
                        GradientStop {
                            offset: 0.0,
                            color: red(),
                        },
                        GradientStop {
                            offset: 1.0,
                            color: Color::rgba(0, 0, 255, 0),
                        },
                    ],
                    repeating: false,
                },
                Command::PopTransform,
                Command::PopLayer,
                // An unmatched pop is dropped; an unclosed push is closed.
                Command::PopLayer,
                Command::PushLayer {
                    clip: None,
                    alpha: 0.25,
                },
            ],
            &WriteOptions::default(),
        );
        assert_eq!(out.matches("<g").count(), 3, "{out}");
        assert_eq!(out.matches("</g>").count(), 3, "{out}");
        assert!(out.contains("<clipPath id=\"cl0\">"));
        assert!(out.contains("<linearGradient id=\"gr1\""));
        assert!(out.contains("stop-opacity=\"0\""));
        assert_valid(&out);
    }

    #[test]
    fn rings_shadows_and_images_are_valid() {
        let out = svg(
            vec![
                Command::FillRing {
                    outer: rect(0.0, 0.0, 20.0, 20.0),
                    outer_radius: (4.0, 4.0, 4.0, 4.0),
                    inner: rect(2.0, 2.0, 16.0, 16.0),
                    inner_radius: (2.0, 2.0, 2.0, 2.0),
                    color: red(),
                },
                Command::BoxShadow {
                    rect: rect(1.0, 1.0, 20.0, 20.0),
                    radius: (0.0, 0.0, 0.0, 0.0),
                    blur: 6.0,
                    color: Color::rgba(0, 0, 0, 100),
                    element: rect(0.0, 0.0, 20.0, 20.0),
                    element_radius: (0.0, 0.0, 0.0, 0.0),
                },
                Command::DrawImage {
                    rect: rect(0.0, 0.0, 4.0, 4.0),
                    image: noonoo_paint::EncodedImage {
                        format: ImageFormat::Png,
                        data: vec![1u8, 2, 3, 4].into(),
                    },
                },
            ],
            &WriteOptions::default(),
        );
        assert!(out.contains(r#"fill-rule="evenodd""#));
        assert!(out.contains(r#"<feGaussianBlur stdDeviation="3"/>"#));
        assert!(
            out.contains("href=\"data:image/png;base64,AQIDBA==\""),
            "{out}"
        );
        assert_valid(&out);
    }

    #[test]
    fn base64_pads_like_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
    }

    #[test]
    fn rounded_corners_clip_the_picture() {
        let out = svg(vec![], &WriteOptions::default().corner_radius(12.0));
        assert!(out.contains(r#"<clipPath id="frame"><rect width="100" height="50" rx="12"/>"#));
        assert!(out.contains(r##"<g clip-path="url(#frame)">"##));
        assert_valid(&out);
    }

    #[test]
    fn the_output_is_deterministic_and_the_svg_reader_reads_it_back() {
        let commands = vec![
            Command::FillRect {
                rect: rect(0.0, 0.0, 10.0, 10.0),
                color: red(),
                radius: (0.0, 0.0, 0.0, 0.0),
            },
            glyph(1.0, 2.0, 8.0),
        ];
        let options = WriteOptions::default().rows(true);
        let a = svg(commands.clone(), &options);
        assert_eq!(a, svg(commands, &options));
        // The reader sees the rectangle.
        let read = crate::render(&a, Size::new(100.0, 50.0));
        assert!(!read.commands().is_empty());
    }

    #[test]
    fn numbers_are_short_and_never_negative_zero() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.5), "1.5");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(12.34), "12.34");
    }

    /// XML 1.0's Char production.
    fn is_xml_char(c: char) -> bool {
        matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
    }

    #[test]
    fn characters_xml_forbids_are_replaced() {
        let all: String = (0u32..0x30)
            .chain([0xFFFE, 0xFFFF, 0xFFFD])
            .filter_map(char::from_u32)
            .collect();
        let out = svg(
            vec![Command::DrawText {
                text: all.clone(),
                x: 0.0,
                y: 10.0,
                font_size: 12.0,
                color: red(),
            }],
            &WriteOptions::default(),
        );
        assert!(out.chars().all(is_xml_char), "{out:?}");
        // Tab, LF and CR stay; the others became U+FFFD.
        assert!(out.contains("\t\n"));
        assert_eq!(
            out.chars().filter(|c| *c == '\u{FFFD}').count(),
            all.chars().filter(|c| !is_xml_char(*c)).count() + 1
        );
        assert_valid(&out);
    }

    #[test]
    fn a_command_with_a_non_finite_number_is_skipped() {
        let out = svg(
            vec![
                Command::FillRect {
                    rect: rect(f32::NAN, 0.0, 5.0, 5.0),
                    color: red(),
                    radius: (0.0, 0.0, 0.0, 0.0),
                },
                Command::DrawText {
                    text: "x".into(),
                    x: f32::INFINITY,
                    y: 0.0,
                    font_size: 12.0,
                    color: red(),
                },
                // A skipped push still opens a group, so its pop balances.
                Command::PushTransform {
                    matrix: [f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0],
                },
                Command::FillRect {
                    rect: rect(1.0, 1.0, 5.0, 5.0),
                    color: red(),
                    radius: (0.0, 0.0, 0.0, 0.0),
                },
                Command::PopTransform,
                glyph(f32::NEG_INFINITY, 0.0, 4.0),
            ],
            &WriteOptions::default(),
        );
        assert_eq!(out.matches("<rect").count(), 1, "{out}");
        assert!(!out.contains("NaN") && !out.contains("inf"), "{out}");
        assert_eq!(out.matches("<g>").count(), 1);
        assert_eq!(out.matches("</g>").count(), 1);
        assert_valid(&out);
        let bad = to_svg(
            &list(vec![]),
            Size::new(f32::NAN, 5.0),
            &WriteOptions::default(),
        );
        assert!(bad.contains(r#"width="0""#), "{bad}");
    }
}

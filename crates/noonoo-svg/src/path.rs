//! Path data (`d`) flattened to polylines.

use std::f32::consts::{FRAC_PI_2, TAU};

type Point = (f32, f32);

/// Segments a cubic or quadratic curve is flattened into.
const CURVE_SEGMENTS: usize = 24;

/// Segments a quarter turn of an arc is flattened into.
const QUARTER_SEGMENTS: f32 = 12.0;

struct Cursor<'a> {
    rest: &'a str,
}

impl Cursor<'_> {
    /// Drop separators and characters that are neither a command nor part of
    /// a number.
    fn skip(&mut self) {
        self.rest = self.rest.trim_start_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        });
    }

    fn command(&mut self) -> Option<char> {
        self.skip();
        let c = self.rest.chars().next()?;
        c.is_ascii_alphabetic().then(|| {
            self.rest = &self.rest[1..];
            c
        })
    }

    /// The next number; numbers need no separator where one can't go on
    /// (`1-2`, `.5.5`).
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let bytes = self.rest.as_bytes();
        let digits = |mut at: usize| {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            at
        };
        let sign = |at: usize| at + usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
        let mut end = digits(sign(0));
        if bytes.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let exponent = sign(end + 1);
            if digits(exponent) > exponent {
                end = digits(exponent);
            }
        }
        let value = self.rest[..end].parse().ok()?;
        self.rest = &self.rest[end..];
        Some(value)
    }

    /// An arc flag: one digit, which may run into what follows.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let flag = match self.rest.as_bytes().first()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.rest = &self.rest[1..];
        Some(flag)
    }

    fn numbers<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for value in &mut out {
            *value = self.number()?;
        }
        Some(out)
    }
}

/// The subpaths of `d`, each with whether `Z` closed it. Reading stops at the
/// first error, as a browser draws up to it.
pub(crate) fn parse(d: &str) -> Vec<(Vec<Point>, bool)> {
    let mut cursor = Cursor { rest: d };
    let mut done: Vec<(Vec<Point>, bool)> = Vec::new();
    let mut open: Vec<Point> = Vec::new();
    let mut at = (0.0_f32, 0.0_f32);
    let mut start = at;
    // The last control point, for the curve `S` or `T` mirrors.
    let mut cubic: Option<Point> = None;
    let mut quad: Option<Point> = None;
    let mut current = ' ';

    loop {
        if let Some(command) = cursor.command() {
            current = command;
        } else {
            cursor.skip();
            if cursor.rest.is_empty() || matches!(current, ' ' | 'z' | 'Z') {
                break;
            }
        }
        let base = if current.is_ascii_lowercase() {
            at
        } else {
            (0.0, 0.0)
        };
        let point = |x: f32, y: f32| (base.0 + x, base.1 + y);
        let upper = current.to_ascii_uppercase();
        let (mut next_cubic, mut next_quad) = (None, None);
        // Drawing after a `Z` starts a new subpath where it closed.
        if open.is_empty() && !matches!(upper, 'M' | 'Z') {
            open.push(at);
        }
        match upper {
            'M' => {
                let Some([x, y]) = cursor.numbers() else {
                    break;
                };
                finish(&mut done, &mut open, false);
                at = point(x, y);
                start = at;
                open.push(at);
                // Further pairs are line-tos.
                current = if current == 'm' { 'l' } else { 'L' };
            }
            'L' => {
                let Some([x, y]) = cursor.numbers() else {
                    break;
                };
                at = point(x, y);
                open.push(at);
            }
            'H' => {
                let Some(x) = cursor.number() else { break };
                at.0 = base.0 + x;
                open.push(at);
            }
            'V' => {
                let Some(y) = cursor.number() else { break };
                at.1 = base.1 + y;
                open.push(at);
            }
            'C' | 'S' => {
                let first = if upper == 'C' {
                    let Some([x, y]) = cursor.numbers() else {
                        break;
                    };
                    point(x, y)
                } else {
                    mirror(cubic, at)
                };
                let Some([x2, y2, x, y]) = cursor.numbers() else {
                    break;
                };
                let (second, end) = (point(x2, y2), point(x, y));
                bezier(&mut open, [at, first, second, end]);
                next_cubic = Some(second);
                at = end;
            }
            'Q' | 'T' => {
                let control = if upper == 'Q' {
                    let Some([x, y]) = cursor.numbers() else {
                        break;
                    };
                    point(x, y)
                } else {
                    mirror(quad, at)
                };
                let Some([x, y]) = cursor.numbers() else {
                    break;
                };
                let end = point(x, y);
                // The same curve as a cubic.
                let toward = |from: Point| {
                    (
                        from.0 + (control.0 - from.0) * 2.0 / 3.0,
                        from.1 + (control.1 - from.1) * 2.0 / 3.0,
                    )
                };
                bezier(&mut open, [at, toward(at), toward(end), end]);
                next_quad = Some(control);
                at = end;
            }
            'A' => {
                let Some([rx, ry, turn]) = cursor.numbers() else {
                    break;
                };
                let (Some(large), Some(sweep)) = (cursor.flag(), cursor.flag()) else {
                    break;
                };
                let Some([x, y]) = cursor.numbers() else {
                    break;
                };
                let end = point(x, y);
                arc(&mut open, at, end, (rx, ry), turn, large, sweep);
                at = end;
            }
            'Z' => {
                finish(&mut done, &mut open, true);
                at = start;
            }
            _ => break,
        }
        (cubic, quad) = (next_cubic, next_quad);
    }
    finish(&mut done, &mut open, false);
    done
}

/// Keep the open subpath, if it has anything to draw.
fn finish(done: &mut Vec<(Vec<Point>, bool)>, open: &mut Vec<Point>, closed: bool) {
    let points = std::mem::take(open);
    if points.len() > 1 {
        done.push((points, closed));
    }
}

fn mirror(control: Option<Point>, at: Point) -> Point {
    control.map_or(at, |(x, y)| (2.0 * at.0 - x, 2.0 * at.1 - y))
}

fn bezier(out: &mut Vec<Point>, [a, b, c, d]: [Point; 4]) {
    for step in 1..=CURVE_SEGMENTS {
        let t = step as f32 / CURVE_SEGMENTS as f32;
        let u = 1.0 - t;
        let (wa, wb, wc, wd) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push((
            wa * a.0 + wb * b.0 + wc * c.0 + wd * d.0,
            wa * a.1 + wb * b.1 + wc * c.1 + wd * d.1,
        ));
    }
}

/// An elliptical arc from `from` to `to`, by the centre form of SVG 1.1
/// appendix F.6.
fn arc(
    out: &mut Vec<Point>,
    from: Point,
    to: Point,
    (rx, ry): (f32, f32),
    turn: f32,
    large: bool,
    sweep: bool,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        out.push(to);
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x, y) = (cos * dx + sin * dy, cos * dy - sin * dx);
    // Radii too small to reach are scaled up.
    let reach = (x / rx).powi(2) + (y / ry).powi(2);
    if reach > 1.0 {
        rx *= reach.sqrt();
        ry *= reach.sqrt();
    }
    let denominator = (rx * y).powi(2) + (ry * x).powi(2);
    let mut factor = (((rx * ry).powi(2) - denominator) / denominator)
        .max(0.0)
        .sqrt();
    if large == sweep {
        factor = -factor;
    }
    let (cx, cy) = (factor * rx * y / ry, -factor * ry * x / rx);
    let centre = (
        cos * cx - sin * cy + (from.0 + to.0) / 2.0,
        sin * cx + cos * cy + (from.1 + to.1) / 2.0,
    );
    let angle = |x: f32, y: f32| y.atan2(x);
    let first = angle((x - cx) / rx, (y - cy) / ry);
    let mut span = angle((-x - cx) / rx, (-y - cy) / ry) - first;
    if sweep && span < 0.0 {
        span += TAU;
    } else if !sweep && span > 0.0 {
        span -= TAU;
    }
    let segments = (span.abs() / FRAC_PI_2 * QUARTER_SEGMENTS).ceil().max(1.0) as usize;
    for step in 1..segments {
        let (s, c) = (first + span * step as f32 / segments as f32).sin_cos();
        out.push((
            centre.0 + rx * c * cos - ry * s * sin,
            centre.1 + rx * c * sin + ry * s * cos,
        ));
    }
    out.push(to);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_arc_flags_need_no_separators() {
        assert_eq!(parse("M1-2L.5.5"), [(vec![(1.0, -2.0), (0.5, 0.5)], false)]);
        let arc = parse("M0 0a5 5 0 0110 0");
        assert_eq!(arc[0].0.last(), Some(&(10.0, 0.0)));
        // A sweep of one is clockwise on screen: over the top.
        assert!(arc[0].0.iter().any(|&(_, y)| y < -4.9), "{arc:?}");
    }

    #[test]
    fn smooth_curves_mirror_the_last_control_point() {
        let smooth = parse("M0 0C0 1 1 1 1 0S2-1 2 0");
        let spelled = parse("M0 0C0 1 1 1 1 0C1-1 2-1 2 0");
        assert_eq!(smooth, spelled);
    }

    #[test]
    fn drawing_after_close_starts_where_it_closed() {
        let paths = parse("M1 1H3V3ZL0 0");
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1], (vec![(1.0, 1.0), (0.0, 0.0)], false));
    }
}

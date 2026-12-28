//! The state of the form controls noonoo draws itself: checkboxes, radio
//! buttons and ranges under `appearance: auto`.

use noonoo_dom::{Document, ElementData, Namespace, NodeId};
use noonoo_style::{Appearance, Styles};

/// A form control with a default look, and the state it shows. It is drawn
/// by the painter (see [`LayoutTree::control`](crate::LayoutTree::control)).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Control {
    /// `<input type=checkbox>`.
    Checkbox {
        /// Whether it is checked.
        checked: bool,
    },
    /// `<input type=radio>`.
    Radio {
        /// Whether it is checked.
        checked: bool,
    },
    /// `<input type=range>`.
    Range {
        /// Where the thumb sits, from `0.0` (at `min`) to `1.0` (at `max`).
        position: f32,
    },
}

/// The control `node` draws, unless the page turned its look off with
/// `appearance: none`.
pub(crate) fn control(document: &Document, styles: &Styles, node: NodeId) -> Option<Control> {
    let element = document.element(node)?;
    if element.name != "input" || element.namespace != Namespace::Html {
        return None;
    }
    if styles.get(node)?.appearance == Appearance::None {
        return None;
    }
    let kind = element.attr("type")?;
    let checked = || document.is_checked(node);
    if kind.eq_ignore_ascii_case("checkbox") {
        Some(Control::Checkbox { checked: checked() })
    } else if kind.eq_ignore_ascii_case("radio") {
        Some(Control::Radio { checked: checked() })
    } else if kind.eq_ignore_ascii_case("range") {
        Some(Control::Range {
            position: range_position(element),
        })
    } else {
        None
    }
}

/// Where a range's value lies between its bounds, after HTML's value
/// sanitization: `min` 0 and `max` 100 by default, the midpoint for no
/// value, clamped to the bounds and rounded to a `step`.
fn range_position(element: &ElementData) -> f32 {
    let number = |name: &str| {
        element
            .attr(name)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    };
    let min = number("min").unwrap_or(0.0);
    let max = number("max").unwrap_or(100.0);
    if max <= min {
        return 0.0;
    }
    // Unlike `min` and `max`, a value may not be written with a `+`.
    let given = number("value").filter(|_| {
        element
            .attr("value")
            .is_some_and(|value| !value.starts_with('+'))
    });
    let mut value = given.unwrap_or(min + (max - min) / 2.0).clamp(min, max);
    let any = element
        .attr("step")
        .is_some_and(|step| step.eq_ignore_ascii_case("any"));
    if !any {
        let step = number("step").filter(|&step| step > 0.0).unwrap_or(1.0);
        // Steps count from `min`, or from the value attribute without one.
        let base = number("min").or(given).unwrap_or(0.0);
        // A tie goes to the larger value.
        let mut stepped = base + ((value - base) / step + 0.5).floor() * step;
        if stepped > max {
            stepped -= step;
        }
        if stepped >= min {
            value = stepped;
        }
    }
    ((value - min) / (max - min)) as f32
}

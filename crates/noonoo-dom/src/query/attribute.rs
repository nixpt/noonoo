//! A compound selector with attribute selectors, for the document's query
//! methods. [`Selector`] stays as it is: its fields are public.

use super::{ElementData, Namespace, Selector, SelectorError};

#[derive(Debug, Clone, Copy)]
enum Op {
    Exists,
    Equals,
    Includes,
    DashMatch,
    Prefix,
    Suffix,
    Substring,
}

#[derive(Debug)]
struct AttrTest {
    name: String,
    op: Op,
    value: String,
}

/// A [`Selector`] plus any number of attribute selectors.
#[derive(Debug)]
pub(crate) struct Compound {
    base: Option<Selector>,
    attributes: Vec<AttrTest>,
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || !c.is_ascii() || matches!(c, '-' | '_')
}

/// Whether `s` is a CSS identifier (without escapes).
fn is_ident(s: &str) -> bool {
    let rest = s.strip_prefix('-').unwrap_or(s);
    rest.chars()
        .next()
        .is_some_and(|c| !c.is_ascii_digit() && (c != '-' || s.starts_with("--")))
        && s.chars().all(name_char)
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// Parse what follows a `[`, returning the test and what follows its `]`.
fn attribute(input: &str) -> Option<(AttrTest, &str)> {
    let input = input.trim_start_matches(is_space);
    let end = input.find(|c| !name_char(c)).unwrap_or(input.len());
    let (name, rest) = input.split_at(end);
    if !is_ident(name) {
        return None;
    }
    let rest = rest.trim_start_matches(is_space);
    let test = |op, value: &str| AttrTest {
        name: name.to_owned(),
        op,
        value: value.to_owned(),
    };
    if let Some(after) = rest.strip_prefix(']') {
        return Some((test(Op::Exists, ""), after));
    }
    let (op, rest) = [
        ("=", Op::Equals),
        ("~=", Op::Includes),
        ("|=", Op::DashMatch),
        ("^=", Op::Prefix),
        ("$=", Op::Suffix),
        ("*=", Op::Substring),
    ]
    .into_iter()
    .find_map(|(token, op)| Some((op, rest.strip_prefix(token)?)))?;
    let rest = rest.trim_start_matches(is_space);
    let (value, rest) = if let Some(quote @ ('"' | '\'')) = rest.chars().next() {
        let (value, after) = rest[1..].split_once(quote)?;
        // Escapes and unterminated lines are `noonoo-query`'s to read.
        if value.contains(['\\', '\n', '\r', '\x0c']) {
            return None;
        }
        (value, after)
    } else {
        let end = rest.find(|c| !name_char(c)).unwrap_or(rest.len());
        let (value, after) = rest.split_at(end);
        if !is_ident(value) {
            return None;
        }
        (value, after)
    };
    let after = rest.trim_start_matches(is_space).strip_prefix(']')?;
    Some((test(op, value), after))
}

impl Compound {
    pub(crate) fn parse(input: &str) -> Result<Self, SelectorError> {
        let source = input.trim();
        let unsupported = || SelectorError::Unsupported(source.to_owned());
        let Some(start) = source.find('[') else {
            return Ok(Self {
                base: Some(Selector::parse(source)?),
                attributes: Vec::new(),
            });
        };
        let base = match &source[..start] {
            "" => None,
            head if head.ends_with(is_space) => return Err(unsupported()),
            head => Some(Selector::parse(head).map_err(|_| unsupported())?),
        };
        let mut attributes = Vec::new();
        let mut rest = &source[start..];
        // `#id` and `.class` may follow an attribute selector too.
        let mut tail = Selector::default();
        while !rest.is_empty() {
            if let Some(body) = rest.strip_prefix('[') {
                let (test, after) = attribute(body).ok_or_else(unsupported)?;
                attributes.push(test);
                rest = after;
            } else {
                // Skip the first character by its length: it may be multibyte.
                let first = rest.chars().next().map_or(0, char::len_utf8);
                let end = rest[first..]
                    .find(['#', '.', '['])
                    .map_or(rest.len(), |i| i + first);
                let part = Selector::parse(&rest[..end]).map_err(|_| unsupported())?;
                if part.tag.is_some() || (part.id.is_some() && tail.id.is_some()) {
                    return Err(unsupported());
                }
                tail.id = tail.id.or(part.id);
                tail.classes.extend(part.classes);
                rest = &rest[end..];
            }
        }
        let base = match base {
            Some(mut base) => {
                if base.id.is_some() && tail.id.is_some() {
                    return Err(unsupported());
                }
                base.id = base.id.or(tail.id);
                base.classes.extend(tail.classes);
                Some(base)
            }
            None => Some(tail),
        };
        Ok(Self { base, attributes })
    }

    pub(crate) fn matches(&self, element: &ElementData) -> bool {
        self.base.as_ref().is_none_or(|base| base.matches(element))
            && self.attributes.iter().all(|test| test.matches(element))
    }
}

impl AttrTest {
    fn matches(&self, element: &ElementData) -> bool {
        // As in `noonoo-selectors`: an HTML element's attribute names match
        // ignoring case, and so do some attributes' values.
        let name = element.attribute_name(&self.name);
        let Some(actual) = element.attr(&name) else {
            return false;
        };
        if element.namespace == Namespace::Html && is_case_insensitive(&name) {
            self.compare(
                &actual.to_ascii_lowercase(),
                &self.value.to_ascii_lowercase(),
            )
        } else {
            self.compare(actual, &self.value)
        }
    }

    fn compare(&self, actual: &str, value: &str) -> bool {
        match self.op {
            Op::Exists => true,
            Op::Equals => actual == value,
            Op::Includes => actual.split_whitespace().any(|part| part == value),
            Op::DashMatch => actual
                .strip_prefix(value)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
            // An empty value matches nothing (Selectors 4).
            Op::Prefix => !value.is_empty() && actual.starts_with(value),
            Op::Suffix => !value.is_empty() && actual.ends_with(value),
            Op::Substring => !value.is_empty() && actual.contains(value),
        }
    }
}

/// The attributes whose values HTML's selectors compare without ASCII case
/// (HTML, "case-sensitivity of selectors").
fn is_case_insensitive(name: &str) -> bool {
    matches!(
        name,
        "accept"
            | "accept-charset"
            | "align"
            | "alink"
            | "axis"
            | "bgcolor"
            | "charset"
            | "checked"
            | "clear"
            | "codetype"
            | "color"
            | "compact"
            | "declare"
            | "defer"
            | "dir"
            | "direction"
            | "disabled"
            | "enctype"
            | "face"
            | "frame"
            | "hreflang"
            | "http-equiv"
            | "lang"
            | "language"
            | "link"
            | "media"
            | "method"
            | "multiple"
            | "nohref"
            | "noresize"
            | "noshade"
            | "nowrap"
            | "readonly"
            | "rel"
            | "rev"
            | "rules"
            | "scope"
            | "scrolling"
            | "selected"
            | "shape"
            | "target"
            | "text"
            | "type"
            | "valign"
            | "valuetype"
            | "vlink"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_multibyte_character_after_an_attribute_is_refused_not_a_panic() {
        for selector in ["[a]é", "[a]€", "[a]日本", "[a]é.b"] {
            assert!(
                matches!(
                    Compound::parse(selector),
                    Err(SelectorError::Unsupported(_))
                ),
                "{selector}"
            );
        }
        for selector in ["[a].mü", "[a]#日本", "[a].é[b]"] {
            assert!(Compound::parse(selector).is_ok(), "{selector}");
        }
    }
}

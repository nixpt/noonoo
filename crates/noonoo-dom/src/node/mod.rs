//! The node payload model.
//!
//! A node is one of a small closed set of kinds. Elements carry a tag name,
//! the namespace they belong to and an ordered attribute list; text, comments
//! and doctypes carry a string. This is deliberately parser-agnostic and
//! CSS-agnostic — no `stylo` `LocalName`, no namespace URIs or prefixes — so
//! the tree stands alone.

/// Which vocabulary an element belongs to: HTML, or foreign content (SVG,
/// MathML) inside it. An HTML element's attribute names are ASCII
/// lowercase; a foreign one keeps their case (`viewBox`), as the HTML
/// parser adjusts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Namespace {
    /// The HTML namespace (the default).
    #[default]
    Html,
    /// SVG.
    Svg,
    /// MathML.
    MathMl,
}

/// An element attribute, name/value, in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    /// The attribute name: lowercase on an HTML element, as given (the HTML
    /// parser adjusts SVG's camelCase names) on a foreign one.
    pub name: String,
    /// The attribute value.
    pub value: String,
}

/// The payload of an element node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementData {
    /// The tag name, lowercased.
    pub name: String,
    /// The namespace it belongs to.
    pub namespace: Namespace,
    /// Attributes, in insertion order.
    pub attrs: Vec<Attribute>,
}

impl ElementData {
    /// Create an HTML element with the given (lowercased) tag name.
    pub fn new(name: impl Into<String>) -> Self {
        Self::new_ns(name, Namespace::Html)
    }

    /// Create an element in `namespace` with the given (lowercased) tag
    /// name.
    pub fn new_ns(name: impl Into<String>, namespace: Namespace) -> Self {
        Self {
            name: name.into().to_ascii_lowercase(),
            namespace,
            attrs: Vec::new(),
        }
    }

    /// The name an attribute set or removed by `name` has here: ASCII
    /// lowercase on an HTML element, as given on a foreign one.
    pub fn attribute_name(&self, name: &str) -> String {
        match self.namespace {
            Namespace::Html => name.to_ascii_lowercase(),
            Namespace::Svg | Namespace::MathMl => name.to_owned(),
        }
    }

    /// The value of `name`, if present.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.value.as_str())
    }

    /// The `id` attribute, if present.
    pub fn id(&self) -> Option<&str> {
        self.attr("id")
    }

    /// The classes in the `class` attribute.
    pub fn classes(&self) -> impl Iterator<Item = &str> {
        self.attr("class")
            .into_iter()
            .flat_map(str::split_whitespace)
    }

    /// Whether the element carries `class`.
    pub fn has_class(&self, class: &str) -> bool {
        self.classes().any(|c| c == class)
    }

    /// The text this element shows in place of its media or control — an
    /// `<img>`'s `alt` text, an `<input>`'s `value` — empty for every other
    /// name, and for a checkbox, radio button, range or hidden input.
    ///
    /// This is the engine's *documented placeholder* for replaced content:
    /// `noonoo-paint` has no image or form-control operations yet, so the
    /// layout tree carries the fallback text through plain text runs the way
    /// a browser shows it while the source fails to load. An
    /// element with nothing to show paints nothing, per the empty-run rule.
    pub fn placeholder_text(&self) -> &str {
        match self.name.as_str() {
            "img" => self.attr("alt").unwrap_or(""),
            "input" if !self.value_is_hidden() => self.attr("value").unwrap_or(""),
            _ => "",
        }
    }

    /// Whether this `<input>`'s `value` is state a control holds, not text
    /// it shows.
    fn value_is_hidden(&self) -> bool {
        self.attr("type").is_some_and(|kind| {
            ["checkbox", "radio", "range", "hidden"]
                .iter()
                .any(|hidden| kind.eq_ignore_ascii_case(hidden))
        })
    }

    pub(crate) fn set_attr(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self.attrs.iter_mut().find(|a| a.name == name) {
            Some(a) => a.value = value,
            None => self.attrs.push(Attribute {
                name: name.to_owned(),
                value,
            }),
        }
    }

    pub(crate) fn remove_attr(&mut self, name: &str) {
        self.attrs.retain(|a| a.name != name);
    }
}

/// The payload of a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeData {
    /// The document root.
    Document,
    /// A doctype declaration.
    Doctype {
        /// The doctype name.
        name: String,
    },
    /// An element.
    Element(ElementData),
    /// A text run.
    Text(String),
    /// A comment.
    Comment(String),
}

impl NodeData {
    /// Borrow this node's element data, if it is an element.
    pub fn as_element(&self) -> Option<&ElementData> {
        match self {
            Self::Element(element) => Some(element),
            _ => None,
        }
    }

    /// Mutably borrow this node's element data, if it is an element.
    pub fn as_element_mut(&mut self) -> Option<&mut ElementData> {
        match self {
            Self::Element(element) => Some(element),
            _ => None,
        }
    }

    /// This node's text, if it is a text node.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Whether this node is an element.
    pub fn is_element(&self) -> bool {
        matches!(self, Self::Element(_))
    }

    /// Whether this node may contain children.
    pub fn can_have_children(&self) -> bool {
        matches!(self, Self::Document | Self::Element(_))
    }
}

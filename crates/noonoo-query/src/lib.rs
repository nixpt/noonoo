//! DOM queries with full CSS selectors.
//!
//! `noonoo-dom` stays a leaf crate, so its own `Document::query_selector`
//! only matches simple compounds (`tag`, `#id`, `.class`). This crate runs
//! the full [`noonoo_selectors`] engine over a [`Document`]: combinators,
//! attribute operators, structural and logical pseudo-classes, and
//! selector lists.
//!
//! The scoped queries ([`query_selector_in`], [`query_selector_all_in`])
//! follow the DOM's `element.querySelector` rule. They return descendants of
//! the root, never the root itself, but the selector matches against the
//! whole document, so `body .card` finds a `.card` under the root even
//! though `body` is above it. Results are always in document order, whatever
//! order a selector list names its parts in.
//!
//! A selector that doesn't parse, or names a pseudo-class this engine does
//! not evaluate (`:enabled`, `:empty`, `:first-of-type`), is an error rather
//! than an empty answer. That is so wherever it is in the selector: one part
//! makes a list an error (`a, input:enabled`, `:is(a, :enabled)`), as an
//! invalid one does in the DOM, and `:not(:enabled)`, which would match
//! everything, is one too. A stylesheet differs: there such a part matches
//! nothing (and a `:not()` of it everything), and the rest of the list applies.
//!
//! [`ElementRef`] is the read-only element view the matcher walks. The style
//! cascade uses the same view.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use noonoo_dom::{Document, NodeId};
pub use noonoo_parse::ParseError;
use noonoo_selectors::{
    ComplexSelector, Element, MatchContext, PseudoClass, SelectorList, SimpleSelector,
};

/// One element of a [`Document`], viewed for selector matching.
///
/// Sibling helpers count element siblings only, as selectors require. The
/// parent of a top-level element is `None`: the document node is not an
/// element, which is what makes `:root` match `<html>`.
#[derive(Clone, Copy)]
pub struct ElementRef<'a> {
    doc: &'a Document,
    id: NodeId,
    interaction: Interaction,
}

/// The document's hovered, focused and pressed elements.
#[derive(Clone, Copy, Default)]
struct Interaction {
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
    active: Option<NodeId>,
}

impl<'a> ElementRef<'a> {
    /// A view of `id`, if it is an element of `doc`.
    pub fn new(doc: &'a Document, id: NodeId) -> Option<Self> {
        doc.element(id).is_some().then_some(Self {
            doc,
            id,
            interaction: Interaction::default(),
        })
    }

    /// The same view in a document with these elements hovered, focused and
    /// pressed, for `:has()` to find them.
    pub fn with_interaction(
        self,
        hovered: Option<NodeId>,
        focused: Option<NodeId>,
        active: Option<NodeId>,
    ) -> Self {
        Self {
            interaction: Interaction {
                hovered,
                focused,
                active,
            },
            ..self
        }
    }

    fn at(&self, id: NodeId) -> Self {
        Self { id, ..*self }
    }

    /// The node this view is of.
    pub fn id(&self) -> NodeId {
        self.id
    }

    fn element_children(&self, parent: NodeId) -> impl Iterator<Item = NodeId> + 'a {
        let doc = self.doc;
        doc.tree()
            .children(parent)
            .iter()
            .copied()
            .filter(move |&child| doc.element(child).is_some())
    }
}

impl Element for ElementRef<'_> {
    fn tag_name(&self) -> String {
        self.doc
            .element(self.id)
            .map(|element| element.name.clone())
            .unwrap_or_default()
    }
    fn id(&self) -> Option<String> {
        self.doc
            .element(self.id)
            .and_then(|element| element.id().map(str::to_owned))
    }
    fn classes(&self) -> Vec<String> {
        self.doc
            .element(self.id)
            .map(|element| element.classes().map(str::to_owned).collect())
            .unwrap_or_default()
    }
    fn attr(&self, name: &str) -> Option<String> {
        self.doc
            .element(self.id)
            .and_then(|element| element.attr(name).map(str::to_owned))
    }
    fn is_html(&self) -> bool {
        self.doc
            .element(self.id)
            .is_none_or(|element| element.namespace == noonoo_dom::Namespace::Html)
    }
    fn parent(&self) -> Option<Self> {
        let parent = self.doc.tree().parent(self.id)?;
        self.doc.element(parent).map(|_| self.at(parent))
    }
    fn previous_siblings(&self) -> Vec<Self> {
        let Some(parent) = self.doc.tree().parent(self.id) else {
            return Vec::new();
        };
        self.element_children(parent)
            .take_while(|&child| child != self.id)
            .map(|id| self.at(id))
            .collect()
    }
    fn next_siblings(&self) -> Vec<Self> {
        let Some(parent) = self.doc.tree().parent(self.id) else {
            return Vec::new();
        };
        self.element_children(parent)
            .skip_while(|&child| child != self.id)
            .skip(1)
            .map(|id| self.at(id))
            .collect()
    }
    fn children(&self) -> Vec<Self> {
        self.element_children(self.id)
            .map(|id| self.at(id))
            .collect()
    }
    fn is_checked(&self) -> bool {
        self.doc.is_checked(self.id)
    }
    fn state(&self) -> MatchContext {
        MatchContext {
            hovered: self.interaction.hovered == Some(self.id),
            focused: self.interaction.focused == Some(self.id),
            active: self.interaction.active == Some(self.id),
        }
    }
    fn sibling_index(&self) -> usize {
        let Some(parent) = self.doc.tree().parent(self.id) else {
            return 0;
        };
        self.element_children(parent)
            .position(|child| child == self.id)
            .unwrap_or(0)
    }
    fn sibling_count(&self) -> usize {
        let Some(parent) = self.doc.tree().parent(self.id) else {
            return 1;
        };
        self.element_children(parent).count()
    }
}

/// `selector` parsed, if every part of it can be evaluated: a pseudo-class
/// that isn't would match nothing, which reads as an answer.
fn parse(selector: &str) -> Result<SelectorList, ParseError> {
    let list = SelectorList::parse(selector)?;
    match list.selectors.iter().find_map(unevaluated) {
        Some(name) => Err(ParseError::new(
            0,
            format!("unsupported pseudo-class `:{name}`"),
        )),
        None => Ok(list),
    }
}

fn unevaluated(selector: &ComplexSelector) -> Option<&str> {
    let simples = selector.compounds.iter().flat_map(|c| &c.simples);
    simples.into_iter().find_map(|simple| {
        let SimpleSelector::PseudoClass(pseudo) = simple else {
            return None;
        };
        match pseudo {
            PseudoClass::Unknown(name) => Some(name.as_str()),
            PseudoClass::Not(inner) | PseudoClass::Is(inner) => {
                inner.selectors.iter().find_map(unevaluated)
            }
            PseudoClass::Has(list) => list.iter().find_map(|r| unevaluated(&r.selector)),
            _ => None,
        }
    })
}

/// Run one query with a fresh `:has()` work budget.
fn with_budget<R>(f: impl FnOnce() -> R) -> R {
    noonoo_selectors::with_match_budget(noonoo_selectors::DEFAULT_MATCH_STEPS, f)
}

fn is_match(doc: &Document, node: NodeId, selectors: &SelectorList) -> bool {
    ElementRef::new(doc, node)
        .is_some_and(|element| selectors.matches(&element, MatchContext::default()))
}

/// The elements under `root` matching `selectors`, in document order.
fn matching_under<'a>(
    doc: &'a Document,
    root: NodeId,
    selectors: &'a SelectorList,
) -> impl Iterator<Item = NodeId> + 'a {
    doc.tree()
        .descendants(root)
        .into_iter()
        .filter(move |&node| is_match(doc, node, selectors))
}

/// Whether `node` is an element matching `selector`.
pub fn matches(doc: &Document, node: NodeId, selector: &str) -> Result<bool, ParseError> {
    let selectors = parse(selector)?;
    Ok(with_budget(|| is_match(doc, node, &selectors)))
}

/// The first element in the document matching `selector`.
pub fn query_selector(doc: &Document, selector: &str) -> Result<Option<NodeId>, ParseError> {
    query_selector_in(doc, doc.root(), selector)
}

/// Every element in the document matching `selector`, in document order.
pub fn query_selector_all(doc: &Document, selector: &str) -> Result<Vec<NodeId>, ParseError> {
    query_selector_all_in(doc, doc.root(), selector)
}

/// The first descendant of `root` matching `selector`: `element.querySelector`.
///
/// `root` itself is never a result. The selector matches against the whole
/// document, not just the subtree.
pub fn query_selector_in(
    doc: &Document,
    root: NodeId,
    selector: &str,
) -> Result<Option<NodeId>, ParseError> {
    let selectors = parse(selector)?;
    Ok(with_budget(|| matching_under(doc, root, &selectors).next()))
}

/// Every descendant of `root` matching `selector`, in document order:
/// `element.querySelectorAll`.
///
/// `root` itself is never a result. The selector matches against the whole
/// document, not just the subtree.
pub fn query_selector_all_in(
    doc: &Document,
    root: NodeId,
    selector: &str,
) -> Result<Vec<NodeId>, ParseError> {
    let selectors = parse(selector)?;
    Ok(with_budget(|| {
        matching_under(doc, root, &selectors).collect()
    }))
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

//! Checkedness (checkboxes, radios) and selectedness (options), as HTML
//! defines them: what `:checked` matches.
//!
//! An element follows its `checked` or `selected` attribute until
//! [`DocumentMutator::set_checked`](crate::DocumentMutator::set_checked)
//! sets its state. On top of that, a radio group has at most one checked
//! button, and a single-choice `<select>` at most one selected option.

use std::collections::{HashMap, HashSet};

use crate::node::{ElementData, Namespace, NodeData};
use crate::tree::{NodeId, Tree};

/// The states set by hand, over the attributes.
pub(crate) type States = HashMap<NodeId, bool>;

fn html<'a>(tree: &'a Tree<NodeData>, id: NodeId, name: &str) -> Option<&'a ElementData> {
    tree.get(id)?
        .data
        .as_element()
        .filter(|e| e.namespace == Namespace::Html && e.name == name)
}

fn input_type(element: &ElementData, kind: &str) -> bool {
    element
        .attr("type")
        .is_some_and(|t| t.eq_ignore_ascii_case(kind))
}

fn own(states: &States, id: NodeId, element: &ElementData, attribute: &str) -> bool {
    states
        .get(&id)
        .copied()
        .unwrap_or_else(|| element.attr(attribute).is_some())
}

/// The options of `select`, its own and its `<optgroup>`s', in order, each
/// with whether it is disabled.
fn options(tree: &Tree<NodeData>, select: NodeId) -> Vec<(NodeId, bool)> {
    let mut options = Vec::new();
    for &child in tree.children(select) {
        if let Some(option) = html(tree, child, "option") {
            options.push((child, option.attr("disabled").is_some()));
        } else if let Some(group) = html(tree, child, "optgroup") {
            let off = group.attr("disabled").is_some();
            options.extend(tree.children(child).iter().filter_map(|&id| {
                let option = html(tree, id, "option")?;
                Some((id, off || option.attr("disabled").is_some()))
            }));
        }
    }
    options
}

/// The other radio buttons of `element`'s group, or the other options of
/// its single-choice `<select>`.
pub(crate) fn peers(tree: &Tree<NodeData>, element: NodeId) -> Vec<NodeId> {
    if let Some(radio) = html(tree, element, "input").filter(|e| input_type(e, "radio")) {
        let Some(name) = radio.attr("name").filter(|name| !name.is_empty()) else {
            return Vec::new();
        };
        let form_of = |id: NodeId| {
            tree.ancestors(id)
                .into_iter()
                .find(|&a| html(tree, a, "form").is_some())
        };
        let top_of = |id: NodeId| tree.ancestors(id).into_iter().last().unwrap_or(id);
        let (form, top) = (form_of(element), top_of(element));
        return tree
            .descendants(top)
            .into_iter()
            .chain([top])
            .filter(|&id| id != element)
            .filter(|&id| {
                html(tree, id, "input")
                    .is_some_and(|e| input_type(e, "radio") && e.attr("name") == Some(name))
                    && form_of(id) == form
            })
            .collect();
    }
    if html(tree, element, "option").is_none() {
        return Vec::new();
    }
    let select = tree
        .ancestors(element)
        .into_iter()
        .take(2)
        .find(|&a| html(tree, a, "select").is_some_and(|e| e.attr("multiple").is_none()));
    select.map_or_else(Vec::new, |select| {
        options(tree, select)
            .into_iter()
            .map(|(option, _)| option)
            .filter(|&option| option != element)
            .collect()
    })
}

/// Every checked or selected element, in the document and detached from it,
/// in one pass.
pub(crate) fn checked_elements(tree: &Tree<NodeData>, states: &States) -> HashSet<NodeId> {
    let mut checked = HashSet::new();
    for top in tree.ids().filter(|&id| tree.parent(id).is_none()) {
        // A radio group is one name in one form of one tree.
        let mut radios: HashMap<(Option<NodeId>, &str), NodeId> = HashMap::new();
        let mut in_select = HashSet::new();
        let mut pending = vec![(top, None)];
        while let Some((id, mut form)) = pending.pop() {
            if let Some(input) = html(tree, id, "input") {
                if input_type(input, "checkbox") && own(states, id, input, "checked") {
                    checked.insert(id);
                } else if input_type(input, "radio") && own(states, id, input, "checked") {
                    // The last one in the group wins.
                    if let Some(name) = input.attr("name").filter(|name| !name.is_empty())
                        && let Some(earlier) = radios.insert((form, name), id)
                    {
                        checked.remove(&earlier);
                    }
                    checked.insert(id);
                }
            } else if let Some(select) = html(tree, id, "select") {
                let options = options(tree, id);
                in_select.extend(options.iter().map(|&(option, _)| option));
                let selected = |&&(option, _): &&(NodeId, bool)| {
                    html(tree, option, "option").is_some_and(|e| own(states, option, e, "selected"))
                };
                if select.attr("multiple").is_some() {
                    checked.extend(options.iter().filter(selected).map(|&(option, _)| option));
                } else {
                    let drop_down = select
                        .attr("size")
                        .and_then(|size| size.trim().parse::<u32>().ok())
                        .is_none_or(|size| size <= 1);
                    let chosen = options.iter().rev().find(selected).or_else(|| {
                        options
                            .iter()
                            .find(|&&(_, disabled)| drop_down && !disabled)
                    });
                    checked.extend(chosen.map(|&(option, _)| option));
                }
            } else if let Some(option) = html(tree, id, "option")
                && !in_select.contains(&id)
                && own(states, id, option, "selected")
            {
                checked.insert(id);
            } else if html(tree, id, "form").is_some() {
                form = Some(id);
            }
            pending.extend(tree.children(id).iter().rev().map(|&child| (child, form)));
        }
    }
    checked
}

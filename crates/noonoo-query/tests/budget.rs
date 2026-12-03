//! `:has()` work is bounded: a budget of steps ends it, and then `:has()`
//! matches nothing.

use noonoo_dom::{Document, NodeId};
use noonoo_html::parse;
use noonoo_query::{ElementRef, matches, query_selector_all};
use noonoo_selectors::{MatchContext, SelectorList, with_match_budget};

/// `n` copies of `<a><b></b></a>`.
fn pairs(n: usize) -> Document {
    let mut html = String::from("<!doctype html><body>");
    html.push_str(&"<a><b></b></a>".repeat(n));
    parse(&html)
}

fn chain(terms: usize) -> String {
    format!("a:has(~ a{})", " ~ a".repeat(terms - 1))
}

/// How many of the `a` elements `selector` matches, with `steps` to spend.
fn count(doc: &Document, selector: &str, steps: u64) -> usize {
    let list = SelectorList::parse(selector).unwrap();
    let anchors: Vec<NodeId> = doc.get_elements_by_tag_name("a");
    with_match_budget(steps, || {
        anchors
            .into_iter()
            .filter(|&id| {
                let view = ElementRef::new(doc, id).unwrap();
                list.matches(&view, MatchContext::default())
            })
            .count()
    })
}

#[test]
fn a_sibling_search_over_many_pairs_stops_at_the_budget() {
    let doc = pairs(3000);
    // Every `a` but the last has one after it; with room to look, all do.
    assert_eq!(count(&doc, "a:has(~ a)", u64::MAX), 2999);
    // Without it, the early ones match and the later ones find nothing.
    let cut = count(&doc, "a:has(~ a)", 20_000);
    assert!(cut > 0 && cut < 2999, "{cut}");
}

#[test]
fn a_long_chain_is_cut_off() {
    let doc = pairs(1500);
    assert_eq!(count(&doc, &chain(8), 0), 0);
    let cut = count(&doc, &chain(32), 20_000);
    assert!(cut < 1500, "{cut}");
}

#[test]
fn a_wide_is_does_not_multiply_the_work() {
    let doc = pairs(1500);
    let one = chain(8);
    let wide = format!(":is({})", vec![one.as_str(); 30].join(", "));
    // The budget is shared by every arm, so the whole thing stops.
    let cut = count(&doc, &wide, 20_000);
    assert!(cut < 1500, "{cut}");
}

#[test]
fn not_around_has_is_cut_off_too() {
    let doc = pairs(1500);
    // `:has()` gives up and says no, so `:not()` of it says yes.
    let all = count(&doc, "a:not(:has(~ a ~ a ~ a ~ a))", 20_000);
    assert!(all > 0);
}

#[test]
fn a_spent_budget_leaves_the_rest_of_the_selector_matching() {
    let doc = pairs(50);
    assert_eq!(count(&doc, "a:has(~ a)", 0), 0);
    assert_eq!(count(&doc, "a", 0), 50);
    assert_eq!(count(&doc, "a:not(:has(~ a))", 0), 50);
    assert_eq!(count(&doc, "a:has(b), a", 0), 50);
}

#[test]
fn an_ordinary_page_fits_in_the_default_budget() {
    let doc = pairs(100);
    let all = query_selector_all(&doc, "a:has(~ a)").unwrap();
    assert_eq!(all.len(), 99);
    let last = *all.last().unwrap();
    assert!(matches(&doc, last, "a:has(b)").unwrap());
}

#[test]
fn queries_stop_at_the_default_budget() {
    let doc = pairs(4000);
    let found = query_selector_all(&doc, "a:has(~ a)").unwrap();
    assert!(found.len() < 3999, "{}", found.len());
    let wide = format!(":is({})", vec![chain(16); 30].join(", "));
    let found = query_selector_all(&doc, &wide).unwrap();
    assert!(found.len() < 4000, "{}", found.len());
}

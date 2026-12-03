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
    // A cut `:has()` doesn't make `:not()` of it a match: the later `a`
    // elements, past the budget, match nothing.
    let all = count(&doc, "a:not(:has(~ a ~ a ~ a ~ a))", 20_000);
    assert!(all < 1500, "{all}");
}

#[test]
fn a_spent_budget_leaves_the_rest_of_the_selector_matching() {
    let doc = pairs(50);
    assert_eq!(count(&doc, "a:has(~ a)", 0), 0);
    assert_eq!(count(&doc, "a", 0), 50);
    assert_eq!(count(&doc, "a:not(:has(~ a))", 0), 0);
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

/// Spend `steps` on a selector that has to run out, then match `selector`
/// against the `p` in a page, in the same scope.
fn after_running_out(selector: &str) -> bool {
    let mut html = String::from("<!doctype html><body>");
    html.push_str(&"<a><b></b></a>".repeat(300));
    html.push_str("<p id=p><i></i></p>");
    let doc = parse(&html);
    let p = doc.get_elements_by_tag_name("p")[0];
    let burn = SelectorList::parse("a:has(~ a ~ a ~ a ~ a ~ a ~ a ~ p)").unwrap();
    let list = SelectorList::parse(selector).unwrap();
    with_match_budget(2_000, || {
        for a in doc.get_elements_by_tag_name("a") {
            burn.matches(&ElementRef::new(&doc, a).unwrap(), MatchContext::default());
        }
        list.matches(&ElementRef::new(&doc, p).unwrap(), MatchContext::default())
    })
}

#[test]
fn a_cut_has_never_becomes_a_match_through_not() {
    // `p` has an `i`, so this is false with room; cut, it must not turn true.
    assert!(!after_running_out("p:not(:has(i))"));
    assert!(!after_running_out("p:not(:not(:not(:has(i))))"));
    assert!(!after_running_out(":not(:has(i))"));
}

#[test]
fn a_cut_has_fails_the_whole_selector_through_is_and_where() {
    assert!(!after_running_out("p:is(:has(i), p)"));
    assert!(!after_running_out("p:where(:not(:has(i)))"));
    assert!(!after_running_out("p:is(:not(:is(:where(:has(b)))))"));
}

#[test]
fn not_has_still_works_within_the_budget() {
    let doc = parse("<!doctype html><body><p id=with><i></i></p><p id=without></p>");
    let ps = doc.get_elements_by_tag_name("p");
    let list = SelectorList::parse("p:not(:has(i))").unwrap();
    let hit =
        |id: NodeId| list.matches(&ElementRef::new(&doc, id).unwrap(), MatchContext::default());
    assert!(!hit(ps[0]));
    assert!(hit(ps[1]));
    assert!(matches(&doc, ps[1], "p:not(:has(i))").unwrap());
    assert!(!matches(&doc, ps[0], "p:not(:has(i))").unwrap());
    assert!(matches(&doc, ps[0], "p:is(:has(i), b)").unwrap());
}

//! A bound on the work `:has()` may do.
//!
//! `:has()` looks through whole subtrees and sibling runs, and `:is()`,
//! `:where()` and `:not()` can repeat that, so a short selector can cost far
//! more than its length. A budget counts the steps taken inside `:has()`
//! arguments: each element a relative selector visits (per compound), and each
//! compound tried against an element by the combinator walks inside them. When
//! it runs out, the `:has()` is cut: it matches nothing, and a selector whose
//! evaluation reached it fails as a whole, through `:not()`, `:is()` and any
//! nesting, so negation never turns a cut into a match. The rest of the
//! stylesheet or query carries on.
//!
//! The budget belongs to the thread and lasts for a scope: a stylesheet pass
//! ([`with_match_budget`]) or, with no scope open, one top-level match call.

use std::cell::Cell;

/// The steps one scope may spend inside `:has()`: a restyle pass, a query, or
/// a single selector match. A page of ordinary size uses a tiny share; a
/// pathological selector is cut off after a moment's work rather than
/// minutes. A scope that runs out doesn't fail: selectors that reach a cut
/// `:has()` stop matching and the rest carries on.
///
/// A pass that ran out can therefore style differently from a later
/// incremental restyle, which starts with a fresh budget.
pub const DEFAULT_MATCH_STEPS: u64 = 4_000_000;

thread_local! {
    /// Steps left, `None` with no scope open.
    static REMAINING: Cell<Option<u64>> = const { Cell::new(None) };
    /// How many `:has()` arguments are being evaluated.
    static IN_HAS: Cell<u32> = const { Cell::new(0) };
    /// How many complex selectors are being matched, nested ones included.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    /// Whether a `:has()` was cut since the outermost selector began.
    static CUT: Cell<bool> = const { Cell::new(false) };
}

/// Run `f` with `steps` for `:has()` matching, then put back whatever budget
/// was open before.
pub fn with_match_budget<R>(steps: u64, f: impl FnOnce() -> R) -> R {
    let saved = REMAINING.with(|r| r.replace(Some(steps)));
    let saved_has = IN_HAS.with(|h| h.replace(0));
    let _restore = Restore { saved, saved_has };
    f()
}

struct Restore {
    saved: Option<u64>,
    saved_has: u32,
}

impl Drop for Restore {
    fn drop(&mut self) {
        REMAINING.with(|r| r.set(self.saved));
        IN_HAS.with(|h| h.set(self.saved_has));
    }
}

/// Run `f` in the open scope, or in a default one if none is open.
pub(crate) fn scoped<R>(f: impl FnOnce() -> R) -> R {
    if REMAINING.with(|r| r.get().is_some()) {
        f()
    } else {
        with_match_budget(DEFAULT_MATCH_STEPS, f)
    }
}

/// Whether the open scope still has steps.
pub(crate) fn has_left() -> bool {
    REMAINING.with(|r| r.get().is_none_or(|n| n > 0))
}

/// Spend `n` steps, if inside a `:has()` argument.
pub(crate) fn spend(n: u64) {
    if IN_HAS.with(|h| h.get()) == 0 {
        return;
    }
    REMAINING.with(|r| {
        if let Some(left) = r.get() {
            r.set(Some(left.saturating_sub(n)));
        }
    });
}

/// Inside a `:has()` argument until the guard drops.
pub(crate) struct InHas;

impl InHas {
    pub(crate) fn enter() -> Self {
        IN_HAS.with(|h| h.set(h.get() + 1));
        InHas
    }
}

impl Drop for InHas {
    fn drop(&mut self) {
        IN_HAS.with(|h| h.set(h.get() - 1));
    }
}

/// Note that a `:has()` was cut by the budget.
pub(crate) fn cut() {
    CUT.with(|c| c.set(true));
}

/// Match one complex selector in the open scope (or a default one): if any
/// `:has()` inside it, however nested, was cut, it doesn't match.
pub(crate) fn guarded(f: impl FnOnce() -> bool) -> bool {
    scoped(|| {
        let outer = DEPTH.with(|d| d.replace(d.get() + 1)) == 0;
        if outer {
            CUT.with(|c| c.set(false));
        }
        let result = f();
        DEPTH.with(|d| d.set(d.get() - 1));
        result && !(outer && CUT.with(|c| c.get()))
    })
}

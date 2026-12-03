//! Hostile font bytes: counts and lengths taken from the file must not
//! drive allocation, and composite glyphs must cost work bounded by the
//! input. The fonts here are crafted on purpose.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use noonoo_ttf::Font;

/// Records the largest single allocation request.
struct Largest;
static LARGEST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards every call to the system allocator unchanged.
unsafe impl GlobalAlloc for Largest {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        // Refuse absurd requests so a regression fails instead of paging.
        if layout.size() > 1 << 30 {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Largest = Largest;

fn u16b(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}
fn u32b(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn head() -> Vec<u8> {
    let mut t = Vec::new();
    u32b(&mut t, 0x0001_0000);
    u32b(&mut t, 0x0001_0000);
    u32b(&mut t, 0);
    u32b(&mut t, 0x5F0F_3CF5);
    u16b(&mut t, 0);
    u16b(&mut t, 1000);
    t.extend_from_slice(&[0u8; 16]);
    t.extend_from_slice(&[0u8; 8]);
    u16b(&mut t, 0);
    u16b(&mut t, 8);
    u16b(&mut t, 2);
    u16b(&mut t, 0); // indexToLocFormat: short
    u16b(&mut t, 0);
    t
}

fn maxp(glyphs: u16) -> Vec<u8> {
    let mut t = Vec::new();
    u32b(&mut t, 0x0000_5000);
    u16b(&mut t, glyphs);
    t
}

fn hhea() -> Vec<u8> {
    let mut t = Vec::new();
    u32b(&mut t, 0x0001_0000);
    for _ in 0..3 {
        u16b(&mut t, 0);
    }
    u16b(&mut t, 700);
    t.extend_from_slice(&[0u8; 22]);
    u16b(&mut t, 1); // numberOfHMetrics
    t
}

fn hmtx() -> Vec<u8> {
    vec![0x01, 0xF4, 0, 0]
}

fn build(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut offset = 12 + 16 * tables.len();
    let mut dir = Vec::new();
    let mut body = Vec::new();
    for (tag, data) in tables {
        let pad = (4 - data.len() % 4) % 4;
        dir.push((*tag, offset, data.len()));
        body.extend_from_slice(data);
        body.extend(std::iter::repeat_n(0u8, pad));
        offset += data.len() + pad;
    }
    let mut out = Vec::new();
    u32b(&mut out, 0x0001_0000);
    u16b(&mut out, tables.len() as u16);
    out.extend_from_slice(&[0u8; 6]);
    for (tag, at, len) in dir {
        out.extend_from_slice(&tag);
        u32b(&mut out, 0);
        u32b(&mut out, at as u32);
        u32b(&mut out, len as u32);
    }
    out.extend_from_slice(&body);
    out
}

fn cmap_with(subtable: &[u8], platform: u16, encoding: u16) -> Vec<u8> {
    let mut t = Vec::new();
    u16b(&mut t, 0);
    u16b(&mut t, 1);
    u16b(&mut t, platform);
    u16b(&mut t, encoding);
    u32b(&mut t, 12);
    t.extend_from_slice(subtable);
    t
}

/// A font whose `glyf` holds the given glyph records (even-padded).
fn font_with_glyphs(glyphs: &[Vec<u8>]) -> Vec<u8> {
    let mut glyf = Vec::new();
    let mut loca = Vec::new();
    u16b(&mut loca, 0);
    for glyph in glyphs {
        glyf.extend_from_slice(glyph);
        if glyf.len() % 2 != 0 {
            glyf.push(0);
        }
        u16b(&mut loca, (glyf.len() / 2) as u16);
    }
    build(&[
        (*b"head", head()),
        (*b"maxp", maxp(glyphs.len() as u16)),
        (*b"hhea", hhea()),
        (*b"hmtx", hmtx()),
        (*b"glyf", glyf),
        (*b"loca", loca),
    ])
}

/// A composite glyph record of `refs` components, each naming a glyph.
fn composite(refs: &[u16]) -> Vec<u8> {
    let mut g = Vec::new();
    u16b(&mut g, 0xFFFF); // numberOfContours = -1
    g.extend_from_slice(&[0u8; 8]);
    for (i, &component) in refs.iter().enumerate() {
        let more = if i + 1 < refs.len() { 0x0020 } else { 0 };
        u16b(&mut g, 0x0003 | more); // words | xy values
        u16b(&mut g, component);
        u16b(&mut g, 1);
        u16b(&mut g, 1);
    }
    g
}

fn triangle() -> Vec<u8> {
    let mut g = Vec::new();
    u16b(&mut g, 1);
    g.extend_from_slice(&[0u8; 8]);
    u16b(&mut g, 2);
    u16b(&mut g, 0);
    g.extend_from_slice(&[0x01, 0x01, 0x01]);
    for dx in [0i16, 700, -700] {
        g.extend_from_slice(&dx.to_be_bytes());
    }
    for dy in [0i16, 0, 700] {
        g.extend_from_slice(&dy.to_be_bytes());
    }
    g
}

fn font_with_cmap(sub: &[u8], platform: u16, encoding: u16) -> Vec<u8> {
    build(&[
        (*b"cmap", cmap_with(sub, platform, encoding)),
        (*b"head", head()),
        (*b"hhea", hhea()),
        (*b"hmtx", hmtx()),
        (*b"maxp", maxp(1)),
    ])
}

#[test]
fn a_huge_format12_count_does_not_drive_allocation() {
    let mut sub = Vec::new();
    u16b(&mut sub, 12);
    u16b(&mut sub, 0);
    u32b(&mut sub, 28);
    u32b(&mut sub, 0);
    u32b(&mut sub, u32::MAX); // nGroups, far more than the file holds
    u32b(&mut sub, 0x41);
    u32b(&mut sub, 0x42);
    u32b(&mut sub, 1);
    let font = font_with_cmap(&sub, 3, 10);
    LARGEST.store(0, Ordering::Relaxed);
    let parsed = Font::parse(&font);
    assert!(
        LARGEST.load(Ordering::Relaxed) < 1 << 20,
        "no huge allocation"
    );
    // The bad subtable is dropped, not trusted.
    if let Ok(parsed) = parsed {
        assert_eq!(parsed.glyph_for_char('A'), None);
    }
}

#[test]
fn a_huge_format4_segment_count_does_not_drive_allocation() {
    let mut sub = Vec::new();
    u16b(&mut sub, 4);
    u16b(&mut sub, 24);
    u16b(&mut sub, 0);
    u16b(&mut sub, 0xFFFE); // segCountX2: 32767 segments, far more than held
    sub.extend_from_slice(&[0u8; 10]);
    let font = font_with_cmap(&sub, 3, 1);
    LARGEST.store(0, Ordering::Relaxed);
    let _ = Font::parse(&font);
    assert!(LARGEST.load(Ordering::Relaxed) < 1 << 20);
}

fn timed_outline(glyphs: &[Vec<u8>], glyph: u16) -> (bool, Duration) {
    let font = Font::parse(&font_with_glyphs(glyphs)).unwrap();
    let start = Instant::now();
    let found = font.outline(glyph).is_some();
    (found, start.elapsed())
}

#[test]
fn a_self_referencing_composite_returns_at_once() {
    // glyph 1 includes itself eight times.
    let glyphs = vec![vec![], composite(&[1; 8])];
    let (_, took) = timed_outline(&glyphs, 1);
    assert!(took < Duration::from_millis(250), "{took:?}");
}

#[test]
fn a_mutual_cycle_returns_at_once() {
    let glyphs = vec![vec![], composite(&[2, 2, 2, 2]), composite(&[1, 1, 1, 1])];
    let (_, took) = timed_outline(&glyphs, 1);
    assert!(took < Duration::from_millis(250), "{took:?}");
}

#[test]
fn a_wide_acyclic_composite_tree_is_cut_off_by_the_budget() {
    // glyph 1 -> 8 x glyph 2 -> 8 x glyph 3 ... down to a triangle: without
    // a budget that is 8^8 leaf visits.
    let mut glyphs = vec![vec![]];
    for level in 1..=8u16 {
        glyphs.push(composite(&[level + 1; 8]));
    }
    glyphs.push(triangle());
    let (found, took) = timed_outline(&glyphs, 1);
    assert!(took < Duration::from_millis(250), "{took:?}");
    assert!(!found, "an over-budget glyph has no outline");
}

#[test]
fn a_modest_composite_still_resolves() {
    let glyphs = vec![vec![], composite(&[2, 2, 2]), triangle()];
    let font = Font::parse(&font_with_glyphs(&glyphs)).unwrap();
    assert_eq!(font.outline(1).unwrap().contours.len(), 3);
}

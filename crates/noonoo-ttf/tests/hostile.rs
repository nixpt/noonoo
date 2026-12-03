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

fn font_with_extra(tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let mut all = vec![
        (*b"head", head()),
        (*b"hhea", hhea()),
        (*b"hmtx", hmtx()),
        (*b"maxp", maxp(3)),
    ];
    all.extend(tables);
    all.sort_by_key(|t| t.0);
    build(&all)
}

#[test]
fn kern_pairs_are_read_only_within_the_declared_subtable() {
    // One declared pair (3, 4); the subtable claims many more, and the
    // bytes after it (the next table's) look like a matching pair.
    let mut kern = Vec::new();
    u16b(&mut kern, 0); // version
    u16b(&mut kern, 1); // nTables
    u16b(&mut kern, 0); // subtable version
    u16b(&mut kern, 20); // length: header (14) + one pair
    u16b(&mut kern, 1); // coverage: format 0, horizontal
    u16b(&mut kern, 5000); // nPairs, far past the length
    kern.extend_from_slice(&[0u8; 6]);
    for (l, r, v) in [(3u16, 4u16, 50i16), (1, 2, -100), (1, 2, -100)] {
        u16b(&mut kern, l);
        u16b(&mut kern, r);
        kern.extend_from_slice(&v.to_be_bytes());
    }
    let font = Font::parse(&font_with_extra(vec![(*b"kern", kern)])).unwrap();
    assert_eq!(font.kern(3, 4), 50);
    assert_eq!(font.kern(1, 2), 0, "pairs past the subtable are not read");
}

#[test]
fn a_huge_strike_count_does_not_drive_a_loop() {
    let mut cblc = Vec::new();
    u32b(&mut cblc, 0x0003_0000);
    u32b(&mut cblc, u32::MAX); // numSizes, far past the table
    let font = Font::parse(&font_with_extra(vec![
        (*b"CBLC", cblc),
        (*b"CBDT", vec![0, 3, 0, 0]),
    ]))
    .unwrap();
    let start = Instant::now();
    assert!(font.color_bitmap(1).is_none());
    assert!(start.elapsed() < Duration::from_millis(250));
}

#[test]
fn a_huge_bitmap_subtable_count_does_not_drive_a_loop() {
    // One strike record whose index array claims a vast subtable count.
    let mut cblc = Vec::new();
    u32b(&mut cblc, 0x0003_0000);
    u32b(&mut cblc, 1);
    let mut record = vec![0u8; 48];
    record[0..4].copy_from_slice(&56u32.to_be_bytes()); // array offset: after the record
    record[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    record[45] = 16;
    cblc.extend_from_slice(&record);
    u16b(&mut cblc, 5); // first glyph of the one real entry
    u16b(&mut cblc, 6);
    u32b(&mut cblc, 0);
    let font = Font::parse(&font_with_extra(vec![
        (*b"CBLC", cblc),
        (*b"CBDT", vec![0, 3, 0, 0]),
    ]))
    .unwrap();
    let start = Instant::now();
    assert!(font.color_bitmap(1).is_none());
    assert!(start.elapsed() < Duration::from_millis(250));
}

/// A `cmap` table with `records` encoding records that all name one
/// format 12 subtable of `groups` groups.
fn shared_cmap(records: usize, groups: usize) -> Vec<u8> {
    let mut t = Vec::new();
    u16b(&mut t, 0);
    u16b(&mut t, records as u16);
    let sub_at = 4 + 8 * records;
    for _ in 0..records {
        u16b(&mut t, 3);
        u16b(&mut t, 10);
        u32b(&mut t, sub_at as u32);
    }
    u16b(&mut t, 12);
    u16b(&mut t, 0);
    u32b(&mut t, (16 + 12 * groups) as u32);
    u32b(&mut t, 0);
    u32b(&mut t, groups as u32);
    for i in 0..groups as u32 {
        u32b(&mut t, 0x100 + i * 2);
        u32b(&mut t, 0x100 + i * 2);
        u32b(&mut t, 1);
    }
    t
}

/// A `CBLC` table whose `strikes` records all name one index array of
/// `entries` entries, none of which holds the glyph asked for.
fn shared_cblc(strikes: usize, entries: usize) -> Vec<u8> {
    let mut t = Vec::new();
    u32b(&mut t, 0x0003_0000);
    u32b(&mut t, strikes as u32);
    let array_at = 8 + 48 * strikes;
    for _ in 0..strikes {
        let mut record = vec![0u8; 48];
        record[0..4].copy_from_slice(&(array_at as u32).to_be_bytes());
        record[8..12].copy_from_slice(&(entries as u32).to_be_bytes());
        record[45] = 16;
        t.extend_from_slice(&record);
    }
    for _ in 0..entries {
        u16b(&mut t, 5);
        u16b(&mut t, 6);
        u32b(&mut t, 0);
    }
    t
}

#[test]
fn records_that_share_a_cmap_subtable_cost_one_parse() {
    let font = font_with_extra(vec![(*b"cmap", shared_cmap(1500, 100_000))]);
    let start = Instant::now();
    let parsed = Font::parse(&font).unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(250),
        "{:?}",
        start.elapsed()
    );
    // The shared subtable is still read.
    assert_eq!(parsed.glyph_for_char('\u{100}'), Some(1));
}

#[test]
fn records_that_share_an_index_array_are_cut_off() {
    let font = font_with_extra(vec![
        (*b"CBLC", shared_cblc(1500, 100_000)),
        (*b"CBDT", vec![0, 3, 0, 0]),
    ]);
    let font = Font::parse(&font).unwrap();
    let start = Instant::now();
    assert!(font.color_bitmap(1).is_none());
    assert!(
        start.elapsed() < Duration::from_millis(250),
        "{:?}",
        start.elapsed()
    );
}

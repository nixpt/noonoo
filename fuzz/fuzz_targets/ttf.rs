#![no_main]

use libfuzzer_sys::fuzz_target;

// Parse, look characters up, then outline a range of glyphs. Run it with an
// allocation and time limit, e.g.
// `cargo fuzz run ttf -- -timeout=5 -rss_limit_mb=512 -malloc_limit_mb=256`.
fuzz_target!(|data: &[u8]| {
    let Ok(font) = noonoo_ttf::Font::parse(data) else {
        return;
    };
    for character in ['A', 'z', ' ', '\u{e9}', '\u{4e2d}', '\u{1f600}', '\u{10ffff}'] {
        let glyph = font.glyph_for_char_or_notdef(character);
        let _ = font.advance(glyph);
        let _ = font.kern(glyph, glyph);
        let _ = font.kern(glyph, 1);
        let _ = font.color_bitmap(glyph);
    }
    for glyph in 0..font.glyph_count().min(256) {
        let _ = font.kern(glyph, glyph.wrapping_add(1));
        let _ = font.color_bitmap(glyph);
        if let Some(outline) = font.outline(glyph) {
            let _ = outline.bounds();
            let _ = outline.flatten(4);
        }
    }
    let _ = font.text_polygons("AéB 中", 16.0);
});

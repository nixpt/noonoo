//! `cargo run -p noonoo-cells --example cells -- [--raw] [--plain] [--cols N] [--rows N] [--hit C,R]... FILE...`
//!
//! Renders each HTML file into a cell grid and prints it as ANSI (or plain
//! text), with timings. `--raw` skips the style snapping pass.

use std::time::Instant;

fn main() {
    let mut cols = 120;
    let mut rows = 40;
    let mut opts = noonoo_cells::RenderOptions::default();
    let mut plain = false;
    let mut hits = Vec::new();
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--raw" => {
                opts = noonoo_cells::RenderOptions {
                    snap: false,
                    terminal_css: false,
                }
            }
            "--plain" => plain = true,
            "--cols" => cols = args.next().unwrap().parse().unwrap(),
            "--rows" => rows = args.next().unwrap().parse().unwrap(),
            "--hit" => {
                let v = args.next().unwrap();
                let (c, r) = v.split_once(',').unwrap();
                hits.push((c.parse::<usize>().unwrap(), r.parse::<usize>().unwrap()));
            }
            _ => files.push(a),
        }
    }
    for f in files {
        let html = std::fs::read_to_string(&f).unwrap();
        // Warm once, then time 20 runs.
        let _ = noonoo_cells::render(&html, cols, rows, &opts);
        let n = 20;
        let t = Instant::now();
        for _ in 0..n {
            std::hint::black_box(noonoo_cells::render(&html, cols, rows, &opts));
        }
        let per = t.elapsed() / n;
        let r = noonoo_cells::render(&html, cols, rows, &opts);
        // Trim trailing blank rows for display.
        let text = if plain {
            r.grid.to_plain()
        } else {
            r.grid.to_ansi()
        };
        let mut lines: Vec<&str> = text.lines().collect();
        let plain_lines: Vec<String> = r.grid.to_plain().lines().map(str::to_owned).collect();
        while plain_lines.len() >= lines.len()
            && lines.len() > 1
            && plain_lines[lines.len() - 1].is_empty()
        {
            lines.pop();
        }
        println!(
            "=== {f} ({cols}x{rows}, snap={}) parse+style+layout+paint: {per:?}",
            opts.snap
        );
        println!("{}", "·".repeat(cols));
        for l in lines {
            println!("{l}");
        }
        println!("{}", "·".repeat(cols));
        for &(c, rw) in &hits {
            let hit = noonoo_cells::hit_cell(&r.doc, &r.layout, c, rw);
            let desc = hit.map(|h| {
                let tag = r
                    .doc
                    .element(h.node)
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "#text".into());
                format!("{tag} id={:?}", h.id)
            });
            println!("hit ({c},{rw}) -> {desc:?}");
        }
    }
}

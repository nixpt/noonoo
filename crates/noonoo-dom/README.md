# noonoo-dom

The document tree: stable node identities, checked mutation, and queries.

## Where it sits

Depends on no other noonoo crate; it is a leaf of the stack. Used by: `noonoo-a11y`, `noonoo-caps`, `noonoo-engine`, `noonoo-events`, `noonoo-headless`, `noonoo-html`, `noonoo-hx`, `noonoo-layout`, `noonoo-paint`, `noonoo-query`, `noonoo-shell`, `noonoo-style`, `noonoo-svg`, `noonoo-xml`, the `noonoo-winit` integration, and re-exported by the `noonoo` facade.

## Usage

```rust
use noonoo_dom::Document;

let mut doc = Document::new();
let root = doc.root();
let div = doc.create_element("div");
doc.mutate().append_child(root, div).unwrap();
assert_eq!(doc.element(div).unwrap().name, "div");
assert_eq!(doc.tree().children(root).len(), 1);
```

## Features

- `std`: enabled by default; currently gates no code

Default features: `std`.

## License

MIT OR Apache-2.0. Part of [noonoo](https://github.com/nixpt/noonoo).

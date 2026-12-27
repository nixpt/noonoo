# noonoo-crush-py

PyO3 bindings: run a CVM1 Crush program against a live [noonoo](https://github.com/nixpt/noonoo) DOM.
Builds the `noonoo_crush` Python wheel.

## What it does

```python
import noonoo_crush

result = noonoo_crush.run_with_dom(
    cvm1_blob,          # bytes — a compiled .cvm1 binary
    html_string,        # str   — the document the program will read/mutate
    allowed_caps=[      # optional allowlist (same as crush_vm.run_blob)
        "io.print",
        "dom.query", "dom.text", "dom.set_text", "dom.set_attr",
    ],
)

print(result["output"])   # everything the program printed
print(result["html"])     # the full serialized noonoo document after the run
```

The `result` dict has the same keys as `crush_vm.run_blob` plus `"html"`:

| key | type | meaning |
|-----|------|---------|
| `output` | `str` | everything the program printed to `io.print` |
| `result` | any | top of the value stack (`None` if empty) |
| `return_value` | any | explicit `return` value, or `None` |
| `stack` | `list` | full value stack at halt |
| `steps` | `int` | VM instructions executed |
| `halted` | `bool` | `True` if the program reached `HALT` normally |
| `html` | `str` | serialized noonoo document after the program ran |

## DOM capabilities

The following `dom.*` capabilities are automatically registered:

| cap | args | returns |
|-----|------|---------|
| `dom.query` | `selector: str` | `int` (node\_id) or `null` |
| `dom.text` | `target: str\|int` | `str` |
| `dom.inner_html` | `target: str\|int` | `str` |
| `dom.tag` | `target: str\|int` | `str` or `null` |
| `dom.set_text` | `target: str\|int, text: str` | nothing |
| `dom.set_attr` | `target: str\|int, name: str, value: str` | nothing |

A *target* is either a CSS selector string (first match) or an integer
`node_id` returned by a previous `dom.query` call.

## Crush example

```
# demo.crush — compiled with:  crush build demo.crush --emit vm -o demo.cvm1
let id = dom.query("h1")
dom.set_text(id, "Hello from Crush!")
dom.set_attr(id, "class", "crush-title")
io.print("tag: " + dom.tag("h1"))
```

```python
import noonoo_crush
from pathlib import Path

result = noonoo_crush.run_with_dom(
    Path("demo.cvm1").read_bytes(),
    "<html><body><h1>Original</h1></body></html>",
)
print(result["html"])
# <html><head></head><body><h1 class="crush-title">Hello from Crush!</h1></body></html>
```

## Building the wheel

```bash
cd crates/noonoo-crush-py
maturin build --release
pip install target/wheels/noonoo_crush-*.whl
```

The crate is outside the noonoo workspace, like those under `integrations/`,
because it depends on pyo3 and crush-vm.

## Tests

The crate is a `cdylib` with no Rust tests. `tests/test_wheel.py` runs against
the installed wheel and nothing in it skips; CI builds the wheel and runs it.

```bash
maturin build --release
pip install --force-reinstall target/wheels/noonoo_crush-*.whl
python tests/test_wheel.py
```

The compiled fixtures are committed next to their `.crush` sources, so the
tests need no `crush` binary.

## Relationship to `crush-vm-py`

| | `crush-vm-py` (crush-ast) | `noonoo-crush-py` |
|---|---|---|
| Python module | `crush_vm` | `noonoo_crush` |
| Main function | `run_blob(blob, ...)` | `run_with_dom(blob, html, ...)` |
| DOM caps | none | `dom.query/text/tag/inner_html/set_text/set_attr` |
| Custom Python caps | `host_caps` | none |
| Arrays and maps | a Rust debug string | `list` and `dict` |

Both wheels can be installed side by side.

An array or map referenced from several places is converted once, and the same
Python object appears in each place, as in the Crush program. `ValueError` is
raised for values nested more than 128 levels deep (which includes an array
that contains itself) and for results holding more than 1,000,000 elements.
Functions and records come back as a type name such as `<function>`.

arniko component caps are not bridged here.

#!/usr/bin/env python3
"""Quick demo: compile a Crush program and run it against a noonoo DOM.

Requires:
  - `crush` on PATH (prebuilt binary from the latest release)
  - `noonoo_crush` wheel installed  (`pip install noonoo_crush-*.whl`)
  - `crush_vm` wheel installed      (`pip install crush_vm-*.whl`)

Usage:
    python examples/dom_demo.py
"""
from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

import noonoo_crush

HTML = """
<html><body>
  <h1>Hello, World</h1>
  <p>Crush will rewrite this.</p>
  <ul>
    <li>Alpha</li>
    <li>Beta</li>
    <li>Gamma</li>
  </ul>
</body></html>
"""

CRUSH_SRC = """\
# Rename the heading and tag the first list item.
dom.set_text("h1", "Rewritten by Crush")
dom.set_attr("h1", "class", "crush-title")

let first_li = dom.query("li")
let old_text  = dom.text(first_li)
dom.set_text(first_li, "✓ " + old_text)
dom.set_attr(first_li, "data-processed", "true")

io.print("h1 tag: " + dom.tag("h1"))
io.print("p  text: " + dom.text("p"))
"""


def _compile(src: str) -> bytes:
    crush = _find_crush()
    with tempfile.TemporaryDirectory() as d:
        sp = Path(d) / "demo.crush"
        op = Path(d) / "demo.cvm1"
        sp.write_text(src)
        r = subprocess.run(
            [crush, "build", str(sp), "--emit", "vm", "-o", str(op)],
            capture_output=True,
            text=True,
        )
        if r.returncode != 0:
            sys.exit(f"crushc failed:\n{r.stderr}")
        return op.read_bytes()


def _find_crush() -> str:
    import shutil
    crush = shutil.which("crush")
    if crush is None:
        sys.exit("crush binary not found on PATH — download from the latest release")
    return crush


def main() -> None:
    blob = _compile(CRUSH_SRC)
    result = noonoo_crush.run_with_dom(
        blob,
        HTML,
        allowed_caps=[
            "io.print",
            "dom.query", "dom.text", "dom.tag", "dom.inner_html",
            "dom.set_text", "dom.set_attr",
        ],
    )

    print("── Crush stdout ─────────────────────────────")
    print(result["output"])
    print(f"steps: {result['steps']}  halted: {result['halted']}")

    print("── Final HTML ───────────────────────────────")
    print(result["html"])


if __name__ == "__main__":
    main()

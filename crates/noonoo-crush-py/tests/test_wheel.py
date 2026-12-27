#!/usr/bin/env python3
"""Tests for the installed `noonoo_crush` wheel. Nothing here skips.

    maturin build --release
    pip install --force-reinstall <target>/wheels/noonoo_crush-*.whl
    python tests/test_wheel.py

Each fixtures/*.cvm1 is compiled from the .crush file beside it:
`crushc fixtures/NAME.crush`.
"""
from __future__ import annotations

import time
from pathlib import Path

import noonoo_crush

FIXTURES = Path(__file__).parent / "fixtures"
HTML = "<html><body><h1>Original</h1><ul><li>one</li><li>two</li></ul></body></html>"
# noonoo's serialization of HTML: the parser adds <head>.
PARSED = (
    "<html><head></head><body><h1>Original</h1>"
    "<ul><li>one</li><li>two</li></ul></body></html>"
)


def run(name: str, **kwargs):
    return noonoo_crush.run_with_dom((FIXTURES / f"{name}.cvm1").read_bytes(), HTML, **kwargs)


def raises(kind, needle: str, call) -> None:
    try:
        call()
    except kind as exc:
        assert needle in str(exc), str(exc)
    else:
        raise AssertionError(f"expected {kind.__name__} mentioning {needle!r}")


def test_result_keys_and_untouched_document():
    r = run("print_hi")
    assert set(r) == {"output", "result", "return_value", "stack", "steps", "halted", "html"}
    assert r["output"] == "hi\n", repr(r["output"])
    assert r["halted"] is True
    assert r["html"] == PARSED, r["html"]


def test_query_returns_a_node_id():
    r = run("query", allowed_caps=["dom.query"])
    assert type(r["return_value"]) is int and r["return_value"] > 0, r


def test_mutation_is_in_the_returned_html():
    r = run("mutate", allowed_caps=["dom.set_text", "dom.set_attr"])
    want = PARSED.replace("<h1>Original</h1>", '<h1 data-ok="yes">Changed</h1>')
    assert r["html"] == want, r["html"]


def test_reads_by_node_id_and_selector():
    r = run("read")
    assert r["output"] == "li\none\n<li>one</li><li>two</li>\n", repr(r["output"])


def test_missing_target_raises():
    raises(RuntimeError, "no element matches", lambda: run("missing"))


def test_cap_outside_allowlist_raises():
    raises(RuntimeError, "dom.set_text", lambda: run("mutate", allowed_caps=["dom.query"]))


def test_step_quota_raises():
    raises(RuntimeError, "CVM1 trap", lambda: run("mutate", max_steps=1))


def test_arrays_and_maps_are_lists_and_dicts():
    r = run("nested")
    assert r["return_value"] == {"k": [1, {"n": None}], "b": True, "f": 1.5}, r


def test_self_containing_array_raises_instead_of_crashing():
    raises(ValueError, "nests deeper", lambda: run("cycle"))


def test_shared_arrays_are_converted_once():
    start = time.monotonic()
    value = run("shared")["return_value"]
    assert time.monotonic() - start < 1.0
    for _ in range(24):
        assert len(value) == 2 and value[0] is value[1]
        value = value[0]
    assert value == [1]


def test_too_many_elements_raises():
    raises(ValueError, "more than 1000000", lambda: run("wide", max_steps=100_000_000))


def test_function_values_are_named_not_expanded():
    assert run("closure")["return_value"] == ["<function>"]


def test_bad_blob_raises():
    raises(ValueError, "CVM1 load error", lambda: noonoo_crush.run_with_dom(b"not a blob", HTML))


def main() -> int:
    tests = [(n, f) for n, f in sorted(globals().items()) if n.startswith("test_")]
    failures = 0
    for name, fn in tests:
        try:
            fn()
        except Exception as exc:
            failures += 1
            print(f"FAIL {name}: {type(exc).__name__}: {exc}")
        else:
            print(f"ok   {name}")
    print(f"{len(tests) - failures}/{len(tests)} passed")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())

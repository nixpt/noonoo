//! PyO3 wheel: run a CVM1 Crush program against a live noonoo DOM.
//!
//! Python import: `import noonoo_crush`
//!
//! ## `run_with_dom(blob, html, ...)`
//!
//! Runs a CVM1 blob with the full `dom.*` capability suite wired to a real
//! noonoo document parsed from `html`.  Returns the same dict as
//! `crush_vm.run_blob` plus a `"html"` key with the serialized document
//! after the program completes.
//!
//! ### dom.* caps available to the Crush program
//!
//! | cap | args | returns |
//! |-----|------|---------|
//! | `dom.query`      | selector: str              | int (node_id) or null |
//! | `dom.text`       | target: str\|int           | str |
//! | `dom.inner_html` | target: str\|int           | str |
//! | `dom.tag`        | target: str\|int           | str or null |
//! | `dom.set_text`   | target: str\|int, text: str | nothing |
//! | `dom.set_attr`   | target: str\|int, name: str, value: str | nothing |
//!
//! A *target* is either a CSS selector string (first match) or an integer
//! node_id returned by a previous `dom.query` call.
//!
//! arniko component caps are not bridged here.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyList, PyTuple};

use crush_vm::bytecode::Program;
use crush_vm::host::{HostCap, HostCapSpec, HostCaps};
use crush_vm::vm::{Quotas, Value, run_with_caps};

use noonoo_dom::{Document, NodeId};
use noonoo_html::serialize;

// ── value helpers ─────────────────────────────────────────────────────────────

/// Nesting limit for arrays and maps handed back to Python: a program can put
/// an array inside itself.
const MAX_VALUE_DEPTH: usize = 128;

/// Limit on the values converted for one result, counting every element of
/// every container once.
const MAX_VALUE_NODES: usize = 1_000_000;

/// State of a shared container, keyed by the address of its `Rc`.
enum Shared {
    /// Still being converted: meeting it again means it contains itself.
    Open,
    /// The finished object and the number of container levels in it.
    Done(PyObject, usize),
}

/// Converts the values of one run. Each shared container becomes one Python
/// object, so the work follows the size of the VM's heap, not the number of
/// paths through it.
struct ToPy<'py> {
    py: Python<'py>,
    shared: HashMap<usize, Shared>,
    nodes: usize,
}

fn too_deep() -> PyErr {
    PyValueError::new_err(format!("value nests deeper than {MAX_VALUE_DEPTH} levels"))
}

impl<'py> ToPy<'py> {
    fn new(py: Python<'py>) -> Self {
        Self {
            py,
            shared: HashMap::new(),
            nodes: 0,
        }
    }

    fn convert(&mut self, v: &Value) -> PyResult<PyObject> {
        Ok(self.value(v, 0)?.0)
    }

    /// Returns the object and its height: 0 for a scalar.
    fn value(&mut self, v: &Value, depth: usize) -> PyResult<(PyObject, usize)> {
        if depth > MAX_VALUE_DEPTH {
            return Err(too_deep());
        }
        self.nodes += 1;
        if self.nodes > MAX_VALUE_NODES {
            return Err(PyValueError::new_err(format!(
                "value holds more than {MAX_VALUE_NODES} elements"
            )));
        }
        let py = self.py;
        let scalar = match v {
            Value::Null => py.None(),
            Value::Bool(b) => b.into_pyobject(py)?.to_owned().into_any().unbind(),
            Value::Int(i) => i.into_pyobject(py)?.into_any().unbind(),
            Value::Float(f) => f.into_pyobject(py)?.into_any().unbind(),
            Value::Str(s) => s.into_pyobject(py)?.into_any().unbind(),
            Value::Bytes(b) => PyBytes::new(py, b).into_any().unbind(),
            Value::Array(rc) | Value::Vector(rc) | Value::Set(rc) => {
                return self.once(Rc::as_ptr(rc).addr(), depth, |this| {
                    this.list(rc.borrow().iter(), depth)
                });
            }
            Value::List(rc) => {
                return self.once(Rc::as_ptr(rc).addr(), depth, |this| {
                    this.list(rc.borrow().iter(), depth)
                });
            }
            Value::Map(rc) => {
                return self.once(Rc::as_ptr(rc).addr(), depth, |this| {
                    let d = PyDict::new(py);
                    let mut height = 0;
                    for (k, v) in rc.borrow().iter() {
                        let (item, h) = this.value(v, depth + 1)?;
                        d.set_item(k, item)?;
                        height = height.max(h);
                    }
                    Ok((d.into_any().unbind(), height + 1))
                });
            }
            Value::Tuple(items) => {
                let (items, height) = self.items(items.iter(), depth)?;
                return Ok((PyTuple::new(py, items)?.into_any().unbind(), height + 1));
            }
            // Debug text of these is bounded.
            Value::Error(_) | Value::Handle(_) | Value::Foreign(_) => {
                format!("{v:?}").into_pyobject(py)?.into_any().unbind()
            }
            // Functions, records and the like hold other values, so their
            // Debug text is not bounded: name the type only.
            other => format!("<{}>", other.type_name())
                .into_pyobject(py)?
                .into_any()
                .unbind(),
        };
        Ok((scalar, 0))
    }

    /// Convert the container at `key` the first time, reuse it afterwards.
    fn once(
        &mut self,
        key: usize,
        depth: usize,
        build: impl FnOnce(&mut Self) -> PyResult<(PyObject, usize)>,
    ) -> PyResult<(PyObject, usize)> {
        match self.shared.get(&key) {
            Some(Shared::Open) => return Err(too_deep()),
            Some(Shared::Done(object, height)) => {
                if depth + height > MAX_VALUE_DEPTH {
                    return Err(too_deep());
                }
                return Ok((object.clone_ref(self.py), *height));
            }
            None => {}
        }
        self.shared.insert(key, Shared::Open);
        let (object, height) = build(self)?;
        self.shared
            .insert(key, Shared::Done(object.clone_ref(self.py), height));
        Ok((object, height))
    }

    fn items<'v>(
        &mut self,
        values: impl Iterator<Item = &'v Value>,
        depth: usize,
    ) -> PyResult<(Vec<PyObject>, usize)> {
        let mut items = Vec::new();
        let mut height = 0;
        for v in values {
            let (item, h) = self.value(v, depth + 1)?;
            items.push(item);
            height = height.max(h);
        }
        Ok((items, height))
    }

    fn list<'v>(
        &mut self,
        values: impl Iterator<Item = &'v Value>,
        depth: usize,
    ) -> PyResult<(PyObject, usize)> {
        let (items, height) = self.items(values, depth)?;
        let list = PyList::new(self.py, items)?;
        Ok((list.into_any().unbind(), height + 1))
    }
}

// ── document host ─────────────────────────────────────────────────────────────

#[derive(Clone)]
struct DomHost {
    document: Arc<Mutex<Document>>,
}

impl DomHost {
    fn from_html(html: &str) -> Self {
        Self {
            document: Arc::new(Mutex::new(noonoo_html::parse(html))),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Document> {
        self.document.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Serialise the full document as HTML.
    fn to_html(&self) -> String {
        let doc = self.lock();
        serialize::inner_html(&doc, doc.root())
    }
}

// ── target resolution ─────────────────────────────────────────────────────────

fn resolve_target(cap: &str, doc: &Document, v: &Value) -> Result<NodeId, String> {
    match v {
        Value::Str(selector) => noonoo_query::query_selector(doc, selector)
            .map_err(|e| format!("{cap}: bad selector {selector:?}: {e}"))?
            .ok_or_else(|| format!("{cap}: no element matches {selector:?}")),
        Value::Int(n) => {
            let n = *n as usize;
            let root = doc.root();
            if root.index() == n {
                return Ok(root);
            }
            doc.tree()
                .descendants(root)
                .into_iter()
                .find(|id| id.index() == n)
                .ok_or_else(|| format!("{cap}: node {n} is not in the document"))
        }
        other => Err(format!(
            "{cap}: target must be a selector or node_id, got {}",
            other.type_name()
        )),
    }
}

// ── dom cap implementations ───────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
enum DomOp {
    Query,
    Text,
    InnerHtml,
    Tag,
    SetText,
    SetAttr,
}

impl DomOp {
    const ALL: &'static [DomOp] = &[
        DomOp::Query,
        DomOp::Text,
        DomOp::InnerHtml,
        DomOp::Tag,
        DomOp::SetText,
        DomOp::SetAttr,
    ];

    fn name(self) -> &'static str {
        match self {
            DomOp::Query => "dom.query",
            DomOp::Text => "dom.text",
            DomOp::InnerHtml => "dom.inner_html",
            DomOp::Tag => "dom.tag",
            DomOp::SetText => "dom.set_text",
            DomOp::SetAttr => "dom.set_attr",
        }
    }

    fn argc(self) -> usize {
        match self {
            DomOp::Query | DomOp::Text | DomOp::InnerHtml | DomOp::Tag => 1,
            DomOp::SetText => 2,
            DomOp::SetAttr => 3,
        }
    }

    fn returns(self) -> bool {
        !matches!(self, DomOp::SetText | DomOp::SetAttr)
    }
}

struct DomCap {
    op: DomOp,
    host: DomHost,
}

impl HostCap for DomCap {
    fn spec(&self) -> HostCapSpec {
        HostCapSpec {
            name: self.op.name().to_string(),
            argc: Some(self.op.argc()),
            returns: self.op.returns(),
        }
    }

    fn call(&self, args: Vec<Value>) -> Result<Option<Value>, String> {
        let cap = self.op.name();
        let mut guard = self.host.lock();
        let doc: &mut Document = &mut guard;

        match self.op {
            DomOp::Query => {
                let Value::Str(selector) = &args[0] else {
                    return Err(format!("{cap}: argument must be a selector string"));
                };
                let found = noonoo_query::query_selector(doc, selector)
                    .map_err(|e| format!("{cap}: bad selector {selector:?}: {e}"))?;
                Ok(Some(match found {
                    Some(id) => Value::Int(id.index() as i64),
                    None => Value::Null,
                }))
            }
            DomOp::Text => {
                let id = resolve_target(cap, doc, &args[0])?;
                Ok(Some(Value::Str(doc.text_content(id))))
            }
            DomOp::InnerHtml => {
                let id = resolve_target(cap, doc, &args[0])?;
                Ok(Some(Value::Str(serialize::inner_html(doc, id))))
            }
            DomOp::Tag => {
                let id = resolve_target(cap, doc, &args[0])?;
                Ok(Some(
                    doc.element(id)
                        .map(|el| Value::Str(el.name.clone()))
                        .unwrap_or(Value::Null),
                ))
            }
            DomOp::SetText => {
                let id = resolve_target(cap, doc, &args[0])?;
                let Value::Str(text) = &args[1] else {
                    return Err(format!("{cap}: text argument must be a string"));
                };
                doc.mutate()
                    .set_text(id, text.clone())
                    .map_err(|e| format!("{cap}: {e:?}"))?;
                Ok(None)
            }
            DomOp::SetAttr => {
                let id = resolve_target(cap, doc, &args[0])?;
                let (Value::Str(name), Value::Str(value)) = (&args[1], &args[2]) else {
                    return Err(format!("{cap}: name and value must be strings"));
                };
                doc.mutate()
                    .set_attribute(id, name, value.clone())
                    .map_err(|e| format!("{cap}: {e:?}"))?;
                Ok(None)
            }
        }
    }
}

fn register_dom(caps: &mut HostCaps, host: &DomHost) {
    for &op in DomOp::ALL {
        caps.register(Box::new(DomCap {
            op,
            host: host.clone(),
        }));
    }
}

// ── Python function ───────────────────────────────────────────────────────────

/// Run a CVM1 blob against a live noonoo DOM parsed from `html`.
///
/// Returns `{output, result, return_value, stack, steps, halted, html}`.
/// The `html` key is the full serialized document after the program runs.
///
/// Caps automatically registered: `io.print`, `dom.query`, `dom.text`,
/// `dom.inner_html`, `dom.tag`, `dom.set_text`, `dom.set_attr`.
#[allow(clippy::too_many_arguments)] // the Python signature: one kwarg per quota
#[pyfunction]
#[pyo3(signature = (blob, html, max_steps=None, max_output=None, max_stack=None, max_call_depth=None, allowed_caps=None))]
fn run_with_dom<'py>(
    py: Python<'py>,
    blob: &[u8],
    html: &str,
    max_steps: Option<usize>,
    max_output: Option<usize>,
    max_stack: Option<usize>,
    max_call_depth: Option<usize>,
    allowed_caps: Option<Vec<String>>,
) -> PyResult<Bound<'py, PyDict>> {
    let program = Program::from_blob(blob)
        .map_err(|e| PyValueError::new_err(format!("CVM1 load error: {e:?}")))?;

    let mut q = Quotas::default();
    if let Some(v) = max_steps {
        q.max_steps = v;
    }
    if let Some(v) = max_output {
        q.max_output = v;
    }
    if let Some(v) = max_stack {
        q.max_stack = v;
    }
    if let Some(v) = max_call_depth {
        q.max_call_depth = v;
    }
    q.allowed_caps = allowed_caps;

    let host = DomHost::from_html(html);

    let mut hc = HostCaps::new();
    register_dom(&mut hc, &host);

    let res = run_with_caps(&program, &q, Some(&hc))
        .map_err(|e| PyRuntimeError::new_err(format!("CVM1 trap: {e:?}")))?;

    let final_html = host.to_html();

    let mut to_py = ToPy::new(py);
    let stack = res
        .stack
        .iter()
        .map(|v| to_py.convert(v))
        .collect::<PyResult<Vec<_>>>()?;
    let d = PyDict::new(py);
    d.set_item("output", res.output)?;
    d.set_item(
        "result",
        res.stack.last().map(|v| to_py.convert(v)).transpose()?,
    )?;
    d.set_item(
        "return_value",
        res.return_value
            .as_ref()
            .map(|v| to_py.convert(v))
            .transpose()?,
    )?;
    d.set_item("stack", stack)?;
    d.set_item("steps", res.steps)?;
    d.set_item("halted", res.halted)?;
    d.set_item("html", final_html)?;
    Ok(d)
}

#[pymodule]
#[pyo3(name = "noonoo_crush")]
fn noonoo_crush_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(run_with_dom, m)?)?;
    Ok(())
}

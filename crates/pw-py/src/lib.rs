//! Python bindings: the same engine, sessions and commands as the app, the CLI and MCP.
//!
//! ```python
//! import planwright
//! s = planwright.Session()
//! s.run("wall.addChain", {"points": [[0, 0], [4000, 0], [4000, 3000]], "closed": False})
//! s.preview([{"cmd": "opening.add", "params": {...}}])   # what would change; nothing does
//! s.batch([...])                                         # all or nothing, one undo step
//! ```
//!
//! Parameters and results cross as JSON text, so Python sees plain dicts and lists, and a refused
//! command raises `planwright.Refused` with the engine's sentence.

use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use serde_json::Value;

create_exception!(
    _planwright,
    Refused,
    PyException,
    "The engine refused a command; nothing changed."
);

fn parse(text: &str) -> PyResult<Value> {
    serde_json::from_str(text).map_err(|e| Refused::new_err(format!("not JSON: {e}")))
}

/// One design with its undo history.
#[pyclass]
struct Session {
    inner: pw_engine::Session,
}

#[pymethods]
impl Session {
    #[new]
    #[pyo3(signature = (design_json=None))]
    fn new(design_json: Option<&str>) -> PyResult<Self> {
        let mut inner = pw_engine::Session::new();
        // Python code reaches files through Python, not through engine commands.
        inner.set_file_roots(Some(&[])).map_err(Refused::new_err)?;
        if let Some(text) = design_json {
            inner
                .open_text(text, None)
                .map_err(|e| Refused::new_err(e.to_string()))?;
        }
        Ok(Self { inner })
    }

    /// Runs a command with JSON-text parameters; returns the result as JSON text.
    fn run_json(&mut self, command: &str, params_json: &str) -> PyResult<String> {
        let p = parse(params_json)?;
        self.inner
            .execute(command, &p)
            .map(|v| v.to_string())
            .map_err(|e| Refused::new_err(e.to_string()))
    }

    /// The design as JSON text.
    fn document_json(&self) -> PyResult<String> {
        self.inner
            .document()
            .to_json()
            .map_err(|e| Refused::new_err(e.to_string()))
    }

    fn revision(&self) -> u64 {
        self.inner.revision()
    }

    fn can_undo(&self) -> bool {
        self.inner.can_undo()
    }
}

/// Every command, as JSON text.
#[pyfunction]
fn commands_json() -> PyResult<String> {
    let mut s = pw_engine::Session::new();
    s.execute("help", &Value::Null)
        .map(|v| v.to_string())
        .map_err(|e| Refused::new_err(e.to_string()))
}

#[pymodule]
fn _planwright(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Session>()?;
    m.add_function(wrap_pyfunction!(commands_json, m)?)?;
    m.add("Refused", m.py().get_type::<Refused>())?;
    m.add("SCHEMA_VERSION", pw_engine::SCHEMA_VERSION)?;
    Ok(())
}

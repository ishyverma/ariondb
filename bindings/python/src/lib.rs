use ariondb::{api::Handle, Error};
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use serde_json::Value;

pyo3::create_exception!(_native, ArionError, PyException, "Raised for every database error; see `.code`.");

fn err(py: Python<'_>, e: Error) -> PyErr {
    let out = ArionError::new_err(e.to_string());
    let _ = out.value(py).setattr("code", e.code());
    out
}
fn from_py(v: &Bound<'_, PyAny>) -> PyResult<Value> {
    pythonize::depythonize(v).map_err(|e| err(v.py(), Error::Invalid(e.to_string())))
}

#[pyclass(frozen)]
struct Native(Handle);

#[pymethods]
impl Native {
    #[new]
    fn new(py: Python<'_>, path: &str, passphrase: &str, options: &Bound<'_, PyAny>) -> PyResult<Self> {
        let o = from_py(options)?;
        py.detach(|| Handle::open(path, passphrase, o)).map(Native).map_err(|e| err(py, e))
    }
    /// Releases the GIL while the database works, so other Python threads keep running.
    fn call<'py>(&self, py: Python<'py>, op: &str, args: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let a = from_py(args)?;
        let v = py.detach(|| self.0.call(op, a)).map_err(|e| err(py, e))?;
        Ok(pythonize::pythonize(py, &v)?)
    }
    fn close(&self, py: Python<'_>) -> PyResult<()> {
        py.detach(|| self.0.close()).map_err(|e| err(py, e))
    }
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Native>()?;
    m.add("ArionError", m.py().get_type::<ArionError>())
}

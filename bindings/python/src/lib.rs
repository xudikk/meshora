//! Python module `meshora._meshora`. The public API lives in `meshora/__init__.py`.
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

/// Build a Meshora script. Returns a dict: ok, report, info (JSON text), glb (bytes), png (bytes or None).
#[pyfunction]
#[pyo3(signature = (script, preview=false, view="iso"))]
fn build<'py>(py: Python<'py>, script: &str, preview: bool, view: &str) -> PyResult<Bound<'py, PyDict>> {
    let script = script.to_string();
    let v = view.to_string();
    let r = py.allow_threads(move || {
        meshora::build(
            &script,
            meshora::BuildOpts {
                glb: true,
                preview,
                grid: v == "grid",
                view: meshora::render::View::parse(&v).unwrap_or(meshora::render::View::Iso),
                ..meshora::BuildOpts::default()
            },
        )
    });
    let d = PyDict::new(py);
    d.set_item("ok", r.ok)?;
    d.set_item("report", r.report)?;
    d.set_item("info", r.json.to_string())?;
    d.set_item("glb", PyBytes::new(py, &r.glb.unwrap_or_default()))?;
    match r.png {
        Some(p) => d.set_item("png", PyBytes::new(py, &p))?,
        None => d.set_item("png", py.None())?,
    }
    Ok(d)
}

#[pyfunction]
fn reference() -> String {
    meshora::docs::reference()
}

#[pyfunction]
fn cheatsheet() -> String {
    meshora::docs::cheatsheet().to_string()
}

/// Run the command line tool with the given arguments.
#[pyfunction]
fn run_cli(args: Vec<String>) {
    meshora::cli::run(args);
}

#[pymodule]
fn _meshora(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(build, m)?)?;
    m.add_function(wrap_pyfunction!(reference, m)?)?;
    m.add_function(wrap_pyfunction!(cheatsheet, m)?)?;
    m.add_function(wrap_pyfunction!(run_cli, m)?)?;
    Ok(())
}

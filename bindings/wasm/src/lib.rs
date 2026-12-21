//! JavaScript bindings: `build(script, preview)` returns the .glb bytes, an optional PNG
//! preview and a report, all computed in WebAssembly (Node.js, browsers, workers).
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Output {
    ok: bool,
    report: String,
    json: String,
    glb: Vec<u8>,
    png: Vec<u8>,
}

#[wasm_bindgen]
impl Output {
    /// true when the script built without errors
    #[wasm_bindgen(getter)]
    pub fn ok(&self) -> bool {
        self.ok
    }
    /// short text report (size, triangles, warnings or the error with its line)
    #[wasm_bindgen(getter)]
    pub fn report(&self) -> String {
        self.report.clone()
    }
    /// the same report as a JSON string
    #[wasm_bindgen(getter)]
    pub fn json(&self) -> String {
        self.json.clone()
    }
    /// the model as .glb bytes (empty on error)
    #[wasm_bindgen(getter)]
    pub fn glb(&self) -> Vec<u8> {
        self.glb.clone()
    }
    /// PNG preview bytes (empty unless asked for)
    #[wasm_bindgen(getter)]
    pub fn png(&self) -> Vec<u8> {
        self.png.clone()
    }
}

/// Engineering file of a script: `kind` "svg" (drawing with front, top, side and iso views)
/// or "step" (CAD assembly, one solid per part, millimeters). Empty string on an error.
#[wasm_bindgen]
pub fn cad(script: &str, kind: &str) -> String {
    let svg = kind == "svg";
    let r = meshora::build(script, meshora::BuildOpts { glb: false, svg, step: !svg, ..meshora::BuildOpts::default() });
    (if svg { r.svg } else { r.step }).unwrap_or_default()
}

/// 3D printing file of a script: `kind` "stl" (binary, millimeters, Z up) or "3mf" (zip,
/// one object per part, colours). Empty on an error.
#[wasm_bindgen]
pub fn print_file(script: &str, kind: &str) -> Vec<u8> {
    let stl = kind == "stl";
    let r = meshora::build(script, meshora::BuildOpts { glb: false, stl, threemf: !stl, ..meshora::BuildOpts::default() });
    (if stl { r.stl } else { r.threemf }).unwrap_or_default()
}

/// Add a photo texture set (JPEG bytes; normal map in OpenGL convention) so materials can
/// use real scans in WebAssembly, where there is no texture folder to read. `size` is the
/// metres one tile covers.
#[wasm_bindgen]
pub fn add_photo(name: &str, size: f64, color: &[u8], normal: &[u8], rough: Option<Vec<u8>>, ao: Option<Vec<u8>>) -> Result<(), JsValue> {
    meshora::photo::register(name, size, color, normal, rough.as_deref(), ao.as_deref()).map_err(|e| JsValue::from_str(&e))
}

/// Build a Meshora script. `view` is iso, front, side, back, top or grid.
#[wasm_bindgen]
pub fn build(script: &str, preview: bool, view: Option<String>) -> Output {
    let v = view.unwrap_or_else(|| "iso".into());
    let r = meshora::build(
        script,
        meshora::BuildOpts {
            glb: true,
            preview,
            grid: v == "grid",
            view: meshora::render::View::parse(&v).unwrap_or(meshora::render::View::Iso),
            width: 800,
            height: 600,
            ssaa: 1,
            angles: None,
            lods: None,
            web: None,
            merge: None,
            svg: false,
            step: false,
            stl: false,
            threemf: false,
            check: true,
        },
    );
    Output { ok: r.ok, report: r.report, json: r.json.to_string(), glb: r.glb.unwrap_or_default(), png: r.png.unwrap_or_default() }
}

/// Full language reference (Markdown).
#[wasm_bindgen]
pub fn reference() -> String {
    meshora::docs::reference()
}

/// One-screen cheat sheet for prompts and tool descriptions.
#[wasm_bindgen]
pub fn cheatsheet() -> String {
    meshora::docs::cheatsheet().to_string()
}

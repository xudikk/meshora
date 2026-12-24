//! JavaScript bindings: `build(script, preview)` returns the .glb bytes, an optional PNG
//! preview and a report, all computed in WebAssembly (Node.js, browsers, workers).
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// set by the npm package: cache entry by file name, or undefined
    #[wasm_bindgen(js_namespace = globalThis, js_name = __meshoraCacheGet)]
    fn cache_get_js(name: &str) -> Option<Vec<u8>>;
    #[wasm_bindgen(js_namespace = globalThis, js_name = __meshoraCachePut)]
    fn cache_put_js(name: &str, data: &[u8]);
    /// set by the npm package: texture samples made on worker threads, or undefined
    #[wasm_bindgen(js_namespace = globalThis, js_name = __meshoraSample)]
    fn sample_js(spec: &str, n: usize) -> Option<Vec<f64>>;
}

/// Let the host make procedural texture samples on its worker threads (the npm package
/// runs `sample_rows` in Node.js workers). Call once before building.
#[wasm_bindgen]
pub fn use_host_threads() {
    meshora::material::set_sampler(|spec, n| sample_js(spec, n));
}

/// Texture samples for rows y0..y1 of an n x n texture of the material `spec`
/// (7 numbers per pixel); what a worker thread computes. Empty when the spec is bad.
#[wasm_bindgen]
pub fn sample_rows(spec: &str, n: usize, y0: usize, y1: usize) -> Vec<f64> {
    match meshora::material::Material::from_spec(spec) {
        Some(m) if y0 < y1 && y1 <= n => meshora::material::sample_rows(&m, n, y0, y1),
        _ => Vec::new(),
    }
}

/// Keep texture and image cache entries in the host's store (the npm package passes a
/// folder; see index.js). Call once before building.
#[wasm_bindgen]
pub fn use_host_cache() {
    meshora::cache::set_hooks(meshora::cache::Hooks { get: |n| cache_get_js(n), put: |n, d| cache_put_js(n, d) });
}

#[wasm_bindgen]
pub struct Output {
    ok: bool,
    report: String,
    json: String,
    glb: Vec<u8>,
    png: Vec<u8>,
    lods: Vec<Vec<u8>>,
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
    /// how many lighter copies came with it (mid and far with `phone`)
    #[wasm_bindgen(getter)]
    pub fn lod_count(&self) -> usize {
        self.lods.len()
    }
    /// lighter copy number `i` as .glb bytes; its name is `json.lods[i].name`
    pub fn lod(&self, i: usize) -> Vec<u8> {
        self.lods.get(i).cloned().unwrap_or_default()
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
    build_with(script, preview, view, None, None, None, None)
}

/// `build` with the options that make a model lighter: `profile` is full, web, phone or
/// phone-web, `ktx2` keeps textures compressed in graphics memory, `lods` is 0 to 3.
/// `pose` shows moving parts in that pose in the preview (`open`, `open:0.5`).
#[wasm_bindgen]
pub fn build_with(script: &str, preview: bool, view: Option<String>, profile: Option<String>, ktx2: Option<bool>, lods: Option<usize>, pose: Option<String>) -> Output {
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
            lods,
            web: profile.as_deref().map(|p| p == "web" || p == "phone-web"),
            phone: profile.as_deref().map(|p| p.starts_with("phone")),
            ktx2,
            pose,
            ..meshora::BuildOpts::default()
        },
    );
    Output { ok: r.ok, report: r.report, json: r.json.to_string(), glb: r.glb.unwrap_or_default(), png: r.png.unwrap_or_default(), lods: r.lods }
}

/// Full language reference (Markdown).
#[wasm_bindgen]
pub fn reference() -> String {
    meshora::docs::reference()
}

/// The ready models, one line each.
#[wasm_bindgen]
pub fn library_list() -> String {
    meshora::library::list()
}

/// The script of a ready model, or undefined when there is none with that name.
#[wasm_bindgen]
pub fn library_script(name: &str) -> Option<String> {
    meshora::library::find(name).map(|m| m.script.to_string())
}

/// One-screen cheat sheet for prompts and tool descriptions.
#[wasm_bindgen]
pub fn cheatsheet() -> String {
    meshora::docs::cheatsheet().to_string()
}

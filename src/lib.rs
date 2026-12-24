//! Meshora: a 3D modeling engine for AI agents. A short script becomes a textured
//! glTF model (`.glb`) with PBR materials, plus an optional PNG preview.
//!
//! ```
//! let out = meshora::build("oak = wood(#b98a58)\ntop = box(1, 0.04, 0.6).mat(oak)\nexport top", meshora::BuildOpts::default());
//! assert!(out.ok);
//! assert!(out.glb.unwrap().starts_with(b"glTF"));
//! ```
pub mod bake;
pub mod brep;
pub mod cache;
pub mod cad;
pub mod check;
pub mod cli;
pub mod csg;
pub mod docs;
pub mod glb;
pub mod ktx2;
pub mod lang;
pub mod library;
pub mod material;
pub mod math;
pub mod mcp;
pub mod mesh;
pub mod motion;
pub mod mech;
pub mod meshopt;
pub mod noise;
pub mod optimize;
pub mod par;
pub mod phone;
pub mod photo;
pub mod prim;
pub mod render;
pub mod sdf;
pub mod solid;
pub mod sweep;
pub mod text;

pub struct BuildResult {
    pub glb: Option<Vec<u8>>,
    /// lower-detail copies of the model, when asked for; their names (lod1, lod2, ... or
    /// mid, far for the phone profile) are in `json["lods"][i]["name"]`
    pub lods: Vec<Vec<u8>>,
    pub png: Option<Vec<u8>>,
    /// technical drawing (front, top, side, isometric) when asked for
    pub svg: Option<String>,
    /// STEP (AP214) file for CAD programs when asked for
    pub step: Option<String>,
    /// binary STL (millimeters, Z up) when asked for
    pub stl: Option<Vec<u8>>,
    /// 3MF (zip, millimeters, one object per part) when asked for
    pub threemf: Option<Vec<u8>>,
    pub report: String,
    pub ok: bool,
    /// machine-readable summary (for --json and MCP)
    pub json: serde_json::Value,
}

pub struct BuildOpts {
    pub glb: bool,
    pub preview: bool,
    pub grid: bool,
    pub view: render::View,
    pub width: usize,
    pub height: usize,
    pub ssaa: usize,
    pub angles: Option<(f64, f64)>,
    /// override `set lod` (number of lower-detail copies, 0-3)
    pub lods: Option<usize>,
    /// override `set profile` (true = web)
    pub web: Option<bool>,
    /// override `set profile = phone` (near, mid and far copies)
    pub phone: Option<bool>,
    /// override `set textures = ktx2`
    pub ktx2: Option<bool>,
    /// override `set merge`
    pub merge: Option<bool>,
    /// also make an SVG drawing
    pub svg: bool,
    /// also make a STEP file
    pub step: bool,
    /// also make an STL file
    pub stl: bool,
    /// also make a 3MF file
    pub threemf: bool,
    /// run the self-check (floating, overlapping, hidden parts, floor, holes)
    pub check: bool,
    /// show moving parts in this pose in the preview: `open` (end of that clip),
    /// `open:0.5` (half way), `open:0.5,spin:0.1`; the files stay as built
    pub pose: Option<String>,
}

impl Default for BuildOpts {
    fn default() -> Self {
        BuildOpts { glb: true, preview: false, grid: false, view: render::View::Iso, width: 1024, height: 768, ssaa: 2, angles: None, lods: None, web: None, phone: None, ktx2: None, merge: None, svg: false, step: false, stl: false, threemf: false, check: true, pose: None }
    }
}

/// Run a script on a big-stack thread (deep BSP recursion) and produce outputs.
pub fn build(src: &str, o: BuildOpts) -> BuildResult {
    #[cfg(target_arch = "wasm32")]
    {
        return build_inner(src, &o);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let src = src.to_string();
        let h = std::thread::Builder::new().stack_size(512 << 20).spawn(move || build_inner(&src, &o)).unwrap();
        h.join().unwrap_or_else(|_| failed("internal error while building (please report the script)".into(), 0, 0, "internal error"))
    }
}

fn failed(report: String, line: usize, col: usize, message: &str) -> BuildResult {
    BuildResult {
        glb: None,
        lods: Vec::new(),
        png: None,
        svg: None,
        step: None,
        stl: None,
        threemf: None,
        report,
        ok: false,
        json: serde_json::json!({"ok": false, "error": {"line": line, "col": col, "message": message}}),
    }
}

fn build_inner(src: &str, o: &BuildOpts) -> BuildResult {
    let t0 = Clock::start();
    let mut scene = match lang::run(src) {
        Ok(s) => s,
        Err(e) => {
            return failed(format!("error: {e}\n"), e.line, e.col, &e.msg);
        }
    };
    let pose = match o.pose.as_deref().map(|p| motion::parse_pose(&scene, p)).transpose() {
        Ok(p) => p,
        Err(e) => return failed(format!("error: {e}\n"), 0, 0, &e),
    };
    let ms_script = t0.ms();
    if let Some(w) = o.web {
        scene.web = w;
    }
    if let Some(k) = o.ktx2 {
        scene.ktx2 = k;
    }
    if let Some(p) = o.phone {
        scene.phone = p;
    }
    if let Some(m) = o.merge {
        scene.merge = m;
    }
    if let Some(n) = o.lods {
        scene.lods = n.min(3);
    }
    if scene.split && !scene.merge {
        scene.instances = optimize::find_instances(&scene.nodes, &scene.part_names);
    }
    let tk = Clock::start();
    // compact first, while every part is still closed (the CAD exports want solids)
    let compacted = optimize::compact(&mut scene.nodes, scene.compact);
    let ms_compact = tk.ms();
    // dirt is baked on the final (compacted) corners: same look, a third of the rays
    let tb = Clock::start();
    let own = motion::owners(&scene);
    let par = motion::parents(&scene);
    let spins = |j: usize| std::iter::successors(Some(j), |&k| par[k]).any(|k| scene.joints[k].kind == motion::Kind::Spin);
    let moving = own.iter().map(|(&p, &j)| (p, (j as u32 + 1, spins(j)))).collect();
    bake::bake_moving(&mut scene.nodes, &mut scene.materials, scene.dirt, &moving);
    let ms_bake = tb.ms();
    let tc = Clock::start();
    let checked = if o.check { Some(check::check(&scene)) } else { None };
    let check_ms = tc.ms();
    let (mut svg, mut step, mut stl, mut threemf) = (None, None, None, None);
    if o.svg || o.step || o.stl || o.threemf {
        let cad = scene.clone_shallow();
        if o.svg {
            svg = Some(cad::svg(&cad));
        }
        if o.step {
            step = Some(cad::step(&cad, &format!("{}.step", scene.name)));
        }
        if o.stl {
            stl = Some(cad::stl(&cad));
        }
        if o.threemf {
            threemf = Some(cad::threemf(&cad));
        }
    }
    let hidden = if scene.cull { optimize::remove_hidden_moving(&mut scene.nodes, &scene.materials, &own) } else { 0 };
    if scene.merge && !scene.phone {
        // one mesh for real: the exporter must not take the parts apart again (moving parts
        // still get a mesh each, or they could not move)
        scene.split = false;
        let mut all = mesh::Mesh::new();
        for (_, m) in scene.nodes.drain(..) {
            all.tris.extend(m.tris);
        }
        scene.nodes.push((scene.name.clone(), all));
    }
    let mut cache = glb::TexCache::default();
    let mut report = String::new();
    let mut glb_bytes = None;
    let parts: Vec<serde_json::Value> = scene.nodes.iter().map(|(n, m)| serde_json::json!({"name": n, "triangles": m.tris.len()})).collect();
    let mut js = serde_json::json!({"ok": true, "name": scene.name, "parts": parts, "warnings": scene.warnings});
    let te = Clock::start();
    let (bytes, st) = if scene.phone { glb::export(&phone::level(&scene, &phone::LEVELS[0]), &mut glb::TexCache::default()) } else { glb::export(&scene, &mut cache) };
    let ms_export = te.ms();
    let (lo, hi) = st.bounds;
    let sz = hi - lo;
    report.push_str(&format!(
        "ok {}: {} triangles{}, {} vertices, {:.2} x {:.2} x {:.2} m (w h d), {} KB\nparts: {}\nmaterials: {}\n",
        scene.name,
        st.triangles,
        if st.copies > 0 { format!(" ({} stored, {} parts reuse a copy)", st.stored_triangles, st.copies) } else { String::new() },
        st.vertices,
        sz.x,
        sz.y,
        sz.z,
        st.bytes / 1024,
        scene.nodes.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "),
        if st.materials.is_empty() { "-".into() } else { st.materials.join(", ") },
    ));
    if !scene.joints.is_empty() {
        report.push_str(&motion::report(&scene));
        js["clips"] = serde_json::json!(motion::clips(&scene));
        js["moving"] = motion::json(&scene);
    }
    js["triangles"] = serde_json::json!(st.triangles);
    js["stored_triangles"] = serde_json::json!(st.stored_triangles);
    js["vertices"] = serde_json::json!(st.vertices);
    js["draw_calls"] = serde_json::json!(st.draws);
    js["copies"] = serde_json::json!(st.copies);
    js["size_m"] = serde_json::json!([sz.x, sz.y, sz.z]);
    js["min"] = serde_json::json!([lo.x, lo.y, lo.z]);
    js["max"] = serde_json::json!([hi.x, hi.y, hi.z]);
    js["kb"] = serde_json::json!(st.bytes / 1024);
    js["materials"] = serde_json::json!(st.materials);
    let mut lods = Vec::new();
    if o.glb {
        glb_bytes = Some(bytes);
        // lower-detail copies: fewer triangles, smaller textures
        let diag = sz.len().max(1e-3);
        let mut lod_kb = Vec::new();
        if scene.phone {
            report.push_str(&format!("near: {} triangles, {} KB, {} draw calls\n", st.triangles, st.bytes / 1024, st.draws));
            for l in &phone::LEVELS[1..] {
                let (b, lst) = glb::export(&phone::level(&scene, l), &mut glb::TexCache::default());
                let from = (l.from * diag * 10.0).round() / 10.0;
                report.push_str(&format!("{}: {} triangles, {} KB, {} draw calls, use from {from} m away\n", l.name, lst.triangles, lst.bytes / 1024, lst.draws));
                lod_kb.push(serde_json::json!({"name": l.name, "triangles": lst.triangles, "kb": lst.bytes / 1024, "draw_calls": lst.draws, "from_m": from}));
                lods.push(b);
            }
        }
        for level in 1..=if scene.phone { 0 } else { scene.lods } {
            let (ratio, err) = [(0.5, 0.002), (0.25, 0.006), (0.12, 0.015)][level - 1];
            let mut ls = scene.clone_shallow();
            for (_, m) in ls.nodes.iter_mut() {
                *m = motion::simplify(m, &own, ratio, diag * err);
            }
            ls.texsize = (scene.texsize >> level).max(64);
            let mut lc = glb::TexCache::default();
            let (b, lst) = glb::export(&ls, &mut lc);
            report.push_str(&format!("lod {level}: {} triangles, {} KB\n", lst.triangles, lst.bytes / 1024));
            lod_kb.push(serde_json::json!({"name": format!("lod{level}"), "triangles": lst.triangles, "kb": lst.bytes / 1024}));
            lods.push(b);
        }
        if !lod_kb.is_empty() {
            js["lods"] = serde_json::json!(lod_kb);
        }
    }
    if hidden > 0 {
        report.push_str(&format!("hidden faces removed: {hidden} triangles\n"));
    }
    js["hidden_removed"] = serde_json::json!(hidden);
    if compacted > 0 {
        report.push_str(&format!("flat-area triangles removed: {compacted}\n"));
    }
    js["compacted"] = serde_json::json!(compacted);
    for w in &scene.warnings {
        report.push_str(&format!("warning: {w}\n"));
    }
    if let Some(c) = &checked {
        report.push_str(&c.text());
        js["check"] = c.json();
        js["check"]["ms"] = serde_json::json!(check_ms.round());
    }
    let mut png = None;
    if o.preview {
        let shown = pose.map(|p| motion::posed(&scene, &p));
        let scene = shown.as_ref().unwrap_or(&scene);
        let img = if o.grid {
            render::render_grid(scene, &mut cache, o.width, o.height, o.ssaa)
        } else {
            render::render(scene, &mut cache, &render::Opts { width: o.width, height: o.height, view: o.view, ssaa: o.ssaa, ground: true, angles: o.angles })
        };
        png = Some(img.png());
    }
    let ms = t0.ms();
    if ms > 0.0 {
        report.push_str(&format!("time: {:.0} ms\n", ms));
    }
    js["ms"] = serde_json::json!(ms.round());
    js["phases_ms"] = serde_json::json!({"script": ms_script.round(), "bake": ms_bake.round(), "compact": ms_compact.round(), "check": check_ms.round(), "export": ms_export.round()});
    BuildResult { glb: glb_bytes, lods, png, svg, step, stl, threemf, report, ok: true, json: js }
}


/// Wall clock that also compiles on WebAssembly (where it reports 0).
struct Clock {
    #[cfg(not(target_arch = "wasm32"))]
    t: std::time::Instant,
}

impl Clock {
    fn start() -> Clock {
        Clock {
            #[cfg(not(target_arch = "wasm32"))]
            t: std::time::Instant::now(),
        }
    }
    fn ms(&self) -> f64 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.t.elapsed().as_secs_f64() * 1000.0
        }
        #[cfg(target_arch = "wasm32")]
        {
            0.0
        }
    }
}

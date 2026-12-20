//! Meshora: a 3D modeling engine for AI agents. Write a short script, get a
//! textured GLB (for Godot, three.js, Blender) and a PNG preview.
mod csg;
mod docs;
mod glb;
mod lang;
mod material;
mod math;
mod mcp;
mod mesh;
mod noise;
mod prim;
mod render;
mod sweep;

use std::path::{Path, PathBuf};

macro_rules! say {
    ($($t:tt)*) => {{ use std::io::Write; let _ = write!(std::io::stdout(), $($t)*); }};
}
macro_rules! sayln {
    ($($t:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($t)*); }};
}

pub struct BuildResult {
    pub glb: Option<Vec<u8>>,
    pub png: Option<Vec<u8>>,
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
}

impl Default for BuildOpts {
    fn default() -> Self {
        BuildOpts { glb: true, preview: false, grid: false, view: render::View::Iso, width: 1024, height: 768, ssaa: 2, angles: None }
    }
}

/// Run a script on a big-stack thread (deep BSP recursion) and produce outputs.
pub fn build(src: &str, o: BuildOpts) -> BuildResult {
    let src = src.to_string();
    let h = std::thread::Builder::new().stack_size(512 << 20).spawn(move || build_inner(&src, &o)).unwrap();
    h.join().unwrap_or_else(|_| BuildResult {
        glb: None,
        png: None,
        report: "internal error while building (please report the script)".into(),
        ok: false,
        json: serde_json::json!({"ok": false, "error": {"line": 0, "col": 0, "message": "internal error"}}),
    })
}

fn build_inner(src: &str, o: &BuildOpts) -> BuildResult {
    let t0 = std::time::Instant::now();
    let scene = match lang::run(src) {
        Ok(s) => s,
        Err(e) => {
            return BuildResult {
                glb: None,
                png: None,
                report: format!("error: {e}\n"),
                ok: false,
                json: serde_json::json!({"ok": false, "error": {"line": e.line, "col": e.col, "message": e.msg}}),
            }
        }
    };
    let t_eval = t0.elapsed();
    let mut cache = glb::TexCache::default();
    let mut report = String::new();
    let mut glb_bytes = None;
    let parts: Vec<serde_json::Value> = scene.nodes.iter().map(|(n, m)| serde_json::json!({"name": n, "triangles": m.tris.len()})).collect();
    let mut js = serde_json::json!({"ok": true, "name": scene.name, "parts": parts, "warnings": scene.warnings});
    let (bytes, st) = glb::export(&scene, &mut cache);
    let (lo, hi) = st.bounds;
    let sz = hi - lo;
    report.push_str(&format!(
        "ok {}: {} triangles, {} vertices, {:.2} x {:.2} x {:.2} m (w h d), {} KB\nparts: {}\nmaterials: {}\n",
        scene.name,
        st.triangles,
        st.vertices,
        sz.x,
        sz.y,
        sz.z,
        st.bytes / 1024,
        scene.nodes.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "),
        if st.materials.is_empty() { "-".into() } else { st.materials.join(", ") },
    ));
    js["triangles"] = serde_json::json!(st.triangles);
    js["size_m"] = serde_json::json!([sz.x, sz.y, sz.z]);
    js["min"] = serde_json::json!([lo.x, lo.y, lo.z]);
    js["max"] = serde_json::json!([hi.x, hi.y, hi.z]);
    js["kb"] = serde_json::json!(st.bytes / 1024);
    js["materials"] = serde_json::json!(st.materials);
    if o.glb {
        glb_bytes = Some(bytes);
    }
    for w in &scene.warnings {
        report.push_str(&format!("warning: {w}\n"));
    }
    let mut png = None;
    if o.preview {
        let img = if o.grid {
            render::render_grid(&scene, &mut cache, o.width, o.height, o.ssaa)
        } else {
            render::render(&scene, &mut cache, &render::Opts { width: o.width, height: o.height, view: o.view, ssaa: o.ssaa, ground: true, angles: o.angles })
        };
        png = Some(img.png());
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    report.push_str(&format!("time: {:.0} ms\n", ms));
    let _ = t_eval;
    js["ms"] = serde_json::json!(ms.round());
    BuildResult { glb: glb_bytes, png, report, ok: true, json: js }
}

fn usage() -> ! {
    eprintln!(
        "meshora {} - 3D modeling engine for AI agents

usage:
  meshora build <script.meshora | -> [-o out.glb] [--preview out.png] [--view iso|front|side|back|top|low]
                [--grid] [--size 1024x768] [--ssaa 2] [--angle AZ,EL] [--json]
  meshora check <script.meshora | -> [--json]   parse + evaluate, print stats or the first error
  (use - to read the script from stdin; --json prints one machine-readable line)
  meshora render <model.glb|script.meshora> -o out.png [--view ...] [--grid]
  meshora docs [--short]                   language reference (--short: one-screen cheat sheet)
  meshora materials                        material presets
  meshora mcp                              run as an MCP server on stdio",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let cmd = args[0].as_str();
    let mut input: Option<String> = None;
    let mut out: Option<String> = None;
    let mut preview: Option<String> = None;
    let mut o = BuildOpts::default();
    let mut json_out = false;
    let mut short = false;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let mut val = || {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| usage())
        };
        match a {
            "-o" | "--out" => out = Some(val()),
            "--preview" | "-p" => preview = Some(val()),
            "--view" => {
                let v = val();
                o.view = render::View::parse(&v).unwrap_or_else(|| {
                    eprintln!("unknown view '{v}'");
                    std::process::exit(2)
                })
            }
            "--grid" => o.grid = true,
            "--json" => json_out = true,
            "--short" => short = true,
            "-" => input = Some("-".into()),
            "--size" => {
                let v = val();
                let p: Vec<usize> = v.split('x').filter_map(|s| s.parse().ok()).collect();
                if p.len() == 2 {
                    o.width = p[0].clamp(64, 4096);
                    o.height = p[1].clamp(64, 4096);
                }
            }
            "--ssaa" => o.ssaa = val().parse().unwrap_or(2).clamp(1, 4),
            "--angle" => {
                let v = val();
                let p: Vec<f64> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if p.len() == 2 {
                    o.angles = Some((p[0], p[1]));
                }
            }
            _ if a.starts_with('-') => usage(),
            _ => input = Some(a.to_string()),
        }
        i += 1;
    }
    match cmd {
        "docs" | "reference" => say!("{}", if short { docs::cheatsheet().to_string() } else { docs::reference() }),
        "materials" => {
            for (n, d) in material::PRESETS {
                sayln!("{n:10} {d}");
            }
        }
        "mcp" => mcp::serve(),
        "check" => {
            let path = input.unwrap_or_else(|| usage());
            let src = read(&path);
            let r = build(&src, BuildOpts { glb: false, preview: false, ..BuildOpts::default() });
            if json_out {
                sayln!("{}", r.json);
            } else {
                say!("{}", r.report);
            }
            std::process::exit(if r.ok { 0 } else { 1 });
        }
        "build" => {
            let path = input.unwrap_or_else(|| usage());
            let src = read(&path);
            o.preview = preview.is_some();
            let r = build(&src, o);
            let mut js = r.json.clone();
            if !r.ok {
                if json_out { sayln!("{js}"); } else { say!("{}", r.report); }
                std::process::exit(1);
            }
            let out = out.map(PathBuf::from).unwrap_or_else(|| if path == "-" { PathBuf::from("model.glb") } else { Path::new(&path).with_extension("glb") });
            write(&out, r.glb.as_deref().unwrap());
            js["glb"] = serde_json::json!(out.display().to_string());
            if let (Some(p), Some(png)) = (&preview, &r.png) {
                write(Path::new(p), png);
                js["preview"] = serde_json::json!(p);
            }
            if json_out {
                sayln!("{js}");
            } else {
                say!("{}", r.report);
                sayln!("wrote {}", out.display());
                if let Some(p) = preview {
                    sayln!("wrote {p}");
                }
            }
        }
        "render" => {
            let path = input.unwrap_or_else(|| usage());
            let out = out.unwrap_or_else(|| usage());
            let scene = if path.ends_with(".glb") {
                glb::import(&std::fs::read(&path).unwrap_or_else(|e| {
                    eprintln!("cannot read {path}: {e}");
                    std::process::exit(1)
                }))
                .unwrap_or_else(|e| {
                    eprintln!("error: {e}");
                    std::process::exit(1)
                })
            } else {
                match lang::run(&read(&path)) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error: {e}");
                        std::process::exit(1)
                    }
                }
            };
            let (w, h, ss, grid, view, ang) = (o.width, o.height, o.ssaa, o.grid, o.view, o.angles);
            let png = std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn(move || {
                    let mut cache = glb::TexCache::default();
                    let img = if grid { render::render_grid(&scene, &mut cache, w, h, ss) } else { render::render(&scene, &mut cache, &render::Opts { width: w, height: h, view, ssaa: ss, ground: true, angles: ang }) };
                    img.png()
                })
                .unwrap()
                .join()
                .unwrap();
            write(Path::new(&out), &png);
            sayln!("wrote {out}");
        }
        _ => usage(),
    }
}

fn read(p: &str) -> String {
    if p == "-" {
        let mut s = String::new();
        use std::io::Read;
        let _ = std::io::stdin().read_to_string(&mut s);
        return s;
    }
    std::fs::read_to_string(p).unwrap_or_else(|e| {
        eprintln!("cannot read {p}: {e}");
        std::process::exit(1)
    })
}

fn write(p: &Path, data: &[u8]) {
    if let Some(d) = p.parent() {
        if !d.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(d);
        }
    }
    std::fs::write(p, data).unwrap_or_else(|e| {
        eprintln!("cannot write {}: {e}", p.display());
        std::process::exit(1)
    });
}

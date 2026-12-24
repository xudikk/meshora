//! Command line interface (shared by the `meshora` binary and the Python package).
use crate::{build, docs, glb, lang, material, mcp, render, BuildOpts};
use std::path::{Path, PathBuf};

macro_rules! say {
    ($($t:tt)*) => {{ use std::io::Write; let _ = write!(std::io::stdout(), $($t)*); }};
}
macro_rules! sayln {
    ($($t:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($t)*); }};
}

fn usage() -> ! {
    eprintln!(
        "meshora {} - 3D modeling engine for AI agents

usage:
  meshora build <script.meshora | -> [-o out.glb] [--preview out.png] [--view iso|front|side|back|top|low]
                [--grid] [--size 1024x768] [--ssaa 2] [--angle AZ,EL] [--json]
                [--web] [--lod N] [--merge]   web: smaller file for three.js; lod: also write N
                lower-detail copies; merge: one mesh, one draw call per material
                [--phone]   near, mid and far copies for phones in one go: out.glb, out.mid.glb,
                out.far.glb (parts joined, smaller textures, far copy = 1 draw call without
                pictures); add --web for three.js
                [--ktx2]    textures stay compressed in graphics memory (3 to 8 times less);
                three.js needs KTX2Loader
                [--svg drawing.svg] [--step part.step]   technical drawing / CAD file (mm)
                [--stl part.stl] [--3mf part.3mf]       3D printing files (mm, Z up)
                [--png out.png]   same as --preview
                [--pose open:0.5] show moving parts in this pose in the preview: clip name and
                0 (start) to 1 (end, default), several with commas: open,spin:0.1
  meshora check <script.meshora | -> [--json] [--preview views.png] [--no-image] [--pose open]
                self-check: stats, then parts that float, overlap exactly, hide inside others
                or go below the floor (each with the fix), 3D-printing notes; writes a
                front/side/top/iso image (default <script>.check.png)
  (use - to read the script from stdin; --json prints one machine-readable line)
  meshora render <model.glb|script.meshora> -o out.png [--view ...] [--grid] [--pose open]
  meshora docs [--short]                   language reference (--short: one-screen cheat sheet)
  meshora library [name] [-o file.meshora] ready models (furniture, cars, street, shop, electronics):
                list them, or print / save the script of one to build or change
  meshora materials                        material presets
  meshora textures                         where the photo texture library is and which sets it has
  meshora mcp                              run as an MCP server on stdio",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(2)
}

/// Run the command line interface with `args` (without the program name).
pub fn run(args: Vec<String>) {
    if args.is_empty() {
        usage();
    }
    let cmd = args[0].as_str();
    let mut input: Option<String> = None;
    let mut out: Option<String> = None;
    let mut preview: Option<String> = None;
    let mut svg_out: Option<String> = None;
    let mut step_out: Option<String> = None;
    let mut stl_out: Option<String> = None;
    let mut tmf_out: Option<String> = None;
    let mut o = BuildOpts::default();
    let mut json_out = false;
    let mut short = false;
    let mut no_image = false;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let mut val = || {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| usage())
        };
        match a {
            "-o" | "--out" => out = Some(val()),
            "--preview" | "-p" | "--png" => preview = Some(val()),
            "--view" => {
                let v = val();
                o.view = render::View::parse(&v).unwrap_or_else(|| {
                    eprintln!("unknown view '{v}'");
                    std::process::exit(2)
                })
            }
            "--grid" => o.grid = true,
            "--svg" => svg_out = Some(val()),
            "--step" => step_out = Some(val()),
            "--stl" => stl_out = Some(val()),
            "--3mf" => tmf_out = Some(val()),
            "--web" => o.web = Some(true),
            "--ktx2" => o.ktx2 = Some(true),
            "--phone" => o.phone = Some(true),
            "--full" => o.web = Some(false),
            "--merge" => o.merge = Some(true),
            "--lod" => o.lods = Some(val().parse().unwrap_or(2)),
            "--pose" => o.pose = Some(val()),
            "--json" => json_out = true,
            "--short" => short = true,
            "--no-image" => no_image = true,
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
        "library" => match input {
            None => say!("{}", crate::library::list()),
            Some(n) => match crate::library::script(&n) {
                Ok(s) => match out {
                    Some(p) => {
                        if let Err(e) = std::fs::write(&p, s) {
                            eprintln!("error: cannot write {p}: {e}");
                            std::process::exit(1);
                        }
                        sayln!("wrote {p}");
                    }
                    None => say!("{s}"),
                },
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            },
        },
        "materials" => {
            for (n, d) in material::PRESETS {
                sayln!("{n:10} {d}");
            }
        }
        "textures" => {
            let found = crate::photo::available();
            sayln!("photo texture library: {}", if found.is_empty() { "not found (procedural patterns are used)".to_string() } else { found.join(", ") });
            sayln!("searched:");
            for d in crate::photo::dirs() {
                let ok = d.join("manifest.json").exists();
                sayln!("  {} {}", if ok { "*" } else { " " }, d.display());
            }
            sayln!("get it: meshora textures download (Python or npm package), or python tools/fetch_textures.py ~/.meshora/textures");
        }
        "mcp" => mcp::serve(),
        "check" => {
            let path = input.unwrap_or_else(|| usage());
            let src = read(&path);
            let img = if no_image { None } else { Some(preview.clone().unwrap_or_else(|| if path == "-" { "model.check.png".into() } else { Path::new(&path).with_extension("check.png").display().to_string() })) };
            let r = build(&src, BuildOpts { glb: false, preview: img.is_some(), grid: true, width: 1200, height: 900, pose: o.pose.clone(), ..BuildOpts::default() });
            let mut js = r.json.clone();
            if let (Some(p), Some(png)) = (&img, &r.png) {
                write(Path::new(p), png);
                js["image"] = serde_json::json!(p);
            }
            if json_out {
                sayln!("{js}");
            } else {
                say!("{}", r.report);
                if let (Some(p), true) = (&img, r.ok) {
                    sayln!("views: {p} (front, side, top, iso)");
                }
            }
            std::process::exit(if r.ok { 0 } else { 1 });
        }
        "build" => {
            let path = input.unwrap_or_else(|| usage());
            let src = read(&path);
            o.preview = preview.is_some();
            if o.pose.is_some() && !o.preview {
                eprintln!("note: --pose only changes the picture; add --preview out.png (the .glb is always written as built, with its clips)");
            }
            o.svg = svg_out.is_some();
            o.step = step_out.is_some();
            o.stl = stl_out.is_some();
            o.threemf = tmf_out.is_some();
            let r = build(&src, o);
            let mut js = r.json.clone();
            if !r.ok {
                if json_out { sayln!("{js}"); } else { say!("{}", r.report); }
                std::process::exit(1);
            }
            let out = out.map(PathBuf::from).unwrap_or_else(|| if path == "-" { PathBuf::from("model.glb") } else { Path::new(&path).with_extension("glb") });
            write(&out, r.glb.as_deref().unwrap());
            js["glb"] = serde_json::json!(out.display().to_string());
            let mut lod_paths = Vec::new();
            for (i, b) in r.lods.iter().enumerate() {
                let lp = out.with_extension(format!("{}.glb", r.json["lods"][i]["name"].as_str().unwrap_or("lod")));
                write(&lp, b);
                lod_paths.push(lp.display().to_string());
            }
            if !lod_paths.is_empty() {
                js["lod_files"] = serde_json::json!(lod_paths);
            }
            if let (Some(p), Some(png)) = (&preview, &r.png) {
                write(Path::new(p), png);
                js["preview"] = serde_json::json!(p);
            }
            let mut extra = Vec::new();
            for (key, path, data) in [("svg", &svg_out, &r.svg), ("step", &step_out, &r.step)] {
                if let (Some(p), Some(d)) = (path, data) {
                    write(Path::new(p), d.as_bytes());
                    js[key] = serde_json::json!(p);
                    extra.push(p.clone());
                }
            }
            for (key, path, data) in [("stl", &stl_out, &r.stl), ("3mf", &tmf_out, &r.threemf)] {
                if let (Some(p), Some(d)) = (path, data) {
                    write(Path::new(p), d);
                    js[key] = serde_json::json!(p);
                    extra.push(p.clone());
                }
            }
            if json_out {
                sayln!("{js}");
            } else {
                say!("{}", r.report);
                sayln!("wrote {}", out.display());
                if let Some(p) = preview {
                    sayln!("wrote {p}");
                }
                for p in extra {
                    sayln!("wrote {p}");
                }
            }
        }
        "render" => {
            let path = input.unwrap_or_else(|| usage());
            let out = out.unwrap_or_else(|| usage());
            if path.ends_with(".glb") && o.pose.is_some() {
                eprintln!("error: --pose needs the script; a .glb is drawn as built");
                std::process::exit(1);
            }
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
                let posed = lang::run(&read(&path)).map(|s| match &o.pose {
                    Some(p) => crate::motion::parse_pose(&s, p).map(|p| crate::motion::posed(&s, &p)),
                    None => Ok(s),
                });
                match posed {
                    Ok(Ok(s)) => s,
                    Ok(Err(e)) => {
                        eprintln!("error: {e}");
                        std::process::exit(1)
                    }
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

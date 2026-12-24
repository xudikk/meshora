//! MCP server over stdio (JSON-RPC 2.0, one message per line).
//! Tools: `meshora` (build + preview in one call), `meshora_check` (problems + 4 views)
//! `meshora_docs` (full reference) and `meshora_library` (ready scripts).
use crate::{build, docs, render, BuildOpts};
use base64::Engine;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

fn tools() -> Value {
    json!([
        {
            "name": "meshora",
            "description": format!("Build a 3D model from a Meshora script. Returns a short report (size, triangles, warnings, or the error line) and a PNG preview. Give `save` to write the .glb file.\n\n{}", docs::cheatsheet()),
            "inputSchema": {"type": "object", "properties": {
                "script": {"type": "string"},
                "save": {"type": "string", "description": "path of the .glb to write; omit to only preview"},
                "view": {"type": "string", "enum": ["iso", "front", "side", "back", "top", "grid"], "description": "camera, default iso"},
                "image": {"type": "boolean", "description": "return the PNG preview, default true"},
                "pose": {"type": "string", "description": "show moving parts (.hinge, .slide, .spin) in this pose in the image: clip name and 0 to 1, e.g. open or open:0.5,spin:0.1; the .glb keeps the closed pose and its clips"},
                "profile": {"type": "string", "enum": ["full", "web", "phone", "phone-web"], "description": "web: smaller file for three.js (needs MeshoptDecoder); phone: also saves name.mid.glb and name.far.glb, few draw calls (phone-web: the same for three.js); full: Godot, Blender, any viewer (default)"},
                "ktx2": {"type": "boolean", "description": "KTX2 textures: 3 to 8 times less graphics memory (three.js needs KTX2Loader)"},
                "merge": {"type": "boolean", "description": "join all parts into one mesh: one draw call per material (best for many copies)"},
                "lods": {"type": "integer", "minimum": 0, "maximum": 3, "description": "also save this many lower-detail copies next to the .glb (name.lod1.glb ...)"},
                "svg": {"type": "boolean", "description": "also save a technical drawing (front, top, side, iso views with sizes) as name.svg"},
                "step": {"type": "boolean", "description": "also save name.step for CAD (FreeCAD, Fusion, SolidWorks): one solid per part, millimeters"},
                "stl": {"type": "boolean", "description": "also save name.stl for 3D printing (millimeters, Z up)"},
                "3mf": {"type": "boolean", "description": "also save name.3mf for 3D printing (one object per part, colours)"}
            }, "required": ["script"]}
        },
        {
            "name": "meshora_check",
            "description": "Check a Meshora script before saving: lists parts that float, sit in the same place, hide inside others or go below the floor, each with the move that fixes it, plus 3D-printing notes, and returns front, side, top and iso views in one image. The meshora tool also prints these problems; use this one to look at the model from all sides.",
            "inputSchema": {"type": "object", "properties": {
                "script": {"type": "string"},
                "image": {"type": "boolean", "description": "return the 4-view image, default true"},
                "pose": {"type": "string", "description": "show moving parts in this pose, e.g. open or open:0.5"}
            }, "required": ["script"]}
        },
        {
            "name": "meshora_docs",
            "description": "Full Meshora reference: every shape, method, material option and modeling tips.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "meshora_library",
            "description": "Ready scripts (furniture, cars, trees, buildings, street, shop, electronics): without a name lists them, with a name returns that script to build as it is or to change. Look here before modeling a common object from nothing.",
            "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}}}
        }
    ])
}

fn text(s: String, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": s}], "isError": is_error})
}

fn call(name: &str, args: &Value) -> Value {
    match name {
        "meshora_docs" => text(docs::reference(), false),
        "meshora_library" => match args["name"].as_str().filter(|n| !n.is_empty()) {
            None => text(crate::library::list(), false),
            Some(n) => match crate::library::script(n) {
                Ok(s) => text(s.to_string(), false),
                Err(e) => text(e, true),
            },
        },
        "meshora_check" => {
            let script = args["script"].as_str().unwrap_or("").to_string();
            let want_png = args["image"].as_bool().unwrap_or(true);
            let r = build(&script, BuildOpts { glb: false, preview: want_png, grid: true, width: 1000, height: 750, pose: args["pose"].as_str().map(String::from), ..BuildOpts::default() });
            if !r.ok {
                return text(r.report, true);
            }
            let mut content = vec![json!({"type": "text", "text": r.report})];
            if let Some(png) = r.png {
                content.push(json!({"type": "image", "mimeType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(png)}));
            }
            json!({"content": content, "isError": false})
        }
        "meshora" => {
            let script = args["script"].as_str().unwrap_or("").to_string();
            let view_s = args["view"].as_str().unwrap_or("iso");
            let want_png = args["image"].as_bool().unwrap_or(true);
            let save = args["save"].as_str().map(|s| s.to_string());
            let r = build(
                &script,
                BuildOpts {
                    glb: save.is_some(),
                    preview: want_png,
                    grid: view_s == "grid",
                    view: render::View::parse(view_s).unwrap_or(render::View::Iso),
                    width: 800,
                    height: 600,
                    ssaa: 2,
                    angles: None,
                    lods: args["lods"].as_u64().map(|n| n as usize),
                    web: args["profile"].as_str().map(|p| p == "web" || p == "phone-web"),
                    phone: args["profile"].as_str().map(|p| p.starts_with("phone")),
                    ktx2: args["ktx2"].as_bool(),
                    merge: args["merge"].as_bool(),
                    svg: save.is_some() && args["svg"].as_bool().unwrap_or(false),
                    step: save.is_some() && args["step"].as_bool().unwrap_or(false),
                    stl: save.is_some() && args["stl"].as_bool().unwrap_or(false),
                    threemf: save.is_some() && args["3mf"].as_bool().unwrap_or(false),
                    check: true,
                    pose: args["pose"].as_str().map(String::from),
                },
            );
            if !r.ok {
                return text(r.report, true);
            }
            let mut report = r.report;
            if let Some(path) = save {
                let path = if path.ends_with(".glb") { path } else { format!("{path}.glb") };
                if let Err(e) = std::fs::write(&path, r.glb.as_deref().unwrap_or(&[])) {
                    return text(format!("{report}error: cannot write {path}: {e}"), true);
                }
                for (i, b) in r.lods.iter().enumerate() {
                    let lp = format!("{}.{}.glb", path.trim_end_matches(".glb"), r.json["lods"][i]["name"].as_str().unwrap_or("lod"));
                    if let Err(e) = std::fs::write(&lp, b) {
                        return text(format!("{report}error: cannot write {lp}: {e}"), true);
                    }
                }
                let stem = path.trim_end_matches(".glb").to_string();
                for (ext, data) in [("svg", &r.svg), ("step", &r.step)] {
                    if let Some(d) = data {
                        let p = format!("{stem}.{ext}");
                        if let Err(e) = std::fs::write(&p, d) {
                            return text(format!("{report}error: cannot write {p}: {e}"), true);
                        }
                        report.push_str(&format!("saved {p}\n"));
                    }
                }
                for (ext, data) in [("stl", &r.stl), ("3mf", &r.threemf)] {
                    if let Some(d) = data {
                        let p = format!("{stem}.{ext}");
                        if let Err(e) = std::fs::write(&p, d) {
                            return text(format!("{report}error: cannot write {p}: {e}"), true);
                        }
                        report.push_str(&format!("saved {p}\n"));
                    }
                }
                let abs = std::fs::canonicalize(&path).map(|p| p.display().to_string()).unwrap_or(path);
                report.push_str(&format!("saved {abs}\n"));
            }
            let mut content = vec![json!({"type": "text", "text": report})];
            if let Some(png) = r.png {
                content.push(json!({"type": "image", "mimeType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(png)}));
            }
            json!({"content": content, "isError": false})
        }
        _ => text(format!("unknown tool {name}"), true),
    }
}

pub fn serve() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => {
                let e = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}});
                let _ = writeln!(out, "{e}");
                let _ = out.flush();
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let method = msg["method"].as_str().unwrap_or("");
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let pv = msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18").to_string();
                Ok(json!({
                    "protocolVersion": pv,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "meshora", "version": env!("CARGO_PKG_VERSION")}
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("");
                Ok(call(name, &msg["params"]["arguments"]))
            }
            m if m.starts_with("notifications/") => continue,
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        let Some(id) = id else { continue };
        let resp = match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((c, m)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": c, "message": m}}),
        };
        let _ = writeln!(out, "{resp}");
        let _ = out.flush();
    }
}

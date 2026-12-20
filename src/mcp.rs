//! Minimal MCP (Model Context Protocol) server over stdio (JSON-RPC 2.0, one message per line).
use crate::{build, docs, material, render, BuildOpts};
use base64::Engine;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

fn tools() -> Value {
    json!([
        {
            "name": "build_model",
            "description": "Build a 3D model from a Meshora script and save it as a .glb file (textured PBR materials, ready for Godot/three.js/Blender). Returns stats, warnings or errors with line numbers, and a PNG preview. Call get_reference first if you don't know the language.",
            "inputSchema": {"type": "object", "properties": {
                "script": {"type": "string", "description": "Meshora script"},
                "path": {"type": "string", "description": "where to write the .glb (default ./model.glb)"},
                "preview": {"type": "boolean", "description": "return a PNG preview (default true)"},
                "view": {"type": "string", "enum": ["iso", "front", "side", "back", "top", "low", "grid"], "description": "preview camera (default iso; grid = 4 views)"}
            }, "required": ["script"]}
        },
        {
            "name": "preview_model",
            "description": "Render a Meshora script to a PNG without writing files. Use it to check shapes and materials while iterating.",
            "inputSchema": {"type": "object", "properties": {
                "script": {"type": "string"},
                "view": {"type": "string", "enum": ["iso", "front", "side", "back", "top", "low", "grid"]},
                "azimuth": {"type": "number", "description": "custom camera azimuth in degrees (0 = front)"},
                "elevation": {"type": "number", "description": "custom camera elevation in degrees"}
            }, "required": ["script"]}
        },
        {
            "name": "check_script",
            "description": "Parse and evaluate a Meshora script; returns triangle counts, size and warnings, or the first error with its line number. Fast, no rendering.",
            "inputSchema": {"type": "object", "properties": {"script": {"type": "string"}}, "required": ["script"]}
        },
        {
            "name": "get_reference",
            "description": "The Meshora language reference: shapes, methods, booleans, materials, with examples.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "list_materials",
            "description": "Material presets (wood, leather, fabric, metal, ...) and their options.",
            "inputSchema": {"type": "object", "properties": {}}
        }
    ])
}

fn text(s: String, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": s}], "isError": is_error})
}

fn call(name: &str, args: &Value) -> Value {
    let script = args["script"].as_str().unwrap_or("").to_string();
    let view_s = args["view"].as_str().unwrap_or("iso");
    let grid = view_s == "grid";
    let view = render::View::parse(view_s).unwrap_or(render::View::Iso);
    match name {
        "get_reference" => text(docs::reference(), false),
        "list_materials" => text(material::PRESETS.iter().map(|(n, d)| format!("{n}: {d}")).collect::<Vec<_>>().join("\n"), false),
        "check_script" => {
            let r = build(&script, BuildOpts { glb: true, preview: false, ..BuildOpts::default() });
            text(r.report, !r.ok)
        }
        "preview_model" | "build_model" => {
            let want_png = name == "preview_model" || args["preview"].as_bool().unwrap_or(true);
            let angles = match (args["azimuth"].as_f64(), args["elevation"].as_f64()) {
                (Some(a), Some(e)) => Some((a, e)),
                (Some(a), None) => Some((a, 22.0)),
                _ => None,
            };
            let r = build(&script, BuildOpts { glb: name == "build_model", preview: want_png, grid, view, width: 960, height: 720, ssaa: 2, angles });
            if !r.ok {
                return text(r.report, true);
            }
            let mut report = r.report;
            if name == "build_model" {
                let path = args["path"].as_str().unwrap_or("model.glb");
                if let Err(e) = std::fs::write(path, r.glb.as_deref().unwrap_or(&[])) {
                    return text(format!("{report}error: cannot write {path}: {e}"), true);
                }
                let abs = std::fs::canonicalize(path).map(|p| p.display().to_string()).unwrap_or(path.to_string());
                report.push_str(&format!("wrote {abs}\n"));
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
                    "serverInfo": {"name": "meshora", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Meshora builds 3D models (GLB) from short scripts. Read get_reference once, then iterate with preview_model and save with build_model."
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

use meshora::{build, BuildOpts};

fn ok(src: &str) -> serde_json::Value {
    let r = build(src, BuildOpts::default());
    assert!(r.ok, "build failed: {}", r.report);
    let glb = r.glb.expect("glb");
    assert_eq!(&glb[0..4], b"glTF");
    assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
    r.json
}

fn err(src: &str) -> String {
    let r = build(src, BuildOpts::default());
    assert!(!r.ok, "expected an error for: {src}");
    r.json["error"]["message"].as_str().unwrap().to_string()
}

#[test]
fn every_example_builds() {
    // the library is shared out over a few threads: 60 models
    std::thread::scope(|s| {
        for k in 0..4 {
            s.spawn(move || {
                for m in meshora::library::MODELS.iter().skip(k).step_by(4) {
                    let j = ok(m.script);
                    assert!(j["triangles"].as_u64().unwrap() > 100, "{}", m.name);
                }
            });
        }
    });
}

#[test]
fn sizes_are_in_meters() {
    let j = ok("b = box(1.2, 0.04, 0.7).mat(plain())\nexport b");
    let s = j["size_m"].as_array().unwrap();
    assert!((s[0].as_f64().unwrap() - 1.2).abs() < 1e-6);
    assert!((s[1].as_f64().unwrap() - 0.04).abs() < 1e-6);
    let j = ok("b = box(12cm, 5mm, 1).mat(plain())\nexport b");
    assert!((j["size_m"][0].as_f64().unwrap() - 0.12).abs() < 1e-6);
}

#[test]
fn booleans_cut_and_keep_closed_shapes() {
    let cut = ok("m = plain()\na = box(1, 0.1, 1).mat(m) - cylinder(0.1, 0.3).move(0.3, 0, 0.3)\nexport a");
    let whole = ok("m = plain()\na = box(1, 0.1, 1).mat(m)\nexport a");
    assert!(cut["triangles"].as_u64() > whole["triangles"].as_u64());
    let inter = ok("a = box(1, 1, 1).mat(plain()) & sphere(0.6)\nexport a");
    assert!(inter["size_m"][0].as_f64().unwrap() <= 1.0 + 1e-6);
    let un = ok("a = union(box(1, 1, 1).mat(plain()), sphere(0.6).move(0.5, 0, 0))\nexport a");
    assert!((un["size_m"][0].as_f64().unwrap() - 1.6).abs() < 0.02);
}

#[test]
fn curves_and_smoothing() {
    ok("p = sweep(circle(0.02), spline([[0,0,0],[0,1,0],[1,1,0]]), twist: 90).mat(chrome())\nexport p");
    ok("v = loft([circle(0.1), rect(0.2, 0.2, round: 0.03), circle(0.05)], [0, 0.2, 0.4]).mat(plastic())\nexport v");
    let s = ok("set compact = off\nc = box(0.5, 0.1, 0.5, round: 0.04).subdivide(1).mat(fabric())\nexport c");
    assert!(s["triangles"].as_u64().unwrap() > 1000);
}

#[test]
fn bars_between_points() {
    let s = ok("x = beam([0, 0, 0], [2, 1, 0], 0.04) + rod([0, 0, 0], [0, 0, 1], 0.02)\nexport x");
    let w = s["size_m"][0].as_f64().unwrap();
    assert!((w - 2.0).abs() < 0.05, "beam should span 2 m in x, got {w}");
    assert!(err("x = rod([1, 1, 1], [1, 1, 1])").contains("same point"));
}

#[test]
fn cushions_and_deformers() {
    let s = ok("c = cushion(0.5, 0.1, 0.4).mat(leather())\nexport c");
    let sz = &s["size_m"];
    assert!((sz[0].as_f64().unwrap() - 0.5).abs() < 0.01 && (sz[1].as_f64().unwrap() - 0.1).abs() < 0.01);
    // a 40 degree bend of a flat 1 m panel pulls its ends forward
    let b = ok("p = box(1, 0.5, 0.02).bend(40, along: x, toward: z).mat(plastic())\nexport p");
    assert!(b["size_m"][2].as_f64().unwrap() > 0.08, "bend should give the panel depth");
    let t = ok("t = box(1, 1, 1).taper(0.5).mat(plastic())\nexport t");
    assert!((t["size_m"][0].as_f64().unwrap() - 1.0).abs() < 0.01);
    assert!(err("p = box(1, 1, 1).bend(20, along: y, toward: y)").contains("different axes"));
}

#[test]
fn dirt_is_baked_into_vertex_colours() {
    let src = "a = box(1, 0.1, 1).mat(plastic())\nb = box(0.2, 0.5, 0.2).move(0, 0.3, 0).mat(plastic())\nexport a, b";
    let r = build(src, BuildOpts::default());
    let glb = r.glb.expect("glb");
    assert!(glb.windows(7).any(|w| w == b"COLOR_0"), "dirt should export COLOR_0");
    let clean = build(&format!("set dirt = 0\n{src}"), BuildOpts::default()).glb.unwrap();
    assert!(!clean.windows(7).any(|w| w == b"COLOR_0"));
}

#[test]
fn text_and_stitches() {
    let r = ok("t = text(\"$8 Ўў o'g'\", size: 0.1, depth: 0.01).mat(plastic())\nexport t");
    let h = r["size_m"][1].as_f64().unwrap();
    assert!(h > 0.09 && h < 0.2, "capital height should be about 0.1 m, got {h}");
    let flat = ok("t = text(\"A\", size: 0.1, depth: 0).mat(plastic())\nexport t");
    assert!(flat["size_m"][2].as_f64().unwrap() < 1e-6);
    assert!(err("t = text(\"漢\")").contains("no 漢"));
    let s = ok("s = stitches(rect(0.2, 0.2), closed: 1, every: 0.01).mat(plastic())\nexport s");
    let n = s["triangles"].as_u64().unwrap();
    assert!((280..=340).contains(&n), "80 stitches of 4 triangles expected, got {n}");
}

#[test]
fn errors_point_to_the_fix() {
    assert!(err("a = boks(1, 1, 1)").contains("Did you mean 'box'"));
    assert!(err("a = box(1, 1, 1).mov(0, 1, 0)").contains("Did you mean 'move'"));
    assert!(err("o = wood(colr: #aa7744)").contains("unknown material option"));
    assert!(err("a = box(1, 1, 1).mat(oak)").contains("Define it first"));
    let r = build("a = box(1,1,1)\nb = box(1, 1, -1)", BuildOpts::default());
    assert_eq!(r.json["error"]["line"], 2);
}

#[test]
fn identical_texture_maps_are_shared() {
    let one = ok("a = box(1, 1, 1).mat(leather(#111111))\nexport a");
    let two = ok("a = box(1, 1, 1).mat(leather(#111111))\nb = box(1, 1, 1).move(2, 0, 0).mat(leather(#aa2222))\nexport a, b");
    let (k1, k2) = (one["kb"].as_u64().unwrap(), two["kb"].as_u64().unwrap());
    assert!(k2 < k1 * 2, "second leather should reuse normal and roughness maps ({k1} KB -> {k2} KB)");
}

#[test]
fn web_profile_is_smaller_and_reads_back() {
    let src = "oak = wood(#b98a58)\nglass1 = glass(#e8f6fa, opacity: 0.2)\nt = box(1.2, 0.04, 0.6, round: 0.01).move(0, 0.75, 0).mat(oak)\nl = cylinder(0.02, 0.73).move(0.55, 0.365, 0.25).mat(oak).array(2, -1.1, 0, 0)\ng = box(0.5, 0.3, 0.3).move(0, 0.92, 0).mat(glass1)\nexport t, l, g";
    let full = build(src, BuildOpts::default());
    let web = build(&format!("set profile = web\n{src}"), BuildOpts::default());
    assert!(full.ok && web.ok);
    let (a, b) = (full.glb.unwrap(), web.glb.unwrap());
    assert!(b.len() * 10 < a.len() * 9, "web profile should be smaller ({} -> {} bytes)", a.len(), b.len());
    let js = String::from_utf8_lossy(&b[20..20 + u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize]).to_string();
    for e in ["EXT_meshopt_compression", "KHR_mesh_quantization", "KHR_materials_transmission"] {
        assert!(js.contains(e), "{e} missing");
    }
    let (sa, sb) = (meshora::glb::import(&a).unwrap(), meshora::glb::import(&b).unwrap());
    let count = |s: &meshora::lang::Scene| s.nodes.iter().map(|(_, m)| m.tris.len()).sum::<usize>();
    assert_eq!(count(&sa), count(&sb), "full {} web {}", sa.nodes.len(), sb.nodes.len());
    let (la, ha) = sa.nodes.iter().fold((f64::MAX, f64::MIN), |(l, h), (_, m)| m.tris.iter().flat_map(|t| t.v.iter()).fold((l, h), |(l, h), v| (l.min(v.p.y), h.max(v.p.y))));
    let (lb, hb) = sb.nodes.iter().fold((f64::MAX, f64::MIN), |(l, h), (_, m)| m.tris.iter().flat_map(|t| t.v.iter()).fold((l, h), |(l, h), v| (l.min(v.p.y), h.max(v.p.y))));
    assert!((la - lb).abs() < 1e-4 && (ha - hb).abs() < 1e-4, "bounds moved: {la}..{ha} vs {lb}..{hb}");
}

#[test]
fn buried_faces_are_removed() {
    let r = ok("a = box(1, 1, 1).move(0, 0.5, 0).mat(plastic())\nb = box(1.2, 0.1, 1.2).move(0, 1.05, 0).mat(plastic())\nexport a, b");
    assert_eq!(r["hidden_removed"], 2, "the top of the lower box is covered by the upper one");
    let r = ok("set cull = off\na = box(1, 1, 1).move(0, 0.5, 0).mat(plastic())\nb = box(1.2, 0.1, 1.2).move(0, 1.05, 0).mat(plastic())\nexport a, b");
    assert_eq!(r["hidden_removed"], 0);
    // a partly covered face stays; only the small box's underside goes
    let r = ok("a = box(1, 1, 1).move(0, 0.5, 0).mat(plastic())\nb = box(0.4, 0.1, 0.4).move(0, 1.05, 0).mat(plastic())\nexport a, b");
    assert_eq!(r["hidden_removed"], 2);
    // glass hides nothing
    let r = ok("a = box(1, 1, 1).move(0, 0.5, 0).mat(plastic())\nb = box(1.2, 0.1, 1.2).move(0, 1.05, 0).mat(glass())\nexport a, b");
    assert_eq!(r["hidden_removed"], 0);
}

/// llms.txt (short) and llms-full.txt (reference) must match what the program prints.
#[test]
fn llms_files_are_current() {
    let root = env!("CARGO_MANIFEST_DIR");
    // a Windows checkout may have CRLF line ends
    let lf = |s: &str| s.replace("\r\n", "\n");
    let short = lf(&std::fs::read_to_string(format!("{root}/llms.txt")).unwrap());
    assert!(short.starts_with(&lf(meshora::docs::cheatsheet())), "llms.txt is out of date: rebuild it from docs/cheatsheet.md");
    let full = lf(&std::fs::read_to_string(format!("{root}/llms-full.txt")).unwrap());
    assert_eq!(full.trim_end(), lf(&meshora::docs::reference()).trim_end(), "llms-full.txt is out of date: run `meshora docs > llms-full.txt`");
}

fn glb_json(glb: &[u8]) -> serde_json::Value {
    let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&glb[20..20 + n]).unwrap()
}

const CHAIR_BASE: &str = "met = chrome(#d0d0d0)\nrub = rubber(#111111)\npl = plastic(#1a1a1a)\nspoke = box(0.045, 0.035, 0.30, round: 1cm).move(0, 0.09, 0.17).mat(met)\ncaster = cylinder(0.03, 0.025, round: 0.5cm).rotate(0, 0, 90).move(0, 0.03, 0.31).mat(rub)\nlegs = (spoke + caster).radial(5)\narm = box(0.04, 0.26, 0.05, round: 0.8cm).move(0.3, 0.54, 0).mat(pl)\narms = arm.mirror(x)\nexport legs, arms";

#[test]
fn named_parts_become_separate_meshes() {
    let r = build(CHAIR_BASE, BuildOpts::default());
    assert!(r.ok, "{}", r.report);
    let j = glb_json(r.glb.as_ref().unwrap());
    let names: Vec<&str> = j["nodes"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap()).collect();
    for want in ["spoke_1", "spoke_5", "caster_3", "arm_l", "arm_r", "legs", "arms"] {
        assert!(names.contains(&want), "{want} missing in {names:?}");
    }
    // radial copies are stored once: 2 meshes for 10 leg parts, plus 2 arms
    assert_eq!(j["meshes"].as_array().unwrap().len(), 4);
    assert_eq!(r.json["copies"].as_u64().unwrap(), 8);
    let flat = build(&format!("set parts = off\n{CHAIR_BASE}"), BuildOpts::default());
    assert_eq!(glb_json(flat.glb.as_ref().unwrap())["meshes"].as_array().unwrap().len(), 2);
    // the copies come back at their own places
    let back = meshora::glb::import(r.glb.as_ref().unwrap()).unwrap();
    let tris: usize = back.nodes.iter().map(|(_, m)| m.tris.len()).sum();
    assert_eq!(tris as u64, r.json["triangles"].as_u64().unwrap());
}

#[test]
fn compact_removes_flat_triangles_and_is_repeatable() {
    let src = "s = blend(cushion(0.5, 0.1, 0.5).mat(leather(#151515)), capsule(0.045, 0.48).rotate(90, 0, 0).move(0.23, 0.02, 0).mat(leather(#c4161c)).mirror(x), r: 3cm)\nexport s";
    let off = ok(&format!("set compact = off\n{src}"));
    let on = ok(src);
    let (a, b) = (off["triangles"].as_u64().unwrap(), on["triangles"].as_u64().unwrap());
    assert!(b * 2 < a, "compact should at least halve the triangles ({a} -> {b})");
    for k in 0..3 {
        assert!((off["size_m"][k].as_f64().unwrap() - on["size_m"][k].as_f64().unwrap()).abs() < 0.002);
    }
    let again = ok(src);
    assert_eq!(on["triangles"], again["triangles"]);
    assert_eq!(on["kb"], again["kb"]);
}

#[test]
fn svg_drawing_and_step_file() {
    let r = build(CHAIR_BASE, BuildOpts { svg: true, step: true, ..BuildOpts::default() });
    assert!(r.ok);
    let svg = r.svg.unwrap();
    assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
    for t in ["FRONT", "TOP", "RIGHT", "ISO", "Scale 1:"] {
        assert!(svg.contains(t), "{t} missing in the drawing");
    }
    let step = r.step.unwrap();
    assert!(step.starts_with("ISO-10303-21;") && step.trim_end().ends_with("END-ISO-10303-21;"));
    // every part is a closed solid with its own product
    assert_eq!(step.matches("MANIFOLD_SOLID_BREP(").count(), 12);
    assert!(step.contains("NEXT_ASSEMBLY_USAGE_OCCURRENCE('arm_l'"));
    // every entity that is used is defined
    let defined: std::collections::HashSet<&str> = step.lines().filter_map(|l| l.strip_prefix('#').and_then(|l| l.split('=').next())).collect();
    for l in step.lines() {
        for (i, _) in l.match_indices('#') {
            let id: String = l[i + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if !id.is_empty() && !l.starts_with("FILE") {
                assert!(defined.contains(id.as_str()), "#{id} is used but not defined");
            }
        }
    }
}

#[test]
fn long_lines_continue_on_the_next_line() {
    // a line that starts with an operator (after blank and comment lines) continues the one above
    let one = ok("a = box(0.2, 0.2, 0.2) + sphere(0.1).move(0, 0.2, 0)\nexport a");
    let split = ok("a = box(0.2, 0.2, 0.2)\n\n  // the knob\n  + sphere(0.1)\n  .move(0, 0.2, 0)\nexport a");
    assert_eq!(one["triangles"], split["triangles"]);
    let cut = ok("a = box(0.2, 0.2, 0.2)\n  - box(0.05, 0.5, 0.05)\nexport a");
    assert!(cut["triangles"].as_u64().unwrap() > 12);
    // a trailing ':' lets the loop body start on the next line
    ok("r = for i in 3:\n  box(0.1, 0.1, 0.1).move(i * 0.2, 0, 0)\nexport r");
}

#[test]
fn loops_repeat_shapes_and_values() {
    let j = ok("row = for i in 12: box(0.1, 0.1, 0.1).move(i * 0.2, 0, 0)\nexport row");
    assert_eq!(j["parts"].as_array().unwrap().len(), 1);
    let w = j["size_m"][0].as_f64().unwrap();
    assert!((w - 2.3).abs() < 1e-6, "{w}");
    // 2..5 = 2, 3, 4; lists and range() too; nested loops
    let j = ok("r = for i in 2..5: box(0.1, 0.1, 0.1).move(i, 0, 0)\nexport r");
    assert!((j["size_m"][0].as_f64().unwrap() - 2.1).abs() < 1e-6);
    let j = ok("r = for a in [0, 90]: box(1, 0.1, 0.1).rotate(0, a, 0)\nexport r");
    assert!((j["size_m"][2].as_f64().unwrap() - 1.0).abs() < 1e-6);
    let j = ok("g = for i in 3: for k in range(0, 1, 0.5): box(0.1, 0.1, 0.1).move(i, 0, k)\nexport g");
    assert!((j["size_m"][2].as_f64().unwrap() - 0.6).abs() < 1e-6);
    // a loop of non-shapes is a list (here: points of a profile); the loop name does not leak
    ok("i = 0.5\np = for a in range(0, 360, 45): [cos(a) * 0.3, sin(a) * 0.3]\nx = extrude(p, 0.1)\ny = box(i, i, i)\nexport x, y");
    // each round is its own named part in the .glb
    let r = build("bags = for i in 3: box(0.1, 0.1, 0.1).move(i * 0.3, 0, 0)\nexport bags", BuildOpts::default());
    let names: Vec<String> = glb_json(&r.glb.unwrap())["nodes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap_or("").to_string()).collect();
    assert!(names.iter().any(|n| n == "bags_3"), "{names:?}");
    assert!(err("a = for i in 2.5: box(1, 1, 1)").contains("whole number"));
    assert!(err("a = for i 3: box(1, 1, 1)").contains("expected 'in'"));
    assert!(err("a = for i in 3 box(1, 1, 1)").contains("expected ':'"));
}

#[test]
fn own_shapes_with_parameters() {
    let src = "bag(x, z, a: 0) = cushion(0.5, 0.14, 0.28).rotate(0, a, 0).move(x, 0.07, z)\nb = bag(1, 0) + bag(x: -1, z: 0, a: 90)\nexport b";
    let j = ok(src);
    assert!((j["size_m"][0].as_f64().unwrap() - 2.39).abs() < 0.02, "{}", j["size_m"]);
    assert!(err("b(x) = box(x, x, x)\na = b(1, 2)").contains("takes 1 value, got 2"));
    assert!(err("b(x) = box(x, x, x)\na = b(y: 1)").contains("Did you mean 'x'"));
    assert!(err("b(x) = box(x, x, x)\na = b()").contains("missing 'x'"));
    assert!(err("box(x) = sphere(x)").contains("built-in"));
    assert!(err("f(n) = f(n)\na = f(1)").contains("too deeply"));
    assert!(err("b(x) = box(x, x, x).mov(0, 1, 0)\n\na = b(1)").contains("inside b, used on line 3"));
}

#[test]
fn mechanical_parts_are_closed_solids() {
    let j = ok("g = gear(20, 2mm, 8mm, hole: 8mm)\nh = gear(16, 1.5mm, 10mm, hole: 5mm, helix: 20).move(0.05, 0, 0)\nb = bolt(8mm, 30mm).move(-0.04, 0, 0)\ns = bolt(6mm, 20mm, head: socket).move(-0.06, 0, 0)\nn = nut(8mm, clear: 0.2mm).move(0, 0, 0.04)\nw = washer(8mm).move(0, 0, -0.04)\nt = thread(5mm, 20mm).move(0.08, 0, 0)\nexport g, h, b, s, n, w, t");
    assert_eq!(j["check"]["closed_parts"], 7, "{}", j["check"]);
    // ISO sizes: M8 hex head 13 mm across flats, gear tip diameter m * (z + 2)
    let j = ok("g = gear(20, 2mm, 8mm)\nexport g");
    assert!((j["size_m"][0].as_f64().unwrap() - 0.044).abs() < 0.0005, "{}", j["size_m"]);
    let j = ok("b = bolt(8mm, 30mm)\nexport b");
    let s = &j["size_m"];
    assert!((s[1].as_f64().unwrap() - (0.03 + 0.0052)).abs() < 0.0005, "{s}");
    assert!(err("b = bolt(8, 30)\nexport b").contains("8mm"));
    assert!(err("g = gear(20, 2, 8mm)\nexport g").contains("2mm"));
}

#[test]
fn fillet_rounds_cuts() {
    let j = ok("p = (box(40mm, 6mm, 30mm) - cylinder(4mm, 10mm)).fillet(1.5mm)\nexport p");
    assert!(j["triangles"].as_u64().unwrap() > 300);
    assert_eq!(j["check"]["closed_parts"], 1);
    // a cut can now be melted with blend()
    let r = build("a = box(0.2, 0.05, 0.2) - sphere(0.05)\nb = blend(a, box(0.05, 0.2, 0.05), r: 1cm)\nexport b", BuildOpts::default());
    assert!(r.ok && !r.report.contains("added as it is"), "{}", r.report);
    assert!(err("a = text(\"A\").fillet(1mm)\nexport a").contains("round:"));
}

#[test]
fn self_check_finds_mistakes() {
    let j = ok("desk = box(1, 0.04, 0.6).move(0, 0.72, 0)\nleg = box(0.05, 0.7, 0.05).move(0.4, 0.35, 0).mirror(x)\nlamp = sphere(0.1).move(0, 1.0, 0)\nexport desk, leg, lamp");
    let p = j["check"]["problems"].to_string();
    assert!(p.contains("'lamp' floats") && p.contains("away from 'desk'"), "{p}");
    assert!(p.contains("(0, -0.16, 0)"), "the move that fixes it: {p}");
    // mirror of a part centred on x = 0
    let j = ok("a = box(0.1, 0.1, 0.1).ground()\nb = a.mirror(x)\nexport b");
    assert!(j["check"]["problems"].to_string().contains("same place"), "{}", j["check"]);
    // hidden inside
    let j = ok("a = box(1, 1, 1).ground()\nb = sphere(0.1).move(0, 0.5, 0)\nexport a, b");
    assert!(j["check"]["problems"].to_string().contains("'b' is hidden"), "{}", j["check"]);
    // a good model passes
    let j = ok("t = box(1, 0.04, 0.6).move(0, 0.72, 0)\nl = box(0.05, 0.7, 0.05).move(0.4, 0.35, 0).mirror(x)\nexport t, l");
    assert_eq!(j["check"]["ok"], true, "{}", j["check"]);
}

#[test]
fn modulo_operator() {
    let j = ok("w = 7 % 3\nn = -1 % 4\nb = box(w, n, 1)\nexport b");
    assert!((j["size_m"][0].as_f64().unwrap() - 1.0).abs() < 1e-9);
    assert!((j["size_m"][1].as_f64().unwrap() - 3.0).abs() < 1e-9);
    assert!(err("x = 1 % 0").contains("% by zero"));
}

#[test]
fn errors_show_how_to_call() {
    assert!(err("a = box(1, 2)\nexport a").contains("Use: box(w, h, d"));
    assert!(err("a = box(1, 2, 3, 4, 5, 6, 7)\nexport a").contains("at most 5"));
    assert!(err("a = cylinder(1, 2, rnd: 3)\nexport a").contains("Did you mean 'round'?"));
}

#[test]
fn step_has_exact_curved_surfaces() {
    let r = build("a = cylinder(5mm, 40mm)\nb = sphere(1cm).move(0.03, 0, 0)\nc = torus(12mm, 3mm).move(0, 0, 0.04)\nd = cylinder(8mm, 20mm, top: 4mm).move(-0.03, 0, 0)\ne = cylinder(5mm, 40mm) - box(2mm, 1, 2mm)\nexport a, b, c, d, e", BuildOpts { step: true, ..BuildOpts::default() });
    let s = r.step.unwrap();
    for k in ["CYLINDRICAL_SURFACE(", "SPHERICAL_SURFACE(", "TOROIDAL_SURFACE(", "CONICAL_SURFACE("] {
        assert!(s.contains(k), "{k}");
    }
    assert_eq!(s.matches("CYLINDRICAL_SURFACE(").count(), 1, "a cut cylinder stays faceted");
}

#[test]
fn step_rounded_edges_are_true_curves() {
    // rounded box (also via .fillet and turned), rounded cylinder and capsule: planes,
    // quarter cylinders, sphere corners and torus rims; every edge used once each way
    let r = build("a = box(40mm, 20mm, 30mm, round: 4mm)\nb = cylinder(15mm, 30mm, round: 3mm).move(0.06, 0, 0)\nc = capsule(8mm, 30mm).move(0, 0, 0.05)\nd = box(30mm, 30mm, 20mm).fillet(5mm).rotate(20, 30, 0).move(-0.06, 0, 0)\nexport a, b, c, d", BuildOpts { step: true, ..BuildOpts::default() });
    let s = r.step.unwrap();
    assert_eq!(s.matches("MANIFOLD_SOLID_BREP(").count(), 4);
    assert_eq!(s.matches("ADVANCED_FACE(").count(), 26 + 5 + 3 + 26, "no faceted faces");
    assert_eq!(s.matches("TOROIDAL_SURFACE(").count(), 2);
    assert_eq!(s.matches("SPHERICAL_SURFACE(").count(), 8 + 2 + 8);
    // closed shells: each edge appears in exactly two oriented edges, once each way
    let mut uses: std::collections::HashMap<String, (i32, i32)> = Default::default();
    for line in s.lines().filter(|l| l.contains("ORIENTED_EDGE(")) {
        let inner = &line[line.find("*,*,#").unwrap() + 4..];
        let id = inner.split(',').next().unwrap().to_string();
        let e = uses.entry(id).or_default();
        if inner.contains(".T.") { e.0 += 1 } else { e.1 += 1 }
    }
    assert!(uses.values().all(|&(f, b)| f == 1 && b == 1), "every edge once each way");
}

/// Vertices of the first exported part, straight from the script (no compacting).
fn verts(src: &str) -> Vec<[f64; 3]> {
    let s = meshora::lang::run(src).expect("script runs");
    s.nodes[0].1.tris.iter().flat_map(|t| t.v.iter().map(|v| [v.p.x, v.p.y, v.p.z])).collect()
}

#[test]
fn picked_edges_round_or_chamfer_and_the_rest_stay_sharp() {
    // top edges rounded: the top face shrinks by r, the bottom keeps its sharp corners
    let v = verts("a = box(40mm, 20mm, 30mm).fillet(4mm, edges: top)\nexport a");
    let at = |y: f64| v.iter().filter(move |p| (p[1] - y).abs() < 1e-6);
    assert!(at(0.01).all(|p| p[0].abs() <= 0.016 + 1e-4 && p[2].abs() <= 0.011 + 1e-4), "top face is inset");
    assert!(at(-0.01).any(|p| (p[0].abs() - 0.02).abs() < 1e-5 && (p[2].abs() - 0.015).abs() < 1e-5), "bottom corner stays sharp");
    // vertical edges only: the top face keeps its long straight edges
    let v = verts("a = box(40mm, 20mm, 30mm).chamfer(3mm, edges: y)\nexport a");
    assert!(v.iter().any(|p| (p[1] - 0.01).abs() < 1e-6 && (p[0].abs() - 0.02).abs() < 1e-5 && p[2].abs() < 0.0121), "chamfered corner");
    assert!(!v.iter().any(|p| (p[0].abs() - 0.02).abs() < 1e-5 && (p[2].abs() - 0.015).abs() < 1e-5), "no sharp vertical corner left");
    // closed solids, also with cuts, gears and chained calls
    let j = ok("a = box(40mm, 20mm, 30mm).chamfer(2mm)\nb = (box(60mm, 8mm, 40mm) - cylinder(5mm, 20mm)).chamfer(1.5mm, edges: top).fillet(6mm, edges: y).move(0.08, 0, 0)\ng = gear(18, 2mm, 8mm, hole: 8mm).chamfer(0.6mm, edges: [top, bottom]).move(0, 0, 0.08)\nt = tube(15mm, 20mm, 5mm).fillet(2mm, edges: top).move(0.08, 0, 0.08)\nexport a, b, g, t");
    assert_eq!(j["check"]["closed_parts"], 4, "{}", j["check"]);
    // wrong name: the error lists the choices; nothing picked: a warning
    assert!(err("a = box(1, 1, 1).fillet(2mm, edges: up_top)\nexport a").contains("top, bottom"));
    let r = build("a = sphere(0.1).chamfer(1mm)\nexport a", BuildOpts::default());
    assert!(r.ok && r.report.contains("no edges matched"), "{}", r.report);
    // the old second value (detail) still works
    ok("a = box(0.1, 0.1, 0.1).fillet(5mm, 2mm)\nexport a");
}

#[test]
fn exact_edges_are_fast_closed_and_take_union_results() {
    // a gear with a hub, bore, keyway and set screw, chamfered top and bottom: built as
    // exact rings (no field), one closed solid, far below the old 17 s
    let t = std::time::Instant::now();
    let j = ok("wheel = gear(24, 2mm, 12mm)\nhub = cylinder(12mm, 10mm).move(0, 11mm, 0)\nbody = (wheel + hub) - cylinder(5mm, 40mm) - box(3mm, 40mm, 2.5mm).move(0, 0, 5.25mm) - cylinder(2mm, 12mm).rotate(0, 0, 90).move(8mm, 11mm, 0)\ng = body.chamfer(0.5mm, edges: [top, bottom])\nexport g");
    assert!(t.elapsed().as_secs_f64() < 5.0, "took {:?}", t.elapsed());
    assert_eq!(j["check"]["closed_parts"], 1, "{}", j["check"]);
    assert!(j["triangles"].as_u64().unwrap() < 6000, "{}", j["triangles"]);
    // union() keeps its basic shapes, so it can be chamfered (it could not before)
    let j = ok("u = union(box(40mm, 10mm, 40mm), cylinder(8mm, 20mm).move(0, 10mm, 0)).chamfer(1mm, edges: top)\nexport u");
    assert_eq!(j["check"]["closed_parts"], 1, "{}", j["check"]);
    // a plate with two holes: rounded top edges, corners and hole rims, closed
    let j = ok("p = (box(60mm, 8mm, 40mm) - cylinder(4mm, 20mm).move(15mm, 0, 0) - cylinder(4mm, 20mm).move(-15mm, 0, 0)).fillet(2mm, edges: [top, y])\nexport p");
    assert_eq!(j["check"]["closed_parts"], 1, "{}", j["check"]);
}

#[test]
fn cuts_give_one_closed_solid() {
    // shapes added with + and then cut become one closed solid (no open edges)
    let j = ok("a = (gear(24, 2mm, 12mm) + cylinder(12mm, 10mm).move(0, 11mm, 0)) - cylinder(5mm, 40mm)\nexport a");
    assert_eq!(j["check"]["closed_parts"], 1, "{}", j["check"]);
    assert_eq!(j["check"]["parts"], 1, "{}", j["check"]);
}

#[test]
fn stl_and_3mf() {
    let src = "a = (box(20mm, 10mm, 20mm) - cylinder(4mm, 20mm)).mat(metal(#888888))\nexport a";
    let r = build(src, BuildOpts { stl: true, threemf: true, ..BuildOpts::default() });
    let stl = r.stl.unwrap();
    let n = u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
    assert!(n > 12 && stl.len() == 84 + 50 * n);
    let z = r.threemf.unwrap();
    assert!(z.starts_with(b"PK\x03\x04") && z.windows(16).any(|w| w == b"3D/3dmodel.model"));
}

#[test]
fn lists_can_be_indexed_and_joined() {
    ok("a = [0.1, 0.2] + [0.3]\nb = box(a[0], a[1], a[-1]).move(len(a), 0, 0)\nt = spline([[1, 2, 3, 4], [2, 3, 4, 5], [3, 4, 5, 6]], 4)\nc = box(t[4][0], t[-1][3], 1)\nexport b, c");
    assert!(err("a = [1, 2]\nb = box(a[2], 1, 1)\nexport b").contains("use 0 to 1"));
    assert!(err("b = extrude([[0, 0] [1, 0], [0, 1]], 0.1)\nexport b").contains("expected ','"));
}

#[test]
fn loft_joins_hollow_3d_rings_point_to_point() {
    // a U-shaped channel: 10 x 6 cm outside, 6 x 4 cm hollow, 1 m long
    let r = ok("u(y) = [[-0.05, y, 0], [0.05, y, 0], [0.05, y, 0.06], [0.03, y, 0.06], [0.03, y, 0.02], [-0.03, y, 0.02], [-0.03, y, 0.06], [-0.05, y, 0.06]]\nc = loft(for i in 3: u(i * 0.5)).mat(plastic())\nexport c");
    let size: Vec<f64> = r["size_m"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert!((size[0] - 0.1).abs() < 1e-6 && (size[1] - 1.0).abs() < 1e-6 && (size[2] - 0.06).abs() < 1e-6);
    assert!(err("a = [[0, 0, 0], [1, 0, 0], [0, 0, 1]]\nb = loft([a, a + [[0, 1, 0]]])\nexport b").contains("same number of points"));
}

#[test]
fn phone_profile_gives_near_mid_and_far() {
    let src = "red = leather(#c4161c)\nseat = cushion(0.5, 0.12, 0.5).mat(red)\nleg = cylinder(0.02, 0.4).move(0.2, -0.2, 0.2).mat(metal(#888888)).radial(4)\nlamp = sphere(0.05).move(0, 0.2, 0).mat(neon(#ff2bd6))\nwin = box(0.2, 0.2, 0.005).move(0, 0.3, 0).mat(glass())\nexport seat, leg, lamp, win";
    let r = build(src, BuildOpts { phone: Some(true), ..BuildOpts::default() });
    assert!(r.ok, "{}", r.report);
    let names: Vec<&str> = r.json["lods"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["mid", "far"]);
    let near = glb_json(r.glb.as_ref().unwrap());
    let far = glb_json(&r.lods[1]);
    // one mesh; far away everything solid is one palette, the glass stays see-through
    assert_eq!(near["meshes"].as_array().unwrap().len(), 1);
    let mats: Vec<&str> = far["materials"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert!(mats.len() == 2 && mats[0] == "palette", "{mats:?}");
    assert_eq!(far["materials"][1]["alphaMode"], "BLEND");
    assert!(far["materials"][0]["emissiveTexture"].is_object());
    assert!(r.lods[1].len() < r.lods[0].len() && r.lods[0].len() < r.glb.unwrap().len());
    // the script can ask for it too
    let s = build(&format!("set profile = phone\n{src}"), BuildOpts::default());
    assert_eq!(s.lods, r.lods);
}

#[test]
fn ktx2_textures_are_well_formed() {
    let r = build("a = box(1, 1, 1).mat(wood())\nexport a", BuildOpts { ktx2: Some(true), ..BuildOpts::default() });
    let glb = r.glb.unwrap();
    let j = glb_json(&glb);
    assert!(j["extensionsRequired"].as_array().unwrap().iter().any(|e| e == "KHR_texture_basisu"));
    let bin = 20 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize + 8;
    for im in j["images"].as_array().unwrap() {
        assert_eq!(im["mimeType"], "image/ktx2");
        let v = &j["bufferViews"][im["bufferView"].as_u64().unwrap() as usize];
        let (o, n) = (bin + v["byteOffset"].as_u64().unwrap_or(0) as usize, v["byteLength"].as_u64().unwrap() as usize);
        let k = &glb[o..o + n];
        assert_eq!(&k[1..7], b"KTX 20");
        let u = |at: usize| u64::from_le_bytes(k[at..at + 8].try_into().unwrap()) as usize;
        let levels = u32::from_le_bytes(k[40..44].try_into().unwrap()) as usize;
        let w = u32::from_le_bytes(k[20..24].try_into().unwrap());
        assert_eq!(levels as u32, w.ilog2() + 1);
        // the largest level comes last and ends the file
        assert_eq!(u(80) + u(88), n);
    }
}

#[test]
fn detail_is_set_per_shape() {
    let tris = |d: &str| ok(&format!("a = torus(0.2, 0.05){d}\nb = torus(0.2, 0.05).move(1, 0, 0)\nexport a, b"))["parts"].as_array().unwrap().iter().map(|p| p["triangles"].as_u64().unwrap()).collect::<Vec<_>>();
    let (plain, high, low, full) = (tris(""), tris(".detail(high)"), tris(".detail(low)"), tris(".detail(full)"));
    assert!(low[0] < plain[0] && plain[0] < high[0] && high[0] < full[0], "{low:?} {plain:?} {high:?} {full:?}");
    assert!(plain[1] == high[1] && plain[1] == low[1]);
    // the inner shape's own word stays
    assert_eq!(tris(".detail(high).detail(low)"), high);
    assert!(err("a = box(1, 1, 1).detail(huge)\nexport a").contains("low, medium, high"));
}

#[test]
fn blend_melts_lofts_sweeps_and_cuts() {
    let sec = "s(y, r) = for k in range(0, 360, 20): [r * cos(k), y, r * sin(k)]\n";
    // a lofted horn growing out of a ball, melted: one closed part, no leftovers
    let j = ok(&format!("{sec}horn = loft([s(0, 0.05), s(0.15, 0.04), s(0.3, 0.015)])\na = blend(sphere(0.1), horn, r: 3cm)\nexport a"));
    assert_eq!((j["check"]["parts"].as_u64(), j["check"]["closed_parts"].as_u64()), (Some(1), Some(1)), "{}", j["check"]);
    let h = j["size_m"][1].as_f64().unwrap();
    assert!((h - 0.4).abs() < 0.01, "{h}");
    // a loft next to a basic shape in one group is not lost, and it can carve too
    let j = ok(&format!("{sec}both = sphere(0.1) + loft([s(0, 0.05), s(0.3, 0.02)])\na = blend(both, r: 2cm, cut: sweep(circle(0.02), [[-0.2, 0.05, 0], [0.2, 0.05, 0]]))\nexport a"));
    assert!(j["size_m"][1].as_f64().unwrap() > 0.38, "{}", j["size_m"]);
    // an open sheet stays as it is, with a word about it
    let r = build("a = blend(sphere(0.1), plane(0.5, 0.5), r: 1cm)\nexport a", BuildOpts::default());
    assert!(r.report.contains("open surface"), "{}", r.report);
}

#[test]
fn same_script_same_file() {
    for f in ["examples/shapes.meshora", "examples/library/bed.meshora"] {
        let src = std::fs::read_to_string(format!("{}/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let glb = || build(&src, BuildOpts::default()).glb.unwrap();
        assert!(glb() == glb(), "{f} differs from run to run");
    }
}

#[test]
fn merge_gives_one_mesh() {
    let src = "m = plain(#aa3322)\na = (for i in 5: box(0.1).move(i * 0.3, 0, 0)).mat(m)\nb = box(0.1).move(0, 0.1, 0).mat(m)\nexport a, b";
    let r = build(src, BuildOpts { merge: Some(true), ..Default::default() });
    assert_eq!(glb_json(&r.glb.unwrap())["meshes"].as_array().unwrap().len(), 1);
}

#[test]
fn library_has_every_example() {
    let list = meshora::library::list();
    for dir in ["examples", "examples/library"] {
        for e in std::fs::read_dir(format!("{}/{dir}", env!("CARGO_MANIFEST_DIR"))).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "meshora") {
                let n = p.file_stem().unwrap().to_str().unwrap();
                assert!(meshora::library::find(n).is_some(), "{n} is not in src/library.rs");
                assert!(list.lines().any(|l| l.split_whitespace().next() == Some(n) && l.split_whitespace().count() > 1), "{n} has no first-line comment");
            }
        }
    }
    assert!(meshora::library::script("sedan").unwrap_err().contains("car_sedan"));
}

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
    for e in std::fs::read_dir("examples").unwrap() {
        let p = e.unwrap().path();
        if p.extension().map(|x| x == "meshora").unwrap_or(false) {
            let j = ok(&std::fs::read_to_string(&p).unwrap());
            assert!(j["triangles"].as_u64().unwrap() > 100, "{}", p.display());
        }
    }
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
    let s = ok("c = box(0.5, 0.1, 0.5, round: 0.04).subdivide(1).mat(fabric())\nexport c");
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

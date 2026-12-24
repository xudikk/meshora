//! Moving parts: script syntax, error texts and the glTF nodes, channels and keys they become.
use meshora::{build, BuildOpts, BuildResult};
use serde_json::Value;

const DOOR: &str = "m = plain(#aa3322)
shell = (box(0.6, 1, 0.4) - box(0.56, 0.96, 0.4).move(0, 0, 0.02)).move(0, 0.5, 0).mat(m)
panel = box(0.6, 1, 0.02).move(0, 0.5, 0.215).mat(m)
knob = sphere(0.02).move(0.25, 0.5, 0.24).mat(m)
door = (panel + knob).hinge([left, front], to: -110)
export shell, door";

fn run(src: &str, o: BuildOpts) -> BuildResult {
    let r = build(src, o);
    assert!(r.ok, "build failed: {}", r.report);
    r
}
fn err(src: &str) -> String {
    let r = build(src, BuildOpts::default());
    assert!(!r.ok, "expected an error for: {src}");
    r.report
}
fn doc(glb: &[u8]) -> Value {
    let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&glb[20..20 + n]).unwrap()
}
fn node<'a>(d: &'a Value, name: &str) -> (usize, &'a Value) {
    d["nodes"].as_array().unwrap().iter().enumerate().find(|(_, n)| n["name"] == name).unwrap_or_else(|| panic!("no node {name} in {}", d["nodes"]))
}
fn floats(glb: &[u8], d: &Value, acc: &Value) -> Vec<f32> {
    let a = &d["accessors"][acc.as_u64().unwrap() as usize];
    assert_eq!(a["componentType"], 5126);
    let n = a["count"].as_u64().unwrap() as usize * match a["type"].as_str().unwrap() { "SCALAR" => 1, "VEC3" => 3, "VEC4" => 4, t => panic!("{t}") };
    let v = &d["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    assert_eq!(v["buffer"], 0);
    let at = 28 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize + v["byteOffset"].as_u64().unwrap() as usize;
    glb[at..at + n * 4].chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
}
/// (times, values, path) of the channel that moves `name` in clip `clip`.
fn channel(glb: &[u8], clip: &str, name: &str) -> (Vec<f32>, Vec<f32>, String) {
    let d = doc(glb);
    let a = d["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap_or_else(|| panic!("no clip {clip}"));
    let id = node(&d, name).0;
    let c = a["channels"].as_array().unwrap().iter().find(|c| c["target"]["node"] == id).unwrap_or_else(|| panic!("no channel for {name}"));
    let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
    assert_eq!(s["interpolation"], "LINEAR");
    (floats(glb, &d, &s["input"]), floats(glb, &d, &s["output"]), c["target"]["path"].as_str().unwrap().into())
}
fn near(a: &[f32], b: &[f64]) {
    assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
    assert!(a.iter().zip(b).all(|(x, y)| (*x as f64 - y).abs() < 1e-5), "{a:?} {b:?}");
}
fn vec3(v: &Value) -> Vec<f32> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect()
}
fn problems(src: &str) -> String {
    run(src, BuildOpts::default()).json["check"]["problems"].to_string()
}

#[test]
fn hinge_writes_a_pivot_node_and_a_clip() {
    let r = run(DOOR, BuildOpts::default());
    let glb = r.glb.unwrap();
    let d = doc(&glb);
    let (_, door) = node(&d, "door");
    near(&vec3(&door["translation"]), &[-0.3, 0.5, 0.225]);
    let kids: Vec<&str> = door["children"].as_array().unwrap().iter().map(|c| d["nodes"][c.as_u64().unwrap() as usize]["name"].as_str().unwrap()).collect();
    assert_eq!(kids, ["panel", "knob"]);
    assert_eq!(door["extras"]["joint"], "hinge");
    assert_eq!(door["extras"]["to"], -110.0);
    // (the knob in front does not push the hinge line forward)
    // the panel is measured from the pivot: it starts at x = 0
    let mesh = &d["meshes"][node(&d, "panel").1["mesh"].as_u64().unwrap() as usize];
    let pos = &d["accessors"][mesh["primitives"][0]["attributes"]["POSITION"].as_u64().unwrap() as usize];
    near(&vec3(&pos["min"]), &[0.0, -0.5, -0.02]);
    // 110 degrees: keys at 0, 55 and 110, never more than 90 apart
    let (t, q, path) = channel(&glb, "open", "door");
    assert_eq!(path, "rotation");
    near(&t, &[0.0, 0.5, 1.0]);
    let h = |a: f64| (a.to_radians() / 2.0).sin_cos();
    near(&q, &[0., 0., 0., 1., 0., h(-55.).0, 0., h(55.).1, 0., h(-110.).0, 0., h(110.).1]);
    assert_eq!(r.json["clips"], serde_json::json!(["open"]));
    assert_eq!(r.json["check"]["ok"], true, "{}", r.report);
    // the model as built is unchanged
    assert!((r.json["size_m"][0].as_f64().unwrap() - 0.6).abs() < 1e-6);
}

#[test]
fn slide_and_spin_keys() {
    let glb = run("b = box(0.2).ground()\nd = b.move(0, 0, 0.1).slide(0, 0, 0.3, time: 2)\nw = cylinder(0.1, 0.05).rotate(0, 0, 90).spin(x, turns: -1).move(1, 0.1, 0)\nexport d, w", BuildOpts::default()).glb.unwrap();
    let (t, p, path) = channel(&glb, "open", "d");
    assert_eq!(path, "translation");
    near(&t, &[0., 2.]);
    near(&p, &[0., 0.1, 0.1, 0., 0.1, 0.4]);
    let (t, q, _) = channel(&glb, "spin", "w");
    near(&t, &[0., 0.25, 0.5, 0.75, 1.]);
    near(&q[4..8], &[-(0.5f64.sqrt()), 0., 0., 0.5f64.sqrt()]);
    near(&q[16..], &[0., 0., 0., -1.]);
    let d = doc(&glb);
    near(&vec3(&node(&d, "w").1["translation"]), &[1., 0.1, 0.]);
    // one shape with the joint's own name: its mesh is told apart
    node(&d, "w_mesh");
}

#[test]
fn parent_carries_child() {
    let src = "tray = box(0.4, 0.1, 0.4).move(0, 0.05, 0)\nflap = box(0.4, 0.01, 0.4).move(0, 0.105, 0).hinge([back, bottom], to: -90, axis: x, clip: flap)\ndrawer = (tray + flap).slide(0, 0, 0.3)\nexport drawer";
    let r = run(src, BuildOpts::default());
    let glb = r.glb.unwrap();
    let d = doc(&glb);
    let (fi, flap) = node(&d, "flap");
    assert!(node(&d, "drawer").1["children"].as_array().unwrap().iter().any(|c| *c == fi));
    // measured from the parent's pivot (its middle: 0, 0.055, 0)
    near(&vec3(&flap["translation"]), &[0., 0.045, -0.2]);
    channel(&glb, "flap", "flap");
    channel(&glb, "open", "drawer");
    assert_eq!(r.json["moving"][0]["parent"], "drawer");
}

#[test]
fn copies_get_their_own_joint_and_mirrors_open_their_own_way() {
    let glb = run(&DOOR.replace("export shell, door", "pair = door.move(0.3, 0, 0).mirror(x)\nexport pair"), BuildOpts::default()).glb.unwrap();
    // both are called door, the right one mirrors the left one
    let (_, r, _) = channel(&glb, "open", "door_r");
    let (_, l, _) = channel(&glb, "open", "door_l");
    assert!((r[9] + l[9]).abs() < 1e-6 && r[9].abs() > 0.8, "{r:?} {l:?}");
    let glb = run("w = cylinder(0.1, 0.05).rotate(0, 0, 90).spin(x)\nws = for z in [0, 1]: w.move(0.5, 0.1, z).mirror(x)\nexport ws", BuildOpts::default()).glb.unwrap();
    let d = doc(&glb);
    // four wheels turn the same way round and the file stores two shapes at most
    for k in 1..=4 {
        let (_, q, _) = channel(&glb, "spin", &format!("w_{k}"));
        assert!(q[4] > 0.7, "wheel {k}: {q:?}");
    }
    assert!(d["meshes"].as_array().unwrap().len() <= 2);
    // the same moving shape twice in a group is two moving parts
    let glb = run("a = box(0.1).slide(0.2, 0, 0)\nb = a + a.move(0, 0, 1)\nexport b", BuildOpts::default()).glb.unwrap();
    assert_eq!(doc(&glb)["animations"][0]["channels"].as_array().unwrap().len(), 2);
}

#[test]
fn names_in_the_script_do_not_shadow_sides_and_clips() {
    let r = run("top = box(1, 0.02, 1).move(0, 0.5, 0)\nflap = box(0.2, 0.01, 0.2).move(0, 0.52, 0).hinge([back, top], to: -90, axis: x, clip: flap)\nexport top, flap", BuildOpts::default());
    assert_eq!(r.json["clips"][0], "flap");
}

#[test]
fn web_phone_merge_and_lod_keep_moving_parts() {
    let still = DOOR.replace(".hinge([left, front], to: -110)", "");
    for (what, o) in [
        ("web", BuildOpts { web: Some(true), ..Default::default() }),
        ("merge", BuildOpts { merge: Some(true), ..Default::default() }),
        ("web merge", BuildOpts { web: Some(true), merge: Some(true), ..Default::default() }),
        ("phone", BuildOpts { phone: Some(true), ..Default::default() }),
        ("phone web", BuildOpts { phone: Some(true), web: Some(true), ..Default::default() }),
        ("lod", BuildOpts { lods: Some(2), ..Default::default() }),
    ] {
        let joined = what.contains("merge") || what.contains("phone");
        let r = run(DOOR, o);
        for glb in r.lods.iter().chain([r.glb.as_ref().unwrap()]) {
            let (_, q, _) = channel(glb, "open", "door");
            assert_eq!(q.len(), 12, "{what}");
            let d = doc(glb);
            let kids = node(&d, "door").1["children"].as_array().unwrap().len();
            assert_eq!(kids, if joined { 1 } else { 2 }, "{what}");
            if joined {
                assert_eq!(d["meshes"].as_array().unwrap().len(), 2, "{what}: body and door");
            }
            // it reads back with the door in its place
            let s = meshora::glb::import(glb).unwrap();
            let x = s.nodes.iter().map(|(_, m)| m.bounds()).fold((9.0f64, -9.0f64), |a, b| (a.0.min(b.0.x), a.1.max(b.1.x)));
            assert!((x.0 + 0.3).abs() < 2e-3 && (x.1 - 0.3).abs() < 2e-3, "{what}: {x:?}");
        }
    }
    // the cabinet behind the closed door is not cut away; without a hinge it may be
    let hidden = |s: &str| run(s, BuildOpts::default()).json["hidden_removed"].as_u64().unwrap();
    assert!(hidden(DOOR) <= hidden(&still));
    let flush = "a = box(1).ground()\nb = box(0.5).move(0, 0.5, 0.75)";
    assert!(hidden(&format!("{flush}\nexport a, b")) > 0);
    assert_eq!(hidden(&format!("{flush}\nc = b.slide(0, 0, 0.5)\nexport a, c")), 0);
}

#[test]
fn self_check_finds_collisions_in_motion() {
    // the wrong way round, and the fix
    let p = problems(&DOOR.replace("to: -110", "to: 110"));
    assert!(p.contains("'door'") && p.contains("'shell'") && p.contains("the other way is free: to: -110"), "{p}");
    // free only part of the way
    let wall = DOOR.replace("export shell", "wall = box(0.02, 1, 1).move(-0.5, 0.5, 0.72)\nexport wall, shell");
    let p = problems(&wall.replace("to: -110", "to: -170"));
    assert!(p.contains("into 'wall'") && p.contains("it is free up to "), "{p}");
    // a drawer pushed through the back
    let p = problems("back = box(1, 1, 0.02).move(0, 0.5, -0.3)\nd = box(0.4, 0.2, 0.4).move(0, 0.1, 0).slide(0, 0, -0.4)\nexport back, d");
    assert!(p.contains("'d' goes") && p.contains("into 'back' at the end of clip 'open'") && p.contains("free for the first"), "{p}");
    // something in the way only half way through
    let p = problems("post = box(0.02, 1, 0.02).move(0, 0.5, 0.5)\nd = box(0.4, 0.2, 0.1).move(0, 0.1, 0).slide(0, 0, 1)\nexport post, d");
    assert!(p.contains("on the way in clip 'open'"), "{p}");
    // overlap as built (a pin in its hole) and round wheels are fine
    assert_eq!(problems("axle = rod([-0.3, 0.2, 0], [0.3, 0.2, 0], 0.02)\nw = cylinder(0.2, 0.1).rotate(0, 0, 90).move(0.25, 0.2, 0).spin(x)\nexport axle, w"), "[]");
    // a clip that needs another one first is a note, not a problem
    let r = run("shell = box(1, 1, 0.02).move(0, 0.5, -0.3)\ndoor = box(1, 1, 0.02).move(0, 0.5, 0.2).hinge(left, to: -120)\nbin = box(0.3, 0.3, 0.3).move(0.2, 0.15, 0).slide(0, 0, 0.3, clip: pull)\nexport shell, door, bin", BuildOpts::default());
    assert_eq!(r.json["check"]["problems"].as_array().unwrap().iter().filter(|p| p.to_string().contains("clip")).count(), 0, "{}", r.report);
    assert!(r.report.contains("clip 'pull' needs clip 'open' first"), "{}", r.report);
    // hinge point in the wrong place
    let r = run("a = box(0.2).ground().move(3, 0, 0).hinge([0, 0, 0], to: 90)\nexport a", BuildOpts::default());
    assert!(r.report.contains("turns around a point"), "{}", r.report);
}

#[test]
fn errors_say_what_to_write() {
    let d = "d = box(1, 2, 0.05)";
    for (tail, want) in [
        (".hinge(left)", "missing 'to'"),
        (".hinge(to: 90)", "missing the hinge line"),
        (".hinge(lft, to: 90)", "Did you mean 'left'?"),
        (".hinge(left, to: 90, axs: x)", "unknown option 'axs'"),
        (".hinge(left, to: 90, axis: w)", "axis must be x, y, z"),
        (".hinge(left, 90, y)", "at most 2 unnamed"),
        (".hinge(left, from: 20, to: 90)", "0 degrees is the shape as you built it"),
        (".hinge(left, to: 0)", "does not move"),
        (".hinge(left, to: 720)", "use .spin"),
        (".hinge(left, to: 90, clip: 3)", "'clip' must be a name"),
        (".hinge(left, to: 90, time: 0)", "greater than 0"),
        (".slide()", "at least one must not be 0"),
        (".spin()", "missing the axis"),
        (".spin(x, turns: 0)", "'turns' must be"),
        (".hing(left, to: 90)", "Did you mean 'hinge'?"),
        (".animate(90)", "Moving parts: .hinge("),
    ] {
        let e = err(&format!("{d}{tail}\nexport d"));
        assert!(e.contains(want) && e.starts_with("error: line 1:"), "{tail}: {e}");
    }
    for tail in [" - sphere(0.1)", ".bend(20)", ".fillet(2mm)", ".blend(1cm)", " & sphere(1)"] {
        let e = err(&format!("{d}.slide(0, 0, 1){tail}\nexport d"));
        assert!(e.contains("already has a moving part (.slide on line 1)"), "{tail}: {e}");
    }
}

#[test]
fn pose_changes_only_the_picture() {
    let shot = |pose: Option<&str>| build(DOOR, BuildOpts { preview: true, width: 200, height: 150, ssaa: 1, pose: pose.map(String::from), ..Default::default() });
    let (a, b, c) = (shot(None), shot(Some("open")), shot(Some("open:0")));
    assert!(a.png != b.png && a.png == c.png);
    assert_eq!(a.glb, b.glb);
    for (p, want) in [("opn", "Did you mean 'open'?"), ("open:2", "from 0 (start) to 1 (end)")] {
        let r = shot(Some(p));
        assert!(!r.ok && r.report.contains(want), "{}", r.report);
    }
    let r = build("a = box(1)\nexport a", BuildOpts { pose: Some("open".into()), ..Default::default() });
    assert!(!r.ok && r.report.contains("no moving parts"), "{}", r.report);
}

#[test]
fn models_without_moving_parts_get_no_animation_keys() {
    let r = run("a = box(1)\nexport a", BuildOpts::default());
    let d = doc(&r.glb.unwrap());
    assert!(d.get("animations").is_none() && r.json.get("moving").is_none());
}

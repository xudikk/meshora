//! Moving parts: `.hinge` (doors, lids), `.slide` (drawers) and `.spin` (wheels, fans).
//! A joint remembers its axis and limits and travels with the shape through later moves,
//! turns and mirrors. A moving part inside another one is carried along (parent and child).
//! The .glb gets one pivot node per joint and one named animation per clip.
use crate::lang::{err, suggest, Args, Error, Scene, Value};
use crate::math::*;
use crate::mesh::{axis_index, Mesh};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Hinge,
    Slide,
    Spin,
}

impl Kind {
    /// how the script writes it
    pub fn method(self) -> &'static str {
        match self {
            Kind::Hinge => ".hinge",
            Kind::Slide => ".slide",
            Kind::Spin => ".spin",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Joint {
    pub id: u32,
    /// the joint that carries this one
    pub parent: Option<u32>,
    /// parts (Tri::part) that hang directly on this joint
    pub parts: Vec<u32>,
    pub name: String,
    pub kind: Kind,
    /// pivot in world coordinates, as built
    pub at: V3,
    /// unit axis to turn around; for a slide the whole way it travels
    pub axis: V3,
    /// limits: degrees, or 0 and 1 for a slide. 0 is always "as built"
    pub from: f64,
    pub to: f64,
    pub clip: String,
    /// seconds the clip takes
    pub time: f64,
    /// script line, for messages
    pub line: usize,
}

impl Joint {
    pub fn transformed(&self, m: &M4) -> Joint {
        let lin = |v: V3| m.point(v) - m.point(V3::ZERO);
        let mut j = self.clone();
        j.at = m.point(self.at);
        j.axis = match self.kind {
            Kind::Slide => lin(self.axis),
            // a mirror also turns the sense of rotation: a mirrored door opens the mirrored way
            _ => lin(self.axis).norm() * if m.det3() < 0.0 { -1.0 } else { 1.0 },
        };
        j
    }
    /// Degrees (or the share of a slide) at `t` = 0..1 of the clip.
    pub fn value(&self, t: f64) -> f64 {
        self.from + (self.to - self.from) * t
    }
    /// Where the part goes for a value, on its own (without its parents).
    pub fn motion(&self, value: f64) -> M4 {
        match self.kind {
            Kind::Slide => M4::translate(self.axis * value),
            _ => M4::translate(-self.at).then(M4::rot_axis(self.axis, value)).then(M4::translate(self.at)),
        }
    }
    /// Turn keys: (seconds, quaternion). At most 90 degrees apart, so viewers that take the
    /// short way round still turn the right way.
    pub fn turn_keys(&self) -> (Vec<f32>, Vec<[f32; 4]>) {
        let n = ((self.to - self.from).abs() / 90.0 - 1e-9).ceil().max(1.0) as usize;
        (0..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                let (s, c) = (self.value(t).to_radians() / 2.0).sin_cos();
                ((t * self.time) as f32, [(self.axis.x * s) as f32, (self.axis.y * s) as f32, (self.axis.z * s) as f32, c as f32])
            })
            .unzip()
    }
    /// "hinge 0 to -110 degrees"
    pub fn range_text(&self) -> String {
        match self.kind {
            Kind::Hinge => format!("hinge {} to {} degrees", num(self.from), num(self.to)),
            Kind::Slide => format!("slide {}", crate::check::len_text(self.axis.len())),
            Kind::Spin => format!("spin {} turn{}", num(self.to / 360.0), if (self.to / 360.0).abs() == 1.0 { "" } else { "s" }),
        }
    }
}

/// A number without needless zeros.
pub fn num(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

const SIDES: &[&str] = &["left", "right", "top", "bottom", "front", "back", "center"];

/// Bounds without the small pieces (knobs, handles, valves), which would push a hinge line
/// or a wheel's center off: only pieces at least 0.6 times as long as the longest count.
fn main_bounds(m: &Mesh) -> (V3, V3) {
    let b: Vec<(V3, V3)> = crate::brep::shells(m).iter().map(|s| s.bounds()).collect();
    let size = |x: &(V3, V3)| (x.1 - x.0).len();
    let most = b.iter().map(size).fold(0.0, f64::max);
    b.iter().filter(|x| size(x) >= most * 0.6).copied().reduce(|a, x| (a.0.min(x.0), a.1.max(x.1))).unwrap_or_else(|| m.bounds())
}

/// Point given as [x, y, z], a side of the shape (left) or sides that meet ([back, bottom]).
fn place(v: &Value, m: &Mesh, at: (usize, usize), what: &str) -> Result<V3, Error> {
    let (lo, hi) = main_bounds(m);
    let mut p = (lo + hi) * 0.5;
    let items: &[Value] = match v {
        Value::List(l) => l,
        one => std::slice::from_ref(one),
    };
    if let [Value::Num(x), Value::Num(y), Value::Num(z)] = items {
        return Ok(v3(*x, *y, *z));
    }
    for i in items {
        match i {
            Value::Sym(s) | Value::Str(s) => match s.as_str() {
                "left" => p.x = lo.x,
                "right" => p.x = hi.x,
                "bottom" => p.y = lo.y,
                "top" => p.y = hi.y,
                "back" => p.z = lo.z,
                "front" => p.z = hi.z,
                "center" => {}
                _ => return err(at, format!("{what}: unknown place '{s}'. Use left, right, top, bottom, front, back, two of them like [back, bottom], or a point [x, y, z].{}", suggest(s, SIDES))),
            },
            _ => return err(at, format!("{what}: the place must be a side like left, two sides like [back, bottom] or a point [x, y, z]")),
        }
    }
    Ok(p)
}

fn axis(v: Option<Value>, at: (usize, usize), what: &str) -> Result<Option<V3>, Error> {
    let bad = |got: String| err(at, format!("{what}: axis must be x, y, z or a direction like [1, 0, 1], got {got}"));
    match v {
        None => Ok(None),
        Some(Value::Sym(s)) | Some(Value::Str(s)) => match axis_index(&s) {
            Some(k) => {
                let mut a = V3::ZERO;
                a.set(k, 1.0);
                Ok(Some(a))
            }
            None => bad(format!("'{s}'")),
        },
        Some(Value::List(l)) => match l.as_slice() {
            [Value::Num(x), Value::Num(y), Value::Num(z)] if v3(*x, *y, *z).len() > 1e-9 => Ok(Some(v3(*x, *y, *z).norm())),
            _ => bad("a list that is not three numbers".into()),
        },
        Some(o) => bad(o.kind().into()),
    }
}

/// The joint of a `.hinge(...)`, `.slide(...)` or `.spin(...)` call on shape `m`.
pub(crate) fn parse(name: &str, a: &mut Args, m: &Mesh) -> Result<Joint, Error> {
    let at = a.at;
    let what = format!(".{name}");
    let (known, most, sig): (&[&str], usize, &str) = match name {
        "hinge" => (&["at", "to", "axis", "from", "clip", "time"], 2, ".hinge(left, to: -110) or .hinge([back, top], to: -100, axis: x)"),
        "slide" => (&["x", "y", "z", "clip", "time"], 3, ".slide(0, 0, 0.35)"),
        _ => (&["axis", "at", "turns", "clip", "time"], 1, ".spin(x)"),
    };
    let fail = |msg: String| err(at, format!("{what}: {msg}. Use: {sig}"));
    if let Some((n, _)) = a.named.iter().find(|(n, _)| !known.contains(&n.as_str())) {
        return fail(format!("unknown option '{n}'. Valid: {}.{}", known.join(", "), suggest(n, known)).trim_end_matches('.').to_string());
    }
    if a.pos.len() > most {
        return fail(format!("takes at most {most} unnamed value{}, got {}; name the others", if most == 1 { "" } else { "s" }, a.pos.len()));
    }
    if m.tris.is_empty() {
        return fail("the shape is empty, there is nothing to move".into());
    }
    let time = a.num_or(99, "time", 1.0)?;
    if !(time > 0.0 && time.is_finite()) {
        return fail(format!("'time' is in seconds and must be greater than 0, got {time}"));
    }
    let clip = match a.get(99, "clip") {
        None => if name == "spin" { "spin" } else { "open" }.to_string(),
        Some(Value::Sym(s)) | Some(Value::Str(s)) if !s.trim().is_empty() => s,
        Some(v) => return fail(format!("'clip' must be a name like open, got {}", v.kind())),
    };
    let (lo, hi) = m.bounds();
    let mut j = Joint { id: 0, parent: None, parts: Vec::new(), name: String::new(), kind: Kind::Slide, at: (lo + hi) * 0.5, axis: V3::ZERO, from: 0.0, to: 1.0, clip, time, line: at.0 };
    match name {
        "hinge" => {
            j.kind = Kind::Hinge;
            let Some(p) = a.get(0, "at") else {
                return fail("missing the hinge line: a side of the shape (left, right, top, bottom, front, back), two sides or a point [x, y, z]".into());
            };
            j.at = place(&p, m, at, &what)?;
            j.axis = axis(a.get(99, "axis"), at, &what)?.unwrap_or(v3(0., 1., 0.));
            if a.get(1, "to").is_none() {
                return fail("missing 'to': how many degrees it turns, e.g. to: 110, or to: -110 for the other way".into());
            }
            (j.from, j.to) = (a.num_or(99, "from", 0.0)?, a.num(1, "to")?);
            if j.from == j.to {
                return fail(format!("'from' and 'to' are both {}, so it does not move", num(j.to)));
            }
            if j.from.min(j.to) > 0.0 || j.from.max(j.to) < 0.0 {
                return fail(format!("0 degrees is the shape as you built it, so it must lie between from and to, got {} to {}", num(j.from), num(j.to)));
            }
            if (j.to - j.from).abs() > 360.0 {
                return fail(format!("{} degrees is more than a full turn; for wheels and fans use .spin(y)", num((j.to - j.from).abs())));
            }
        }
        "slide" => {
            j.axis = v3(a.num_or(0, "x", 0.0)?, a.num_or(1, "y", 0.0)?, a.num_or(2, "z", 0.0)?);
            if j.axis.len() < 1e-9 {
                return fail("says how far it moves in meters along x, y, z, and at least one must not be 0".into());
            }
        }
        _ => {
            j.kind = Kind::Spin;
            let Some(ax) = axis(a.get(0, "axis"), at, &what)? else {
                return fail("missing the axis it turns around: x, y or z".into());
            };
            j.axis = ax;
            j.at = place(&a.get(99, "at").unwrap_or(Value::Sym("center".into())), m, at, &what)?;
            let turns = a.num_or(99, "turns", 1.0)?;
            if turns == 0.0 || turns.abs() > 100.0 {
                return fail(format!("'turns' must be from 1 to 100, or below 0 to turn the other way, got {}", num(turns)));
            }
            j.to = 360.0 * turns;
        }
    }
    Ok(j)
}

/// Which joint (index into Scene::joints) carries a part; parts not in the map stand still.
pub fn owners(scene: &Scene) -> HashMap<u32, usize> {
    scene.joints.iter().enumerate().flat_map(|(i, j)| j.parts.iter().map(move |&p| (p, i))).collect()
}

/// Index of the parent of each joint.
pub fn parents(scene: &Scene) -> Vec<Option<usize>> {
    scene.joints.iter().map(|j| j.parent.and_then(|p| scene.joints.iter().position(|k| k.id == p))).collect()
}

/// Node names of the joints: like parts, joints that share a name get _l / _r for a
/// mirrored pair, otherwise _1, _2, ...
pub fn labels(scene: &Scene) -> Vec<String> {
    let own = owners(scene);
    let mut mid = vec![(0.0, 0usize); scene.joints.len()];
    for t in scene.nodes.iter().flat_map(|(_, m)| &m.tris) {
        if let Some(&j) = own.get(&t.part) {
            mid[j].0 += t.v.iter().map(|v| v.p.x).sum::<f64>() / 3.0;
            mid[j].1 += 1;
        }
    }
    let x = |i: usize| if mid[i].1 > 0 { mid[i].0 / mid[i].1 as f64 } else { scene.joints[i].at.x };
    (0..scene.joints.len())
        .map(|i| {
            let n = &scene.joints[i].name;
            let same: Vec<usize> = (0..scene.joints.len()).filter(|&k| scene.joints[k].name == *n).collect();
            match same.as_slice() {
                [_] => n.clone(),
                [a, b] if x(*a) * x(*b) < 0.0 => format!("{n}_{}", if x(i) < 0.0 { "l" } else { "r" }),
                _ => format!("{n}_{}", same.iter().position(|&k| k == i).unwrap() + 1),
            }
        })
        .collect()
}

/// Clip names in the order the script makes them.
pub fn clips(scene: &Scene) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for j in &scene.joints {
        if !out.contains(&j.clip) {
            out.push(j.clip.clone());
        }
    }
    out
}

/// World movement of every joint for given values (degrees or slide share), parents included.
pub fn matrices(scene: &Scene, value: impl Fn(usize) -> f64) -> Vec<M4> {
    let par = parents(scene);
    let mut out = vec![M4::identity(); scene.joints.len()];
    // the joints that carry others come later in the list
    for i in (0..out.len()).rev() {
        let own = scene.joints[i].motion(value(i));
        out[i] = match par[i] {
            Some(p) => out[p].mul(own),
            None => own,
        };
    }
    out
}

/// A pose from text: `open` (end of that clip), `open:0.5` (half way), `open:0.5,spin:0.1`.
/// Clips that are not named stay as built.
pub fn parse_pose(scene: &Scene, s: &str) -> Result<HashMap<String, f64>, String> {
    let known = clips(scene);
    if known.is_empty() {
        return Err("pose: this model has no moving parts; add .hinge(...), .slide(...) or .spin(...) to a shape".into());
    }
    let mut out = HashMap::new();
    for item in s.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        let (name, t) = match item.rsplit_once([':', '=']) {
            Some((n, t)) => (n.trim(), t.trim().parse::<f64>().ok().filter(|t| (0.0..=1.0).contains(t)).ok_or(format!("pose: '{t}' must be a number from 0 (start) to 1 (end), e.g. {n}:0.5"))?),
            None => (item, 1.0),
        };
        if !known.iter().any(|k| k == name) {
            let k: Vec<&str> = known.iter().map(String::as_str).collect();
            return Err(format!("pose: no clip '{name}'. Clips in this model: {}.{}", known.join(", "), suggest(name, &k)));
        }
        out.insert(name.to_string(), t);
    }
    if out.is_empty() {
        return Err(format!("pose: name a clip, e.g. {}:0.5. Clips in this model: {}", known[0], known.join(", ")));
    }
    Ok(out)
}

/// The scene with its moving parts put in a pose (for previews).
pub fn posed(scene: &Scene, pose: &HashMap<String, f64>) -> Scene {
    let mats = matrices(scene, |i| pose.get(&scene.joints[i].clip).map(|&t| scene.joints[i].value(t)).unwrap_or(0.0));
    let own = owners(scene);
    let mut s = scene.clone_shallow();
    for t in s.nodes.iter_mut().flat_map(|(_, m)| m.tris.iter_mut()) {
        if let Some(&j) = own.get(&t.part) {
            for v in t.v.iter_mut() {
                v.p = mats[j].point(v.p);
                v.n = mats[j].normal(v.n);
            }
        }
    }
    s
}

/// Triangles of a mesh by what carries them: the still ones first (when there are any),
/// then each joint's own.
pub fn split_mesh(m: Mesh, own: &HashMap<u32, usize>) -> Vec<(Option<usize>, Mesh)> {
    let mut out: Vec<(Option<usize>, Mesh)> = Vec::new();
    for t in m.tris {
        let j = own.get(&t.part).copied();
        match out.iter_mut().find(|(k, _)| *k == j) {
            Some((_, g)) => g.tris.push(t),
            None => out.push((j, Mesh { tris: vec![t], ..Mesh::new() })),
        }
    }
    out.sort_by_key(|(j, _)| j.map_or(0, |j| j + 1));
    out
}

/// Simplify a mesh, each moving part on its own: joined corners would tear when it moves.
/// `max_err` in meters; a small moving part moves less, so it never melts away.
pub fn simplify(m: &Mesh, own: &HashMap<u32, usize>, ratio: f64, max_err: f64) -> Mesh {
    if own.is_empty() {
        return crate::optimize::simplify(m, ratio, max_err);
    }
    let mut out = Mesh::new();
    for (j, g) in split_mesh(m.clone(), own) {
        let e = if j.is_some() {
            let (lo, hi) = g.bounds();
            max_err.min((hi - lo).len() * 0.03)
        } else {
            max_err
        };
        let s = crate::optimize::simplify(&g, ratio, e);
        out.tris.extend(if s.tris.is_empty() { g.tris } else { s.tris });
    }
    out
}

/// Lines for the build report.
pub fn report(scene: &Scene) -> String {
    let l = labels(scene);
    let par = parents(scene);
    let mut s = String::new();
    for c in clips(scene) {
        let items: Vec<String> = (0..l.len()).filter(|&i| scene.joints[i].clip == c).map(|i| format!("{}{} ({})", l[i], par[i].map(|p| format!(" on {}", l[p])).unwrap_or_default(), scene.joints[i].range_text())).collect();
        let more = if items.len() > 8 { format!(", {} more", items.len() - 8) } else { String::new() };
        s.push_str(&format!("clip {c}: {}{more}\n", items.iter().take(8).cloned().collect::<Vec<_>>().join(", ")));
    }
    s
}

/// The same for `--json`.
pub fn json(scene: &Scene) -> serde_json::Value {
    let l = labels(scene);
    let par = parents(scene);
    scene.joints.iter().enumerate().map(|(i, j)| {
        let mut v = extras(j);
        v["name"] = serde_json::json!(l[i]);
        v["at"] = serde_json::json!([j.at.x, j.at.y, j.at.z]);
        v["parent"] = serde_json::json!(par[i].map(|p| &l[p]));
        v["time"] = serde_json::json!(j.time);
        v
    }).collect()
}

/// What game code wants to know about a pivot node (glTF `extras`): degrees and meters.
pub fn extras(j: &Joint) -> serde_json::Value {
    let a = [j.axis.x, j.axis.y, j.axis.z];
    match j.kind {
        Kind::Hinge => serde_json::json!({"joint": "hinge", "axis": a, "from": j.from, "to": j.to, "clip": j.clip}),
        Kind::Slide => serde_json::json!({"joint": "slide", "travel": a, "clip": j.clip}),
        Kind::Spin => serde_json::json!({"joint": "spin", "axis": a, "turns": j.to / 360.0, "clip": j.clip}),
    }
}

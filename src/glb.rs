//! glTF 2.0 binary (.glb) export and a minimal importer (for comparisons).
use crate::lang::Scene;
use crate::material::{self, Kind, Material, TexSet};
use crate::math::*;
use crate::mesh::*;
use serde_json::{json, Value as J};
use std::collections::HashMap;

/// Texture sets generated per material index.
#[derive(Default)]
pub struct TexCache {
    pub sets: HashMap<usize, TexSet>,
}

impl TexCache {
    pub fn get(&mut self, idx: usize, m: &Material, size: usize) -> &TexSet {
        self.sets.entry(idx).or_insert_with(|| material::generate(m, size))
    }
}

pub struct Stats {
    /// triangles drawn (shared copies counted once per copy)
    pub triangles: usize,
    /// triangles stored in the file
    pub stored_triangles: usize,
    /// parts written as copies of another part's mesh
    pub copies: usize,
    pub vertices: usize,
    pub bounds: (V3, V3),
    pub materials: Vec<String>,
    pub bytes: usize,
    /// draw calls: primitives times the nodes that use them
    pub draws: usize,
}

struct Bin {
    data: Vec<u8>,
    views: Vec<J>,
}

impl Bin {
    fn push(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let off = self.data.len();
        self.data.extend_from_slice(bytes);
        let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": bytes.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.views.len() - 1
    }
}

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Material list used for export/render: scene materials + a default grey at the end.
pub fn material_table(scene: &Scene) -> Vec<Material> {
    let mut m = scene.materials.clone();
    m.push(Material::default_grey());
    m
}

/// One primitive's vertex data before it is written (floats; quantized at write time).
struct Prim {
    node: usize,
    gm: usize,
    textured: bool,
    pos: Vec<f32>,
    nor: Vec<f32>,
    uvs: Vec<f32>,
    cols: Vec<u8>,
    dirty: bool,
    tans: Option<Vec<f32>>,
    idx: Vec<u32>,
    plo: [f32; 3],
    phi: [f32; 3],
}

/// Buffer writer: plain views, or EXT_meshopt_compression views with a fallback buffer.
struct Writer {
    bin: Bin,
    meshopt: bool,
    fallback: usize,
}

impl Writer {
    /// Vertex attribute data, `elem` bytes per vertex.
    fn attr(&mut self, raw: &[u8], elem: usize, count: usize, stride: bool) -> usize {
        if !self.meshopt {
            let v = self.bin.push(raw, Some(34962));
            if stride {
                self.bin.views[v]["byteStride"] = json!(elem);
            }
            return v;
        }
        let enc = crate::meshopt::encode_vertices(raw, count, elem);
        self.compressed(raw.len(), &enc, elem, count, "ATTRIBUTES", Some(34962))
    }
    fn index(&mut self, idx: &[u32], wide: bool) -> usize {
        let raw: Vec<u8> = if wide { idx.iter().flat_map(|&i| i.to_le_bytes()).collect() } else { idx.iter().flat_map(|&i| (i as u16).to_le_bytes()).collect() };
        if !self.meshopt {
            return self.bin.push(&raw, Some(34963));
        }
        let enc = crate::meshopt::encode_indices(idx);
        self.compressed(raw.len(), &enc, if wide { 4 } else { 2 }, idx.len(), "INDICES", Some(34963))
    }
    fn compressed(&mut self, raw_len: usize, enc: &[u8], elem: usize, count: usize, mode: &str, target: Option<u32>) -> usize {
        while self.bin.data.len() % 4 != 0 {
            self.bin.data.push(0);
        }
        let off = self.bin.data.len();
        self.bin.data.extend_from_slice(enc);
        let mut v = json!({
            "buffer": 1, "byteOffset": self.fallback, "byteLength": raw_len,
            "extensions": {"EXT_meshopt_compression": {"buffer": 0, "byteOffset": off, "byteLength": enc.len(), "byteStride": elem, "count": count, "mode": mode}}
        });
        if mode == "ATTRIBUTES" {
            v["byteStride"] = json!(elem);
        }
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.fallback += (raw_len + 3) & !3;
        self.bin.views.push(v);
        self.bin.views.len() - 1
    }
}

/// All primitives' data of one kind goes into one buffer view (fewer views, smaller
/// JSON, better compression); accessors point into it with byteOffset.
struct Stream {
    key: &'static str,
    elem: usize,
    raw: Vec<u8>,
    idx: Option<Vec<u32>>,
    accs: Vec<usize>,
}

#[derive(Default)]
struct Streams(Vec<Stream>);

impl Streams {
    fn slot(&mut self, key: &'static str, elem: usize, index: bool) -> &mut Stream {
        if let Some(i) = self.0.iter().position(|s| s.key == key) {
            return &mut self.0[i];
        }
        self.0.push(Stream { key, elem, raw: Vec::new(), idx: if index { Some(Vec::new()) } else { None }, accs: Vec::new() });
        self.0.last_mut().unwrap()
    }
    fn put(&mut self, key: &'static str, elem: usize, raw: &[u8], acc: usize) -> usize {
        let s = self.slot(key, elem, false);
        let off = s.raw.len();
        s.raw.extend_from_slice(raw);
        s.accs.push(acc);
        off
    }
    fn put_idx(&mut self, wide: bool, idx: &[u32], acc: usize) -> usize {
        let s = self.slot(if wide { "idx32" } else { "idx16" }, if wide { 4 } else { 2 }, true);
        let v = s.idx.as_mut().unwrap();
        let off = v.len() * s.elem;
        v.extend_from_slice(idx);
        s.accs.push(acc);
        off
    }
    fn write(self, w: &mut Writer, accessors: &mut [J]) {
        for s in self.0 {
            let view = match &s.idx {
                Some(idx) => w.index(idx, s.elem == 4),
                None => w.attr(&s.raw, s.elem, s.raw.len() / s.elem, true),
            };
            for a in s.accs {
                accessors[a]["bufferView"] = json!(view);
            }
        }
    }
}

fn add_ext(j: &mut J, name: &str, v: J) {
    if !j["extensions"].is_object() {
        j["extensions"] = json!({});
    }
    j["extensions"][name] = v;
}

/// Shorten floats in the JSON to 6 significant digits (accessor min/max stay exact).
fn round_floats(v: &mut J) {
    match v {
        J::Object(m) => {
            for (k, x) in m.iter_mut() {
                if k != "min" && k != "max" {
                    round_floats(x);
                }
            }
        }
        J::Array(a) => a.iter_mut().for_each(round_floats),
        J::Number(n) if n.is_f64() => {
            let f = n.as_f64().unwrap();
            if f != 0.0 && f.is_finite() {
                let mag = f.abs().log10().floor() as i32;
                let p = 10f64.powi(5 - mag);
                let r = (f * p).round() / p;
                if let Some(x) = serde_json::Number::from_f64(r) {
                    *v = J::Number(x);
                }
            }
        }
        _ => {}
    }
}

fn collect_ext(v: &J, out: &mut Vec<String>) {
    match v {
        J::Object(m) => {
            for (k, x) in m {
                if k == "extensions" {
                    if let J::Object(e) = x {
                        for n in e.keys() {
                            if !out.contains(n) {
                                out.push(n.clone());
                            }
                        }
                    }
                }
                collect_ext(x, out);
            }
        }
        J::Array(a) => a.iter().for_each(|x| collect_ext(x, out)),
        _ => {}
    }
}

/// Bounds of everything in the scene.
fn scene_bounds(scene: &Scene) -> (V3, V3) {
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for (_, m) in &scene.nodes {
        if !m.tris.is_empty() {
            let (a, b) = m.bounds();
            lo = lo.min(a);
            hi = hi.max(b);
        }
    }
    if lo.x.is_finite() { (lo, hi) } else { (V3::ZERO, V3::ZERO) }
}

/// Split every scene node into its named parts: (name, scene node index, triangles).
/// Copies that share a name get _l / _r (left / right as seen from the front) for a
/// mirrored pair, otherwise _1, _2, ...
pub fn split_parts(scene: &Scene) -> Vec<(String, usize, Vec<&Tri>, u32)> {
    let mut out = Vec::new();
    // joined parts: what moves on its own is still kept apart, one mesh per joint
    let own = if scene.split { HashMap::new() } else { crate::motion::owners(scene) };
    for (si, (name, mesh)) in scene.nodes.iter().enumerate() {
        let mut order: Vec<u32> = Vec::new();
        let mut by: HashMap<u32, Vec<&Tri>> = HashMap::new();
        for t in &mesh.tris {
            let id = if scene.split { t.part } else { own.get(&t.part).map_or(0, |&j| scene.joints[j].parts[0]) };
            by.entry(id).or_insert_with(|| {
                order.push(id);
                Vec::new()
            }).push(t);
        }
        if order.len() <= 1 {
            out.push((name.clone(), si, mesh.tris.iter().collect(), u32::MAX));
            continue;
        }
        let base = |id: u32| -> String {
            let n = match own.get(&id) {
                Some(&j) => scene.joints[j].name.clone(),
                None => scene.part_names.get(id as usize).cloned().unwrap_or_default(),
            };
            if n.is_empty() { name.clone() } else { n }
        };
        let centre: HashMap<u32, f64> = by.iter().map(|(&id, ts)| (id, ts.iter().map(|t| (t.v[0].p.x + t.v[1].p.x + t.v[2].p.x) / 3.0).sum::<f64>() / ts.len().max(1) as f64)).collect();
        let cx = |id: u32| centre[&id];
        let mut seen: HashMap<String, usize> = HashMap::new();
        for &id in &order {
            let b = base(id);
            let same: Vec<u32> = order.iter().copied().filter(|&o| base(o) == b).collect();
            let label = if same.len() == 1 {
                b
            } else if same.len() == 2 && cx(same[0]) * cx(same[1]) < 0.0 {
                format!("{b}_{}", if cx(id) < 0.0 { "l" } else { "r" })
            } else {
                let k = seen.entry(b.clone()).or_insert(0);
                *k += 1;
                format!("{b}_{k}")
            };
            out.push((label, si, by.remove(&id).unwrap_or_default(), id));
        }
    }
    out
}

/// Stand-in material index for everything drawn from the palette.
const PALETTE: usize = usize::MAX;
/// Pixels per palette cell and side: a whole block of every GPU texture format, so
/// engines that compress textures keep the colours apart.
const CELL: usize = 4;

#[derive(Default)]
struct Palette {
    /// material index -> cell
    cell: HashMap<usize, usize>,
    /// cells per row
    side: usize,
    /// pixels per row
    size: usize,
    base: Vec<[u8; 3]>,
    orm: Vec<[u8; 3]>,
    emit: Vec<[u8; 3]>,
    /// strongest light in the palette (0 = none)
    glow: f64,
}

impl Palette {
    fn uv(&self, mat: usize) -> [f64; 2] {
        let c = self.cell[&mat];
        let f = |i: usize| (i as f64 + 0.5) / self.side as f64;
        [f(c % self.side), f(c / self.side)]
    }
}

/// How much a texture set shows a pattern: spread of brightness, roughness and slope (0..1).
fn pattern(t: &TexSet) -> f64 {
    let n = t.albedo.len().max(1) as f64;
    let spread = |f: &dyn Fn(usize) -> f64| {
        let (mut a, mut b) = (0.0, 0.0);
        for i in 0..t.albedo.len() {
            let x = f(i);
            a += x;
            b += x * x;
        }
        (b / n - (a / n).powi(2)).max(0.0).sqrt() / 255.0
    };
    let col = spread(&|i| t.albedo[i].iter().map(|&c| c as f64).sum::<f64>() / 3.0);
    let rough = spread(&|i| t.orm[i][1] as f64);
    let slope = spread(&|i| t.normal[i][0] as f64) + spread(&|i| t.normal[i][1] as f64);
    col.max(rough * 0.5).max(slope)
}

fn palette(scene: &Scene, mats: &[Material], default_idx: usize, cache: &mut TexCache) -> Palette {
    let mut p = Palette::default();
    if scene.flat == 0 {
        return p;
    }
    let mut order: Vec<usize> = scene.nodes.iter().flat_map(|(_, m)| m.tris.iter().map(|t| t.mat.unwrap_or(default_idx))).collect();
    order.sort();
    order.dedup();
    // (material, colour, roughness, metal, light)
    let mut cells: Vec<(usize, [f64; 3], f64, f64, [f64; 3])> = Vec::new();
    for mi in order {
        let m = &mats[mi];
        if m.is_transparent() {
            continue;
        }
        let (mut c, mut r, mut me) = (m.color, m.rough, m.metal);
        if m.has_texture() {
            let t = cache.get(mi, m, scene.texsize);
            if std::env::var_os("MESHORA_DEBUG").is_some() {
                eprintln!("  pattern {}: {:.4}", m.name, pattern(t));
            }
            if scene.flat == 1 && pattern(t) > if scene.texsize > 256 { FLAT_NEAR } else { FLAT_MID } {
                continue;
            }
            let n = t.albedo.len().max(1) as f64;
            let mean = |f: &dyn Fn(&[u8; 3]) -> f64, d: &[[u8; 3]]| d.iter().map(f).sum::<f64>() / n;
            c = [0, 1, 2].map(|k| mean(&|p| material::srgb_to_lin(p[k] as f64 / 255.0), &t.albedo));
            r = mean(&|p| p[1] as f64 / 255.0, &t.orm);
            me = mean(&|p| p[2] as f64 / 255.0, &t.orm);
        }
        let e = m.emissive();
        cells.push((mi, c, r, me, e));
    }
    if cells.len() < 2 && scene.flat == 1 {
        return p;
    }
    if cells.is_empty() {
        return p;
    }
    p.side = (cells.len() as f64).sqrt().ceil() as usize;
    p.side = p.side.next_power_of_two();
    p.size = p.side * CELL;
    p.glow = cells.iter().flat_map(|c| c.4).fold(0.0, f64::max);
    let blank = vec![[0u8; 3]; p.size * p.size];
    (p.base, p.orm, p.emit) = (blank.clone(), blank.clone(), blank);
    let b8 = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let s8 = |x: f64| b8(material::lin_to_srgb(x));
    for (i, (mi, c, r, me, e)) in cells.iter().enumerate() {
        p.cell.insert(*mi, i);
        for y in 0..CELL {
            for x in 0..CELL {
                let at = (i / p.side * CELL + y) * p.size + i % p.side * CELL + x;
                p.base[at] = c.map(s8);
                p.orm[at] = [255, b8(*r), b8(*me)];
                if p.glow > 0.0 {
                    p.emit[at] = e.map(|v| s8(v / p.glow));
                }
            }
        }
    }
    p
}

/// Textures below this `pattern` look like one flat colour, close up / from a few sizes away.
const FLAT_NEAR: f64 = 0.012;
const FLAT_MID: f64 = 0.02;

/// One glTF animation per clip. Turns are rotation keys and slides translation keys on the
/// pivot nodes; parts with the same timing share one time track.
fn animations(scene: &Scene, joint_node: &[Option<usize>], parents: &[Option<usize>], w: &mut Writer, accessors: &mut Vec<J>) -> Vec<J> {
    let mut out = Vec::new();
    let mut tracks: Vec<(Vec<f32>, usize)> = Vec::new();
    for clip in crate::motion::clips(scene) {
        let (mut channels, mut samplers) = (Vec::new(), Vec::new());
        for (j, jt) in scene.joints.iter().enumerate().filter(|(_, x)| x.clip == clip) {
            let Some(node) = joint_node[j] else { continue };
            let (times, values, path) = if jt.kind == crate::motion::Kind::Slide {
                let a = jt.at - parents[j].map_or(V3::ZERO, |p| scene.joints[p].at);
                let b = a + jt.axis;
                (vec![0.0, jt.time as f32], [a, b].iter().flat_map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect::<Vec<f32>>(), "translation")
            } else {
                let (t, q) = jt.turn_keys();
                (t, q.concat(), "rotation")
            };
            let input = match tracks.iter().find(|(t, _)| *t == times) {
                Some((_, a)) => *a,
                None => {
                    let view = w.bin.push(&f32s(&times), None);
                    accessors.push(json!({"bufferView": view, "componentType": 5126, "count": times.len(), "type": "SCALAR", "min": [times[0]], "max": [times[times.len() - 1]]}));
                    tracks.push((times.clone(), accessors.len() - 1));
                    accessors.len() - 1
                }
            };
            let view = w.bin.push(&f32s(&values), None);
            accessors.push(json!({"bufferView": view, "componentType": 5126, "count": times.len(), "type": if path == "rotation" { "VEC4" } else { "VEC3" }}));
            samplers.push(json!({"input": input, "output": accessors.len() - 1, "interpolation": "LINEAR"}));
            channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": node, "path": path}}));
        }
        if !channels.is_empty() {
            out.push(json!({"name": clip, "channels": channels, "samplers": samplers}));
        }
    }
    out
}

pub fn export(scene: &Scene, cache: &mut TexCache) -> (Vec<u8>, Stats) {
    let mats = material_table(scene);
    let default_idx = mats.len() - 1;
    let web = scene.web;
    let texsize = if web { scene.texsize.min(512) } else { scene.texsize };
    let quality = if web && scene.quality > 0 { scene.quality.min(80) } else { scene.quality };
    let mut w = Writer { bin: Bin { data: Vec::new(), views: Vec::new() }, meshopt: web && scene.meshopt, fallback: 0 };
    let mut accessors: Vec<J> = Vec::new();
    let mut gl_mats: Vec<J> = Vec::new();
    let mut gl_tex: Vec<J> = Vec::new();
    let mut gl_img: Vec<J> = Vec::new();
    let mut mat_map: HashMap<usize, usize> = HashMap::new();
    let mut meshes: Vec<J> = Vec::new();
    let mut nodes: Vec<J> = Vec::new();
    let mut tri_count = 0;
    let mut vert_count = 0;
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    let mut used_names = Vec::new();
    let mut img_seen: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut prims: Vec<Prim> = Vec::new();
    let mut node_names: Vec<String> = Vec::new();

    // a grey shared photo image only pays off when two or more colours use it
    let hash = |g: &[u8]| {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        g.hash(&mut h);
        h.finish()
    };
    // web: a material that covers only a small area (feet pads, screws, a label) gets a
    // half-size texture; it is never seen up close enough to need more
    let mut area: HashMap<usize, f64> = HashMap::new();
    if web {
        for (_, m) in &scene.nodes {
            for t in &m.tris {
                *area.entry(t.mat.unwrap_or(default_idx)).or_default() += t.area();
            }
        }
    }
    let tex_for = |mi: usize| if web && area.get(&mi).copied().unwrap_or(0.0) < 0.05 { (texsize / 2).max(64) } else { texsize };
    // phone copies: opaque materials that show no pattern (or, far away, all of them) become
    // cells of one small palette texture, so all their triangles are drawn in one call
    let pal = palette(scene, &mats, default_idx, cache);
    let mut grey_uses: HashMap<u64, usize> = HashMap::new();
    let mut seen_mats: Vec<usize> = scene.nodes.iter().flat_map(|(_, m)| m.tris.iter().map(|t| t.mat.unwrap_or(default_idx))).collect();
    seen_mats.sort();
    seen_mats.dedup();
    // generate every texture set at once, one thread per material
    {
        let todo: Vec<usize> = seen_mats.iter().copied().filter(|&mi| !pal.cell.contains_key(&mi) && mats[mi].has_texture() && !cache.sets.contains_key(&mi)).collect();
        #[cfg(not(target_arch = "wasm32"))]
        let made: Vec<(usize, TexSet)> = std::thread::scope(|sc| {
            let hs: Vec<_> = todo.iter().map(|&mi| {
                let (m, size) = (&mats[mi], tex_for(mi));
                sc.spawn(move || (mi, material::generate(m, size)))
            }).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        #[cfg(target_arch = "wasm32")]
        let made: Vec<(usize, TexSet)> = todo.iter().map(|&mi| (mi, material::generate(&mats[mi], tex_for(mi)))).collect();
        for (mi, t) in made {
            cache.sets.insert(mi, t);
        }
    }
    for &mi in &seen_mats {
        if mats[mi].has_texture() && !pal.cell.contains_key(&mi) {
            if let Some((g, _)) = &cache.get(mi, &mats[mi], tex_for(mi)).grey {
                *grey_uses.entry(hash(g)).or_default() += 1;
            }
        }
    }

    // each named part of a scene node becomes its own mesh (a child node), so it can be
    // picked and edited on its own in Godot or Blender
    let items = split_parts(scene);
    let mut node_group: Vec<usize> = Vec::new();
    let mut split_groups: Vec<bool> = vec![false; scene.nodes.len()];
    for (_, si, _, _) in &items {
        if items.iter().filter(|(_, s, _, _)| s == si).count() > 1 {
            split_groups[*si] = true;
        }
    }

    let inst: HashMap<u32, (u32, M4)> = if scene.split && !scene.merge { scene.instances.iter().map(|&(c, s, m)| (c, (s, m))).collect() } else { HashMap::new() };
    let mut node_of_part: HashMap<u32, usize> = HashMap::new();
    let mut node_tris: Vec<usize> = Vec::new();
    // (name, scene node, source node, transform)
    let mut inst_nodes: Vec<(String, usize, usize, M4)> = Vec::new();
    // moving parts: their vertices are measured from the pivot, which gets a node of its own
    let own = crate::motion::owners(scene);
    let joint_names = crate::motion::labels(scene);
    let joint_of = |tris: &[&Tri]| tris.first().and_then(|t| own.get(&t.part)).copied();
    let pivot = |j: Option<usize>| j.map_or(V3::ZERO, |j| scene.joints[j].at);
    let mut node_joint: Vec<Option<usize>> = Vec::new();
    let mut inst_joint: Vec<Option<usize>> = Vec::new();

    // pass 1: materials and per-primitive vertex data
    for (name, si, mtris, pid) in &items {
        let joint = joint_of(mtris);
        let name = &match joint {
            Some(j) if joint_names[j] == *name => format!("{name}_mesh"),
            _ => name.clone(),
        };
        if let Some(&(src, m)) = inst.get(pid) {
            if let Some(&sn) = node_of_part.get(&src) {
                let m = if own.is_empty() { m } else { M4::translate(pivot(node_joint[sn])).then(m).then(M4::translate(-pivot(joint))) };
                inst_nodes.push((name.clone(), *si, sn, m));
                inst_joint.push(joint);
                continue;
            }
        }
        let local: Vec<Tri> = match joint {
            Some(_) => {
                let o = pivot(joint);
                mtris.iter().map(|&t| {
                    let mut t = t.clone();
                    t.v.iter_mut().for_each(|v| v.p = v.p - o);
                    t
                }).collect()
            }
            None => Vec::new(),
        };
        let shifted: Vec<&Tri> = local.iter().collect();
        let mtris = if joint.is_some() { &shifted } else { mtris };
        let tris_before = tri_count;
        let mut groups: Vec<(usize, Vec<&Tri>)> = Vec::new();
        for &t in mtris {
            let mi = t.mat.unwrap_or(default_idx);
            let mi = if pal.cell.contains_key(&mi) { PALETTE } else { mi };
            match groups.iter_mut().find(|(i, _)| *i == mi) {
                Some(g) => g.1.push(t),
                None => groups.push((mi, vec![t])),
            }
        }
        let node = node_names.len();
        let mut any = false;
        for (mi, tris) in groups {
            let m = if mi == PALETTE { &mats[default_idx] } else { &mats[mi] };
            let textured = mi == PALETTE || m.has_texture();
            // material
            let gm = if let Some(&g) = mat_map.get(&mi) {
                g
            } else if mi == PALETTE {
                let mut add = |px: &[[u8; 3]]| {
                    let bv = w.bin.push(&material::png_rgb(px, pal.size, pal.size), None);
                    gl_img.push(json!({"bufferView": bv, "mimeType": "image/png"}));
                    gl_tex.push(json!({"sampler": 1, "source": gl_img.len() - 1}));
                    gl_tex.len() - 1
                };
                let (a, o) = (add(&pal.base), add(&pal.orm));
                let mut jm = json!({"name": "palette", "pbrMetallicRoughness": {
                    "metallicFactor": 1.0, "roughnessFactor": 1.0,
                    "baseColorTexture": {"index": a}, "metallicRoughnessTexture": {"index": o}}});
                if pal.glow > 0.0 {
                    jm["emissiveTexture"] = json!({"index": add(&pal.emit)});
                    let f = pal.glow.min(1.0);
                    jm["emissiveFactor"] = json!([f, f, f]);
                    if pal.glow > 1.0 {
                        add_ext(&mut jm, "KHR_materials_emissive_strength", json!({"emissiveStrength": pal.glow}));
                    }
                }
                gl_mats.push(jm);
                used_names.push("palette".into());
                mat_map.insert(mi, gl_mats.len() - 1);
                gl_mats.len() - 1
            } else {
                let mut pbr = json!({
                    "baseColorFactor": [m.color[0], m.color[1], m.color[2], m.opacity],
                    "metallicFactor": m.metal,
                    "roughnessFactor": m.rough,
                });
                let mut jm = json!({"name": m.name});
                if m.has_texture() {
                    let ts = cache.get(mi, m, tex_for(mi)).clone();
                    let q = quality;
                    let bin = &mut w.bin;
                    let ktx2 = scene.ktx2 && ts.size >= 4;
                    let mut add_raw = |bytes: Vec<u8>, mime: &str| -> usize {
                        // identical maps (same pattern, other color) are stored once
                        if let Some(&t) = img_seen.get(&bytes) {
                            return t;
                        }
                        let bv = bin.push(&bytes, None);
                        gl_img.push(json!({"bufferView": bv, "mimeType": mime}));
                        gl_tex.push(if mime == "image/ktx2" {
                            json!({"sampler": 0, "extensions": {"KHR_texture_basisu": {"source": gl_img.len() - 1}}})
                        } else {
                            json!({"sampler": 0, "source": gl_img.len() - 1})
                        });
                        img_seen.insert(bytes, gl_tex.len() - 1);
                        gl_tex.len() - 1
                    };
                    let mut base = [1.0, 1.0, 1.0];
                    let a = match &ts.grey {
                        // tinted photo: one grey image shared by every colour of it
                        Some((g, f)) if grey_uses.get(&hash(g)).copied().unwrap_or(0) >= 2 => {
                            base = *f;
                            if ktx2 {
                                let px: Vec<[u8; 3]> = g.iter().map(|&v| [v; 3]).collect();
                                add_raw(crate::ktx2::encode(&px, ts.size, crate::ktx2::Map::Color), "image/ktx2")
                            } else {
                            let bytes = if q == 0 { material::png_grey(g, ts.size, ts.size) } else { material::jpeg_grey(g, ts.size, ts.size, q) };
                            add_raw(bytes, if q == 0 { "image/png" } else { "image/jpeg" })
                            }
                        }
                        _ => {
                            if ktx2 { add_raw(crate::ktx2::encode(&ts.albedo, ts.size, crate::ktx2::Map::Color), "image/ktx2") } else if q == 0 { add_raw(material::png_rgb(&ts.albedo, ts.size, ts.size), "image/png") } else { add_raw(material::jpeg_rgb(&ts.albedo, ts.size, ts.size, q, false), "image/jpeg") }
                        }
                    };
                    let mut add_img = |data: &[[u8; 3]], size: usize, quality: u8, keep: bool, map: crate::ktx2::Map| -> usize {
                        if ktx2 && size >= 4 {
                            add_raw(crate::ktx2::encode(data, size, map), "image/ktx2")
                        } else if q == 0 {
                            add_raw(material::png_rgb(data, size, size), "image/png")
                        } else {
                            add_raw(material::jpeg_rgb(data, size, size, quality, keep), "image/jpeg")
                        }
                    };
                    // albedo full size; occlusion/roughness/metal at half size (smooth data);
                    // normal map full size, no chroma subsampling

                    let (orm_px, orm_size) = if q == 0 || ts.size < 128 { (ts.orm.clone(), ts.size) } else { (material::half(&ts.orm, ts.size), ts.size / 2) };
                    let o = add_img(&orm_px, orm_size, q, true, crate::ktx2::Map::Data);
                    // normal map at half size unless quality is high (>= 90) or lossless
                    let n = if q == 0 || q >= 90 || ts.size < 128 {
                        add_img(&ts.normal, ts.size, if q == 0 { 0 } else { q.saturating_sub(5) }, true, crate::ktx2::Map::Normal)
                    } else {
                        add_img(&material::renorm(&material::half(&ts.normal, ts.size)), ts.size / 2, q, true, crate::ktx2::Map::Normal)
                    };
                    pbr = json!({
                        "baseColorFactor": [base[0], base[1], base[2], m.opacity],
                        "metallicFactor": 1.0,
                        "roughnessFactor": 1.0,
                        "baseColorTexture": {"index": a},
                        "metallicRoughnessTexture": {"index": o},
                    });
                    jm["normalTexture"] = json!({"index": n, "scale": 1.0});
                    jm["occlusionTexture"] = json!({"index": o, "strength": 1.0});
                }
                jm["pbrMetallicRoughness"] = pbr;
                let e = m.emissive();
                let emax = e[0].max(e[1]).max(e[2]);
                if emax > 0.0 {
                    let f = if emax > 1.0 { emax } else { 1.0 };
                    jm["emissiveFactor"] = json!([e[0] / f, e[1] / f, e[2] / f]);
                    if f > 1.0 {
                        add_ext(&mut jm, "KHR_materials_emissive_strength", json!({"emissiveStrength": f}));
                    }
                }
                let glass = matches!(m.kind, Kind::Glass);
                // phones: plain see-through blending (light through glass costs a second pass)
                if glass && scene.flat == 0 {
                    // real glass for viewers that support it: light passes through and refracts.
                    let tr = ((1.0 - m.opacity) / 0.85).clamp(0.0, 1.0);
                    add_ext(&mut jm, "KHR_materials_transmission", json!({"transmissionFactor": tr}));
                    add_ext(&mut jm, "KHR_materials_ior", json!({"ior": 1.5}));
                }
                if glass && web && scene.flat == 0 {
                    // three.js: opaque + transmission draws see-through glass with reflections
                    jm["pbrMetallicRoughness"]["baseColorFactor"][3] = json!(1.0);
                    jm["doubleSided"] = json!(true);
                } else if m.is_transparent() {
                    // Godot ignores transmission and uses alpha blending
                    jm["alphaMode"] = json!("BLEND");
                    jm["doubleSided"] = json!(true);
                }
                gl_mats.push(jm);
                used_names.push(m.name.clone());
                mat_map.insert(mi, gl_mats.len() - 1);
                gl_mats.len() - 1
            };
            // vertices (dedup)
            let tile = if mi != PALETTE && m.has_texture() { m.size } else { 1.0 };
            let mut map: HashMap<[i64; 9], u32> = HashMap::new();
            let (mut pos, mut nor, mut uvs, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::<u32>::new());
            let mut cols: Vec<u8> = Vec::new();
            let mut dirty = false;
            let (mut plo, mut phi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
            let mut tan_acc: Vec<(V3, V3)> = Vec::new();
            for t in &tris {
                // drop slivers that collapse once positions are stored as 32-bit floats
                let f = |v: &Vertex| v3(v.p.x as f32 as f64, v.p.y as f32 as f64, v.p.z as f32 as f64);
                let (fa, fb, fc) = (f(&t.v[0]), f(&t.v[1]), f(&t.v[2]));
                let longest = (fb - fa).len().max((fc - fa).len()).max((fc - fb).len());
                if (fb - fa).cross(fc - fa).len() < 1e-11 + 1e-5 * longest * longest {
                    continue;
                }
                // per-triangle tangent (dP/du) and image-up bitangent (-dP/dv)
                let tuv: Vec<[f64; 2]> = if mi == PALETTE { vec![pal.uv(t.mat.unwrap_or(default_idx)); 3] } else { (0..3).map(|k| t.tex_uv(k, tile)).collect() };
                let e1 = t.v[1].p - t.v[0].p;
                let e2 = t.v[2].p - t.v[0].p;
                let (du1, dv1, du2, dv2) = (tuv[1][0] - tuv[0][0], tuv[1][1] - tuv[0][1], tuv[2][0] - tuv[0][0], tuv[2][1] - tuv[0][1]);
                let det = du1 * dv2 - du2 * dv1;
                let (ft, fb) = if det.abs() > 1e-14 {
                    let r = 1.0 / det;
                    ((e1 * dv2 - e2 * dv1) * r, -((e2 * du1 - e1 * du2) * r))
                } else {
                    (V3::ZERO, V3::ZERO)
                };
                for (vk, v) in t.v.iter().enumerate() {
                    let uv = tuv[vk];
                    let key = [
                        (v.p.x * 1e5).round() as i64,
                        (v.p.y * 1e5).round() as i64,
                        (v.p.z * 1e5).round() as i64,
                        (v.n.x * 1e3).round() as i64,
                        (v.n.y * 1e3).round() as i64,
                        (v.n.z * 1e3).round() as i64,
                        if textured { (uv[0] * 1e4).round() as i64 } else { 0 },
                        if textured { (uv[1] * 1e4).round() as i64 } else { 0 },
                        (v.ao * 255.0).round() as i64,
                    ];
                    let id = *map.entry(key).or_insert_with(|| {
                        let p = [v.p.x as f32, v.p.y as f32, v.p.z as f32];
                        for k in 0..3 {
                            plo[k] = plo[k].min(p[k]);
                            phi[k] = phi[k].max(p[k]);
                        }
                        pos.extend_from_slice(&p);
                        nor.extend_from_slice(&[v.n.x as f32, v.n.y as f32, v.n.z as f32]);
                        uvs.extend_from_slice(&[uv[0] as f32, uv[1] as f32]);
                        let c = (v.ao.clamp(0.0, 1.0) * 255.0).round() as u8;
                        if c < 254 {
                            dirty = true;
                        }
                        cols.extend_from_slice(&[c, c, c, 255]);
                        tan_acc.push((V3::ZERO, V3::ZERO));
                        (pos.len() / 3 - 1) as u32
                    });
                    let ta = &mut tan_acc[id as usize];
                    ta.0 = ta.0 + ft;
                    ta.1 = ta.1 + fb;
                    idx.push(id);
                    lo = lo.min(v.p);
                    hi = hi.max(v.p);
                }
            }
            if idx.is_empty() {
                continue;
            }
            let nv = pos.len() / 3;
            tri_count += idx.len() / 3;
            vert_count += nv;
            let tans = if mi != PALETTE && textured && scene.tangents {
                let mut tans: Vec<f32> = Vec::with_capacity(nv * 4);
                for (k, (tt, bb)) in tan_acc.iter().enumerate() {
                    let n = v3(nor[k * 3] as f64, nor[k * 3 + 1] as f64, nor[k * 3 + 2] as f64);
                    let mut t = *tt - n * n.dot(*tt);
                    if t.len() < 1e-9 {
                        t = if n.x.abs() < 0.9 { v3(1., 0., 0.) } else { v3(0., 1., 0.) };
                        t = t - n * n.dot(t);
                    }
                    let t = t.norm();
                    let wsign = if n.cross(t).dot(*bb) < 0.0 { -1.0 } else { 1.0 };
                    tans.extend_from_slice(&[t.x as f32, t.y as f32, t.z as f32, wsign]);
                }
                Some(tans)
            } else {
                None
            };
            prims.push(Prim { node, gm, textured, pos, nor, uvs, cols, dirty, tans, idx, plo, phi });
            any = true;
        }
        if any {
            node_names.push(name.clone());
            node_group.push(*si);
            node_joint.push(joint);
            node_tris.push(tri_count - tris_before);
            if *pid != u32::MAX {
                node_of_part.insert(*pid, node_names.len() - 1);
            }
        }
    }

    // web: texture coordinates are stored as 16-bit fractions of each material's range,
    // and KHR_texture_transform maps them back
    let mut uv_range: HashMap<usize, ([f32; 2], [f32; 2])> = HashMap::new();
    if web {
        for p in prims.iter().filter(|p| p.textured) {
            let e = uv_range.entry(p.gm).or_insert(([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]));
            for uv in p.uvs.chunks(2) {
                for k in 0..2 {
                    e.0[k] = e.0[k].min(uv[k]);
                    e.1[k] = e.1[k].max(uv[k]);
                }
            }
        }
        for (&gm, (ulo, uhi)) in uv_range.iter_mut() {
            for k in 0..2 {
                if uhi[k] - ulo[k] < 1e-6 {
                    uhi[k] = ulo[k] + 1e-6;
                }
            }
            let tt = json!({"offset": [ulo[0], ulo[1]], "scale": [uhi[0] - ulo[0], uhi[1] - ulo[1]]});
            let jm = &mut gl_mats[gm];
            for path in [&["pbrMetallicRoughness", "baseColorTexture"][..], &["pbrMetallicRoughness", "metallicRoughnessTexture"], &["normalTexture"], &["occlusionTexture"], &["emissiveTexture"]] {
                if jm.pointer(&format!("/{}", path.join("/"))).is_none() {
                    continue;
                }
                let mut t = &mut *jm;
                for k in path {
                    t = &mut t[*k];
                }
                if t.is_object() {
                    add_ext(t, "KHR_texture_transform", tt.clone());
                }
            }
        }
    }

    // pass 2: write buffers, one mesh + node per scene node
    let mut st = Streams::default();
    let mut node_q: Vec<M4> = Vec::new();
    for (ni, name) in node_names.iter().enumerate() {
        let mine: Vec<&Prim> = prims.iter().filter(|p| p.node == ni).collect();
        // web: positions as 16-bit integers; the node's translation and uniform scale
        // turn them back into meters (KHR_mesh_quantization)
        let (mut nlo, mut nhi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in &mine {
            for k in 0..3 {
                nlo[k] = nlo[k].min(p.plo[k]);
                nhi[k] = nhi[k].max(p.phi[k]);
            }
        }
        let ext = (0..3).map(|k| nhi[k] - nlo[k]).fold(0.0f32, f32::max);
        let qs = if ext > 0.0 { ext as f64 / 65535.0 } else { 1.0 };
        let mut jprims = Vec::new();
        for p in mine {
            let nv = p.pos.len() / 3;
            let mut attrs = json!({});
            if web {
                let mut raw = Vec::with_capacity(nv * 8);
                let (mut qlo, mut qhi) = ([u16::MAX; 3], [0u16; 3]);
                for v in p.pos.chunks(3) {
                    for k in 0..3 {
                        let q = (((v[k] - nlo[k]) as f64 / qs).round()).clamp(0.0, 65535.0) as u16;
                        qlo[k] = qlo[k].min(q);
                        qhi[k] = qhi[k].max(q);
                        raw.extend_from_slice(&q.to_le_bytes());
                    }
                    raw.extend_from_slice(&[0, 0]);
                }
                let off = st.put("pos", 8, &raw, accessors.len());
                accessors.push(json!({"byteOffset": off, "componentType": 5123, "count": nv, "type": "VEC3", "min": qlo, "max": qhi}));
                attrs["POSITION"] = json!(accessors.len() - 1);
                let sn = |x: f32| (x.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8;
                let raw: Vec<u8> = p.nor.chunks(3).flat_map(|n| [sn(n[0]), sn(n[1]), sn(n[2]), 0]).collect();
                let off = st.put("nor", 4, &raw, accessors.len());
                accessors.push(json!({"byteOffset": off, "componentType": 5120, "normalized": true, "count": nv, "type": "VEC3"}));
                attrs["NORMAL"] = json!(accessors.len() - 1);
                if p.textured {
                    let (ulo, uhi) = uv_range[&p.gm];
                    let raw: Vec<u8> = p
                        .uvs
                        .chunks(2)
                        .flat_map(|uv| {
                            let q = |k: usize| ((((uv[k] - ulo[k]) / (uhi[k] - ulo[k])) as f64 * 65535.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes();
                            let (a, b) = (q(0), q(1));
                            [a[0], a[1], b[0], b[1]]
                        })
                        .collect();
                    let off = st.put("uv", 4, &raw, accessors.len());
                    accessors.push(json!({"byteOffset": off, "componentType": 5123, "normalized": true, "count": nv, "type": "VEC2"}));
                    attrs["TEXCOORD_0"] = json!(accessors.len() - 1);
                }
                if let Some(t) = &p.tans {
                    let raw: Vec<u8> = t.iter().map(|&x| sn(x)).collect();
                    let off = st.put("tan", 4, &raw, accessors.len());
                    accessors.push(json!({"byteOffset": off, "componentType": 5120, "normalized": true, "count": nv, "type": "VEC4"}));
                    attrs["TANGENT"] = json!(accessors.len() - 1);
                }
            } else {
                let off = st.put("pos", 12, &f32s(&p.pos), accessors.len());
                accessors.push(json!({"byteOffset": off, "componentType": 5126, "count": nv, "type": "VEC3", "min": p.plo, "max": p.phi}));
                attrs["POSITION"] = json!(accessors.len() - 1);
                let off = st.put("nor", 12, &f32s(&p.nor), accessors.len());
                accessors.push(json!({"byteOffset": off, "componentType": 5126, "count": nv, "type": "VEC3"}));
                attrs["NORMAL"] = json!(accessors.len() - 1);
                if p.textured {
                    let off = st.put("uv", 8, &f32s(&p.uvs), accessors.len());
                    accessors.push(json!({"byteOffset": off, "componentType": 5126, "count": nv, "type": "VEC2"}));
                    attrs["TEXCOORD_0"] = json!(accessors.len() - 1);
                }
                if let Some(t) = &p.tans {
                    let off = st.put("tan", 16, &f32s(t), accessors.len());
                    accessors.push(json!({"byteOffset": off, "componentType": 5126, "count": nv, "type": "VEC4"}));
                    attrs["TANGENT"] = json!(accessors.len() - 1);
                }
            }
            if p.dirty {
                let off = st.put("col", 4, &p.cols, accessors.len());
                accessors.push(json!({"byteOffset": off, "componentType": 5121, "normalized": true, "count": nv, "type": "VEC4"}));
                attrs["COLOR_0"] = json!(accessors.len() - 1);
            }
            let wide = nv >= 65536;
            let off = st.put_idx(wide, &p.idx, accessors.len());
            accessors.push(json!({"byteOffset": off, "componentType": if wide { 5125 } else { 5123 }, "count": p.idx.len(), "type": "SCALAR"}));
            jprims.push(json!({"attributes": attrs, "indices": accessors.len() - 1, "material": p.gm, "mode": 4}));
        }
        meshes.push(json!({"name": name, "primitives": jprims}));
        let mut node = json!({"name": name, "mesh": meshes.len() - 1});
        if web {
            node["translation"] = json!([nlo[0], nlo[1], nlo[2]]);
            node["scale"] = json!([qs, qs, qs]);
            node_q.push(M4::translate(v3(nlo[0] as f64, nlo[1] as f64, nlo[2] as f64)).mul(M4::scale(v3(qs, qs, qs))));
        } else {
            node_q.push(M4::identity());
        }
        nodes.push(node);
    }
    st.write(&mut w, &mut accessors);
    // copies reuse the source part's mesh with their own transform
    let mut shared_tris = 0;
    for (name, si, sn, m) in &inst_nodes {
        let t = m.mul(node_q[*sn]);
        let r = &t.m;
        let mat = [r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2], r[2][2], 0.0, r[0][3], r[1][3], r[2][3], 1.0];
        let id = M4::identity().m;
        let still = !own.is_empty() && (0..3).all(|a| (0..4).all(|b| (r[a][b] - id[a][b]).abs() < 1e-9));
        nodes.push(if still { json!({"name": name, "mesh": *sn}) } else { json!({"name": name, "mesh": *sn, "matrix": mat}) });
        node_group.push(*si);
        shared_tris += node_tris[*sn];
    }
    // one node per moving part, at its pivot, holding its meshes and the joints it carries
    node_joint.extend(inst_joint);
    let mut joint_node: Vec<Option<usize>> = vec![None; scene.joints.len()];
    let parents = crate::motion::parents(scene);
    let mut top: Vec<usize> = (0..node_group.len()).filter(|&k| node_joint[k].is_none()).collect();
    for (j, jt) in scene.joints.iter().enumerate() {
        let mut kids: Vec<usize> = (0..node_joint.len()).filter(|&k| node_joint[k] == Some(j)).collect();
        kids.extend((0..j).filter(|&k| parents[k] == Some(j)).filter_map(|k| joint_node[k]));
        let Some(&first) = kids.first() else { continue };
        let t = jt.at - pivot(parents[j]);
        let group = node_group[first];
        nodes.push(json!({"name": joint_names[j], "translation": [t.x, t.y, t.z], "children": kids, "extras": crate::motion::extras(jt)}));
        joint_node[j] = Some(nodes.len() - 1);
        node_group.push(group);
        // its place in node_joint: not a mesh of any joint
        node_joint.push(None);
        if parents[j].is_none() {
            top.push(nodes.len() - 1);
        }
    }
    let animations = animations(scene, &joint_node, &parents, &mut w, &mut accessors);
    let mut children: Vec<usize> = Vec::new();
    for (si, (gname, _)) in scene.nodes.iter().enumerate() {
        let mine: Vec<usize> = top.iter().copied().filter(|&k| node_group[k] == si).collect();
        if (if own.is_empty() { split_groups[si] } else { mine.len() > 1 }) && !mine.is_empty() {
            nodes.push(json!({"name": gname, "children": mine}));
            children.push(nodes.len() - 1);
        } else {
            children.extend(mine);
        }
    }
    nodes.push(json!({"name": scene.name, "children": children}));
    let root = nodes.len() - 1;
    let mut bin = w.bin;
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": format!("meshora {}", env!("CARGO_PKG_VERSION"))},
        "scene": 0,
        "scenes": [{"name": scene.name, "nodes": [root]}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": gl_mats,
        "accessors": accessors,
        "bufferViews": bin.views,
        "buffers": [{"byteLength": 0}],
    });
    if !animations.is_empty() {
        doc["animations"] = json!(animations);
    }
    if !gl_tex.is_empty() {
        doc["textures"] = json!(gl_tex);
        doc["images"] = json!(gl_img);
        doc["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}]);
        if !pal.cell.is_empty() {
            doc["samplers"].as_array_mut().unwrap().push(json!({"magFilter": 9728, "minFilter": 9728, "wrapS": 33071, "wrapT": 33071}));
        }
    }
    let mut used = Vec::new();
    collect_ext(&doc, &mut used);
    let mut required = Vec::new();
    if web {
        used.push("KHR_mesh_quantization".into());
        required.push("KHR_mesh_quantization".to_string());
        if used.iter().any(|e| e == "KHR_texture_transform") {
            required.push("KHR_texture_transform".into());
        }
        if w.meshopt {
            required.push("EXT_meshopt_compression".into());
        }
    }
    if used.iter().any(|e| e == "KHR_texture_basisu") {
        required.push("KHR_texture_basisu".into());
    }
    if !used.is_empty() {
        used.sort();
        doc["extensionsUsed"] = json!(used);
    }
    if !required.is_empty() {
        required.sort();
        doc["extensionsRequired"] = json!(required);
    }
    while bin.data.len() % 4 != 0 {
        bin.data.push(0);
    }
    doc["buffers"] = json!([{"byteLength": bin.data.len()}]);
    if w.meshopt {
        doc["buffers"].as_array_mut().unwrap().push(json!({"byteLength": w.fallback, "extensions": {"EXT_meshopt_compression": {"fallback": true}}}));
    }
    round_floats(&mut doc);
    let mut js = serde_json::to_vec(&doc).unwrap();

    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.data.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin.data);
    let draws = (0..node_names.len()).map(|n| prims.iter().filter(|p| p.node == n).count() * (1 + inst_nodes.iter().filter(|x| x.2 == n).count())).sum();
    let stats = Stats { draws, triangles: tri_count + shared_tris, stored_triangles: tri_count, copies: inst_nodes.len(), vertices: vert_count, bounds: scene_bounds(scene), materials: used_names, bytes: out.len() };
    (out, stats)
}

// ------------------------------------------------------------------ import

fn read_accessor_f32(doc: &J, bin: &[u8], idx: usize, comps: usize) -> Result<Vec<f32>, String> {
    let acc = &doc["accessors"][idx];
    let count = acc["count"].as_u64().ok_or("accessor count")? as usize;
    let ct = acc["componentType"].as_u64().unwrap_or(5126);
    let bv = &doc["bufferViews"][acc["bufferView"].as_u64().ok_or("sparse accessors not supported")? as usize];
    let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let csize = match ct {
        5126 => 4,
        5123 | 5122 => 2,
        _ => 1,
    };
    let stride = bv["byteStride"].as_u64().map(|s| s as usize).unwrap_or(csize * comps);
    let norm = acc["normalized"].as_bool().unwrap_or(false);
    let mut out = Vec::with_capacity(count * comps);
    for i in 0..count {
        for c in 0..comps {
            let o = off + i * stride + c * csize;
            let v = match ct {
                5126 => f32::from_le_bytes(bin[o..o + 4].try_into().unwrap()),
                5123 => {
                    let x = u16::from_le_bytes(bin[o..o + 2].try_into().unwrap()) as f32;
                    if norm { x / 65535.0 } else { x }
                }
                5121 => {
                    let x = bin[o] as f32;
                    if norm { x / 255.0 } else { x }
                }
                5122 => {
                    let x = i16::from_le_bytes(bin[o..o + 2].try_into().unwrap()) as f32;
                    if norm { (x / 32767.0).max(-1.0) } else { x }
                }
                5120 => {
                    let x = bin[o] as i8 as f32;
                    if norm { (x / 127.0).max(-1.0) } else { x }
                }
                _ => return Err(format!("unsupported component type {ct}")),
            };
            out.push(v);
        }
    }
    Ok(out)
}

fn read_indices(doc: &J, bin: &[u8], idx: usize) -> Result<Vec<u32>, String> {
    let acc = &doc["accessors"][idx];
    let count = acc["count"].as_u64().ok_or("count")? as usize;
    let ct = acc["componentType"].as_u64().unwrap_or(5125);
    let bv = &doc["bufferViews"][acc["bufferView"].as_u64().ok_or("bufferView")? as usize];
    let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(match ct {
            5125 => u32::from_le_bytes(bin[off + i * 4..off + i * 4 + 4].try_into().unwrap()),
            5123 => u16::from_le_bytes(bin[off + i * 2..off + i * 2 + 2].try_into().unwrap()) as u32,
            _ => bin[off + i] as u32,
        });
    }
    Ok(out)
}

fn node_matrix(n: &J) -> M4 {
    if let Some(m) = n["matrix"].as_array() {
        let f: Vec<f64> = m.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
        // column-major 4x4
        return M4 { m: [[f[0], f[4], f[8], f[12]], [f[1], f[5], f[9], f[13]], [f[2], f[6], f[10], f[14]]] };
    }
    let g = |k: &str, d: Vec<f64>| -> Vec<f64> { n[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or(d) };
    let t = g("translation", vec![0., 0., 0.]);
    let r = g("rotation", vec![0., 0., 0., 1.]);
    let s = g("scale", vec![1., 1., 1.]);
    let (x, y, z, w) = (r[0], r[1], r[2], r[3]);
    let rm = M4 {
        m: [
            [1. - 2. * (y * y + z * z), 2. * (x * y - z * w), 2. * (x * z + y * w), 0.],
            [2. * (x * y + z * w), 1. - 2. * (x * x + z * z), 2. * (y * z - x * w), 0.],
            [2. * (x * z - y * w), 2. * (y * z + x * w), 1. - 2. * (x * x + y * y), 0.],
        ],
    };
    M4::scale(v3(s[0], s[1], s[2])).then(rm).then(M4::translate(v3(t[0], t[1], t[2])))
}

pub fn import(bytes: &[u8]) -> Result<Scene, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("not a .glb file".into());
    }
    let jlen = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut doc: J = serde_json::from_slice(&bytes[20..20 + jlen]).map_err(|e| e.to_string())?;
    let bstart = 20 + jlen;
    let raw: &[u8] = if bytes.len() > bstart + 8 { &bytes[bstart + 8..] } else { &[] };
    // EXT_meshopt_compression: decode compressed views and append them to a copy of the buffer
    let mut owned: Vec<u8> = Vec::new();
    let has_meshopt = doc["bufferViews"].as_array().map(|a| a.iter().any(|v| v["extensions"]["EXT_meshopt_compression"].is_object())).unwrap_or(false);
    if has_meshopt {
        owned = raw.to_vec();
        let n = doc["bufferViews"].as_array().map(|a| a.len()).unwrap_or(0);
        for i in 0..n {
            let e = doc["bufferViews"][i]["extensions"]["EXT_meshopt_compression"].clone();
            if !e.is_object() {
                continue;
            }
            if e["filter"].as_str().map(|f| f != "NONE").unwrap_or(false) {
                return Err("meshopt filters are not supported".into());
            }
            let off = e["byteOffset"].as_u64().unwrap_or(0) as usize;
            let len = e["byteLength"].as_u64().ok_or("meshopt byteLength")? as usize;
            let count = e["count"].as_u64().ok_or("meshopt count")? as usize;
            let stride = e["byteStride"].as_u64().ok_or("meshopt byteStride")? as usize;
            let src = raw.get(off..off + len).ok_or("meshopt data outside the buffer")?;
            let data = match e["mode"].as_str().unwrap_or("") {
                "ATTRIBUTES" => crate::meshopt::decode_vertices(src, count, stride)?,
                "INDICES" => {
                    let idx = crate::meshopt::decode_indices(src, count)?;
                    if stride == 2 { idx.iter().flat_map(|&x| (x as u16).to_le_bytes()).collect() } else { idx.iter().flat_map(|&x| x.to_le_bytes()).collect() }
                }
                m => return Err(format!("meshopt mode {m} is not supported")),
            };
            while owned.len() % 4 != 0 {
                owned.push(0);
            }
            doc["bufferViews"][i]["byteOffset"] = json!(owned.len());
            owned.extend_from_slice(&data);
        }
    }
    let bin: &[u8] = if has_meshopt { &owned } else { raw };
    let mut materials = Vec::new();
    if let Some(ms) = doc["materials"].as_array() {
        for (i, m) in ms.iter().enumerate() {
            let mut mm = Material::preset("plain").unwrap();
            mm.name = m["name"].as_str().map(|s| s.to_string()).unwrap_or(format!("mat{i}"));
            let p = &m["pbrMetallicRoughness"];
            if let Some(c) = p["baseColorFactor"].as_array() {
                mm.color = [c[0].as_f64().unwrap_or(1.0), c[1].as_f64().unwrap_or(1.0), c[2].as_f64().unwrap_or(1.0)];
                mm.opacity = c.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0);
            } else {
                mm.color = [1.0, 1.0, 1.0];
            }
            mm.metal = p["metallicFactor"].as_f64().unwrap_or(1.0);
            mm.rough = p["roughnessFactor"].as_f64().unwrap_or(1.0);
            if let Some(e) = m["emissiveFactor"].as_array() {
                let ev: Vec<f64> = e.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
                let mx = ev.iter().cloned().fold(0.0, f64::max);
                if mx > 0.0 {
                    let s = m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"].as_f64().unwrap_or(1.0);
                    mm.kind = Kind::Emissive;
                    mm.color = [ev[0] / mx, ev[1] / mx, ev[2] / mx];
                    mm.glow = mx * s;
                }
            }
            materials.push(mm);
        }
    }
    let mut nodes_out = Vec::new();
    let scene_idx = doc["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<usize> = doc["scenes"][scene_idx]["nodes"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as usize).collect()).unwrap_or_default();
    let mut stack: Vec<(usize, M4)> = roots.into_iter().map(|r| (r, M4::identity())).collect();
    while let Some((ni, parent)) = stack.pop() {
        let n = &doc["nodes"][ni];
        let m = node_matrix(n).then(parent);
        if let Some(mi) = n["mesh"].as_u64() {
            let mut mesh = Mesh::new();
            for p in doc["meshes"][mi as usize]["primitives"].as_array().cloned().unwrap_or_default() {
                if p["mode"].as_u64().unwrap_or(4) != 4 {
                    continue;
                }
                let pa = p["attributes"]["POSITION"].as_u64().ok_or("no POSITION")? as usize;
                let pos = read_accessor_f32(&doc, bin, pa, 3)?;
                let nor = match p["attributes"]["NORMAL"].as_u64() {
                    Some(na) => Some(read_accessor_f32(&doc, bin, na as usize, 3)?),
                    None => None,
                };
                let nv = pos.len() / 3;
                let idx = match p["indices"].as_u64() {
                    Some(ia) => read_indices(&doc, bin, ia as usize)?,
                    None => (0..nv as u32).collect(),
                };
                let mat = p["material"].as_u64().map(|x| x as usize);
                let vert = |i: usize| -> Vertex {
                    let pp = v3(pos[i * 3] as f64, pos[i * 3 + 1] as f64, pos[i * 3 + 2] as f64);
                    let nn = nor.as_ref().map(|n| v3(n[i * 3] as f64, n[i * 3 + 1] as f64, n[i * 3 + 2] as f64)).unwrap_or(V3::ZERO);
                    Vertex::new(pp, nn)
                };
                for t in idx.chunks(3) {
                    if t.len() < 3 {
                        break;
                    }
                    let mut tri = Tri { v: [vert(t[0] as usize), vert(t[1] as usize), vert(t[2] as usize)], mat, wrap: [0.0; 2], part: 0, fine: 0.0, detail: 0.0 };
                    if nor.is_none() {
                        let f = tri.face_normal();
                        for v in tri.v.iter_mut() {
                            v.n = f;
                        }
                    }
                    if tri.area() > 0.0 {
                        mesh.tris.push(tri);
                    }
                }
            }
            nodes_out.push((n["name"].as_str().unwrap_or("mesh").to_string(), mesh.transformed(&m)));
        }
        if let Some(ch) = n["children"].as_array() {
            for c in ch {
                if let Some(c) = c.as_u64() {
                    stack.push((c as usize, m));
                }
            }
        }
    }
    Ok(Scene { name: "imported".into(), nodes: nodes_out, materials, texsize: 512, quality: 85, dirt: 0.0, tangents: false, web: false, meshopt: true, cull: false, lods: 0, phone: false, ktx2: false, flat: 0, merge: false, warnings: vec![], part_names: vec![String::new()], split: true, compact: 0.0, instances: Vec::new(), joints: Vec::new() })
}

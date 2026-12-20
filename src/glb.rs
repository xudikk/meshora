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
    pub triangles: usize,
    pub vertices: usize,
    pub bounds: (V3, V3),
    pub materials: Vec<String>,
    pub bytes: usize,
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

pub fn export(scene: &Scene, cache: &mut TexCache) -> (Vec<u8>, Stats) {
    let mats = material_table(scene);
    let default_idx = mats.len() - 1;
    let mut bin = Bin { data: Vec::new(), views: Vec::new() };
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

    for (name, mesh) in &scene.nodes {
        let mut groups: Vec<(usize, Vec<&Tri>)> = Vec::new();
        for t in &mesh.tris {
            let mi = t.mat.unwrap_or(default_idx);
            match groups.iter_mut().find(|(i, _)| *i == mi) {
                Some(g) => g.1.push(t),
                None => groups.push((mi, vec![t])),
            }
        }
        let mut prims = Vec::new();
        for (mi, tris) in groups {
            let m = &mats[mi];
            // material
            let gm = if let Some(&g) = mat_map.get(&mi) {
                g
            } else {
                let mut pbr = json!({
                    "baseColorFactor": [m.color[0], m.color[1], m.color[2], m.opacity],
                    "metallicFactor": m.metal,
                    "roughnessFactor": m.rough,
                });
                let mut jm = json!({"name": m.name});
                if m.has_texture() {
                    let ts = cache.get(mi, m, scene.texsize).clone();
                    let q = scene.quality;
                    let mut add_img = |data: &[[u8; 3]], size: usize, quality: u8, keep: bool| -> usize {
                        let (bytes, mime) = if q == 0 {
                            (material::png_rgb(data, size, size), "image/png")
                        } else {
                            (material::jpeg_rgb(data, size, size, quality, keep), "image/jpeg")
                        };
                        // identical maps (same pattern, other color) are stored once
                        if let Some(&t) = img_seen.get(&bytes) {
                            return t;
                        }
                        let bv = bin.push(&bytes, None);
                        gl_img.push(json!({"bufferView": bv, "mimeType": mime}));
                        gl_tex.push(json!({"sampler": 0, "source": gl_img.len() - 1}));
                        img_seen.insert(bytes, gl_tex.len() - 1);
                        gl_tex.len() - 1
                    };
                    // albedo full size; occlusion/roughness/metal at half size (smooth data);
                    // normal map full size, no chroma subsampling
                    let a = add_img(&ts.albedo, ts.size, q, false);
                    let (orm_px, orm_size) = if q == 0 || ts.size < 128 { (ts.orm.clone(), ts.size) } else { (material::half(&ts.orm, ts.size), ts.size / 2) };
                    let o = add_img(&orm_px, orm_size, q, true);
                    // normal map at half size unless quality is high (>= 90) or lossless
                    let n = if q == 0 || q >= 90 || ts.size < 128 {
                        add_img(&ts.normal, ts.size, if q == 0 { 0 } else { q.saturating_sub(5) }, true)
                    } else {
                        add_img(&material::renorm(&material::half(&ts.normal, ts.size)), ts.size / 2, q, true)
                    };
                    pbr = json!({
                        "baseColorFactor": [1.0, 1.0, 1.0, m.opacity],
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
                        jm["extensions"] = json!({"KHR_materials_emissive_strength": {"emissiveStrength": f}});
                    }
                }
                if m.is_transparent() {
                    jm["alphaMode"] = json!("BLEND");
                    jm["doubleSided"] = json!(true);
                }
                gl_mats.push(jm);
                used_names.push(m.name.clone());
                mat_map.insert(mi, gl_mats.len() - 1);
                gl_mats.len() - 1
            };
            // vertices (dedup)
            let tile = if m.has_texture() { m.size } else { 1.0 };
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
                let tuv: Vec<[f64; 2]> = (0..3).map(|k| t.tex_uv(k, tile)).collect();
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
                        if m.has_texture() { (uv[0] * 1e4).round() as i64 } else { 0 },
                        if m.has_texture() { (uv[1] * 1e4).round() as i64 } else { 0 },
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
            let nv = pos.len() / 3;
            tri_count += idx.len() / 3;
            vert_count += nv;
            let bp = bin.push(&f32s(&pos), Some(34962));
            accessors.push(json!({"bufferView": bp, "componentType": 5126, "count": nv, "type": "VEC3", "min": plo, "max": phi}));
            let ap = accessors.len() - 1;
            let bn = bin.push(&f32s(&nor), Some(34962));
            accessors.push(json!({"bufferView": bn, "componentType": 5126, "count": nv, "type": "VEC3"}));
            let an = accessors.len() - 1;
            let au = if m.has_texture() {
                let bu = bin.push(&f32s(&uvs), Some(34962));
                accessors.push(json!({"bufferView": bu, "componentType": 5126, "count": nv, "type": "VEC2"}));
                accessors.len() - 1
            } else {
                0
            };
            let (ibytes, ctype): (Vec<u8>, u32) = if nv < 65536 {
                (idx.iter().flat_map(|&i| (i as u16).to_le_bytes()).collect(), 5123)
            } else {
                (idx.iter().flat_map(|&i| i.to_le_bytes()).collect(), 5125)
            };
            let bi = bin.push(&ibytes, Some(34963));
            accessors.push(json!({"bufferView": bi, "componentType": ctype, "count": idx.len(), "type": "SCALAR"}));
            let ai = accessors.len() - 1;
            let mut attrs = json!({"POSITION": ap, "NORMAL": an});
            if dirty {
                let bc = bin.push(&cols, Some(34962));
                accessors.push(json!({"bufferView": bc, "componentType": 5121, "normalized": true, "count": nv, "type": "VEC4"}));
                attrs["COLOR_0"] = json!(accessors.len() - 1);
            }
            if m.has_texture() {
                attrs["TEXCOORD_0"] = json!(au);
            }
            if m.has_texture() && scene.tangents {
                let mut tans: Vec<f32> = Vec::with_capacity(nv * 4);
                for (k, (tt, bb)) in tan_acc.iter().enumerate() {
                    let n = v3(nor[k * 3] as f64, nor[k * 3 + 1] as f64, nor[k * 3 + 2] as f64);
                    let mut t = *tt - n * n.dot(*tt);
                    if t.len() < 1e-9 {
                        t = if n.x.abs() < 0.9 { v3(1., 0., 0.) } else { v3(0., 1., 0.) };
                        t = t - n * n.dot(t);
                    }
                    let t = t.norm();
                    let w = if n.cross(t).dot(*bb) < 0.0 { -1.0 } else { 1.0 };
                    tans.extend_from_slice(&[t.x as f32, t.y as f32, t.z as f32, w]);
                }
                let bt = bin.push(&f32s(&tans), Some(34962));
                accessors.push(json!({"bufferView": bt, "componentType": 5126, "count": nv, "type": "VEC4"}));
                attrs["TANGENT"] = json!(accessors.len() - 1);
            }
            prims.push(json!({"attributes": attrs, "indices": ai, "material": gm, "mode": 4}));
        }
        if prims.is_empty() {
            continue;
        }
        meshes.push(json!({"name": name, "primitives": prims}));
        nodes.push(json!({"name": name, "mesh": meshes.len() - 1}));
    }
    let children: Vec<usize> = (0..nodes.len()).collect();
    nodes.push(json!({"name": scene.name, "children": children}));
    let root = nodes.len() - 1;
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
    if !gl_tex.is_empty() {
        doc["textures"] = json!(gl_tex);
        doc["images"] = json!(gl_img);
        doc["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}]);
    }
    let uses_strength = doc["materials"].as_array().map(|a| a.iter().any(|m| m.get("extensions").is_some())).unwrap_or(false);
    if uses_strength {
        doc["extensionsUsed"] = json!(["KHR_materials_emissive_strength"]);
    }
    while bin.data.len() % 4 != 0 {
        bin.data.push(0);
    }
    doc["buffers"] = json!([{"byteLength": bin.data.len()}]);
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
    let stats = Stats { triangles: tri_count, vertices: vert_count, bounds: (lo, hi), materials: used_names, bytes: out.len() };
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
    let doc: J = serde_json::from_slice(&bytes[20..20 + jlen]).map_err(|e| e.to_string())?;
    let bstart = 20 + jlen;
    let bin: &[u8] = if bytes.len() > bstart + 8 { &bytes[bstart + 8..] } else { &[] };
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
                    let mut tri = Tri { v: [vert(t[0] as usize), vert(t[1] as usize), vert(t[2] as usize)], mat, wrap: [0.0; 2] };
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
    Ok(Scene { name: "imported".into(), nodes: nodes_out, materials, texsize: 512, quality: 85, dirt: 0.0, tangents: false, warnings: vec![] })
}

//! Baked dirt: short-range ambient occlusion per vertex (creases, joints, the floor)
//! plus a faint low-frequency colour unevenness, stored in each vertex's `ao` and
//! exported as COLOR_0. Clean CG furniture reads as fake mostly because nothing
//! darkens where parts meet; this restores that.
use crate::material::Material;
use crate::math::*;
use crate::mesh::Mesh;
use std::collections::HashMap;

struct Grid {
    lo: V3,
    cell: f64,
    cells: HashMap<(i32, i32, i32), Vec<u32>>,
    tris: Vec<[V3; 3]>,
    /// what carries each triangle (0 = stands still): only things that move together shade each other
    group: Vec<u32>,
}

impl Grid {
    fn key(&self, p: V3) -> (i32, i32, i32) {
        (((p.x - self.lo.x) / self.cell).floor() as i32, ((p.y - self.lo.y) / self.cell).floor() as i32, ((p.z - self.lo.z) / self.cell).floor() as i32)
    }
    fn build(tris: Vec<[V3; 3]>, group: Vec<u32>, lo: V3, cell: f64) -> Grid {
        let mut g = Grid { lo, cell, cells: HashMap::new(), tris: Vec::new(), group };
        for (i, t) in tris.iter().enumerate() {
            let a = t[0].min(t[1]).min(t[2]);
            let b = t[0].max(t[1]).max(t[2]);
            let (ka, kb) = (g.key(a), g.key(b));
            // giant triangles (floors) would fill many cells; cap the span
            if (kb.0 - ka.0) as i64 * (kb.1 - ka.1) as i64 * (kb.2 - ka.2) as i64 > 20000 {
                continue;
            }
            for x in ka.0..=kb.0 {
                for y in ka.1..=kb.1 {
                    for z in ka.2..=kb.2 {
                        g.cells.entry((x, y, z)).or_default().push(i as u32);
                    }
                }
            }
        }
        g.tris = tris;
        g
    }
    /// nearest hit distance along a short ray, if any
    fn hit(&self, o: V3, d: V3, max: f64, group: u32, stamp: &mut Vec<u32>, ray: u32) -> Option<f64> {
        let step = self.cell * 0.5;
        let mut best: Option<f64> = None;
        let mut s = 0.0;
        let mut last = (i32::MIN, 0, 0);
        while s <= max + step {
            let k = self.key(o + d * s);
            if k != last {
                last = k;
                if let Some(list) = self.cells.get(&k) {
                    for &ti in list {
                        if stamp[ti as usize] == ray {
                            continue;
                        }
                        stamp[ti as usize] = ray;
                        if self.group[ti as usize] != group {
                            continue;
                        }
                        if let Some(t) = intersect(o, d, &self.tris[ti as usize]) {
                            if t > 1e-5 && t <= max && best.map_or(true, |b| t < b) {
                                best = Some(t);
                            }
                        }
                    }
                }
            }
            if let Some(b) = best {
                if b < s - step {
                    break;
                }
            }
            s += step;
        }
        best
    }
}

fn intersect(o: V3, d: V3, t: &[V3; 3]) -> Option<f64> {
    let e1 = t[1] - t[0];
    let e2 = t[2] - t[0];
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(e2.dot(q) * inv)
}

fn hash(p: V3) -> u64 {
    let q = |x: f64| (x * 1e4).round() as i64 as u64;
    let mut h = q(p.x).wrapping_mul(0x9E3779B97F4A7C15) ^ q(p.y).wrapping_mul(0xC2B2AE3D27D4EB4F) ^ q(p.z).wrapping_mul(0x165667B19E3779F9);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58476D1CE4E5B9);
    h ^ (h >> 32)
}

/// Bake dirt into every vertex. `strength` 0..1. Glass and glowing parts stay clean
/// and do not cast dirt.
pub fn bake(nodes: &mut [(String, Mesh)], mats: &mut [Material], strength: f64) {
    bake_moving(nodes, mats, strength, &HashMap::new())
}

/// `bake` for a model with moving parts. `moving`: part -> (what carries it, from 1; does it
/// spin). A closed door leaves no shadow on the cabinet behind it, and a wheel no floor dirt.
pub fn bake_moving(nodes: &mut [(String, Mesh)], mats: &mut [Material], strength: f64, moving: &HashMap<u32, (u32, bool)>) {
    if strength <= 0.0 {
        return;
    }
    // textured, opaque, non-glowing materials can show worn (lighter) edges: their vertex
    // colour sits a little below 1 and the texture is lifted to compensate
    const BASE: f64 = 0.88;
    let wears: Vec<bool> = mats.iter().map(|m| m.has_texture() && !m.is_transparent() && m.emissive() == [0.0; 3]).collect();
    for (m, w) in mats.iter_mut().zip(&wears) {
        if *w {
            m.lift = 1.0 / BASE;
        }
    }
    let mats: &[Material] = mats;
    let wears_of = |m: Option<usize>| m.map(|i| wears.get(i).copied().unwrap_or(false)).unwrap_or(false);
    let clean = |m: Option<usize>| m.and_then(|i| mats.get(i)).map(|m| m.is_transparent() || m.emissive() != [0.0; 3]).unwrap_or(false);
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    let mut occ = Vec::new();
    let mut occ_group = Vec::new();
    let carrier = |part: u32| moving.get(&part).copied().unwrap_or((0, false));
    for (_, m) in nodes.iter() {
        for t in &m.tris {
            for v in &t.v {
                lo = lo.min(v.p);
                hi = hi.max(v.p);
            }
            if !(t.mat.and_then(|i| mats.get(i)).map(|m| m.is_transparent()).unwrap_or(false)) {
                occ.push([t.v[0].p, t.v[1].p, t.v[2].p]);
                occ_group.push(carrier(t.part).0);
            }
        }
    }
    if occ.is_empty() {
        return;
    }
    let diag = (hi - lo).len();
    // small parts (a gear, a bolt) get a short reach, furniture keeps 3-15 cm
    let reach = (diag * 0.06).clamp(0.03f64.min(diag * 0.08), 0.15);
    let grid = Grid::build(occ, occ_group, lo - v3(reach, reach, reach), (reach / 3.0).max(diag / 400.0));
    let floor = lo.y;

    // unique (position, normal) pairs
    let mut keys: crate::par::FastMap<[i64; 7], usize> = Default::default();
    let mut work: Vec<(V3, V3)> = Vec::new();
    let mut wear_ok: Vec<bool> = Vec::new();
    let mut carried: Vec<(u32, bool)> = Vec::new();
    let key = |p: V3, n: V3, part: u32| [carrier(part).0 as i64, (p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64, (n.x * 100.0).round() as i64, (n.y * 100.0).round() as i64, (n.z * 100.0).round() as i64];
    for (_, m) in nodes.iter() {
        for t in &m.tris {
            if clean(t.mat) {
                continue;
            }
            for v in &t.v {
                let k = key(v.p, v.n, t.part);
                if !keys.contains_key(&k) {
                    keys.insert(k, work.len());
                    work.push((v.p, v.n));
                    wear_ok.push(wears_of(t.mat));
                    carried.push(carrier(t.part));
                }
            }
        }
    }
    // convex curvature per vertex from its triangle edges: tight rounded edges score high
    let mut curv = vec![0.0f64; work.len()];
    for (_, m) in nodes.iter() {
        for t in &m.tris {
            if clean(t.mat) {
                continue;
            }
            for e in 0..3 {
                let (a, b) = (&t.v[e], &t.v[(e + 1) % 3]);
                let d = a.p - b.p;
                let l2 = d.dot(d);
                if l2 < 1e-12 {
                    continue;
                }
                let kappa = (a.n - b.n).dot(d) / l2;
                for (v, _) in [(a, 0), (b, 1)] {
                    if let Some(&i) = keys.get(&key(v.p, v.n, t.part)) {
                        curv[i] = curv[i].max(kappa);
                    }
                }
            }
        }
    }
    // fixed cosine-weighted directions (Fibonacci on the hemisphere)
    const N: usize = 20;
    let dirs: Vec<(f64, f64, f64)> = (0..N)
        .map(|i| {
            let r = ((i as f64 + 0.5) / N as f64).sqrt();
            let a = i as f64 * 2.399963229728653;
            (r * a.cos(), r * a.sin(), (1.0 - r * r).sqrt())
        })
        .collect();
    let mut out = vec![1.0f32; work.len()];
    let ntri = grid.tris.len();
    crate::par::chunks(&mut out, |first, ch| {
        let mut stamp = vec![u32::MAX; ntri];
        let mut ray: u32 = 0;
        for (k, o) in ch.iter_mut().enumerate() {
            let (p, n) = work[first + k];
            let (group, spins) = carried[first + k];
            let n = if n.len() < 1e-9 { v3(0., 1., 0.) } else { n.norm() };
            let h = hash(p);
            let rot = (h & 0xffff) as f64 / 65536.0 * std::f64::consts::TAU;
            let tx = if n.x.abs() < 0.9 { v3(1., 0., 0.) } else { v3(0., 1., 0.) };
            let t1 = (tx - n * n.dot(tx)).norm();
            let t2 = n.cross(t1);
            let (c, s) = (rot.cos(), rot.sin());
            let start = p + n * (reach * 0.01).max(1e-4);
            let mut blocked = 0.0;
            for &(x, y, z) in &dirs {
                let (xr, yr) = (x * c - y * s, x * s + y * c);
                let d = (t1 * xr + t2 * yr + n * z).norm();
                ray = ray.wrapping_add(1);
                if ray == u32::MAX {
                    stamp.iter_mut().for_each(|v| *v = u32::MAX);
                    ray = 0;
                }
                let mut dist = grid.hit(start, d, reach, group, &mut stamp, ray);
                if d.y < -1e-6 && !spins {
                    let tf = (floor - start.y) / d.y;
                    if tf >= 0.0 && tf <= reach && dist.map_or(true, |b| tf < b) {
                        dist = Some(tf);
                    }
                }
                if let Some(t) = dist {
                    blocked += 1.0 - 0.6 * (t / reach);
                }
            }
            let occl = blocked / N as f64;
            // faint large-scale unevenness so flat panels are not perfectly uniform
            let wob = ((p.x * 7.3 + p.z * 3.1).sin() * (p.y * 5.7 + p.x * 2.3).sin() + (p.z * 11.0 + p.y * 4.0).sin() * 0.5) * 0.02;
            let a = 1.0 - strength * (occl * 1.1).min(0.75) - strength * wob.abs();
            let i = first + k;
            let a = if wear_ok[i] {
                // patchy wear on exposed edges, never where the edge is tucked away
                let patch = 0.5 + 0.5 * ((p.x * 23.0 + p.y * 17.0).sin() * (p.z * 19.0 - p.x * 7.0).cos());
                let wear = smoothstep(25.0, 160.0, curv[i]) * smoothstep(0.25, 0.75, patch) * (1.0 - occl * 2.0).max(0.0);
                BASE * a + (1.0 - BASE) * (wear * (0.6 + strength)).min(1.0)
            } else {
                a
            };
            *o = a.clamp(0.2, 1.0) as f32;
        }
    });
    for (_, m) in nodes.iter_mut() {
        for t in m.tris.iter_mut() {
            if clean(t.mat) {
                continue;
            }
            for v in t.v.iter_mut() {
                if let Some(&i) = keys.get(&key(v.p, v.n, t.part)) {
                    v.ao = out[i];
                }
            }
        }
    }
}

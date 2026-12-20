//! Size optimisations that do not change how a model looks:
//! removing faces that are buried inside other parts, and simple LOD meshes.
use crate::material::Material;
use crate::math::*;
use crate::mesh::*;
use std::collections::HashMap;

fn weld_key(p: V3) -> [i64; 3] {
    [(p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64]
}

/// A closed, opaque piece of a node, used to decide whether a point is inside it.
struct Solid {
    node: usize,
    comp: usize,
    lo: V3,
    hi: V3,
    tris: Vec<[V3; 3]>,
    /// per axis: grid over the other two axes, triangle indices per cell
    grids: [Grid; 3],
}

struct Grid {
    n: usize,
    lo: [f64; 2],
    cell: [f64; 2],
    cells: Vec<Vec<u32>>,
}

fn other(a: usize) -> (usize, usize) {
    match a {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    }
}

fn comp(v: V3, k: usize) -> f64 {
    match k {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

impl Grid {
    fn build(tris: &[[V3; 3]], lo: V3, hi: V3, axis: usize) -> Grid {
        let (u, v) = other(axis);
        let n = ((tris.len() as f64).sqrt() as usize).clamp(1, 48);
        let glo = [comp(lo, u), comp(lo, v)];
        let cell = [((comp(hi, u) - glo[0]) / n as f64).max(1e-9), ((comp(hi, v) - glo[1]) / n as f64).max(1e-9)];
        let mut cells = vec![Vec::new(); n * n];
        for (i, t) in tris.iter().enumerate() {
            let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for p in t {
                a0 = a0.min(comp(*p, u));
                a1 = a1.max(comp(*p, u));
                b0 = b0.min(comp(*p, v));
                b1 = b1.max(comp(*p, v));
            }
            let ci = |x: f64, k: usize| (((x - glo[k]) / cell[k]).floor().max(0.0) as usize).min(n - 1);
            for y in ci(b0, 1)..=ci(b1, 1) {
                for x in ci(a0, 0)..=ci(a1, 0) {
                    cells[y * n + x].push(i as u32);
                }
            }
        }
        Grid { n, lo: glo, cell, cells }
    }
}

impl Solid {
    /// Ray parity along +axis. None when the ray grazes an edge (ambiguous).
    fn parity(&self, p: V3, axis: usize) -> Option<bool> {
        let (u, v) = other(axis);
        let g = &self.grids[axis];
        let (pu, pv, pa) = (comp(p, u), comp(p, v), comp(p, axis));
        let cx = ((pu - g.lo[0]) / g.cell[0]).floor();
        let cy = ((pv - g.lo[1]) / g.cell[1]).floor();
        if cx < 0.0 || cy < 0.0 || cx >= g.n as f64 || cy >= g.n as f64 {
            return Some(false);
        }
        let mut odd = false;
        for &ti in &g.cells[cy as usize * g.n + cx as usize] {
            let t = &self.tris[ti as usize];
            let (a, b, c) = (t[0], t[1], t[2]);
            let (au, av, bu, bv, cu, cv) = (comp(a, u), comp(a, v), comp(b, u), comp(b, v), comp(c, u), comp(c, v));
            let d = (bu - au) * (cv - av) - (cu - au) * (bv - av);
            if d.abs() < 1e-14 {
                continue; // edge-on to the ray
            }
            let w0 = ((bu - pu) * (cv - pv) - (cu - pu) * (bv - pv)) / d;
            let w1 = ((cu - pu) * (av - pv) - (au - pu) * (cv - pv)) / d;
            let w2 = 1.0 - w0 - w1;
            let e = 1e-7;
            if w0 < -e || w1 < -e || w2 < -e {
                continue;
            }
            if w0 < e || w1 < e || w2 < e {
                return None;
            }
            let ha = w0 * comp(a, axis) + w1 * comp(b, axis) + w2 * comp(c, axis);
            if (ha - pa).abs() < 1e-9 {
                return None;
            }
            if ha > pa {
                odd = !odd;
            }
        }
        Some(odd)
    }

    fn contains(&self, p: V3) -> bool {
        if p.x < self.lo.x || p.y < self.lo.y || p.z < self.lo.z || p.x > self.hi.x || p.y > self.hi.y || p.z > self.hi.z {
            return false;
        }
        let mut votes = 0;
        for a in 0..3 {
            match self.parity(p, a) {
                Some(true) => votes += 1,
                Some(false) => return false,
                None => {}
            }
        }
        votes >= 2
    }
}

/// Connected pieces of a mesh (by shared vertex positions): component id per triangle.
fn components(m: &Mesh) -> (Vec<usize>, usize) {
    let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    fn find(p: &mut Vec<usize>, mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let tv: Vec<[usize; 3]> = m
        .tris
        .iter()
        .map(|t| {
            let mut r = [0; 3];
            for k in 0..3 {
                let n = ids.len();
                r[k] = *ids.entry(weld_key(t.v[k].p)).or_insert_with(|| {
                    parent.push(n);
                    n
                });
            }
            r
        })
        .collect();
    for t in &tv {
        let a = find(&mut parent, t[0]);
        for &x in &t[1..] {
            let b = find(&mut parent, x);
            if a != b {
                parent[b] = a;
            }
        }
    }
    let mut remap: HashMap<usize, usize> = HashMap::new();
    let out: Vec<usize> = tv
        .iter()
        .map(|t| {
            let r = find(&mut parent, t[0]);
            let n = remap.len();
            *remap.entry(r).or_insert(n)
        })
        .collect();
    let n = remap.len();
    (out, n)
}

/// Remove triangles whose whole face is buried inside another closed, opaque part
/// (the back of a coin set into a counter, the underside of a top resting on a body).
/// Returns the number of triangles removed.
pub fn remove_hidden(nodes: &mut [(String, Mesh)], mats: &[Material]) -> usize {
    let opaque = |t: &Tri| t.mat.map(|i| mats.get(i).map(|m| !m.is_transparent()).unwrap_or(true)).unwrap_or(true);
    let mut solids: Vec<Solid> = Vec::new();
    let mut comp_of: Vec<Vec<usize>> = Vec::new();
    for (ni, (_, m)) in nodes.iter().enumerate() {
        let (cid, nc) = components(m);
        let mut by: Vec<Vec<usize>> = vec![Vec::new(); nc];
        for (ti, &c) in cid.iter().enumerate() {
            by[c].push(ti);
        }
        for (c, tis) in by.iter().enumerate() {
            if tis.len() < 4 || !tis.iter().all(|&i| opaque(&m.tris[i])) {
                continue;
            }
            // closed: every edge (welded) is used an even number of times
            let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
            for &i in tis {
                let t = &m.tris[i];
                for k in 0..3 {
                    let (a, b) = (weld_key(t.v[k].p), weld_key(t.v[(k + 1) % 3].p));
                    *edges.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
                }
            }
            if edges.values().any(|&n| n % 2 == 1) {
                continue;
            }
            let tris: Vec<[V3; 3]> = tis.iter().map(|&i| [m.tris[i].v[0].p, m.tris[i].v[1].p, m.tris[i].v[2].p]).collect();
            let mut lo = v3(f64::MAX, f64::MAX, f64::MAX);
            let mut hi = -lo;
            for t in &tris {
                for p in t {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
            }
            let grids = [Grid::build(&tris, lo, hi, 0), Grid::build(&tris, lo, hi, 1), Grid::build(&tris, lo, hi, 2)];
            solids.push(Solid { node: ni, comp: c, lo, hi, tris, grids });
        }
        comp_of.push(cid);
    }
    if solids.is_empty() {
        return 0;
    }
    let mut removed = 0;
    for (ni, (_, m)) in nodes.iter_mut().enumerate() {
        let cid = &comp_of[ni];
        let keep: Vec<bool> = m
            .tris
            .iter()
            .enumerate()
            .map(|(ti, t)| {
                let n = t.face_normal();
                if n.len() < 0.5 {
                    return true;
                }
                let eps = 4e-4;
                let jitter = v3(1.37e-6, 0.71e-6, 1.13e-6);
                // sample a lattice on the face, about one point per centimetre along the
                // longest edge, so a narrow visible strip between two covering parts is found
                let (pa, pb, pc) = (t.v[0].p, t.v[1].p, t.v[2].p);
                let longest = (pb - pa).len().max((pc - pa).len()).max((pc - pb).len());
                let k = ((longest / 0.01).ceil() as usize).clamp(2, 40);
                let mut pts = Vec::with_capacity((k + 1) * (k + 2) / 2);
                for i in 0..=k {
                    for j in 0..=(k - i) {
                        let (mut u, mut v) = (i as f64 / k as f64, j as f64 / k as f64);
                        let mut w = 1.0 - u - v;
                        // pull the samples slightly inside the triangle
                        u = u * 0.96 + 0.0133;
                        v = v * 0.96 + 0.0133;
                        w = w * 0.96 + 0.0134;
                        pts.push(pa * u + pb * v + pc * w);
                    }
                }
                let buried = pts.iter().all(|&p| {
                    let q = p + n * eps + jitter;
                    solids.iter().any(|s| !(s.node == ni && s.comp == cid[ti]) && s.contains(q))
                });
                !buried
            })
            .collect();
        let before = m.tris.len();
        let mut k = 0;
        m.tris.retain(|_| {
            k += 1;
            keep[k - 1]
        });
        removed += before - m.tris.len();
    }
    removed
}

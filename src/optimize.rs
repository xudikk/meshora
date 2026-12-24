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
    let mut ids: crate::par::FastMap<[i64; 3], usize> = Default::default();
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

/// Leave out loose pieces (connected by corners) whose bounding box is smaller than `size`.
pub fn drop_small(m: &mut Mesh, size: f64) {
    let (cid, nc) = components(m);
    let mut bb = vec![(v3(f64::MAX, f64::MAX, f64::MAX), v3(f64::MIN, f64::MIN, f64::MIN)); nc];
    for (t, &c) in m.tris.iter().zip(&cid) {
        for v in &t.v {
            bb[c].0 = bb[c].0.min(v.p);
            bb[c].1 = bb[c].1.max(v.p);
        }
    }
    let mut i = 0;
    m.tris.retain(|_| {
        i += 1;
        let (lo, hi) = bb[cid[i - 1]];
        (hi - lo).len() >= size
    });
}

/// `remove_hidden` for a model with moving parts: a face stays when only something that moves
/// separately covers it (the cabinet behind a closed door), because it shows once that opens.
pub fn remove_hidden_moving(nodes: &mut [(String, Mesh)], mats: &[Material], own: &HashMap<u32, usize>) -> usize {
    if own.is_empty() {
        return remove_hidden(nodes, mats);
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<(usize, Mesh)>> = Default::default();
    for (ni, (_, m)) in nodes.iter_mut().enumerate() {
        let tris = std::mem::take(&mut m.tris);
        for (j, g) in crate::motion::split_mesh(Mesh { tris, ..Mesh::new() }, own) {
            groups.entry(j.map_or(0, |j| j + 1)).or_default().push((ni, g));
        }
    }
    let mut removed = 0;
    for (_, g) in groups {
        let (at, mut sub): (Vec<usize>, Vec<(String, Mesh)>) = g.into_iter().map(|(ni, m)| (ni, (String::new(), m))).unzip();
        removed += remove_hidden(&mut sub, mats);
        for (ni, (_, m)) in at.into_iter().zip(sub) {
            nodes[ni].1.tris.extend(m.tris);
        }
    }
    removed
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

// ------------------------------------------------------------------ LOD

type Quadric = [f64; 10];

fn plane_quadric(n: V3, p: V3, w: f64) -> Quadric {
    let d = -n.dot(p);
    [n.x * n.x * w, n.x * n.y * w, n.x * n.z * w, n.x * d * w, n.y * n.y * w, n.y * n.z * w, n.y * d * w, n.z * n.z * w, n.z * d * w, d * d * w]
}

fn qadd(a: &mut Quadric, b: &Quadric) {
    for i in 0..10 {
        a[i] += b[i];
    }
}

fn qerr(q: &Quadric, p: V3) -> f64 {
    let (x, y, z) = (p.x, p.y, p.z);
    (q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x + q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y + q[7] * z * z + 2.0 * q[8] * z + q[9]).max(0.0)
}

#[derive(PartialEq)]
struct Cand(f64, usize, usize, u32, u32);
impl Eq for Cand {}
impl PartialOrd for Cand {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Cand {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal)
    }
}

/// Simplify a mesh to about `ratio` of its triangles by collapsing the edges whose
/// removal changes the surface least (quadric error), never moving the surface more
/// than `max_err` meters. Normals, texture coordinates and dirt stay with each corner.
pub fn simplify(m: &Mesh, ratio: f64, max_err: f64) -> Mesh {
    simplify_with(m, ratio, max_err, false)
}

/// `strict`: also refuse collapses that tilt a face more than about 35 degrees away from
/// the smooth normals it carries (keeps the shading of a compacted mesh unchanged).
pub fn simplify_with(m: &Mesh, ratio: f64, max_err: f64, strict: bool) -> Mesh {
    simplify_core(m, ratio, max_err, if strict { Some((0.55, 0.82)) } else { None }, None, true)
}

/// Like `simplify` (positions only: normals and texture coordinates are left for the caller
/// to recompute), but large meshes are first simplified in 8 fixed regions on separate
/// threads (vertices shared between regions stay put, so no cracks open), then once more
/// as a whole. Same result for any number of threads.
pub fn simplify_fast(m: &Mesh, ratio: f64, max_err: f64) -> Mesh {
    if m.tris.len() < 16000 {
        return simplify(m, ratio, max_err);
    }
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for t in &m.tris {
        for v in &t.v {
            lo = lo.min(v.p);
            hi = hi.max(v.p);
        }
    }
    let mid = (lo + hi) * 0.5;
    let tf = crate::par::Tick::now();
    let region = |t: &crate::mesh::Tri| {
        let c = (t.v[0].p + t.v[1].p + t.v[2].p) / 3.0;
        (c.x > mid.x) as usize | (((c.y > mid.y) as usize) << 1) | (((c.z > mid.z) as usize) << 2)
    };
    // a corner shared by triangles of two regions lies within 2/3 of an edge of a split
    // plane: pin every corner that close (pinning a few more only leaves them to the last pass)
    let mut edge = 0.0f64;
    for t in &m.tris {
        for k in 0..3 {
            edge = edge.max((t.v[k].p - t.v[(k + 1) % 3].p).len());
        }
    }
    let reach = edge * 0.7 + 1e-9;
    let pin = move |p: V3| (p.x - mid.x).abs() < reach || (p.y - mid.y).abs() < reach || (p.z - mid.z).abs() < reach;
    let mut work: Vec<(usize, Mesh)> = (0..8).map(|r| (r, Mesh::new())).collect();
    crate::par::chunks_n(&mut work, 1, |_, ch| {
        for (r, o) in ch.iter_mut() {
            let mut s = Mesh::new();
            s.tris = m.tris.iter().filter(|t| region(t) == *r).cloned().collect();
            if !s.tris.is_empty() {
                *o = simplify_core(&s, ratio * 1.6, max_err, None, Some(&pin), false);
            }
        }
    });
    let target = (m.tris.len() as f64 * ratio).ceil();
    let mut merged = Mesh::new();
    for (_, o) in work {
        merged.tris.extend(o.tris);
    }
    let r2 = (target / merged.tris.len().max(1) as f64).min(1.0);
    if std::env::var_os("MESHORA_DEBUG").is_some() {
        eprintln!("  simplify_fast: {} -> {} in regions, then -> {target} ({:.0} ms so far)", m.tris.len(), merged.tris.len(), tf.ms());
    }
    simplify_core(&merged, r2, max_err, None, None, false)
}

/// `attrs`: carry normals, texture coordinates and dirt over to moved corners (off when
/// the caller recomputes them, as blend does).
/// `tilt`: (smallest cosine between a carried corner normal and the new face, smallest
/// cosine a face may turn by); None = no limit.
fn simplify_core(m: &Mesh, ratio: f64, max_err: f64, tilt: Option<(f64, f64)>, lock: Option<&(dyn Fn(V3) -> bool + Sync)>, attrs: bool) -> Mesh {
    let tm = crate::par::Tick::now();
    let mut ids: crate::par::FastMap<[i64; 3], usize> = Default::default();
    let mut pos: Vec<V3> = Vec::new();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for t in &m.tris {
        let mut r = [0; 3];
        for k in 0..3 {
            let n = pos.len();
            r[k] = *ids.entry(weld_key(t.v[k].p)).or_insert(n);
            if r[k] == n {
                pos.push(t.v[k].p);
            }
        }
        tris.push(r);
    }
    let nv = pos.len();
    let pinned: Vec<bool> = match lock {
        Some(l) => pos.iter().map(|p| l(*p)).collect(),
        None => Vec::new(),
    };
    let orig = tris.clone();
    let mut alive = vec![true; tris.len()];
    let mut vt: Vec<Vec<usize>> = vec![Vec::new(); nv];
    let mut q: Vec<Quadric> = vec![[0.0; 10]; nv];
    for (ti, t) in tris.iter().enumerate() {
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            alive[ti] = false;
            continue;
        }
        let (a, b, c) = (pos[t[0]], pos[t[1]], pos[t[2]]);
        let cr = (b - a).cross(c - a);
        let area = cr.len() * 0.5;
        if area < 1e-14 {
            alive[ti] = false;
            continue;
        }
        // finer parts (.detail) count their error more, so lighter copies keep them longest
        let k = match m.tris[ti].detail {
            d if d > 0.0 && attrs => (d as f64).clamp(0.25, 4.0),
            _ => 1.0,
        };
        let pq = plane_quadric(cr.norm(), a, if tilt.is_none() { area * k * k } else { area });
        for &v in t {
            qadd(&mut q[v], &pq);
            vt[v].push(ti);
        }
    }
    // edges on a border or between materials keep their place: add a steep plane along them
    // (edge, triangle) pairs sorted by edge: each run is one edge and its triangles
    let mut et: Vec<((usize, usize), usize)> = Vec::with_capacity(tris.len() * 3);
    for (ti, t) in tris.iter().enumerate() {
        if !alive[ti] {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            et.push((if a < b { (a, b) } else { (b, a) }, ti));
        }
    }
    et.sort_unstable();
    let mut runs: Vec<((usize, usize), std::ops::Range<usize>)> = Vec::with_capacity(et.len() / 2 + 1);
    let mut i0 = 0;
    for i in 1..=et.len() {
        if i == et.len() || et[i].0 != et[i0].0 {
            runs.push((et[i0].0, i0..i));
            i0 = i;
        }
    }
    for ((a, b), rg) in &runs {
        let (a, b) = (*a, *b);
        let ts: Vec<usize> = et[rg.clone()].iter().map(|x| x.1).collect();
        let ts = &ts;
        let border = ts.len() == 1 || ts.iter().any(|&t| m.tris[t].mat != m.tris[ts[0]].mat);
        if !border {
            continue;
        }
        let t = tris[ts[0]];
        let n = (pos[t[1]] - pos[t[0]]).cross(pos[t[2]] - pos[t[0]]).norm();
        let e = pos[b] - pos[a];
        let side = e.cross(n).norm();
        if side.len() < 0.5 {
            continue;
        }
        let pq = plane_quadric(side, pos[a], e.dot(e) * 10.0);
        qadd(&mut q[a], &pq);
        qadd(&mut q[b], &pq);
    }
    let mut ver = vec![0u32; nv];
    let mut dead = vec![false; nv];
    let mut heap: std::collections::BinaryHeap<Cand>;
    let push = |heap: &mut std::collections::BinaryHeap<Cand>, q: &[Quadric], ver: &[u32], u: usize, v: usize| {
        let mut qq = q[u];
        qadd(&mut qq, &q[v]);
        heap.push(Cand(qerr(&qq, pos[v]), u, v, ver[u], ver[v]));
    };
    // sorted so equal costs always collapse in the same order (same script, same file)
    {
        let mut init: Vec<Cand> = Vec::with_capacity(runs.len() * 2);
        for ((a, b), _) in &runs {
            for (u, v) in [(*a, *b), (*b, *a)] {
                let mut qq = q[u];
                qadd(&mut qq, &q[v]);
                init.push(Cand(qerr(&qq, pos[v]), u, v, ver[u], ver[v]));
            }
        }
        heap = std::collections::BinaryHeap::from(init);
    }
    let t_setup = tm.ms();
    let mut live = alive.iter().filter(|&&a| a).count();
    let target = ((live as f64) * ratio).ceil() as usize;
    let max_cost = max_err * max_err;
    while live > target {
        let Some(Cand(cost, u, v, vu, vv)) = heap.pop() else { break };
        if dead[u] || dead[v] || ver[u] != vu || ver[v] != vv {
            continue;
        }
        if !pinned.is_empty() && pinned[u] {
            continue;
        }
        // very busy vertices make every later collapse slow and give slivers: skip
        if vt[u].len() + vt[v].len() > 40 {
            continue;
        }
        // the quadric is area weighted: compare against the error over the touched area
        let area: f64 = if cost <= 1e-300 { 1.0 } else { vt[u].iter().filter(|&&t| alive[t]).map(|&t| (pos[tris[t][1]] - pos[tris[t][0]]).cross(pos[tris[t][2]] - pos[tris[t][0]]).len() * 0.5).sum::<f64>().max(1e-12) };
        if cost / area > max_cost {
            continue;
        }
        // reject collapses that fold a triangle over
        let mut ok = true;
        for &t in &vt[u] {
            if !alive[t] || tris[t].contains(&v) {
                continue;
            }
            let tt = tris[t];
            let p = [pos[tt[0]], pos[tt[1]], pos[tt[2]]];
            let n0 = (p[1] - p[0]).cross(p[2] - p[0]);
            let rr = |x: usize| if x == u { pos[v] } else { pos[x] };
            let r = [rr(tt[0]), rr(tt[1]), rr(tt[2])];
            let n1 = (r[1] - r[0]).cross(r[2] - r[0]);
            if n1.len() < 1e-12 || n0.norm().dot(n1.norm()) < 0.3 {
                ok = false;
                break;
            }
            if let Some((cmin, fmin)) = tilt {
                let fnn = n1.norm();
                let ti = &m.tris[t];
                if (0..3).any(|k| ti.v[k].n.dot(fnn) < cmin) || n0.norm().dot(fnn) < fmin {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        dead[u] = true;
        let ut = std::mem::take(&mut vt[u]);
        for t in ut {
            if !alive[t] {
                continue;
            }
            if tris[t].contains(&v) {
                alive[t] = false;
                live -= 1;
                continue;
            }
            for x in tris[t].iter_mut() {
                if *x == u {
                    *x = v;
                }
            }
            vt[v].push(t);
        }
        vt[v].retain(|&t| alive[t]);
        let qu = q[u];
        qadd(&mut q[v], &qu);
        // only edges that touch v changed cost; older heap entries for v are now stale
        ver[v] += 1;
        let mut nb: Vec<usize> = vt[v].iter().flat_map(|&t| tris[t]).filter(|&x| x != v).collect();
        nb.sort();
        nb.dedup();
        for &w in &nb {
            push(&mut heap, &q, &ver, v, w);
            push(&mut heap, &q, &ver, w, v);
        }
    }
    if std::env::var_os("MESHORA_DEBUG").is_some() {
        eprintln!("  simplify: setup {t_setup:.0} ms, collapses {:.0} ms", tm.ms() - t_setup);
    }
    // corners that moved onto another vertex take that vertex's normal, dirt and texture
    // coordinate when they are close (so the exporter can share one vertex between them)
    if !attrs {
        let mut out = Mesh::new();
        out.tris = m.tris.iter().enumerate().filter(|(ti, _)| alive[*ti]).map(|(ti, t)| {
            let mut nt = t.clone();
            for k in 0..3 {
                nt.v[k].p = pos[tris[ti][k]];
            }
            nt
        }).collect();
        return out;
    }
    let mut home: Vec<Vec<crate::mesh::Vertex>> = vec![Vec::new(); nv];
    for (ti, t) in m.tris.iter().enumerate() {
        if !alive[ti] {
            continue;
        }
        for k in 0..3 {
            if tris[ti][k] == orig[ti][k] {
                let h = &mut home[orig[ti][k]];
                if !h.iter().any(|x: &crate::mesh::Vertex| x.n.dot(t.v[k].n) > 0.9999 && x.uv == t.v[k].uv) {
                    h.push(t.v[k]);
                }
            }
        }
    }
    // vertices whose corners all carry the same normal and texture coordinate (no seam, no crease)
    let mut seamless = vec![true; nv];
    let mut first: Vec<Option<crate::mesh::Vertex>> = vec![None; nv];
    for (ti, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            let o = orig[ti][k];
            match &first[o] {
                None => first[o] = Some(t.v[k]),
                Some(f) => {
                    if f.n.dot(t.v[k].n) < 0.9999 || (f.uv[0] - t.v[k].uv[0]).abs() > 1e-6 || (f.uv[1] - t.v[k].uv[1]).abs() > 1e-6 {
                        seamless[o] = false;
                    }
                }
            }
        }
    }
    let mut out = Mesh::new();
    for (ti, t) in m.tris.iter().enumerate() {
        if !alive[ti] {
            continue;
        }
        let mut nt = t.clone();
        for k in 0..3 {
            let (cur, o) = (tris[ti][k], orig[ti][k]);
            nt.v[k].p = pos[cur];
            if cur != o && seamless[o] && seamless[cur] && t.wrap == [0.0; 2] {
                if let Some(h) = first[cur] {
                    nt.v[k].n = h.n;
                    nt.v[k].uv = h.uv;
                    nt.v[k].ao = h.ao;
                    continue;
                }
            }
            if cur != o {
                // texture coordinate where the new point lies in the original triangle's
                // own mapping (exact for planar and box projection), so the pattern does not smear
                let uv_ex = extrapolate_uv(t, pos[cur]).unwrap_or(t.v[k].uv);
                nt.v[k].uv = uv_ex;
                let v = nt.v[k];
                if let Some(h) = home[cur].iter().max_by(|a, b| a.n.dot(v.n).partial_cmp(&b.n.dot(v.n)).unwrap_or(std::cmp::Ordering::Equal)) {
                    if h.n.dot(v.n) > 0.85 {
                        nt.v[k].n = h.n;
                        nt.v[k].ao = h.ao;
                        let du = ((h.uv[0] - uv_ex[0]).powi(2) + (h.uv[1] - uv_ex[1]).powi(2)).sqrt();
                        if du < 3e-3 {
                            nt.v[k].uv = h.uv;
                        }
                    }
                }
            }
        }
        if nt.area() > 1e-14 {
            out.tris.push(nt);
        }
    }
    out
}

/// Remove triangles that add no visible detail: flat areas keep few large triangles,
/// curved areas keep what their curve needs. Each named part is simplified on its own
/// and the surface moves at most about `factor` x 0.4 mm on a 30 cm part (factor 2 = default).
/// Returns how many triangles were removed.
pub fn compact(nodes: &mut [(String, Mesh)], factor: f64) -> usize {
    // compact = off, but shapes with their own .detail(low) are still thinned out
    let factor = if factor <= 0.0 && nodes.iter().any(|(_, m)| m.tris.iter().any(|t| t.detail > 0.0 && t.detail < 1.0)) {
        for t in nodes.iter_mut().flat_map(|(_, m)| m.tris.iter_mut()) {
            if t.detail == 0.0 || t.detail >= 1.0 {
                t.detail = f32::INFINITY;
            }
        }
        2.0
    } else {
        factor
    };
    if factor <= 0.0 {
        return 0;
    }
    let before: usize = nodes.iter().map(|(_, m)| m.tris.len()).sum();
    // small parts may move as much as a fraction of the whole model's size allows
    let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    for (_, m) in nodes.iter() {
        if !m.tris.is_empty() {
            let (a, b) = m.bounds();
            lo = lo.min(a);
            hi = hi.max(b);
        }
    }
    let model = if lo.x.is_finite() { (hi - lo).len() } else { 1.0 };
    // 0.9: 0.03% of the model (was 0.012%): small rounds (a caster, a 5 mm edge) need no
    // more bands than the whole model shows; about 30% fewer triangles, same look in full view
    let floor = (0.0003 * model).clamp(0.00005, 0.0008);
    crate::par::chunks(nodes, |_, ch| for (_, m) in ch.iter_mut() {
        let mut parts: Vec<((u32, u32), Mesh)> = Vec::new();
        for t in m.tris.drain(..) {
            let id = (t.part, t.detail.to_bits());
            match parts.iter_mut().find(|(p, _)| *p == id) {
                Some((_, pm)) => pm.tris.push(t),
                None => {
                    let mut pm = Mesh::new();
                    pm.tris.push(t);
                    parts.push((id, pm));
                }
            }
        }
        for (_, pm) in parts {
            if pm.tris.len() < 24 {
                m.tris.extend(pm.tris);
                continue;
            }
            let (lo, hi) = pm.bounds();
            let diag = (hi - lo).len();
            // .detail(...): this shape is kept finer or coarser than the rest
            let finer = match pm.tris[0].detail {
                d if d.is_infinite() => {
                    m.tris.extend(pm.tris);
                    continue;
                }
                d if d > 0.0 => d as f64,
                _ => 1.0,
            };
            let mut tol = factor / finer * (0.0013 * diag).clamp(floor, 0.0016);
            // fine surface detail (wrinkles) sets its own, smaller limit
            if let Some(fine) = pm.tris.iter().map(|t| t.fine).filter(|&f| f > 0.0).reduce(f32::min) {
                tol = tol.min(fine as f64 / finer);
            }
            let s = simplify_with(&pm, 0.0, tol, true);
            m.tris.extend(s.tris);
        }
    });
    let after: usize = nodes.iter().map(|(_, m)| m.tris.len()).sum();
    before.saturating_sub(after)
}

/// Texture coordinate of point `p` (projected onto the triangle's plane) under the
/// triangle's own linear mapping.
fn extrapolate_uv(t: &crate::mesh::Tri, p: V3) -> Option<[f64; 2]> {
    let (a, b, c) = (t.v[0].p, t.v[1].p, t.v[2].p);
    let (e1, e2, d) = (b - a, c - a, p - a);
    let (d11, d12, d22) = (e1.dot(e1), e1.dot(e2), e2.dot(e2));
    let den = d11 * d22 - d12 * d12;
    if den.abs() < 1e-20 {
        return None;
    }
    let (r1, r2) = (d.dot(e1), d.dot(e2));
    let s = (d22 * r1 - d12 * r2) / den;
    let w = (d11 * r2 - d12 * r1) / den;
    let uv = |i: usize| t.v[0].uv[i] + s * (t.v[1].uv[i] - t.v[0].uv[i]) + w * (t.v[2].uv[i] - t.v[0].uv[i]);
    Some([uv(0), uv(1)])
}

/// Find parts that are exact rotated / moved copies of an earlier part with the same name
/// (made by array or radial). The exporter writes such a copy as a second node that uses
/// the first part's mesh, so the file stores the shape once.
/// Returns (copy part, source part, transform from source to copy).
pub fn find_instances(nodes: &[(String, Mesh)], names: &[String]) -> Vec<(u32, u32, M4)> {
    // triangles of every part, in order; a part used in two nodes is never shared
    let mut parts: Vec<(u32, Vec<&Tri>)> = Vec::new();
    let mut owner: HashMap<u32, usize> = HashMap::new();
    let mut twice: std::collections::HashSet<u32> = Default::default();
    for (ni, (_, m)) in nodes.iter().enumerate() {
        for t in &m.tris {
            match owner.get(&t.part) {
                Some(&o) if o != ni => {
                    twice.insert(t.part);
                }
                Some(_) => {}
                None => {
                    owner.insert(t.part, ni);
                }
            }
            match parts.iter_mut().rev().find(|(p, _)| *p == t.part) {
                Some((_, v)) => v.push(t),
                None => parts.push((t.part, vec![t])),
            }
        }
    }
    parts.retain(|(p, ts)| *p != 0 && !twice.contains(p) && ts.len() >= 4);
    let mut out = Vec::new();
    let mut is_source: Vec<usize> = Vec::new();
    for i in 0..parts.len() {
        let (pid, ref ts) = parts[i];
        let name = names.get(pid as usize).map(|s| s.as_str()).unwrap_or("");
        let mut found = None;
        for &s in &is_source {
            let (sid, ref ss) = parts[s];
            if names.get(sid as usize).map(|x| x.as_str()).unwrap_or("") != name || ss.len() != ts.len() {
                continue;
            }
            if let Some(m) = rigid_match(ss, ts) {
                found = Some((sid, m));
                break;
            }
        }
        match found {
            Some((sid, m)) => out.push((pid, sid, m)),
            None => is_source.push(i),
        }
    }
    out
}

/// The rotation + translation that maps triangles `a` onto `b` exactly (same order,
/// materials, texture coordinates), if there is one.
fn rigid_match(a: &[&Tri], b: &[&Tri]) -> Option<M4> {
    let pa: Vec<V3> = a.iter().flat_map(|t| t.v.iter().map(|v| v.p)).collect();
    let pb: Vec<V3> = b.iter().flat_map(|t| t.v.iter().map(|v| v.p)).collect();
    let p0 = pa[0];
    let i1 = (0..pa.len()).max_by(|&x, &y| (pa[x] - p0).len().partial_cmp(&(pa[y] - p0).len()).unwrap())?;
    let e1 = pa[i1] - p0;
    let i2 = (0..pa.len()).max_by(|&x, &y| e1.cross(pa[x] - p0).len().partial_cmp(&e1.cross(pa[y] - p0).len()).unwrap())?;
    let e2 = pa[i2] - p0;
    let size = e1.len();
    if size < 1e-6 || e1.cross(e2).len() < 1e-4 * size * size {
        return None;
    }
    let frame = |o: V3, x: V3, y: V3| {
        let z = x.cross(y);
        M4 { m: [[x.x, y.x, z.x, o.x], [x.y, y.y, z.y, o.y], [x.z, y.z, z.z, o.z]] }
    };
    let fa = frame(p0, e1, e2);
    let fb = frame(pb[0], pb[i1] - pb[0], pb[i2] - pb[0]);
    let m = fb.mul(crate::sdf::inverse(&fa));
    // must be a proper rotation (no mirror, no stretch)
    let c = |j: usize| v3(m.m[0][j], m.m[1][j], m.m[2][j]);
    for j in 0..3 {
        if (c(j).len() - 1.0).abs() > 1e-6 || c(j).dot(c((j + 1) % 3)).abs() > 1e-6 {
            return None;
        }
    }
    if m.det3() < 0.0 {
        return None;
    }
    let tol = 1e-6 * (1.0 + size);
    for (ta, tb) in a.iter().zip(b.iter()) {
        if ta.mat != tb.mat || ta.wrap != tb.wrap {
            return None;
        }
        for k in 0..3 {
            let (va, vb) = (&ta.v[k], &tb.v[k]);
            if (m.point(va.p) - vb.p).len() > tol || (m.normal(va.n).norm() - vb.n).len() > 1e-4 || (va.uv[0] - vb.uv[0]).abs() > 1e-7 || (va.uv[1] - vb.uv[1]).abs() > 1e-7 {
                return None;
            }
        }
    }
    Some(m)
}

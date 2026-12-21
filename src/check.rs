//! Self-check after a build: finds the mistakes an agent cannot see in a report of
//! numbers (parts floating in the air, parts in the same place, parts hidden inside
//! others, a model below the floor, inside-out faces, holes for 3D printing) and says
//! how to fix each one in a short line.
use crate::lang::Scene;
use crate::math::*;
use crate::mesh::Tri;
use std::collections::HashMap;

pub struct Report {
    /// things that are almost surely wrong, each with a fix
    pub problems: Vec<String>,
    /// worth knowing (3D printing, units)
    pub notes: Vec<String>,
    pub parts: usize,
    pub closed: usize,
}

impl Report {
    pub fn text(&self) -> String {
        let mut s = String::new();
        if self.problems.is_empty() {
            s.push_str(&format!("check: ok ({} parts", self.parts));
            if self.parts > 1 {
                s.push_str(", all connected");
            }
            s.push_str(")\n");
        } else {
            s.push_str(&format!("check: {} problem{}\n", self.problems.len(), if self.problems.len() == 1 { "" } else { "s" }));
            for p in &self.problems {
                s.push_str(&format!("- {p}\n"));
            }
        }
        for n in &self.notes {
            s.push_str(&format!("note: {n}\n"));
        }
        s
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"ok": self.problems.is_empty(), "problems": self.problems, "notes": self.notes, "closed_parts": self.closed, "parts": self.parts})
    }
}

/// Length in the unit a person would say.
pub fn len_text(m: f64) -> String {
    let a = m.abs();
    if a >= 1.0 {
        format!("{:.2} m", m)
    } else if a >= 0.01 {
        format!("{:.1} cm", m * 100.0)
    } else {
        format!("{:.1} mm", m * 1000.0)
    }
}

fn num(x: f64) -> String {
    let s = format!("{:.4}", if x.abs() < 5e-5 { 0.0 } else { x });
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

struct Part {
    name: String,
    pos: Vec<V3>,
    faces: Vec<[usize; 3]>,
    lo: V3,
    hi: V3,
    closed: bool,
    open: usize,
    flipped: bool,
    /// see-through (glass): parts inside it stay visible
    clear: bool,
    volume: f64,
    grid: Grid,
}

/// Triangles bucketed in a 3D grid for nearby-triangle queries.
struct Grid {
    lo: V3,
    cell: f64,
    n: [usize; 3],
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn new(pos: &[V3], faces: &[[usize; 3]], lo: V3, hi: V3) -> Grid {
        let ext = hi - lo;
        let target = (faces.len() as f64 / 2.0).max(1.0);
        let vol = (ext.x.max(1e-6) * ext.y.max(1e-6) * ext.z.max(1e-6)).max(1e-18);
        let mut cell = (vol / target).cbrt();
        cell = cell.max(ext.x.max(ext.y).max(ext.z) / 64.0).max(1e-6);
        let n = [((ext.x / cell).ceil() as usize).max(1), ((ext.y / cell).ceil() as usize).max(1), ((ext.z / cell).ceil() as usize).max(1)];
        let mut g = Grid { lo, cell, n, cells: vec![Vec::new(); n[0] * n[1] * n[2]] };
        for (i, f) in faces.iter().enumerate() {
            let (a, b, c) = (pos[f[0]], pos[f[1]], pos[f[2]]);
            let (l, h) = (a.min(b).min(c), a.max(b).max(c));
            g.visit(l, h, |cl| cl.push(i as u32));
        }
        g
    }
    fn idx(&self, x: f64, k: usize) -> usize {
        ((x / self.cell).floor().max(0.0) as usize).min(self.n[k] - 1)
    }
    fn range(&self, l: V3, h: V3) -> [(usize, usize); 3] {
        let a = l - self.lo;
        let b = h - self.lo;
        [(self.idx(a.x, 0), self.idx(b.x, 0)), (self.idx(a.y, 1), self.idx(b.y, 1)), (self.idx(a.z, 2), self.idx(b.z, 2))]
    }
    fn visit(&mut self, l: V3, h: V3, mut f: impl FnMut(&mut Vec<u32>)) {
        let r = self.range(l, h);
        for z in r[2].0..=r[2].1 {
            for y in r[1].0..=r[1].1 {
                for x in r[0].0..=r[0].1 {
                    let i = (z * self.n[1] + y) * self.n[0] + x;
                    f(&mut self.cells[i]);
                }
            }
        }
    }
    /// triangles whose cells touch the box (may repeat)
    fn near(&self, l: V3, h: V3, out: &mut Vec<u32>) {
        out.clear();
        let r = self.range(l, h);
        for z in r[2].0..=r[2].1 {
            for y in r[1].0..=r[1].1 {
                for x in r[0].0..=r[0].1 {
                    out.extend_from_slice(&self.cells[(z * self.n[1] + y) * self.n[0] + x]);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

/// Closest point on triangle abc to p.
fn closest(p: V3, a: V3, b: V3, c: V3) -> V3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let den = 1.0 / (va + vb + vc);
    a + ab * (vb * den) + ac * (vc * den)
}

/// Does segment pq cross triangle abc?
fn seg_hits(p: V3, q: V3, a: V3, b: V3, c: V3) -> bool {
    let d = q - p;
    let (e1, e2) = (b - a, c - a);
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-18 {
        return false;
    }
    let inv = 1.0 / det;
    let s = p - a;
    let u = s.dot(h) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let qv = s.cross(e1);
    let v = d.dot(qv) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let t = e2.dot(qv) * inv;
    (0.0..=1.0).contains(&t)
}

impl Part {
    fn tri(&self, i: u32) -> (V3, V3, V3) {
        let f = self.faces[i as usize];
        (self.pos[f[0]], self.pos[f[1]], self.pos[f[2]])
    }
    /// inside a closed part: count crossings of a ray going up (slightly tilted)
    fn inside(&self, p: V3, buf: &mut Vec<u32>) -> bool {
        if !self.closed || p.x < self.lo.x || p.x > self.hi.x || p.z < self.lo.z || p.z > self.hi.z || p.y < self.lo.y || p.y > self.hi.y {
            return false;
        }
        let top = v3(p.x + 1.37e-7, self.hi.y + 1.0, p.z + 2.91e-7);
        let q = v3(p.x + 1.37e-7, p.y, p.z + 2.91e-7);
        self.grid.near(v3(q.x, q.y, q.z), v3(q.x, self.hi.y, q.z), buf);
        let mut n = 0;
        for &i in buf.iter() {
            let (a, b, c) = self.tri(i);
            if seg_hits(q, top, a, b, c) {
                n += 1;
            }
        }
        n % 2 == 1
    }
    /// nearest point of this part to p within `r` (None if farther)
    fn nearest(&self, p: V3, r: f64, buf: &mut Vec<u32>) -> Option<(f64, V3)> {
        let rv = v3(r, r, r);
        self.grid.near(p - rv, p + rv, buf);
        let mut best: Option<(f64, V3)> = None;
        for &i in buf.iter() {
            let (a, b, c) = self.tri(i);
            let q = closest(p, a, b, c);
            let d = (q - p).len();
            if d <= r && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, q));
            }
        }
        best
    }
}

fn box_gap(a: &Part, b: &Part) -> f64 {
    let d = (a.lo - b.hi).max(b.lo - a.hi).max(V3::ZERO);
    d.len()
}

/// Do two parts touch (within tol) or pass through each other?
fn touch(a: &Part, b: &Part, tol: f64, buf: &mut Vec<u32>) -> bool {
    if box_gap(a, b) > tol {
        return false;
    }
    for (x, y) in [(a, b), (b, a)] {
        let (l, h) = (y.lo - v3(tol, tol, tol), y.hi + v3(tol, tol, tol));
        for p in &x.pos {
            if p.x < l.x || p.y < l.y || p.z < l.z || p.x > h.x || p.y > h.y || p.z > h.z {
                continue;
            }
            if y.nearest(*p, tol, buf).is_some() || y.inside(*p, buf) {
                return true;
            }
        }
    }
    // a thin part through a face, with no vertex near it
    for (x, y) in [(a, b), (b, a)] {
        let mut seen = 0usize;
        for f in &x.faces {
            for k in 0..3 {
                let (p, q) = (x.pos[f[k]], x.pos[f[(k + 1) % 3]]);
                let (l, h) = (p.min(q), p.max(q));
                if h.x < y.lo.x || h.y < y.lo.y || h.z < y.lo.z || l.x > y.hi.x || l.y > y.hi.y || l.z > y.hi.z {
                    continue;
                }
                seen += 1;
                if seen > 200_000 {
                    return false;
                }
                y.grid.near(l, h, buf);
                for &i in buf.iter() {
                    let (ta, tb, tc) = y.tri(i);
                    if seg_hits(p, q, ta, tb, tc) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn find(p: &mut [usize], mut x: usize) -> usize {
    while p[x] != x {
        p[x] = p[p[x]];
        x = p[x];
    }
    x
}

/// Check a built scene (call before hidden faces are removed and parts are merged).
pub fn check(scene: &Scene) -> Report {
    let raw: Vec<(String, Vec<&Tri>)> = crate::glb::split_parts(scene).into_iter().map(|(n, _, t, _)| (n, t)).collect();
    let mut parts: Vec<Part> = Vec::new();
    for (name, tris) in raw {
        let mut ids: HashMap<(i64, i64, i64), usize> = HashMap::new();
        let mut pos = Vec::new();
        let mut faces = Vec::new();
        let mut flipped_normals = 0usize;
        for t in &tris {
            let mut f = [0usize; 3];
            for k in 0..3 {
                let p = t.v[k].p;
                let key = ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
                let n = pos.len();
                f[k] = *ids.entry(key).or_insert(n);
                if f[k] == n {
                    pos.push(p);
                }
            }
            if f[0] != f[1] && f[1] != f[2] && f[0] != f[2] {
                faces.push(f);
            }
            let fnn = t.face_normal();
            if t.v.iter().all(|v| v.n.dot(fnn) < -0.2) {
                flipped_normals += 1;
            }
        }
        if faces.is_empty() {
            continue;
        }
        let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = -lo;
        for p in &pos {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let mut edges: HashMap<(usize, usize), i32> = HashMap::new();
        let mut volume = 0.0;
        for f in &faces {
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { 1000 };
            }
            volume += pos[f[0]].dot(pos[f[1]].cross(pos[f[2]])) / 6.0;
        }
        // closed: every edge used once in each direction
        let open = edges.values().filter(|&&c| c != 1001).count();
        let grid = Grid::new(&pos, &faces, lo, hi);
        let closed = open == 0;
        let flipped = flipped_normals * 5 > tris.len();
        let see = tris.iter().filter(|t| t.mat.and_then(|m| scene.materials.get(m)).map(|m| m.opacity < 0.95 || matches!(m.kind, crate::material::Kind::Glass)).unwrap_or(false)).count();
        let clear = see * 2 > tris.len();
        parts.push(Part { name, pos, faces, lo, hi, closed, open, flipped, clear, volume, grid });
    }
    let mut rep = Report { problems: Vec::new(), notes: Vec::new(), parts: parts.len(), closed: parts.iter().filter(|p| p.closed).count() };
    if parts.is_empty() {
        rep.problems.push("the model is empty: export at least one shape".into());
        return rep;
    }
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for p in &parts {
        lo = lo.min(p.lo);
        hi = hi.max(p.hi);
    }
    let size = hi - lo;
    let diag = size.len().max(1e-6);
    let tol = (diag * 0.004).clamp(0.0003, 0.005);
    let mut buf = Vec::new();

    // inside-out parts
    for p in &parts {
        if p.closed && p.volume < 0.0 {
            rep.problems.push(format!("'{}' is inside out (its faces point inward); a scale with a negative number does this, use .mirror(x) or rotate instead", p.name));
        } else if p.flipped {
            rep.problems.push(format!("'{}' has normals against its faces (it looks dark or see-through); add .smooth() after the shape", p.name));
        }
    }

    // parts in exactly the same place (usually .mirror(x) of a part centred at x = 0)
    for i in 0..parts.len() {
        for j in i + 1..parts.len() {
            let (a, b) = (&parts[i], &parts[j]);
            if a.faces.len() == b.faces.len() && (a.lo - b.lo).len() < tol * 0.5 && (a.hi - b.hi).len() < tol * 0.5 && {
                let step = (a.pos.len() / 200).max(1);
                let (mut tot, mut on) = (0, 0);
                for p in a.pos.iter().step_by(step) {
                    tot += 1;
                    if b.nearest(*p, tol * 0.25, &mut buf).is_some() {
                        on += 1;
                    }
                }
                on * 10 >= tot * 9
            } {
                let mirror = a.lo.x.abs() > 1e-6 && (a.lo.x + a.hi.x).abs() < tol;
                rep.problems.push(format!(
                    "'{}' and '{}' are in the same place{}",
                    a.name,
                    b.name,
                    if mirror { ": .mirror(x) copies a part to the other side of x = 0, so move the part to its side first, e.g. .move(0.2, 0, 0).mirror(x)" } else { "; move one of them" }
                ));
            }
        }
    }

    // parts hidden inside other parts
    let mut hidden = vec![false; parts.len()];
    for i in 0..parts.len() {
        for j in 0..parts.len() {
            if i == j || !parts[j].closed || parts[j].clear || box_gap(&parts[i], &parts[j]) > 0.0 {
                continue;
            }
            let a = &parts[i];
            // vertices and face centres (a flat disk has all its vertices on the rim)
            let mut probe: Vec<V3> = a.pos.iter().step_by((a.pos.len() / 300).max(1)).copied().collect();
            probe.extend(a.faces.iter().step_by((a.faces.len() / 300).max(1)).map(|f| (a.pos[f[0]] + a.pos[f[1]] + a.pos[f[2]]) * (1.0 / 3.0)));
            let (mut tot, mut inn) = (0, 0);
            for p in probe.iter() {
                tot += 1;
                if parts[j].inside(*p, &mut buf) {
                    inn += 1;
                }
            }
            if tot > 0 && inn == tot && (a.hi - a.lo).len() < (parts[j].hi - parts[j].lo).len() {
                rep.problems.push(format!("'{}' is hidden: it is completely inside '{}'", a.name, parts[j].name));
                hidden[i] = true;
                break;
            } else if tot > 0 && inn * 100 >= tot * 85 {
                rep.notes.push(format!("'{}' is mostly ({}%) inside '{}'", a.name, inn * 100 / tot, parts[j].name));
            }
        }
    }

    // floor
    if lo.y > tol && size.y > 0.0 {
        rep.notes.push(format!("the lowest point is {} above the floor (y = 0); add .ground() to the parts if it should stand on the floor", len_text(lo.y)));
    } else if lo.y < -tol && hi.y > 0.0 && -lo.y < size.y * 0.5 {
        rep.notes.push(format!("{} of the model is below the floor (y = 0); add .ground() if it should stand on the floor", len_text(-lo.y)));
    }

    // floating parts: connect parts that touch, and every part that reaches the lowest
    // level (things standing side by side on one floor are fine)
    if parts.len() > 1 && parts.iter().map(|p| p.faces.len()).sum::<usize>() < 600_000 {
        let n = parts.len();
        let floor = n;
        // the floor: y = 0 when something stands on it, else the lowest point
        let floor_y = if parts.iter().any(|p| p.lo.y.abs() <= tol) { 0.0 } else { lo.y };
        let mut par: Vec<usize> = (0..=n).collect();
        for i in 0..n {
            if parts[i].lo.y <= floor_y + tol {
                let (a, b) = (find(&mut par, i), find(&mut par, floor));
                par[a] = b;
            }
        }
        for i in 0..n {
            for j in i + 1..n {
                if find(&mut par, i) == find(&mut par, j) {
                    continue;
                }
                if touch(&parts[i], &parts[j], tol, &mut buf) {
                    let (a, b) = (find(&mut par, i), find(&mut par, j));
                    par[a] = b;
                }
            }
        }
        let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..n {
            if !hidden[i] {
                groups.entry(find(&mut par, i)).or_default().push(i);
            }
        }
        let main = if groups.contains_key(&find(&mut par, floor)) {
            find(&mut par, floor)
        } else {
            *groups.iter().max_by(|a, b| {
                let va: f64 = a.1.iter().map(|&i| (parts[i].hi - parts[i].lo).len()).sum();
                let vb: f64 = b.1.iter().map(|&i| (parts[i].hi - parts[i].lo).len()).sum();
                va.partial_cmp(&vb).unwrap()
            }).unwrap().0
        };
        let mut loose: Vec<(usize, Vec<usize>)> = groups.into_iter().filter(|(g, _)| *g != main).collect();
        loose.sort_by_key(|(_, v)| v[0]);
        for (_, members) in loose.iter().take(6) {
            let mut glo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut ghi = -glo;
            for &m in members {
                glo = glo.min(parts[m].lo);
                ghi = ghi.max(parts[m].hi);
            }
            let others: Vec<usize> = (0..n).filter(|i| !members.contains(i) && !hidden[*i]).collect();
            let mut names: Vec<String> = members.iter().take(4).map(|&m| format!("'{}'", parts[m].name)).collect();
            if members.len() > 4 {
                names.push(format!("{} more", members.len() - 4));
            }
            let names = names.join(", ");
            let what = if members.len() == 1 { format!("{names} floats") } else { format!("{names} float together") };
            // nearest part: closest point pair, preferring the part that stands on the floor
            let nearest = |set: &[usize], buf: &mut Vec<u32>| -> Option<(f64, usize, V3, V3)> {
                let mut best: Option<(f64, usize, V3, V3)> = None;
                for &m in members {
                    for &o in set {
                        let (a, b) = (&parts[m], &parts[o]);
                        let gap = box_gap(a, b);
                        if best.map(|x| gap > x.0).unwrap_or(false) {
                            continue;
                        }
                        let mut r = best.map(|x| x.0).unwrap_or(gap + diag);
                        // both ways: a big flat face has no corner near a small part below it
                        for (from, to, flip) in [(a, b, false), (b, a, true)] {
                            let step = (from.pos.len() / 400).max(1);
                            for p in from.pos.iter().step_by(step) {
                                if let Some((d, q)) = to.nearest(*p, r, buf) {
                                    if best.map(|x| d < x.0).unwrap_or(true) {
                                        best = Some(if flip { (d, o, q, *p) } else { (d, o, *p, q) });
                                        r = d;
                                    }
                                }
                            }
                        }
                    }
                }
                best
            };
            let any = nearest(&others, &mut buf);
            let grounded: Vec<usize> = others.iter().copied().filter(|&o| find(&mut par, o) == main).collect();
            let on_main = nearest(&grounded, &mut buf);
            let best = match (any, on_main) {
                (Some(a), Some(m)) if m.0 <= a.0 * 3.0 => Some(m),
                (a, _) => a,
            };
            let near = (ghi - glo).len().max(diag * 0.1);
            match best {
                Some((d, o, p, q)) if d < near => {
                    let mv = q - p;
                    rep.problems.push(format!("{what}: {} away from '{}'. Move by ({}, {}, {}) to touch it", len_text(d), parts[o].name, num(mv.x), num(mv.y), num(mv.z)));
                }
                _ => {
                    let h = glo.y - floor_y;
                    rep.problems.push(format!("{what} {} above the floor and touches nothing; add .ground() to it or move by (0, {}, 0)", len_text(h), num(-h)));
                }
            }
        }
        if loose.len() > 6 {
            rep.problems.push(format!("{} more groups of parts float", loose.len() - 6));
        }
    }

    // 3D printing and units
    let open: Vec<&Part> = parts.iter().filter(|p| !p.closed).collect();
    if !open.is_empty() {
        let list = open.iter().take(4).map(|p| format!("'{}' ({} open edges)", p.name, p.open)).collect::<Vec<_>>().join(", ");
        rep.notes.push(format!("for 3D printing: {} of {} parts are closed solids; not closed: {list}{}", rep.closed, parts.len(), if open.len() > 4 { ", ..." } else { "" }));
    }
    if diag > 60.0 {
        rep.notes.push(format!("the model is {} across: sizes are meters, write 12cm or 8mm for small things", len_text(diag)));
    } else if diag < 0.002 {
        rep.notes.push(format!("the model is only {} across: sizes are meters (1 = 1 m)", len_text(diag)));
    }
    rep
}

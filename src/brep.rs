//! Exact edge treatments and robust booleans.
//!
//! Shapes made of boxes, cylinders, tubes and extrusions (gears included), joined with
//! `+` / union() and cut with `-`, get their picked fillets and chamfers built straight
//! as rings of points (no field sampling): a rim of a face becomes a band of offset
//! outlines, the rim of a hole becomes a flared cutter. The pieces are then joined and
//! cut with boolmesh, so the result is always one closed solid. Anything this cannot do
//! exactly returns None and the caller falls back to the field mesher.
use crate::math::*;
use crate::mesh::{Mesh, Tri, Vertex};
use crate::sdf::{inverse, Field, Piece, Pick, Shape};
use boolmesh::prelude::{compute_boolean, Manifold, OpType};

type P2 = [f64; 2];

/// A closed solid in world space; each triangle has a tag (material + 1, 0 = none,
/// -1 = made by a cutter, takes the material of what it cut).
#[derive(Default, Clone, Debug)]
pub struct Solid {
    pub tris: Vec<([V3; 3], f64)>,
}

// ---------------------------------------------------------------- booleans

fn to_mfd(s: &Solid) -> Option<Manifold<f64>> {
    let mut pos = Vec::with_capacity(s.tris.len() * 9);
    let mut val = Vec::with_capacity(s.tris.len() * 3);
    let mut w = Weld::new();
    for (t, tag) in &s.tris {
        for p in t {
            let p = w.at(*p);
            pos.extend_from_slice(&[p.x, p.y, p.z]);
            val.push(*tag);
        }
    }
    let idx: Vec<usize> = (0..val.len()).collect();
    Manifold::new_with_values(&pos, &idx, &val).ok()
}

fn from_mfd(m: &Manifold<f64>) -> Solid {
    let mut tris = Vec::with_capacity(m.nf);
    for f in 0..m.hs.len() / 3 {
        let p = |k: usize| {
            let q = m.ps[m.hs[3 * f + k].tail];
            v3(q.x, q.y, q.z)
        };
        let tag = m.vals.get(3 * f).copied().unwrap_or(0.0).round();
        tris.push(([p(0), p(1), p(2)], tag));
    }
    Solid { tris }
}

/// Robust boolean of two closed solids; None if either is not a closed manifold.
pub fn boolean(a: &Solid, b: &Solid, op: char) -> Option<Solid> {
    if b.tris.is_empty() {
        return if op == '&' { Some(Solid::default()) } else { Some(a.clone()) };
    }
    if a.tris.is_empty() {
        return if op == '+' { Some(b.clone()) } else { Some(Solid::default()) };
    }
    let dbg = std::env::var_os("MESHORA_DEBUG").is_some();
    let (Some(ma), Some(mb)) = (to_mfd(a), to_mfd(b)) else {
        if dbg {
            eprintln!("edge boolean {op}: a solid is not closed");
        }
        return None;
    };
    let ty = match op {
        '+' => OpType::Add,
        '-' => OpType::Subtract,
        _ => OpType::Intersect,
    };
    let r = compute_boolean(&ma, &mb, ty);
    if dbg {
        eprintln!("edge boolean {op}: {:?}", r.as_ref().map(|m| m.hs.len() / 3).map_err(|e| e.clone()));
    }
    r.ok().map(|r| from_mfd(&r))
}

// ---------------------------------------------------------------- mesh booleans with attributes

/// What a triangle corner carries through a boolean.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Attr {
    uv: [f64; 2],
    n: [f64; 3],
    ao: f64,
    mat: f64,
    part: f64,
    fine: f64,
    detail: f64,
    wrap: [f64; 2],
}
impl std::ops::Add for Attr {
    type Output = Attr;
    fn add(self, o: Attr) -> Attr {
        Attr {
            uv: [self.uv[0] + o.uv[0], self.uv[1] + o.uv[1]],
            n: [self.n[0] + o.n[0], self.n[1] + o.n[1], self.n[2] + o.n[2]],
            ao: self.ao + o.ao,
            mat: self.mat + o.mat,
            part: self.part + o.part,
            fine: self.fine + o.fine,
            detail: self.detail + o.detail,
            wrap: [self.wrap[0] + o.wrap[0], self.wrap[1] + o.wrap[1]],
        }
    }
}
impl std::ops::Mul<f64> for Attr {
    type Output = Attr;
    fn mul(self, k: f64) -> Attr {
        Attr {
            uv: [self.uv[0] * k, self.uv[1] * k],
            n: [self.n[0] * k, self.n[1] * k, self.n[2] * k],
            ao: self.ao * k,
            mat: self.mat * k,
            part: self.part * k,
            fine: self.fine * k,
            detail: self.detail * k,
            wrap: [self.wrap[0] * k, self.wrap[1] * k],
        }
    }
}

/// Corners closer than 10 nm become the same point (meshes built from sin/cos can be a
/// few bits apart at their seams, and the boolean needs shared corners).
struct Weld(std::collections::HashMap<(i64, i64, i64), V3>);
impl Weld {
    fn new() -> Weld {
        Weld(std::collections::HashMap::new())
    }
    fn at(&mut self, p: V3) -> V3 {
        let k = ((p.x * 1e8).round() as i64, (p.y * 1e8).round() as i64, (p.z * 1e8).round() as i64);
        *self.0.entry(k).or_insert(p)
    }
}

fn mesh_mfd(m: &Mesh) -> Option<Manifold<Attr>> {
    let mut pos = Vec::with_capacity(m.tris.len() * 9);
    let mut val = Vec::with_capacity(m.tris.len() * 3);
    let mut w = Weld::new();
    for t in &m.tris {
        for v in &t.v {
            let p = w.at(v.p);
            pos.extend_from_slice(&[p.x, p.y, p.z]);
            val.push(Attr {
                uv: v.uv,
                n: [v.n.x, v.n.y, v.n.z],
                ao: v.ao as f64,
                mat: t.mat.map(|x| x as f64 + 1.0).unwrap_or(0.0),
                part: t.part as f64,
                fine: t.fine as f64,
                detail: t.detail as f64,
                wrap: t.wrap,
            });
        }
    }
    let idx: Vec<usize> = (0..val.len()).collect();
    Manifold::new_with_values(&pos, &idx, &val).ok()
}

/// Robust boolean of two closed triangle meshes, keeping uv, normals, materials and parts.
/// None when either mesh is not closed (the caller then uses the BSP booleans).
pub fn mesh_boolean(a: &Mesh, b: &Mesh, op: char) -> Option<Mesh> {
    let dbg = std::env::var_os("MESHORA_DEBUG").is_some();
    let (ma, mb) = match (mesh_mfd(a), mesh_mfd(b)) {
        (Some(x), Some(y)) => (x, y),
        (x, y) => {
            if dbg {
                eprintln!("boolean {op}: not closed: a {} b {}", x.is_some(), y.is_some());
            }
            return None;
        }
    };
    let ty = match op {
        '+' => OpType::Add,
        '-' => OpType::Subtract,
        _ => OpType::Intersect,
    };
    let r = match compute_boolean(&ma, &mb, ty) {
        Ok(r) => r,
        Err(e) => {
            if dbg {
                eprintln!("boolean {op}: {e}");
            }
            return None;
        }
    };
    if dbg {
        eprintln!("boolean {op}: {} + {} -> {} tris", a.tris.len(), b.tris.len(), r.hs.len() / 3);
    }
    let mut out = Mesh::new();
    for f in 0..r.hs.len() / 3 {
        let mut v = [Vertex::new(V3::ZERO, V3::ZERO); 3];
        let a0 = r.vals.get(3 * f).copied().unwrap_or_default();
        for k in 0..3 {
            let q = r.ps[r.hs[3 * f + k].tail];
            let at = r.vals.get(3 * f + k).copied().unwrap_or_default();
            v[k] = Vertex { p: v3(q.x, q.y, q.z), n: v3(at.n[0], at.n[1], at.n[2]).norm(), uv: at.uv, ao: at.ao as f32 };
        }
        let mat = a0.mat.round();
        out.tris.push(Tri { v, mat: if mat >= 1.0 { Some(mat as usize - 1) } else { None }, wrap: a0.wrap, part: a0.part.round().max(0.0) as u32, fine: a0.fine as f32, detail: a0.detail as f32 });
    }
    // cutter faces come out turned over (their normals too); corners made along the cut
    // with no usable normal get the face normal
    for t in out.tris.iter_mut() {
        let fnrm = t.face_normal();
        for v in t.v.iter_mut() {
            if v.n.dot(fnrm) < 0.0 {
                v.n = -v.n;
            }
            if !(v.n.len() > 0.5) || v.n.dot(fnrm) < 0.3 {
                v.n = fnrm;
            }
        }
    }
    Some(out)
}

// ---------------------------------------------------------------- 2D helpers

fn area2(p: &[P2]) -> f64 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (q, r) = (p[i], p[(i + 1) % p.len()]);
        a += q[0] * r[1] - r[0] * q[1];
    }
    a * 0.5
}

/// Offset a loop toward its material (on the left of the walking direction) by d
/// (negative d grows the material). Mitred corners; None when an edge would turn over.
fn offset(p: &[P2], d: f64) -> Option<Vec<P2>> {
    if d == 0.0 {
        return Some(p.to_vec());
    }
    let n = p.len();
    let nrm = |a: P2, b: P2| {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let l = (x * x + y * y).sqrt().max(1e-300);
        [-y / l, x / l]
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let (n1, n2) = (nrm(a, b), nrm(b, c));
        let dd = 1.0 + n1[0] * n2[0] + n1[1] * n2[1];
        if dd < 0.05 {
            return None;
        }
        out.push([b[0] + (n1[0] + n2[0]) / dd * d, b[1] + (n1[1] + n2[1]) / dd * d]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (e0, e1) = ([p[j][0] - p[i][0], p[j][1] - p[i][1]], [out[j][0] - out[i][0], out[j][1] - out[i][1]]);
        if e0[0] * e1[0] + e0[1] * e1[1] <= 0.0 {
            return None;
        }
    }
    Some(out)
}

fn circle(r: f64, n: usize) -> Vec<P2> {
    (0..n).map(|i| {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        [r * a.cos(), r * a.sin()]
    }).collect()
}

/// Circle segments for a radius in meters: the cylinder() rule, but never further than
/// 0.1 mm from the true circle (machined parts look round up close).
pub fn circle_segs(r: f64) -> usize {
    let base = ((8.0 + r.abs() * 160.0) / 4.0).round().clamp(3.0, 12.0) * 4.0;
    let r = r.abs().max(1e-6);
    let chord = if r > 0.0001 { std::f64::consts::PI / (1.0 - 0.0001 / r).acos() } else { 12.0 };
    base.max((chord / 4.0).ceil().min(24.0) * 4.0) as usize
}

/// Segments of a quarter round of size r (meters).
fn arc_segs(r: f64, chamfer: bool) -> usize {
    if chamfer {
        1
    } else if r < 0.003 {
        3
    } else if r < 0.02 {
        4
    } else {
        6
    }
}

/// Points of the profile of a treated edge, from the face (inset r, depth 0) to the wall
/// (inset 0, depth r): (inset, depth).
fn band(r: f64, chamfer: bool, nb: usize) -> Vec<(f64, f64)> {
    if chamfer {
        return vec![(r, 0.0), (0.0, r)];
    }
    (0..=nb)
        .map(|j| {
            let a = std::f64::consts::FRAC_PI_2 * j as f64 / nb as f64;
            (r - r * a.sin(), r - r * a.cos())
        })
        .collect()
}

/// Round or chamfer chosen corners of a loop (material on the left).
fn corners(p: &[P2], pick: &[bool], r: f64, chamfer: bool, nb: usize) -> Vec<P2> {
    let n = p.len();
    let mut out = Vec::new();
    for i in 0..n {
        if !pick[i] {
            out.push(p[i]);
            continue;
        }
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let u = |x: P2, y: P2| {
            let (dx, dy) = (y[0] - x[0], y[1] - x[1]);
            let l = (dx * dx + dy * dy).sqrt().max(1e-300);
            [dx / l, dy / l]
        };
        let (da, dc) = (u(b, a), u(b, c));
        let cosang = (da[0] * dc[0] + da[1] * dc[1]).clamp(-1.0, 1.0);
        let half = cosang.acos() * 0.5;
        let t = if chamfer { r } else { r / half.tan().max(1e-9) };
        let pa = [b[0] + da[0] * t, b[1] + da[1] * t];
        let pc = [b[0] + dc[0] * t, b[1] + dc[1] * t];
        if chamfer {
            out.push(pa);
            out.push(pc);
            continue;
        }
        // arc center along the bisector
        let bis = u([0.0, 0.0], [da[0] + dc[0], da[1] + dc[1]]);
        let dist = r / half.sin().max(1e-9);
        let ctr = [b[0] + bis[0] * dist, b[1] + bis[1] * dist];
        let a0 = (pa[1] - ctr[1]).atan2(pa[0] - ctr[0]);
        let mut a1 = (pc[1] - ctr[1]).atan2(pc[0] - ctr[0]);
        // go the short way round
        let mut da1 = a1 - a0;
        while da1 > std::f64::consts::PI {
            da1 -= std::f64::consts::TAU;
        }
        while da1 < -std::f64::consts::PI {
            da1 += std::f64::consts::TAU;
        }
        a1 = a0 + da1;
        let m = (nb as f64 * (da1.abs() / std::f64::consts::FRAC_PI_2)).ceil().max(1.0) as usize;
        for j in 0..=m {
            let ang = a0 + (a1 - a0) * j as f64 / m as f64;
            out.push([ctr[0] + r * ang.cos(), ctr[1] + r * ang.sin()]);
        }
    }
    // drop points that landed on each other
    let mut d: Vec<P2> = Vec::with_capacity(out.len());
    for q in out {
        if d.last().map(|l: &P2| (l[0] - q[0]).abs() + (l[1] - q[1]).abs() < 1e-12).unwrap_or(false) {
            continue;
        }
        d.push(q);
    }
    while d.len() > 2 && (d[0][0] - d[d.len() - 1][0]).abs() + (d[0][1] - d[d.len() - 1][1]).abs() < 1e-12 {
        d.pop();
    }
    d
}

// ---------------------------------------------------------------- stacked rings

/// One ring level: height along the stack axis and its loops (first = outside, counter-
/// clockwise; the rest are holes, clockwise). Every level has the same loops and counts.
struct Level {
    w: f64,
    loops: Vec<Vec<P2>>,
}

/// Closed solid from levels (rising w): walls between levels, flat caps at both ends.
fn stack(levels: &[Level], out: &mut Vec<[V3; 3]>) -> Option<()> {
    if levels.len() < 2 {
        return None;
    }
    let p3 = |q: P2, w: f64| v3(q[0], q[1], w);
    for k in 0..levels.len() - 1 {
        let (a, b) = (&levels[k], &levels[k + 1]);
        if !(b.w > a.w) || a.loops.len() != b.loops.len() {
            return None;
        }
        for (la, lb) in a.loops.iter().zip(&b.loops) {
            if la.len() != lb.len() {
                return None;
            }
            let n = la.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let (a0, a1, b0, b1) = (p3(la[i], a.w), p3(la[j], a.w), p3(lb[i], b.w), p3(lb[j], b.w));
                out.push([a0, a1, b1]);
                out.push([a0, b1, b0]);
            }
        }
    }
    for (lv, up) in [(&levels[0], false), (&levels[levels.len() - 1], true)] {
        let mut flat = Vec::new();
        let mut holes = Vec::new();
        let mut pts: Vec<P2> = Vec::new();
        for (i, l) in lv.loops.iter().enumerate() {
            if i > 0 {
                holes.push(pts.len());
            }
            for q in l {
                flat.push(q[0]);
                flat.push(q[1]);
                pts.push(*q);
            }
        }
        let tris = earcutr::earcut(&flat, &holes, 2).ok()?;
        if tris.len() / 3 + 2 < pts.len() - 2 * holes.len() {
            return None;
        }
        for t in tris.chunks(3) {
            let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
            let s = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            let (b, c) = if (s > 0.0) == up { (b, c) } else { (c, b) };
            out.push([p3(a, lv.w), p3(b, lv.w), p3(c, lv.w)]);
        }
    }
    Some(())
}

// ---------------------------------------------------------------- the shape tree

enum Node {
    Prim { shape: Shape, w2s: M4, k: f64, tag: f64 },
    Union(Vec<Node>),
    Diff(Box<Node>, Vec<Node>),
}

fn tree(p: &Piece, w2: &M4, kk: f64, mat: Option<usize>) -> Option<Node> {
    if p.aniso < 0.999 {
        return None;
    }
    let w2s = w2.then(p.inv);
    let k = kk * p.k;
    let mat = p.mat.or(mat);
    match &*p.shape {
        Shape::Blend(f) => {
            if f.k != 0.0 || f.kc != 0.0 {
                return None;
            }
            let mut add = f.add.iter().map(|q| tree(q, &w2s, k, mat)).collect::<Option<Vec<_>>>()?;
            let base = if add.len() == 1 { add.pop()? } else { Node::Union(add) };
            if f.cut.is_empty() {
                return Some(base);
            }
            let cut = f.cut.iter().map(|q| tree(q, &w2s, k, None)).collect::<Option<Vec<_>>>()?;
            Some(Node::Diff(Box::new(base), cut))
        }
        Shape::Box { r, .. } if *r <= 0.0 => Some(Node::Prim { shape: (*p.shape).clone(), w2s, k, tag: tag_of(mat) }),
        Shape::Cyl { round, .. } if *round <= 0.0 => Some(Node::Prim { shape: (*p.shape).clone(), w2s, k, tag: tag_of(mat) }),
        Shape::Extrude { round, poly, .. } if *round <= 0.0 && poly.len() >= 3 => Some(Node::Prim { shape: (*p.shape).clone(), w2s, k, tag: tag_of(mat) }),
        Shape::Tube { .. } => Some(Node::Prim { shape: (*p.shape).clone(), w2s, k, tag: tag_of(mat) }),
        _ => None,
    }
}

fn tag_of(m: Option<usize>) -> f64 {
    m.map(|x| x as f64 + 1.0).unwrap_or(0.0)
}

/// A flat face of a basic shape, in world space.
#[derive(Clone, Copy)]
struct Plane {
    n: V3,
    p: V3,
}

fn caps(node: &Node, out: &mut Vec<Plane>) {
    match node {
        Node::Prim { shape, w2s, .. } => {
            let s2w = inverse(w2s);
            let mut add = |ax: V3, at: V3| {
                let n = s2w.normal(ax).norm();
                out.push(Plane { n, p: s2w.point(at) });
            };
            match shape {
                Shape::Box { h, .. } => {
                    for a in 0..3 {
                        for s in [-1.0, 1.0] {
                            let mut e = V3::ZERO;
                            e.set(a, s);
                            let mut at = V3::ZERO;
                            at.set(a, s * h.get(a));
                            add(e, at);
                        }
                    }
                }
                Shape::Cyl { hh, .. } | Shape::Tube { hh, .. } => {
                    add(v3(0., 1., 0.), v3(0., *hh, 0.));
                    add(v3(0., -1., 0.), v3(0., -*hh, 0.));
                }
                Shape::Extrude { hd, .. } => {
                    add(v3(0., 0., 1.), v3(0., 0., *hd));
                    add(v3(0., 0., -1.), v3(0., 0., -*hd));
                }
                _ => {}
            }
        }
        Node::Union(v) => v.iter().for_each(|c| caps(c, out)),
        Node::Diff(b, _) => caps(b, out),
    }
}

struct Ctx<'a> {
    body: &'a Field,
    picks: &'a [Pick],
    r: f64,
    chamfer: bool,
    treated: usize,
}

impl Ctx<'_> {
    /// Does a pick ask for the edges of a face pointing this way?
    fn face_picked(&self, n: V3) -> bool {
        self.picks.is_empty() || self.picks.iter().any(|p| matches!(p, Pick::Face(d) if n.dot(*d) > 0.999))
    }
    /// Rim samples: (point, outward normal of one face, outward normal of the other).
    /// Some(true) when the whole rim is an outside edge of the body, Some(false) when none
    /// of it is, None when only part of it is (the caller gives up).
    fn exposed(&self, samples: &[(V3, V3, V3)]) -> Option<bool> {
        let d = self.r * 0.4;
        let (mut rel, mut exp) = (0usize, 0usize);
        for (s, nc, nw) in samples {
            let m = *s - *nw * d - *nc * d;
            if self.body.dist(m) >= 0.0 {
                continue;
            }
            rel += 1;
            let q1 = *s - *nw * d + *nc * d;
            let q2 = *s + *nw * d - *nc * d;
            if self.body.dist(q1) > 0.0 && self.body.dist(q2) > 0.0 {
                exp += 1;
            }
        }
        if rel == 0 || exp * 10 <= rel {
            Some(false)
        } else if exp * 10 >= rel * 9 {
            Some(true)
        } else {
            None
        }
    }
}

fn lift(tris: Vec<[V3; 3]>, map: &dyn Fn(V3) -> V3, tag: f64) -> Solid {
    let mut s = Solid { tris: tris.into_iter().map(|t| ([map(t[0]), map(t[1]), map(t[2])], tag)).collect() };
    // make sure the solid faces outwards
    let mut vol = 0.0;
    for (t, _) in &s.tris {
        vol += t[0].dot(t[1].cross(t[2]));
    }
    if vol < 0.0 {
        for (t, _) in s.tris.iter_mut() {
            t.swap(1, 2);
        }
    }
    s
}

/// Stack levels for a prism from z0 to z1 with loops `base`; each loop has its own
/// bottom / top treatment flag. Insets follow the band profile.
fn prism_levels(base: &[Vec<P2>], z0: f64, z1: f64, bot: &[bool], top: &[bool], r: f64, chamfer: bool, nb: usize) -> Option<Vec<Level>> {
    let any_b = bot.iter().any(|x| *x);
    let any_t = top.iter().any(|x| *x);
    if (any_b as u8 as f64 + any_t as u8 as f64) * r > z1 - z0 + 1e-12 {
        return None;
    }
    let prof = band(r, chamfer, nb);
    let mut st: Vec<(f64, Vec<f64>)> = Vec::new();
    if any_b {
        for (ins, dep) in &prof {
            st.push((z0 + dep, bot.iter().map(|b| if *b { *ins } else { 0.0 }).collect()));
        }
    } else {
        st.push((z0, vec![0.0; base.len()]));
    }
    if any_t {
        for (ins, dep) in prof.iter().rev() {
            let w = z1 - dep;
            if st.last().map(|l| (l.0 - w).abs() < 1e-12).unwrap_or(false) {
                st.pop();
            }
            st.push((w, top.iter().map(|b| if *b { *ins } else { 0.0 }).collect()));
        }
    } else {
        st.push((z1, vec![0.0; base.len()]));
    }
    let mut lv = Vec::new();
    for (w, ins) in st {
        let mut loops = Vec::new();
        for (l, d) in base.iter().zip(&ins) {
            // a rounded corner as big as the inset shrinks to (almost) a point
            let o = [1.0, 0.999, 0.98, 0.95, 0.9].iter().find_map(|f| offset(l, *d * f))?;
            loops.push(o);
        }
        lv.push(Level { w, loops });
    }
    Some(lv)
}

impl Ctx<'_> {
    fn solid(&mut self, node: &Node) -> Option<Solid> {
        match node {
            Node::Prim { .. } => self.prim(node),
            Node::Union(v) => {
                let mut acc: Option<Solid> = None;
                for c in v {
                    let s = self.solid(c)?;
                    acc = Some(match acc {
                        None => s,
                        Some(a) => boolean(&a, &s, '+')?,
                    });
                }
                acc
            }
            Node::Diff(base, cuts) => {
                let mut planes = Vec::new();
                caps(base, &mut planes);
                planes.retain(|p| self.face_picked(p.n));
                let mut acc = self.solid(base)?;
                for c in cuts {
                    let mut list = Vec::new();
                    flat_prims(c, &mut list)?;
                    for pr in list {
                        let s = self.cutter(pr, &planes)?;
                        acc = boolean(&acc, &s, '-')?;
                    }
                }
                // faces made by cutters take the material of what they cut
                let mut count = std::collections::HashMap::new();
                for (_, t) in &acc.tris {
                    if *t >= 0.0 {
                        *count.entry(*t as i64).or_insert(0usize) += 1;
                    }
                }
                let main = count.into_iter().max_by_key(|(t, n)| (*n, std::cmp::Reverse(*t))).map(|(t, _)| t as f64).unwrap_or(0.0);
                for (_, t) in acc.tris.iter_mut() {
                    if *t < 0.0 {
                        *t = main;
                    }
                }
                Some(acc)
            }
        }
    }

    fn prim(&mut self, node: &Node) -> Option<Solid> {
        let Node::Prim { shape, w2s, k, tag } = node else { return None };
        let s2w = inverse(w2s);
        let rs = self.r / k.max(1e-12);
        let r_world = self.r;
        let nb = arc_segs(r_world, self.chamfer);
        let dirw = |d: V3| s2w.normal(d).norm();
        let mut tris = Vec::new();
        match shape {
            Shape::Box { h, .. } => {
                // which of the 12 edges: along axis a, at signs (sb, sc) of the next two axes
                let mut t = [[[false; 2]; 2]; 3];
                for a in 0..3 {
                    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
                    for (ib, sb) in [-1.0f64, 1.0].iter().enumerate() {
                        for (ic, sc) in [-1.0f64, 1.0].iter().enumerate() {
                            let mut eb = V3::ZERO;
                            eb.set(b, *sb);
                            let mut ec = V3::ZERO;
                            ec.set(c, *sc);
                            let mut ea = V3::ZERO;
                            ea.set(a, 1.0);
                            let (nb_, nc_, na) = (dirw(eb), dirw(ec), dirw(ea));
                            let pick = self.picks.is_empty()
                                || self.picks.iter().any(|p| match p {
                                    Pick::Face(d) => nb_.dot(*d) > 0.999 || nc_.dot(*d) > 0.999,
                                    Pick::Along(d) => na.dot(*d).abs() > 0.999,
                                });
                            if !pick {
                                continue;
                            }
                            let samples: Vec<(V3, V3, V3)> = [0.2, 0.35, 0.5, 0.65, 0.8]
                                .iter()
                                .map(|f| {
                                    let mut q = V3::ZERO;
                                    q.set(a, (2.0 * f - 1.0) * h.get(a));
                                    q.set(b, sb * h.get(b));
                                    q.set(c, sc * h.get(c));
                                    (s2w.point(q), nb_, nc_)
                                })
                                .collect();
                            t[a][ib][ic] = self.exposed(&samples)?;
                        }
                    }
                }
                let get = |a: usize, s: V3| {
                    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
                    t[a][(s.get(b) > 0.0) as usize][(s.get(c) > 0.0) as usize]
                };
                let rr = rs.min(h.x).min(h.y).min(h.z);
                // pick a stacking axis whose two caps have all-or-nothing rims
                for kax in [1usize, 2, 0] {
                    let (u, v) = ((kax + 1) % 3, (kax + 2) % 3);
                    let rim = |sk: f64| -> Option<bool> {
                        let mut vals = Vec::new();
                        for sx in [-1.0, 1.0] {
                            let mut s = V3::ZERO;
                            s.set(kax, sk);
                            s.set(v, sx);
                            vals.push(get(u, s));
                            let mut s2 = V3::ZERO;
                            s2.set(kax, sk);
                            s2.set(u, sx);
                            vals.push(get(v, s2));
                        }
                        if vals.iter().all(|x| *x) {
                            Some(true)
                        } else if vals.iter().all(|x| !*x) {
                            Some(false)
                        } else {
                            None
                        }
                    };
                    let (Some(bot), Some(top)) = (rim(-1.0), rim(1.0)) else { continue };
                    let (hu, hv) = (h.get(u), h.get(v));
                    let rect = vec![[-hu, -hv], [hu, -hv], [hu, hv], [-hu, hv]];
                    let cpick: Vec<bool> = rect
                        .iter()
                        .map(|q| {
                            let mut s = V3::ZERO;
                            s.set(u, q[0].signum());
                            s.set(v, q[1].signum());
                            get(kax, s)
                        })
                        .collect();
                    let outline = corners(&rect, &cpick, rr.min(hu).min(hv), self.chamfer, nb);
                    let lv = prism_levels(&[outline], -h.get(kax), h.get(kax), &[bot], &[top], rr, self.chamfer, nb)?;
                    stack(&lv, &mut tris)?;
                    self.treated += cpick.iter().filter(|x| **x).count() + 4 * (bot as usize + top as usize);
                    let map = move |p: V3| {
                        let mut q = V3::ZERO;
                        q.set(u, p.x);
                        q.set(v, p.y);
                        q.set(kax, p.z);
                        s2w.point(q)
                    };
                    return Some(lift(tris, &map, *tag));
                }
                None
            }
            Shape::Cyl { r1, r2, hh, .. } | Shape::Tube { r: r1, hh, t: r2 } => {
                let tube = matches!(shape, Shape::Tube { .. });
                let (ro1, ro2) = if tube { (*r1, *r1) } else { (*r1, *r2) };
                let ri = if tube { r1 - r2 } else { 0.0 };
                let (up, dn) = (dirw(v3(0., 1., 0.)), dirw(v3(0., -1., 0.)));
                // rims: outer bottom, outer top, inner bottom, inner top
                let ring_samples = |rad: f64, y: f64, nc: V3, inner: bool| -> Vec<(V3, V3, V3)> {
                    (0..12)
                        .map(|i| {
                            let a = std::f64::consts::TAU * (i as f64 + 0.5) / 12.0;
                            let (c, s) = (a.cos(), a.sin());
                            let rad_dir = dirw(v3(c, 0.0, s));
                            (s2w.point(v3(rad * c, y, rad * s)), nc, if inner { -rad_dir } else { rad_dir })
                        })
                        .collect()
                };
                let mut f = [false; 4];
                if self.face_picked(dn) {
                    f[0] = self.exposed(&ring_samples(ro1, -hh, dn, false))?;
                    if tube {
                        f[2] = self.exposed(&ring_samples(ri, -hh, dn, true))?;
                    }
                }
                if self.face_picked(up) {
                    f[1] = self.exposed(&ring_samples(ro2, *hh, up, false))?;
                    if tube {
                        f[3] = self.exposed(&ring_samples(ri, *hh, up, true))?;
                    }
                }
                let wall = if tube { (r1 - ri) * 0.5 } else { ro1.min(ro2) };
                let rr = rs.min(*hh).min(wall * if tube { 1.0 } else { 0.999 });
                let n = circle_segs(ro1.max(ro2) * k);
                let ni = if tube { circle_segs(ri * k) } else { 0 };
                let prof = band(rr, self.chamfer, nb);
                // levels: (y, outer inset, inner inset)
                let mut st: Vec<(f64, f64, f64)> = Vec::new();
                if f[0] || f[2] {
                    for (ins, dep) in &prof {
                        st.push((-hh + dep, if f[0] { *ins } else { 0.0 }, if f[2] { *ins } else { 0.0 }));
                    }
                } else {
                    st.push((-hh, 0.0, 0.0));
                }
                if f[1] || f[3] {
                    if (f[0] || f[2]) && 2.0 * rr > 2.0 * hh + 1e-12 {
                        return None;
                    }
                    for (ins, dep) in prof.iter().rev() {
                        let y = hh - dep;
                        if st.last().map(|l| (l.0 - y).abs() < 1e-12).unwrap_or(false) {
                            st.pop();
                        }
                        st.push((y, if f[1] { *ins } else { 0.0 }, if f[3] { *ins } else { 0.0 }));
                    }
                } else {
                    st.push((*hh, 0.0, 0.0));
                }
                let lv: Vec<Level> = st
                    .iter()
                    .map(|(y, io, ii)| {
                        let ro = ro1 + (ro2 - ro1) * (y + hh) / (2.0 * hh);
                        let mut loops = vec![circle((ro - io).max(ro * 1e-3), n)];
                        if tube {
                            let mut c = circle(ri + ii, ni);
                            c.reverse();
                            loops.push(c);
                        }
                        Level { w: *y, loops }
                    })
                    .collect();
                stack(&lv, &mut tris)?;
                self.treated += f.iter().filter(|x| **x).count();
                // stack (x, y, w) -> shape (y -> z, w -> y): (u, v, w) = (z, x, y)
                Some(lift(tris, &|p: V3| s2w.point(v3(p.y, p.z, p.x)), *tag))
            }
            Shape::Extrude { poly, hd, .. } => {
                if self.picks.is_empty() || self.picks.iter().any(|p| matches!(p, Pick::Along(_))) {
                    return None;
                }
                let mut base = poly.clone();
                if area2(&base) < 0.0 {
                    base.reverse();
                }
                let (fz, bz) = (dirw(v3(0., 0., 1.)), dirw(v3(0., 0., -1.)));
                let n = base.len();
                let step = (n / 48).max(1);
                let samples = |z: f64, nc: V3| -> Vec<(V3, V3, V3)> {
                    (0..n)
                        .step_by(step)
                        .map(|i| {
                            let (a, b) = (base[i], base[(i + 1) % n]);
                            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                            let l = (dx * dx + dy * dy).sqrt().max(1e-300);
                            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                            (s2w.point(v3(mid[0], mid[1], z)), nc, dirw(v3(dy / l, -dx / l, 0.0)))
                        })
                        .collect()
                };
                let bot = self.face_picked(bz) && self.exposed(&samples(-hd, bz))?;
                let top = self.face_picked(fz) && self.exposed(&samples(*hd, fz))?;
                let rr = rs.min(*hd);
                let lv = prism_levels(&[base], -hd, *hd, &[bot], &[top], rr, self.chamfer, nb)?;
                stack(&lv, &mut tris)?;
                self.treated += bot as usize + top as usize;
                Some(lift(tris, &|p: V3| s2w.point(p), *tag))
            }
            _ => None,
        }
    }

    /// A cutter, flared where it opens through a picked face of what it cuts.
    fn cutter(&mut self, node: &Node, planes: &[Plane]) -> Option<Solid> {
        let Node::Prim { shape, w2s, k, .. } = node else { return None };
        let s2w = inverse(w2s);
        let rs = self.r / k.max(1e-12);
        let nb = arc_segs(self.r, self.chamfer);
        let dirw = |d: V3| s2w.normal(d).norm();
        // the stacking axis and the outline of the cutter
        let (axis_local, z0, z1, outline, round): (usize, f64, f64, Vec<P2>, Option<(f64, f64)>) = match shape {
            Shape::Cyl { r1, r2, hh, .. } => (1, -hh, *hh, Vec::new(), Some((*r1, *r2))),
            Shape::Extrude { poly, hd, .. } => {
                let mut b = poly.clone();
                if area2(&b) < 0.0 {
                    b.reverse();
                }
                (2, -hd, *hd, b, None)
            }
            Shape::Box { h, .. } => {
                // stack along the box axis that some plane runs across (y first)
                let mut ax = 1;
                for a in [1usize, 0, 2] {
                    let mut e = V3::ZERO;
                    e.set(a, 1.0);
                    let d = dirw(e);
                    if planes.iter().any(|p| p.n.dot(d).abs() > 0.999) {
                        ax = a;
                        break;
                    }
                }
                let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
                let (hu, hv) = (h.get(u), h.get(v));
                (ax, -h.get(ax), h.get(ax), vec![[-hu, -hv], [hu, -hv], [hu, hv], [-hu, hv]], None)
            }
            _ => return None,
        };
        let (u, v) = ((axis_local + 1) % 3, (axis_local + 2) % 3);
        let to_shape = move |p: V3| {
            let mut q = V3::ZERO;
            q.set(u, p.x);
            q.set(v, p.y);
            q.set(axis_local, p.z);
            q
        };
        let mut e = V3::ZERO;
        e.set(axis_local, 1.0);
        let ax_w = dirw(e);
        let (lo, hi) = (s2w.point(to_shape(v3(0.0, 0.0, z0))), s2w.point(to_shape(v3(0.0, 0.0, z1))));
        // flares: (plane height along the axis, +1 if the material is below it)
        let mut flares: Vec<(f64, f64)> = Vec::new();
        for pl in planes {
            let c = pl.n.dot(ax_w);
            if c.abs() < 0.999 {
                // a slanted cutter is fine as long as it stays clear of the face
                let ext = match round {
                    Some((a, b)) => a.max(b),
                    None => outline.iter().fold(0.0f64, |m, q| m.max((q[0] * q[0] + q[1] * q[1]).sqrt())),
                } * k;
                let near = (0..=16).any(|i| {
                    let q = lo.lerp(hi, i as f64 / 16.0);
                    (q - pl.p).dot(pl.n).abs() < ext + self.r && self.body.dist(q) < ext + self.r
                });
                if near {
                    return None;
                }
                continue;
            }
            // plane height in the cutter's own frame
            let pl_local = w2s.point(pl.p).get(axis_local);
            if pl_local <= z0 + 1e-12 || pl_local >= z1 - 1e-12 {
                continue;
            }
            let s = c.signum(); // face normal along +axis: material below
            // samples on the cutter outline at the plane
            let ring: Vec<P2> = match round {
                Some((r1, r2)) => {
                    let rad = r1 + (r2 - r1) * (pl_local - z0) / (z1 - z0);
                    circle(rad, 16)
                }
                None => {
                    let n = outline.len();
                    let st = (n / 32).max(1);
                    (0..n).step_by(st).map(|i| [(outline[i][0] + outline[(i + 1) % n][0]) * 0.5, (outline[i][1] + outline[(i + 1) % n][1]) * 0.5]).collect()
                }
            };
            let nring = ring.len();
            let samples: Vec<(V3, V3, V3)> = (0..nring)
                .map(|i| {
                    let q = ring[i];
                    let nrm = match round {
                        Some(_) => {
                            let l = (q[0] * q[0] + q[1] * q[1]).sqrt().max(1e-300);
                            [q[0] / l, q[1] / l]
                        }
                        None => {
                            // midpoint of edge i: outward normal of that edge
                            let n = outline.len();
                            let st = (n / 32).max(1);
                            let (a, b) = (outline[(i * st) % n], outline[(i * st + 1) % n]);
                            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                            let l = (dx * dx + dy * dy).sqrt().max(1e-300);
                            [dy / l, -dx / l]
                        }
                    };
                    let p = s2w.point(to_shape(v3(q[0], q[1], pl_local)));
                    // the body's wall here faces into the cutter
                    let nw = -dirw(to_shape(v3(nrm[0], nrm[1], 0.0)));
                    (p, pl.n, nw)
                })
                .collect();
            if self.exposed(&samples)? {
                flares.push((pl_local, s));
            }
        }
        flares.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        flares.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
        let rr = rs;
        let prof = band(rr, self.chamfer, nb);
        // levels: (w, grow)
        let mut st: Vec<(f64, f64)> = Vec::new();
        let (mut lo_w, mut hi_w) = (z0, z1);
        for (zp, s) in &flares {
            if *s > 0.0 {
                hi_w = hi_w.max(zp + 2.0 * rr);
            } else {
                lo_w = lo_w.min(zp - 2.0 * rr);
            }
        }
        st.push((lo_w, 0.0));
        for (zp, s) in &flares {
            let mut seg: Vec<(f64, f64)> = prof.iter().map(|(ins, dep)| (zp - s * dep, *ins)).collect();
            // outside the face: keep the full width a little, then come back
            seg.push((zp + s * 2.0 * rr, rr));
            seg.push((zp + s * 3.0 * rr, 0.0));
            seg.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            for (w, g) in seg {
                let w = w.clamp(lo_w, hi_w);
                match st.last() {
                    Some(l) if w <= l.0 + 1e-12 => {
                        if (w - l.0).abs() < 1e-12 && g > l.1 {
                            st.pop();
                            st.push((w, g));
                        } else if w < l.0 - 1e-12 {
                            return None;
                        }
                    }
                    _ => st.push((w, g)),
                }
            }
        }
        if st.last().map(|l| l.0 < hi_w - 1e-12).unwrap_or(true) {
            st.push((hi_w, if st.last().map(|l| (l.0 - hi_w).abs() < 1e-12).unwrap_or(false) { st.last().unwrap().1 } else { 0.0 }));
        }
        let mut lv = Vec::new();
        let ncut = round.map(|(r1, r2)| circle_segs(r1.max(r2) * k)).unwrap_or(0);
        for (w, g) in &st {
            let l = match round {
                Some((r1, r2)) => {
                    let t = ((w - z0) / (z1 - z0)).clamp(0.0, 1.0);
                    circle(r1 + (r2 - r1) * t + g, ncut)
                }
                None => offset(&outline, -g)?,
            };
            lv.push(Level { w: *w, loops: vec![l] });
        }
        let mut tris = Vec::new();
        stack(&lv, &mut tris)?;
        self.treated += flares.len();
        Some(lift(tris, &move |p: V3| s2w.point(to_shape(p)), -1.0))
    }
}

fn flat_prims<'a>(n: &'a Node, out: &mut Vec<&'a Node>) -> Option<()> {
    match n {
        Node::Prim { .. } => out.push(n),
        Node::Union(v) => {
            for c in v {
                flat_prims(c, out)?;
            }
        }
        Node::Diff(..) => return None,
    }
    Some(())
}

/// Fillet / chamfer picked edges of `pieces` (world space) as exact geometry.
/// None when the shape has parts this cannot do exactly (the caller then meshes the field).
pub fn edge_treat(pieces: &[Piece], picks: &[Pick], r: f64, chamfer: bool) -> Option<Mesh> {
    let nodes = pieces.iter().map(|p| tree(p, &M4::identity(), 1.0, None)).collect::<Option<Vec<_>>>();
    if nodes.is_none() && std::env::var_os("MESHORA_DEBUG").is_some() {
        eprintln!("exact edges: shape has parts other than boxes, cylinders, tubes and extrusions");
    }
    let nodes = nodes?;
    let root = if nodes.len() == 1 { nodes.into_iter().next()? } else { Node::Union(nodes) };
    let body = Field::new(pieces.to_vec(), Vec::new(), 0.0, 0.0);
    let mut cx = Ctx { body: &body, picks, r, chamfer, treated: 0 };
    let s = cx.solid(&root);
    if std::env::var_os("MESHORA_DEBUG").is_some() {
        eprintln!("exact edges: {}", if s.is_some() { "done" } else { "not possible, using the field" });
    }
    let s = s?;
    if s.tris.is_empty() {
        return None;
    }
    Some(to_mesh(&s))
}

/// World-space solid to a mesh with face normals smoothed across soft edges and box UVs.
pub fn to_mesh(s: &Solid) -> Mesh {
    let mut m = Mesh::new();
    for (t, tag) in &s.tris {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).norm();
        let mat = if *tag >= 1.0 { Some(*tag as usize - 1) } else { None };
        m.tris.push(Tri { v: [Vertex::new(t[0], n), Vertex::new(t[1], n), Vertex::new(t[2], n)], mat, wrap: [0.0; 2], part: 0, fine: 0.0, detail: 0.0 });
    }
    m.smooth(35.0);
    m.reproject_uv(1);
    m
}

/// Split a triangle soup into its connected shells (triangles that share an edge).
pub fn shells(m: &Mesh) -> Vec<Mesh> {
    use std::collections::HashMap;
    let q = |p: V3| ((p.x * 1e8).round() as i64, (p.y * 1e8).round() as i64, (p.z * 1e8).round() as i64);
    let mut vid: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut edge: HashMap<(usize, usize), usize> = HashMap::new();
    let mut parent: Vec<usize> = (0..m.tris.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for (ti, t) in m.tris.iter().enumerate() {
        let ids: Vec<usize> = t.v.iter().map(|v| {
            let n = vid.len();
            *vid.entry(q(v.p)).or_insert(n)
        }).collect();
        for k in 0..3 {
            let (a, b) = (ids[k], ids[(k + 1) % 3]);
            let e = (a.min(b), a.max(b));
            if let Some(&o) = edge.get(&e) {
                let (x, y) = (find(&mut parent, o), find(&mut parent, ti));
                if x != y {
                    parent[x] = y;
                }
            } else {
                edge.insert(e, ti);
            }
        }
    }
    let mut groups: HashMap<usize, Mesh> = HashMap::new();
    let mut order = Vec::new();
    for (ti, t) in m.tris.iter().enumerate() {
        let r = find(&mut parent, ti);
        groups.entry(r).or_insert_with(|| {
            order.push(r);
            Mesh::new()
        }).tris.push(t.clone());
    }
    order.into_iter().filter_map(|r| groups.remove(&r)).collect()
}

/// One closed solid from a soup of closed shells that may overlap (a + b + c), or None
/// when a shell is not closed.
pub fn solid_union(m: &Mesh) -> Option<Mesh> {
    let parts = shells(m);
    if parts.len() <= 1 {
        return mesh_mfd(m).map(|_| m.clone());
    }
    let mut acc: Option<Mesh> = None;
    for p in parts {
        acc = Some(match acc {
            None => {
                mesh_mfd(&p)?;
                p
            }
            Some(a) => mesh_boolean(&a, &p, '+')?,
        });
    }
    acc
}

/// The part (named piece) most of the mesh belongs to.
pub fn main_part(m: &Mesh) -> u32 {
    let mut count: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for t in &m.tris {
        *count.entry(t.part).or_default() += 1;
    }
    count.into_iter().max_by_key(|(p, n)| (*n, std::cmp::Reverse(*p))).map(|(p, _)| p).unwrap_or(0)
}

//! Constructive solid geometry with a BSP tree (union / difference / intersection).
use crate::math::*;
use crate::mesh::*;

const EPS: f64 = 1e-6;

#[derive(Clone, Copy, Debug)]
struct Plane {
    n: V3,
    w: f64,
}

impl Plane {
    fn from_points(a: V3, b: V3, c: V3) -> Option<Plane> {
        let n = (b - a).cross(c - a);
        let l = n.len();
        if l < 1e-14 {
            return None;
        }
        let n = n / l;
        Some(Plane { n, w: n.dot(a) })
    }
    fn flip(&mut self) {
        self.n = -self.n;
        self.w = -self.w;
    }
}

#[derive(Clone, Debug)]
struct Poly {
    v: Vec<Vertex>,
    plane: Plane,
    mat: Option<usize>,
    wrap: [f64; 2],
    part: u32,
    fine: f32,
    detail: f32,
}

impl Poly {
    fn flip(&mut self) {
        self.v.reverse();
        for x in self.v.iter_mut() {
            x.n = -x.n;
        }
        self.plane.flip();
    }
}

const COPLANAR: u8 = 0;
const FRONT: u8 = 1;
const BACK: u8 = 2;
const SPANNING: u8 = 3;

fn split(
    pl: &Plane,
    poly: &Poly,
    cof: &mut Vec<Poly>,
    cob: &mut Vec<Poly>,
    front: &mut Vec<Poly>,
    back: &mut Vec<Poly>,
) {
    let mut ptype = 0u8;
    let types: Vec<u8> = poly
        .v
        .iter()
        .map(|v| {
            let t = pl.n.dot(v.p) - pl.w;
            let ty = if t < -EPS { BACK } else if t > EPS { FRONT } else { COPLANAR };
            ptype |= ty;
            ty
        })
        .collect();
    match ptype {
        COPLANAR => {
            if pl.n.dot(poly.plane.n) > 0.0 {
                cof.push(poly.clone())
            } else {
                cob.push(poly.clone())
            }
        }
        FRONT => front.push(poly.clone()),
        BACK => back.push(poly.clone()),
        _ => {
            let mut f = Vec::new();
            let mut b = Vec::new();
            let n = poly.v.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let (ti, tj) = (types[i], types[j]);
                let (vi, vj) = (&poly.v[i], &poly.v[j]);
                if ti != BACK {
                    f.push(*vi);
                }
                if ti != FRONT {
                    b.push(*vi);
                }
                if (ti | tj) == SPANNING {
                    let t = (pl.w - pl.n.dot(vi.p)) / pl.n.dot(vj.p - vi.p);
                    let v = vi.lerp(vj, t);
                    f.push(v);
                    b.push(v);
                }
            }
            if f.len() >= 3 {
                front.push(Poly { v: f, plane: poly.plane, mat: poly.mat, wrap: poly.wrap, part: poly.part, fine: poly.fine, detail: poly.detail });
            }
            if b.len() >= 3 {
                back.push(Poly { v: b, plane: poly.plane, mat: poly.mat, wrap: poly.wrap, part: poly.part, fine: poly.fine, detail: poly.detail });
            }
        }
    }
}

#[derive(Default)]
struct Node {
    plane: Option<Plane>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
    polys: Vec<Poly>,
}

impl Node {
    fn new(polys: Vec<Poly>) -> Node {
        let mut n = Node::default();
        n.build(polys);
        n
    }
    fn invert(&mut self) {
        for p in self.polys.iter_mut() {
            p.flip();
        }
        if let Some(pl) = self.plane.as_mut() {
            pl.flip();
        }
        if let Some(f) = self.front.as_mut() {
            f.invert();
        }
        if let Some(b) = self.back.as_mut() {
            b.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }
    fn clip_polygons(&self, polys: Vec<Poly>) -> Vec<Poly> {
        let pl = match self.plane {
            Some(p) => p,
            None => return polys,
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for p in &polys {
            let mut cof = Vec::new();
            let mut cob = Vec::new();
            split(&pl, p, &mut cof, &mut cob, &mut front, &mut back);
            front.extend(cof);
            back.extend(cob);
        }
        let front = match &self.front {
            Some(f) => f.clip_polygons(front),
            None => front,
        };
        let back = match &self.back {
            Some(b) => b.clip_polygons(back),
            None => Vec::new(),
        };
        let mut out = front;
        out.extend(back);
        out
    }
    fn build(&mut self, polys: Vec<Poly>) {
        if polys.is_empty() {
            return;
        }
        if self.plane.is_none() {
            // pick a splitting plane from a sample that balances the tree a bit
            let pick = pick_plane(&polys);
            self.plane = Some(polys[pick].plane);
        }
        let pl = self.plane.unwrap();
        let mut front = Vec::new();
        let mut back = Vec::new();
        let mut cof = Vec::new();
        let mut cob = Vec::new();
        for p in &polys {
            split(&pl, p, &mut cof, &mut cob, &mut front, &mut back);
        }
        self.polys.extend(cof);
        self.polys.extend(cob);
        if !front.is_empty() {
            self.front.get_or_insert_with(|| Box::new(Node::default())).build(front);
        }
        if !back.is_empty() {
            self.back.get_or_insert_with(|| Box::new(Node::default())).build(back);
        }
    }
}

fn pick_plane(polys: &[Poly]) -> usize {
    if polys.len() < 16 {
        return 0;
    }
    let step = (polys.len() / 8).max(1);
    let mut best = 0;
    let mut best_score = i64::MAX;
    for c in (0..polys.len()).step_by(step).take(8) {
        let pl = polys[c].plane;
        let (mut f, mut b, mut s) = (0i64, 0i64, 0i64);
        for p in polys.iter().step_by((polys.len() / 64).max(1)) {
            let mut ty = 0u8;
            for v in &p.v {
                let t = pl.n.dot(v.p) - pl.w;
                ty |= if t < -EPS { BACK } else if t > EPS { FRONT } else { COPLANAR };
            }
            match ty {
                FRONT => f += 1,
                BACK => b += 1,
                SPANNING => s += 1,
                _ => {}
            }
        }
        let score = (f - b).abs() + 4 * s;
        if score < best_score {
            best_score = score;
            best = c;
        }
    }
    best
}

fn to_polys(m: &Mesh) -> Vec<Poly> {
    // triangles written as quad pairs (a,b,c)+(a,c,d) are merged back into one quad when
    // coplanar: half as many polygons makes every BSP step about 2-4x cheaper
    let mut out = Vec::with_capacity(m.tris.len());
    let same = |x: &Vertex, y: &Vertex| (x.p - y.p).len() < 1e-12;
    let mut i = 0;
    while i < m.tris.len() {
        let t = &m.tris[i];
        let Some(plane) = Plane::from_points(t.v[0].p, t.v[1].p, t.v[2].p) else {
            i += 1;
            continue;
        };
        if i + 1 < m.tris.len() {
            let u = &m.tris[i + 1];
            if u.mat == t.mat && u.wrap == t.wrap && same(&u.v[0], &t.v[0]) && same(&u.v[1], &t.v[2]) {
                let d = u.v[2];
                let coplanar = (plane.n.dot(d.p) - plane.w).abs() < 1e-9;
                // convex check: d must lie on the far side of edge a-c from b
                let convex = (t.v[2].p - t.v[0].p).cross(d.p - t.v[0].p).dot(plane.n) > 0.0;
                if coplanar && convex && Plane::from_points(u.v[0].p, u.v[1].p, u.v[2].p).map(|q| q.n.dot(plane.n) > 0.999).unwrap_or(false) {
                    out.push(Poly { v: vec![t.v[0], t.v[1], t.v[2], d], plane, mat: t.mat, wrap: t.wrap, part: t.part, fine: t.fine, detail: t.detail });
                    i += 2;
                    continue;
                }
            }
        }
        out.push(Poly { v: t.v.to_vec(), plane, mat: t.mat, wrap: t.wrap, part: t.part, fine: t.fine, detail: t.detail });
        i += 1;
    }
    out
}

fn to_mesh(polys: Vec<Poly>) -> Mesh {
    let mut m = Mesh::new();
    for p in polys {
        for i in 1..p.v.len() - 1 {
            let t = Tri { v: [p.v[0], p.v[i], p.v[i + 1]], mat: p.mat, wrap: p.wrap, part: p.part, fine: p.fine, detail: p.detail };
            if t.area() > 1e-14 {
                m.tris.push(t);
            }
        }
    }
    m
}

fn overlap(a: &Mesh, b: &Mesh) -> bool {
    let (alo, ahi) = a.bounds();
    let (blo, bhi) = b.bounds();
    !(ahi.x < blo.x || bhi.x < alo.x || ahi.y < blo.y || bhi.y < alo.y || ahi.z < blo.z || bhi.z < alo.z)
}

/// Split polygons into those touching the box (lo, hi) and those clearly outside it.
fn near_far(polys: Vec<Poly>, lo: V3, hi: V3) -> (Vec<Poly>, Vec<Poly>) {
    let e = 1e-5;
    let mut near = Vec::new();
    let mut far = Vec::new();
    for p in polys {
        let mut plo = p.v[0].p;
        let mut phi = p.v[0].p;
        for v in &p.v {
            plo = plo.min(v.p);
            phi = phi.max(v.p);
        }
        let outside = phi.x < lo.x - e || plo.x > hi.x + e || phi.y < lo.y - e || plo.y > hi.y + e || phi.z < lo.z - e || plo.z > hi.z + e;
        if outside { far.push(p) } else { near.push(p) }
    }
    (near, far)
}

fn flip_all(p: &mut [Poly]) {
    for x in p.iter_mut() {
        x.flip();
    }
}

fn with_cut_material(a: &Mesh, b: &Mesh) -> Mesh {
    // cut faces with no material inherit the material of the solid being cut
    let mut bm = b.clone();
    if let Some(mm) = a.tris.iter().find_map(|t| t.mat) {
        bm.set_material(mm, true);
    }
    bm
}

// Only polygons near the other solid are clipped, so faces far from a cut are never split
// by the cutter's planes (fewer triangles, cleaner topology). Classification still uses
// full BSP trees of both solids, so the result stays correct.

pub fn union(a: &Mesh, b: &Mesh) -> Mesh {
    if a.tris.is_empty() || b.tris.is_empty() || !overlap(a, b) {
        let mut m = a.clone();
        m.merge(b);
        return m;
    }
    // closed solids: robust boolean (always a closed result); else the BSP below
    if let Some(mut m) = crate::brep::mesh_boolean(a, b, '+') {
        m.pieces = a.pieces.iter().chain(&b.pieces).cloned().collect();
        return m;
    }
    let (alo, ahi) = a.bounds();
    let (blo, bhi) = b.bounds();
    let ta = Node::new(to_polys(a));
    let tb = Node::new(to_polys(b));
    let (an, af) = near_far(to_polys(a), blo, bhi);
    let (bn, bf) = near_far(to_polys(b), alo, ahi);
    let mut out = af;
    // a outside b
    out.extend(tb.clip_polygons(an));
    // b outside a, without faces that duplicate a's surface
    let mut bp = ta.clip_polygons(bn);
    flip_all(&mut bp);
    bp = ta.clip_polygons(bp);
    flip_all(&mut bp);
    out.extend(bp);
    out.extend(bf);
    let mut m = to_mesh(out);
    m.pieces = a.pieces.iter().chain(&b.pieces).cloned().collect();
    m
}

pub fn subtract(a: &Mesh, b: &Mesh) -> Mesh {
    if a.tris.is_empty() || b.tris.is_empty() || !overlap(a, b) {
        return a.clone();
    }
    let bm = with_cut_material(a, b);
    if let Some(sa) = crate::brep::solid_union(a) {
        if let Some(mut m) = crate::brep::mesh_boolean(&sa, &crate::brep::solid_union(&bm).unwrap_or(bm.clone()), '-') {
            // one closed solid: it is one part
            let p = crate::brep::main_part(a);
            m.tris.iter_mut().for_each(|t| t.part = p);
            return m;
        }
    }
    let (blo, bhi) = bm.bounds();
    let mut ta = Node::new(to_polys(a));
    let tb = Node::new(to_polys(&bm));
    let (mut an, af) = near_far(to_polys(a), blo, bhi);
    let mut out = af;
    // a outside b
    flip_all(&mut an);
    let mut ap = tb.clip_polygons(an);
    flip_all(&mut ap);
    out.extend(ap);
    // b inside a, turned inside out
    ta.invert();
    let mut bp = ta.clip_polygons(to_polys(&bm));
    flip_all(&mut bp);
    bp = ta.clip_polygons(bp);
    out.extend(bp);
    to_mesh(out)
}

pub fn intersect(a: &Mesh, b: &Mesh) -> Mesh {
    if a.tris.is_empty() || b.tris.is_empty() || !overlap(a, b) {
        return Mesh::new();
    }
    let bm = with_cut_material(a, b);
    if let Some(sa) = crate::brep::solid_union(a) {
        if let Some(mut m) = crate::brep::mesh_boolean(&sa, &crate::brep::solid_union(&bm).unwrap_or(bm.clone()), '&') {
            let p = crate::brep::main_part(a);
            m.tris.iter_mut().for_each(|t| t.part = p);
            return m;
        }
    }
    let mut ta = Node::new(to_polys(a));
    let mut tb = Node::new(to_polys(&bm));
    ta.invert();
    tb.invert();
    // a inside b
    let mut ap = to_polys(a);
    flip_all(&mut ap);
    let mut ap = tb.clip_polygons(ap);
    flip_all(&mut ap);
    // b inside a, without duplicate coplanar faces
    let mut bp = ta.clip_polygons(to_polys(&bm));
    flip_all(&mut bp);
    bp = ta.clip_polygons(bp);
    flip_all(&mut bp);
    let mut out = ap;
    out.extend(bp);
    to_mesh(out)
}

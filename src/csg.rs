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
                front.push(Poly { v: f, plane: poly.plane, mat: poly.mat });
            }
            if b.len() >= 3 {
                back.push(Poly { v: b, plane: poly.plane, mat: poly.mat });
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
    fn clip_to(&mut self, other: &Node) {
        let polys = std::mem::take(&mut self.polys);
        self.polys = other.clip_polygons(polys);
        if let Some(f) = self.front.as_mut() {
            f.clip_to(other);
        }
        if let Some(b) = self.back.as_mut() {
            b.clip_to(other);
        }
    }
    fn all(&self, out: &mut Vec<Poly>) {
        out.extend(self.polys.iter().cloned());
        if let Some(f) = &self.front {
            f.all(out);
        }
        if let Some(b) = &self.back {
            b.all(out);
        }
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
    m.tris
        .iter()
        .filter_map(|t| {
            Plane::from_points(t.v[0].p, t.v[1].p, t.v[2].p).map(|plane| Poly { v: t.v.to_vec(), plane, mat: t.mat })
        })
        .collect()
}

fn to_mesh(polys: Vec<Poly>) -> Mesh {
    let mut m = Mesh::new();
    for p in polys {
        for i in 1..p.v.len() - 1 {
            let t = Tri { v: [p.v[0], p.v[i], p.v[i + 1]], mat: p.mat };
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

pub fn union(a: &Mesh, b: &Mesh) -> Mesh {
    if a.tris.is_empty() || b.tris.is_empty() || !overlap(a, b) {
        let mut m = a.clone();
        m.merge(b);
        return m;
    }
    let mut na = Node::new(to_polys(a));
    let mut nb = Node::new(to_polys(b));
    na.clip_to(&nb);
    nb.clip_to(&na);
    nb.invert();
    nb.clip_to(&na);
    nb.invert();
    let mut bp = Vec::new();
    nb.all(&mut bp);
    na.build(bp);
    let mut out = Vec::new();
    na.all(&mut out);
    to_mesh(out)
}

pub fn subtract(a: &Mesh, b: &Mesh) -> Mesh {
    if a.tris.is_empty() || b.tris.is_empty() || !overlap(a, b) {
        return a.clone();
    }
    // cut faces with no material inherit the material of the solid being cut
    let base_mat = a.tris.iter().find_map(|t| t.mat);
    let mut bm = b.clone();
    if let Some(mm) = base_mat {
        bm.set_material(mm, true);
    }
    let mut na = Node::new(to_polys(a));
    let mut nb = Node::new(to_polys(&bm));
    na.invert();
    na.clip_to(&nb);
    nb.clip_to(&na);
    nb.invert();
    nb.clip_to(&na);
    nb.invert();
    let mut bp = Vec::new();
    nb.all(&mut bp);
    na.build(bp);
    na.invert();
    let mut out = Vec::new();
    na.all(&mut out);
    to_mesh(out)
}

pub fn intersect(a: &Mesh, b: &Mesh) -> Mesh {
    if a.tris.is_empty() || b.tris.is_empty() || !overlap(a, b) {
        return Mesh::new();
    }
    let base_mat = a.tris.iter().find_map(|t| t.mat);
    let mut bm = b.clone();
    if let Some(mm) = base_mat {
        bm.set_material(mm, true);
    }
    let mut na = Node::new(to_polys(a));
    let mut nb = Node::new(to_polys(&bm));
    na.invert();
    nb.clip_to(&na);
    nb.invert();
    na.clip_to(&nb);
    nb.clip_to(&na);
    let mut bp = Vec::new();
    nb.all(&mut bp);
    na.build(bp);
    na.invert();
    let mut out = Vec::new();
    na.all(&mut out);
    to_mesh(out)
}

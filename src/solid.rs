//! Any closed mesh as a distance field, so lofts, sweeps, subdivided shapes and cuts can be
//! melted into a `blend(...)` like basic shapes. The nearest triangle is found through a box
//! tree; the sign comes from angle-weighted normals; and the flat triangles are bulged out
//! to the curve their smooth corner normals describe, so facets do not show in the result.
use crate::math::*;
use crate::mesh::Mesh;

type Key = [i64; 3];

fn key(p: V3) -> Key {
    [(p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64]
}

struct T {
    p: [V3; 3],
    /// shading normals at the corners
    s: [V3; 3],
    face: V3,
    /// normals that decide inside / outside when the nearest point is a corner or an edge
    corner: [V3; 3],
    edge: [V3; 3],
}

struct Node {
    lo: V3,
    hi: V3,
    /// leaf: first triangle and count; inner: right child and 0 (left child is the next node)
    at: u32,
    n: u32,
}

struct Tree {
    tris: Vec<T>,
    nodes: Vec<Node>,
}

pub struct Solid {
    all: Tree,
    /// one tree per material when there are several
    mats: Vec<(Option<usize>, Tree)>,
    lo: V3,
    hi: V3,
    /// average wall: 2 x volume / area
    pub thin: f64,
}

impl std::fmt::Debug for Solid {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Solid({} triangles)", self.all.tris.len())
    }
}

fn box_d2(p: V3, n: &Node) -> f64 {
    let q = (n.lo - p).max(p - n.hi).max(V3::ZERO);
    q.dot(q)
}

/// Closest point of a triangle: point, corner weights, and where it lies
/// (0 = face, 1..=3 corner, 4..=6 edge 01, 12, 20).
fn closest(p: V3, t: &[V3; 3]) -> (V3, [f64; 3], usize) {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1., 0., 0.], 1);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0., 1., 0.], 2);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, [1. - v, v, 0.], 4);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0., 0., 1.], 3);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, [1. - w, 0., w], 6);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, [0., 1. - w, w], 5);
    }
    let k = 1.0 / (va + vb + vc);
    let (v, w) = (vb * k, vc * k);
    (a + ab * v + ac * w, [1. - v - w, v, w], 0)
}

impl T {
    /// How far the curve through the corner normals stands out of the flat triangle here.
    fn bulge(&self, c: V3, w: &[f64; 3]) -> f64 {
        let mut o = V3::ZERO;
        for k in 0..3 {
            o = o - self.s[k] * ((c - self.p[k]).dot(self.s[k]) * w[k]);
        }
        o.dot(self.face) * 0.75
    }
}

impl Tree {
    fn build(mut tris: Vec<T>) -> Tree {
        let mut nodes = Vec::with_capacity(tris.len());
        fn split(tris: &mut [T], at: usize, nodes: &mut Vec<Node>) {
            let (mut lo, mut hi) = (tris[0].p[0], tris[0].p[0]);
            let (mut clo, mut chi) = (V3::ZERO + v3(1., 1., 1.) * f64::INFINITY, v3(1., 1., 1.) * f64::NEG_INFINITY);
            let mid = |t: &T| (t.p[0] + t.p[1] + t.p[2]) / 3.0;
            for t in tris.iter() {
                for p in t.p {
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                clo = clo.min(mid(t));
                chi = chi.max(mid(t));
            }
            let me = nodes.len();
            nodes.push(Node { lo, hi, at: at as u32, n: tris.len() as u32 });
            if tris.len() <= 4 {
                return;
            }
            let d = chi - clo;
            let ax = if d.x >= d.y && d.x >= d.z { 0 } else if d.y >= d.z { 1 } else { 2 };
            let h = tris.len() / 2;
            tris.select_nth_unstable_by(h, |a, b| mid(a).get(ax).total_cmp(&mid(b).get(ax)));
            let (l, r) = tris.split_at_mut(h);
            split(l, at, nodes);
            nodes[me].at = nodes.len() as u32;
            nodes[me].n = 0;
            split(r, at + h, nodes);
        }
        split(&mut tris, 0, &mut nodes);
        Tree { tris, nodes }
    }
    fn nearest(&self, p: V3) -> (&T, V3, [f64; 3], usize, f64) {
        let mut best = (&self.tris[0], V3::ZERO, [0.0; 3], 0usize, f64::INFINITY);
        let mut stack = [(0u32, 0.0f64); 64];
        let mut top = 1;
        stack[0] = (0, box_d2(p, &self.nodes[0]));
        while top > 0 {
            top -= 1;
            let (i, d) = stack[top];
            if d >= best.4 {
                continue;
            }
            let n = &self.nodes[i as usize];
            if n.n > 0 {
                for t in &self.tris[n.at as usize..(n.at + n.n) as usize] {
                    let (c, w, f) = closest(p, &t.p);
                    let e = p - c;
                    let d = e.dot(e);
                    if d < best.4 {
                        best = (t, c, w, f, d);
                    }
                }
                continue;
            }
            let (l, r) = (i + 1, n.at);
            let (dl, dr) = (box_d2(p, &self.nodes[l as usize]), box_d2(p, &self.nodes[r as usize]));
            // the closer child is looked at first
            let (a, b) = if dl <= dr { ((r, dr), (l, dl)) } else { ((l, dl), (r, dr)) };
            stack[top] = a;
            stack[top + 1] = b;
            top += 2;
        }
        best
    }
    fn dist(&self, p: V3) -> f64 {
        let (t, c, w, f, d2) = self.nearest(p);
        let n = match f {
            0 => t.face,
            1..=3 => t.corner[f - 1],
            _ => t.edge[f - 4],
        };
        let s = if (p - c).dot(n) < 0.0 { -1.0 } else { 1.0 };
        s * d2.sqrt() - t.bulge(c, &w)
    }
}

impl Solid {
    /// None when the mesh is not closed (every edge used once in each direction).
    pub fn new(m: &Mesh) -> Option<Solid> {
        if m.tris.len() < 4 {
            return None;
        }
        let mut edges: crate::par::FastMap<(Key, Key), (i32, V3)> = Default::default();
        let mut corners: crate::par::FastMap<Key, V3> = Default::default();
        let (mut vol, mut area) = (0.0, 0.0);
        for t in &m.tris {
            let k = [key(t.v[0].p), key(t.v[1].p), key(t.v[2].p)];
            let n = t.face_normal();
            area += t.area();
            vol += t.v[0].p.dot(t.v[1].p.cross(t.v[2].p)) / 6.0;
            for i in 0..3 {
                let (a, b) = (k[i], k[(i + 1) % 3]);
                if a != b {
                    let e = edges.entry(if a < b { (a, b) } else { (b, a) }).or_insert((0, V3::ZERO));
                    e.0 += if a < b { 1 } else { -1 };
                    e.1 = e.1 + n;
                }
                let (u, v) = ((t.v[(i + 1) % 3].p - t.v[i].p).norm(), (t.v[(i + 2) % 3].p - t.v[i].p).norm());
                let c = corners.entry(a).or_insert(V3::ZERO);
                *c = *c + n * u.dot(v).clamp(-1.0, 1.0).acos();
            }
        }
        if edges.values().any(|e| e.0 != 0) || vol <= 0.0 {
            return None;
        }
        let make = |keep: &dyn Fn(Option<usize>) -> bool| -> Tree {
            Tree::build(
                m.tris
                    .iter()
                    .filter(|t| keep(t.mat) && t.area() > 1e-14)
                    .map(|t| {
                        let k = [key(t.v[0].p), key(t.v[1].p), key(t.v[2].p)];
                        let face = t.face_normal();
                        T {
                            p: [t.v[0].p, t.v[1].p, t.v[2].p],
                            s: [0, 1, 2].map(|i| if t.v[i].n.dot(face) > 0.3 { t.v[i].n.norm() } else { face }),
                            face,
                            corner: k.map(|x| corners[&x]),
                            edge: [0, 1, 2].map(|i| {
                                let (a, b) = (k[i], k[(i + 1) % 3]);
                                edges.get(&if a < b { (a, b) } else { (b, a) }).map(|e| e.1).unwrap_or(face)
                            }),
                        }
                    })
                    .collect(),
            )
        };
        let mut used: Vec<Option<usize>> = m.tris.iter().map(|t| t.mat).collect();
        used.sort();
        used.dedup();
        let mats = if used.len() > 1 { used.iter().map(|&u| (u, make(&|x| x == u))).collect() } else { Vec::new() };
        let all = make(&|_| true);
        let out = all.tris.iter().map(|t| t.bulge((t.p[0] + t.p[1] + t.p[2]) / 3.0, &[1.0 / 3.0; 3])).fold(0.0, f64::max);
        let (lo, hi) = m.bounds();
        let e = v3(1., 1., 1.) * (out * 1.2);
        Some(Solid { all, mats, lo: lo - e, hi: hi + e, thin: 2.0 * vol / area.max(1e-12) })
    }
    pub fn dist(&self, p: V3) -> f64 {
        self.all.dist(p)
    }
    pub fn bounds(&self) -> (V3, V3) {
        (self.lo, self.hi)
    }
    /// Distance to the faces of each material (only when there are several).
    pub fn per_material(&self, p: V3) -> Vec<(Option<usize>, f64)> {
        self.mats.iter().map(|(m, t)| (*m, t.nearest(p).4.sqrt())).collect()
    }
    /// The material of the face nearest to p.
    pub fn material(&self, p: V3) -> Option<Option<usize>> {
        self.per_material(p).into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_ball_of_triangles_reads_like_a_sphere() {
        let s = Solid::new(&crate::prim::sphere(0.5, 24)).unwrap();
        for i in 0..400 {
            let r = |k: i64| crate::noise::rnd(i, k, 7) * 1.6 - 0.8;
            let p = v3(r(1), r(2), r(3));
            let off = (s.dist(p) - (p.len() - 0.5)).abs();
            // flat triangles alone would be off by up to 8 mm
            assert!(off < if (p.len() - 0.5).abs() < 0.05 { 0.0025 } else { 0.007 } || p.len() < 0.2, "{p:?} {off}");
        }
    }
}

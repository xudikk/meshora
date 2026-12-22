//! Smooth blending of basic shapes: every primitive also remembers what it is (a distance
//! function), so `blend(...)` can melt parts together with soft fillets instead of
//! stacking them. The blended field is turned back into triangles with surface nets,
//! projected onto the exact surface and simplified where it is flat.
use crate::math::*;
use crate::mesh::*;
use std::sync::Arc;

/// A basic shape in its own coordinates (centred like the primitive that made it).
#[derive(Debug, Clone)]
pub enum Shape {
    /// half sizes and corner radius
    Box { h: V3, r: f64 },
    Sphere { r: f64 },
    /// frustum along Y: bottom radius, top radius, half height, edge round (r1 == r2 only)
    Cyl { r1: f64, r2: f64, hh: f64, round: f64 },
    Capsule { r: f64, half: f64 },
    Torus { big: f64, small: f64 },
    /// superellipsoid (cushion): half sizes and squareness (1 = ellipsoid, small = boxy)
    Super { a: V3, e: f64 },
    Tube { r: f64, hh: f64, t: f64 },
    /// polygon in XY extruded along Z (half depth), edges rounded
    Extrude { poly: Vec<[f64; 2]>, hd: f64, round: f64 },
    /// closed profile in (radius, y) turned around Y
    Lathe { poly: Vec<[f64; 2]> },
    /// an earlier blend, so blends can be placed and blended again
    Blend(Arc<Field>),
    /// any closed mesh (loft, sweep, cut, subdivided shape)
    Solid(Arc<crate::solid::Solid>),
    /// `base` with some of its edges rounded or chamfered (see EdgeOp)
    Edged { base: Arc<Shape>, op: Arc<EdgeOp> },
}

/// Which edges `.fillet(r, edges: ...)` / `.chamfer(c, edges: ...)` touch, in world directions.
#[derive(Debug, Clone, Copy)]
pub enum Pick {
    /// edges of flat faces whose outside points this way (top = +Y)
    Face(V3),
    /// straight edges running along this axis
    Along(V3),
}

/// Rounds (or chamfers) chosen edges of the shape it wraps. Works on the flat faces of
/// boxes, cylinders, tubes and extrusions, and on the rims that cuts leave behind.
#[derive(Debug, Clone)]
pub struct EdgeOp {
    /// empty = every edge
    pub picks: Vec<Pick>,
    /// size in shape units
    pub r: f64,
    pub chamfer: bool,
    /// shape -> world (for matching picks)
    pub to_world: M4,
    /// weights of the fixed edges of the core shape (box: 12, cylinder/tube: top, bottom)
    wts: Vec<f64>,
    /// fast lookup for long extrusion outlines
    index: Option<Arc<PolyIndex>>,
    /// box faces whose whole edge loop is treated (done along the face's outline, so the
    /// treatment follows corners rounded earlier)
    loops: [bool; 6],
    /// box edges: largest treatment so far (this one and earlier ones): size, chamfer
    corner: [Option<(f64, bool)>; 12],
}

fn box_edge(i: usize, j: usize) -> usize {
    let (a, b) = (i.min(j), i.max(j));
    BOX_EDGES.iter().position(|&x| x == (a, b)).unwrap_or(0)
}

const FACE_N: [V3; 6] = [V3 { x: 1., y: 0., z: 0. }, V3 { x: -1., y: 0., z: 0. }, V3 { x: 0., y: 1., z: 0. }, V3 { x: 0., y: -1., z: 0. }, V3 { x: 0., y: 0., z: 1. }, V3 { x: 0., y: 0., z: -1. }];
const BOX_EDGES: [(usize, usize); 12] = [(0, 2), (0, 3), (0, 4), (0, 5), (1, 2), (1, 3), (1, 4), (1, 5), (2, 4), (2, 5), (3, 4), (3, 5)];

fn grad_of(f: impl Fn(V3) -> f64, p: V3, e: f64) -> V3 {
    v3(f(p + v3(e, 0., 0.)) - f(p - v3(e, 0., 0.)), f(p + v3(0., e, 0.)) - f(p - v3(0., e, 0.)), f(p + v3(0., 0., e)) - f(p - v3(0., 0., e))) / (2.0 * e)
}

impl EdgeOp {
    pub fn new(picks: Vec<Pick>, r: f64, chamfer: bool, to_world: M4, base: &Shape) -> EdgeOp {
        let core = base.core();
        let index = match core {
            Shape::Extrude { poly, .. } if poly.len() > 48 => Some(Arc::new(PolyIndex::new(poly))),
            _ => None,
        };
        let mut op = EdgeOp { picks, r, chamfer, to_world, wts: Vec::new(), index, loops: [false; 6], corner: [None; 12] };
        let up = v3(0., 1., 0.);
        let side = v3(1., 0., 0.);
        op.wts = match core {
            Shape::Box { .. } => BOX_EDGES.iter().map(|&(i, j)| op.weight(FACE_N[i], true, FACE_N[j], true)).collect(),
            Shape::Cyl { .. } | Shape::Tube { .. } => vec![op.weight(side, false, up, true), op.weight(side, false, -up, true)],
            _ => Vec::new(),
        };
        if let Shape::Box { .. } = core {
            for f in 0..6 {
                op.loops[f] = BOX_EDGES.iter().enumerate().filter(|(_, e)| e.0 == f || e.1 == f).all(|(k, _)| op.wts[k] >= 0.99);
            }
            let mut put = |k: usize, t: (f64, bool)| {
                if op.corner[k].map(|c| t.0 > c.0).unwrap_or(true) {
                    op.corner[k] = Some(t);
                }
            };
            for k in 0..12 {
                if op.wts[k] >= 0.5 {
                    put(k, (r, chamfer));
                }
            }
            let mut s = base;
            while let Shape::Edged { base: b, op: prev } = s {
                for k in 0..12 {
                    if prev.wts.get(k).copied().unwrap_or(0.0) >= 0.5 {
                        put(k, (prev.r, prev.chamfer));
                    }
                }
                s = b;
            }
        }
        op
    }
    /// Signed distance to the box's cross-section across axis `ax`, with its corners
    /// (the box edges along `ax`) rounded or chamfered as treated so far.
    fn section(&self, h: V3, p: V3, ax: usize) -> f64 {
        let (a1, a2) = ((ax + 1) % 3, (ax + 2) % 3);
        let (u, v) = (p.get(a1), p.get(a2));
        let (bu, bv) = (h.get(a1), h.get(a2));
        let k = box_edge(2 * a1 + (u < 0.0) as usize, 2 * a2 + (v < 0.0) as usize);
        let (qx, qy) = (u.abs() - bu, v.abs() - bv);
        match self.corner[k] {
            Some((c, true)) => qx.max(qy).max((qx + qy + c) * std::f64::consts::FRAC_1_SQRT_2),
            Some((rc, false)) => {
                let rc = rc.min(bu).min(bv);
                let (x, y) = (qx + rc, qy + rc);
                len2(x.max(0.0), y.max(0.0)) + x.max(y).min(0.0) - rc
            }
            None => len2(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0),
        }
    }
    /// How many fixed edges were picked (None: depends on cuts or the outline).
    pub fn picked(&self, core: &Shape) -> Option<usize> {
        match core {
            Shape::Box { .. } | Shape::Cyl { .. } | Shape::Tube { .. } => Some(self.wts.iter().filter(|w| **w > 0.5).count()),
            _ => None,
        }
    }
    /// 0..1: is the edge between faces with local normals n1, n2 picked? `flat`: whether
    /// that face may be picked by its direction.
    fn weight(&self, n1: V3, flat1: bool, n2: V3, flat2: bool) -> f64 {
        if self.picks.is_empty() {
            return 1.0;
        }
        let w1 = self.to_world.normal(n1);
        let w2 = self.to_world.normal(n2);
        let t = w1.cross(w2);
        let mut w: f64 = 0.0;
        for pk in &self.picks {
            match *pk {
                Pick::Face(v) => {
                    if flat1 {
                        w = w.max(smoothstep(0.85, 0.95, w1.dot(v)));
                    }
                    if flat2 {
                        w = w.max(smoothstep(0.85, 0.95, w2.dot(v)));
                    }
                }
                Pick::Along(v) => {
                    if t.len() > 1e-6 {
                        w = w.max(smoothstep(0.85, 0.95, t.norm().dot(v).abs()));
                    }
                }
            }
        }
        w
    }
    /// The intersection of two faces with their edge rounded/chamfered, mixed in by w.
    #[inline]
    fn join(&self, a: f64, b: f64, w: f64) -> f64 {
        let m = a.max(b);
        if w <= 0.0 {
            return m;
        }
        let r = self.r;
        let e = if self.chamfer {
            m.max((a + b + r) * std::f64::consts::FRAC_1_SQRT_2)
        } else {
            let (x, y) = (a + r, b + r);
            len2(x.max(0.0), y.max(0.0)) + x.max(y).min(0.0) - r
        };
        m + (e - m) * w
    }
    /// Distance of `base` with this treatment.
    fn apply(&self, base: &Shape, p: V3) -> f64 {
        let r = self.r;
        let core = base.core();
        // an extrusion right under the treatment: one pass over the outline gives both
        let mut ext = None;
        let d0 = match base {
            Shape::Extrude { poly, hd, round } => {
                let (side, g) = match &self.index {
                    Some(ix) => ix.query(p.x, p.y),
                    None => poly_dist_n(poly, p.x, p.y),
                };
                ext = Some((side, g));
                let d2 = side + round;
                let wz = p.z.abs() - (hd - round);
                len2(d2.max(0.0), wz.max(0.0)) + d2.max(wz).min(0.0) - round
            }
            _ => base.dist(p),
        };
        // the treatment only changes the surface within r of an edge
        if d0 < -r || d0 > 2.0 * r {
            return d0;
        }
        let mut d = d0;
        match core {
            Shape::Box { h, .. } => {
                let f = [p.x - h.x, -p.x - h.x, p.y - h.y, -p.y - h.y, p.z - h.z, -p.z - h.z];
                // a face with its whole edge loop picked: treat along its outline
                for (i, &fi) in f.iter().enumerate() {
                    if self.loops[i] && fi > -r {
                        let s = self.section(*h, p, i / 2);
                        if s > -r {
                            d = d.max(self.join(fi, s, 1.0));
                        }
                    }
                }
                for (k, &(i, j)) in BOX_EDGES.iter().enumerate() {
                    if self.wts[k] > 0.0 && !self.loops[i] && !self.loops[j] && f[i] > -r && f[j] > -r {
                        d = d.max(self.join(f[i], f[j], self.wts[k]));
                    }
                }
            }
            Shape::Cyl { r1, r2, hh, .. } => {
                let q = len2(p.x, p.z);
                let rr = r1 + (r2 - r1) * ((p.y + hh) / (2.0 * hh)).clamp(0.0, 1.0);
                let side = (q - rr) * (2.0 * hh) / len2(2.0 * hh, r1 - r2);
                if side > -r {
                    d = d.max(self.join(side, p.y - hh, self.wts[0])).max(self.join(side, -p.y - hh, self.wts[1]));
                }
            }
            Shape::Tube { r: ro, hh, t } => {
                let q = len2(p.x, p.z);
                for side in [q - ro, (ro - t) - q] {
                    if side > -r {
                        d = d.max(self.join(side, p.y - hh, self.wts[0])).max(self.join(side, -p.y - hh, self.wts[1]));
                    }
                }
            }
            Shape::Extrude { poly, hd, .. } => {
                let (side, g) = ext.unwrap_or_else(|| match &self.index {
                    Some(ix) => ix.query(p.x, p.y),
                    None => poly_dist_n(poly, p.x, p.y),
                });
                let (front, back) = (p.z - hd, -p.z - hd);
                if side > -r && (front > -r || back > -r) {
                    let ns = v3(g[0], g[1], 0.0);
                    if front > -r {
                        d = d.max(self.join(side, front, self.weight(ns, true, v3(0., 0., 1.), true)));
                    }
                    if back > -r {
                        d = d.max(self.join(side, back, self.weight(ns, true, v3(0., 0., -1.), true)));
                    }
                }
            }
            Shape::Blend(f) if !f.cut.is_empty() => {
                // rims left by cuts: the body's face and the cut's wall meet there
                let mut acc = f.union_dist(p);
                for (c, b) in f.cut.iter().zip(&f.cut_boxes) {
                    if box_dist(p, b) * c.aniso > -acc + f.kc.max(r) {
                        continue;
                    }
                    let ci = c.dist(p);
                    let plain = -smin(-acc, ci, f.kc);
                    if acc > -r && -ci > -r {
                        let e = (r * 0.05).max(1e-7);
                        let na = grad_of(|q| f.union_dist(q), p, e);
                        let nc = -grad_of(|q| c.dist(q), p, e);
                        if na.len() > 1e-9 && nc.len() > 1e-9 {
                            let w = self.weight(na.norm(), true, nc.norm(), false);
                            acc = plain.max(self.join(acc, -ci, w));
                            continue;
                        }
                    }
                    acc = plain;
                }
                d = d.max(acc);
            }
            _ => {}
        }
        d
    }
}

/// A shape placed in the world: `inv` maps world to shape coordinates, `k` turns a shape
/// distance into (a lower bound of) the world distance.
#[derive(Debug, Clone)]
pub struct Piece {
    pub shape: Arc<Shape>,
    pub inv: M4,
    pub k: f64,
    /// how much smaller than the true distance `dist` can be (1 = exact)
    pub aniso: f64,
    pub mat: Option<usize>,
}

impl Piece {
    pub fn new(s: Shape) -> Piece {
        Piece { shape: Arc::new(s), inv: M4::identity(), k: 1.0, aniso: 1.0, mat: None }
    }
    /// The same piece after the world moves by `m`.
    pub fn transformed(&self, m: &M4) -> Piece {
        let mi = inverse(m);
        // smallest stretch of m bounds how distances shrink: 1 / largest stretch of m^-1
        let mut s: f64 = 0.0;
        for c in 0..3 {
            s = s.max(v3(mi.m[0][c], mi.m[1][c], mi.m[2][c]).len());
        }
        let rows = (0..3).map(|r| v3(mi.m[r][0], mi.m[r][1], mi.m[r][2]).len()).fold(0.0f64, f64::max);
        let smax = s.max(rows).max(1e-12);
        let smin = (0..3).map(|c| v3(mi.m[0][c], mi.m[1][c], mi.m[2][c]).len()).fold(f64::INFINITY, f64::min).min((0..3).map(|r| v3(mi.m[r][0], mi.m[r][1], mi.m[r][2]).len()).fold(f64::INFINITY, f64::min));
        Piece { shape: self.shape.clone(), inv: mi.then(self.inv), k: self.k / smax, aniso: self.aniso * (smin / smax).min(1.0), mat: self.mat }
    }
    #[inline]
    pub fn dist(&self, p: V3) -> f64 {
        self.shape.dist(self.inv.point(p)) * self.k
    }
    /// World-space box around the piece.
    pub fn bounds(&self) -> (V3, V3) {
        let (lo, hi) = self.shape.bounds();
        let fwd = inverse(&self.inv);
        let mut a = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut b = -a;
        for i in 0..8 {
            let c = v3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
            let w = fwd.point(c);
            a = a.min(w);
            b = b.max(w);
        }
        (a, b)
    }
    /// thinnest size of the shape (for choosing the grid)
    pub fn thinnest(&self) -> f64 {
        let (lo, hi) = self.shape.bounds();
        let d = hi - lo;
        let t = match &*self.shape {
            Shape::Tube { t, .. } => *t,
            Shape::Torus { small, .. } => small * 2.0,
            Shape::Solid(s) => s.thin,
            _ => d.x.min(d.y).min(d.z),
        };
        t * self.k
    }
}

/// Inverse of an affine matrix.
pub fn inverse(m: &M4) -> M4 {
    let a = &m.m;
    let det = m.det3();
    let id = if det.abs() < 1e-300 { 0.0 } else { 1.0 / det };
    let c = |r0: usize, c0: usize, r1: usize, c1: usize| a[r0][c0] * a[r1][c1] - a[r0][c1] * a[r1][c0];
    let mut r = [[0.0; 4]; 3];
    r[0][0] = c(1, 1, 2, 2) * id;
    r[0][1] = -c(0, 1, 2, 2) * id;
    r[0][2] = c(0, 1, 1, 2) * id;
    r[1][0] = -c(1, 0, 2, 2) * id;
    r[1][1] = c(0, 0, 2, 2) * id;
    r[1][2] = -c(0, 0, 1, 2) * id;
    r[2][0] = c(1, 0, 2, 1) * id;
    r[2][1] = -c(0, 0, 2, 1) * id;
    r[2][2] = c(0, 0, 1, 1) * id;
    for i in 0..3 {
        r[i][3] = -(r[i][0] * a[0][3] + r[i][1] * a[1][3] + r[i][2] * a[2][3]);
    }
    M4 { m: r }
}

fn len2(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

/// Distance to a 2D rounded rectangle-ish box centred at 0 with half sizes (bx, by).
fn box2(x: f64, y: f64, bx: f64, by: f64) -> f64 {
    let (qx, qy) = (x.abs() - bx, y.abs() - by);
    len2(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0)
}

/// Signed distance to a closed polygon (negative inside).
pub fn poly_dist(p: &[[f64; 2]], x: f64, y: f64) -> f64 {
    let n = p.len();
    let mut d = f64::INFINITY;
    let mut s = 1.0;
    let mut j = n - 1;
    for i in 0..n {
        let (vi, vj) = (p[i], p[j]);
        let (ex, ey) = (vj[0] - vi[0], vj[1] - vi[1]);
        let (wx, wy) = (x - vi[0], y - vi[1]);
        let ee = ex * ex + ey * ey;
        let t = if ee > 0.0 { ((wx * ex + wy * ey) / ee).clamp(0.0, 1.0) } else { 0.0 };
        let (bx, by) = (wx - ex * t, wy - ey * t);
        d = d.min(bx * bx + by * by);
        let c1 = y >= vi[1];
        let c2 = y < vj[1];
        let c3 = ex * wy > ey * wx;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
        j = i;
    }
    s * d.sqrt()
}

/// Signed distance to a closed polygon and its 2D gradient (one pass).
fn poly_dist_n(p: &[[f64; 2]], x: f64, y: f64) -> (f64, [f64; 2]) {
    let n = p.len();
    let mut d = f64::INFINITY;
    let mut g = [1.0, 0.0];
    let mut s = 1.0;
    let mut j = n - 1;
    for i in 0..n {
        let (vi, vj) = (p[i], p[j]);
        let (ex, ey) = (vj[0] - vi[0], vj[1] - vi[1]);
        let (wx, wy) = (x - vi[0], y - vi[1]);
        let ee = ex * ex + ey * ey;
        let t = if ee > 0.0 { ((wx * ex + wy * ey) / ee).clamp(0.0, 1.0) } else { 0.0 };
        let (bx, by) = (wx - ex * t, wy - ey * t);
        let dd = bx * bx + by * by;
        if dd < d {
            d = dd;
            g = [bx, by];
        }
        let c1 = y >= vi[1];
        let c2 = y < vj[1];
        let c3 = ex * wy > ey * wx;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
        j = i;
    }
    let l = d.sqrt();
    if l > 1e-15 {
        g = [g[0] / l * s, g[1] / l * s];
    }
    (s * l, g)
}

/// Long outlines (gears) split into runs of edges with boxes, so the nearest edge is
/// found without visiting every edge. Inside/outside comes from the nearest edge.
#[derive(Debug, Clone)]
pub struct PolyIndex {
    pts: Vec<[f64; 2]>,
    chunks: Vec<([f64; 2], [f64; 2], usize, usize)>,
    /// +1 when the outline runs counter-clockwise
    turn: f64,
}

impl PolyIndex {
    pub fn new(p: &[[f64; 2]]) -> PolyIndex {
        let n = p.len();
        let mut area = 0.0;
        for i in 0..n {
            let (a, b) = (p[i], p[(i + 1) % n]);
            area += a[0] * b[1] - b[0] * a[1];
        }
        let mut chunks = Vec::new();
        let mut s = 0;
        while s < n {
            let e = (s + 8).min(n);
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for k in s..=e {
                let q = p[k % n];
                for c in 0..2 {
                    lo[c] = lo[c].min(q[c]);
                    hi[c] = hi[c].max(q[c]);
                }
            }
            chunks.push((lo, hi, s, e));
            s = e;
        }
        PolyIndex { pts: p.to_vec(), chunks, turn: if area >= 0.0 { 1.0 } else { -1.0 } }
    }
    /// signed distance (negative inside) and its gradient
    pub fn query(&self, x: f64, y: f64) -> (f64, [f64; 2]) {
        let n = self.pts.len();
        let bd = |c: &([f64; 2], [f64; 2], usize, usize)| {
            let dx = (c.0[0] - x).max(x - c.1[0]).max(0.0);
            let dy = (c.0[1] - y).max(y - c.1[1]).max(0.0);
            dx * dx + dy * dy
        };
        let mut best = (f64::INFINITY, 0usize, 0.0f64, [0.0f64; 2]);
        let run = |ci: usize, best: &mut (f64, usize, f64, [f64; 2])| {
            let (_, _, s, e) = self.chunks[ci];
            for k in s..e {
                let (a, b) = (self.pts[k], self.pts[(k + 1) % n]);
                let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                let (wx, wy) = (x - a[0], y - a[1]);
                let ee = ex * ex + ey * ey;
                let t = if ee > 0.0 { ((wx * ex + wy * ey) / ee).clamp(0.0, 1.0) } else { 0.0 };
                let (bx, by) = (wx - ex * t, wy - ey * t);
                let dd = bx * bx + by * by;
                if dd < best.0 {
                    *best = (dd, k, t, [bx, by]);
                }
            }
        };
        let first = (0..self.chunks.len()).min_by(|&i, &j| bd(&self.chunks[i]).partial_cmp(&bd(&self.chunks[j])).unwrap()).unwrap_or(0);
        run(first, &mut best);
        for ci in 0..self.chunks.len() {
            if ci != first && bd(&self.chunks[ci]) < best.0 {
                run(ci, &mut best);
            }
        }
        let (dd, k, t, w) = best;
        // outward normal of an edge (right side for a counter-clockwise outline)
        let out = |k: usize| {
            let (a, b) = (self.pts[k % n], self.pts[(k + 1) % n]);
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let l = (ex * ex + ey * ey).sqrt().max(1e-300);
            [ey / l * self.turn, -ex / l * self.turn]
        };
        let nrm = if t <= 0.0 {
            let (p0, p1) = (out(k + n - 1), out(k));
            [p0[0] + p1[0], p0[1] + p1[1]]
        } else if t >= 1.0 {
            let (p0, p1) = (out(k), out(k + 1));
            [p0[0] + p1[0], p0[1] + p1[1]]
        } else {
            out(k)
        };
        let sign = if w[0] * nrm[0] + w[1] * nrm[1] < 0.0 { -1.0 } else { 1.0 };
        let l = dd.sqrt();
        let g = if l > 1e-15 { [w[0] / l * sign, w[1] / l * sign] } else { let m = (nrm[0] * nrm[0] + nrm[1] * nrm[1]).sqrt().max(1e-300); [nrm[0] / m, nrm[1] / m] };
        (sign * l, g)
    }
}

impl Shape {
    pub fn dist(&self, p: V3) -> f64 {
        match self {
            Shape::Box { h, r } => {
                let r = r.min(h.x).min(h.y).min(h.z);
                let q = v3(p.x.abs() - h.x + r, p.y.abs() - h.y + r, p.z.abs() - h.z + r);
                q.max(V3::ZERO).len() + q.x.max(q.y).max(q.z).min(0.0) - r
            }
            Shape::Sphere { r } => p.len() - r,
            Shape::Cyl { r1, r2, hh, round } => {
                let q = len2(p.x, p.z);
                if (r1 - r2).abs() < 1e-12 {
                    let rd = round.min(*r1).min(*hh);
                    let (dx, dy) = (q - (r1 - rd), p.y.abs() - (hh - rd));
                    len2(dx.max(0.0), dy.max(0.0)) + dx.max(dy).min(0.0) - rd
                } else {
                    // capped cone (exact)
                    let (h, ra, rb) = (*hh, *r1, *r2);
                    let (qx, qy) = (q, p.y);
                    let (k1x, k1y) = (rb, h);
                    let (k2x, k2y) = (rb - ra, 2.0 * h);
                    let cax = qx - qx.min(if qy < 0.0 { ra } else { rb });
                    let cay = qy.abs() - h;
                    let t = (((k1x - qx) * k2x + (k1y - qy) * k2y) / (k2x * k2x + k2y * k2y)).clamp(0.0, 1.0);
                    let cbx = qx - k1x + k2x * t;
                    let cby = qy - k1y + k2y * t;
                    let s = if cbx < 0.0 && cay < 0.0 { -1.0 } else { 1.0 };
                    s * (cax * cax + cay * cay).min(cbx * cbx + cby * cby).sqrt()
                }
            }
            Shape::Capsule { r, half } => (p - v3(0.0, p.y.clamp(-half, *half), 0.0)).len() - r,
            Shape::Torus { big, small } => len2(len2(p.x, p.z) - big, p.y) - small,
            Shape::Super { a, e } => {
                // F is 1 on the surface and grows like a scaled length; dividing by |grad F|
                // makes it close to a true distance near the surface
                let pw = 2.0 / e;
                let u = [p.x.abs() / a.x, p.y.abs() / a.y, p.z.abs() / a.z];
                // u^pw once per axis; u^(pw-1) = u^pw / u and s^(e/2-1) = s^(e/2) / s
                // (half the powf calls: this runs a million times per cushion)
                let up = u.map(|x| if x > 0.0 { x.powf(pw) } else { 0.0 });
                let s: f64 = up[0] + up[1] + up[2];
                if s < 1e-24 {
                    return -a.x.min(a.y).min(a.z);
                }
                let fval = s.powf(e / 2.0);
                let c = fval / s;
                let d1 = |k: usize| if u[k] > 0.0 { up[k] / u[k] } else { 0.0 };
                let g = v3(c * d1(0) / a.x, c * d1(1) / a.y, c * d1(2) / a.z).len();
                let lin = (fval - 1.0) / g.max(1e-9);
                // far away, fall back to the scaled form (never larger than the distance)
                if fval > 2.0 { lin.min((fval - 1.0) * a.x.max(a.y).max(a.z)) } else { lin }
            }
            Shape::Tube { r, hh, t } => box2(len2(p.x, p.z) - (r - t * 0.5), p.y, t * 0.5, *hh),
            Shape::Extrude { poly, hd, round } => {
                let d2 = poly_dist(poly, p.x, p.y) + round;
                let wz = p.z.abs() - (hd - round);
                len2(d2.max(0.0), wz.max(0.0)) + d2.max(wz).min(0.0) - round
            }
            Shape::Lathe { poly } => poly_dist(poly, len2(p.x, p.z), p.y),
            Shape::Blend(f) => f.dist(p),
            Shape::Solid(s) => s.dist(p),
            Shape::Edged { base, op } => op.apply(base, p),
        }
    }
    /// The shape under any edge treatments.
    pub fn core(&self) -> &Shape {
        match self {
            Shape::Edged { base, .. } => base.core(),
            s => s,
        }
    }
    /// The blend field inside (also under edge treatments).
    pub fn field(&self) -> Option<&Arc<Field>> {
        match self.core() {
            Shape::Blend(f) => Some(f),
            _ => None,
        }
    }
    pub fn bounds(&self) -> (V3, V3) {
        let b = |x: f64, y: f64, z: f64| (v3(-x, -y, -z), v3(x, y, z));
        match self {
            Shape::Box { h, .. } => b(h.x, h.y, h.z),
            Shape::Sphere { r } => b(*r, *r, *r),
            Shape::Cyl { r1, r2, hh, .. } => {
                let r = r1.max(*r2);
                b(r, *hh, r)
            }
            Shape::Capsule { r, half } => b(*r, half + r, *r),
            Shape::Torus { big, small } => b(big + small, *small, big + small),
            Shape::Super { a, .. } => b(a.x, a.y, a.z),
            Shape::Tube { r, hh, .. } => b(*r, *hh, *r),
            Shape::Extrude { poly, hd, .. } => {
                let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for q in poly {
                    for k in 0..2 {
                        lo[k] = lo[k].min(q[k]);
                        hi[k] = hi[k].max(q[k]);
                    }
                }
                (v3(lo[0], lo[1], -hd), v3(hi[0], hi[1], *hd))
            }
            Shape::Lathe { poly } => {
                let rmax = poly.iter().fold(0.0f64, |m, q| m.max(q[0]));
                let (ylo, yhi) = poly.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[1]), b.max(q[1])));
                (v3(-rmax, ylo, -rmax), v3(rmax, yhi, rmax))
            }
            Shape::Blend(f) => f.bounds(),
            Shape::Solid(s) => s.bounds(),
            Shape::Edged { base, .. } => base.bounds(),
        }
    }
}

/// Polynomial smooth minimum: like min(a, b) but rounds the crease with radius about k.
#[inline]
pub fn smin(a: f64, b: f64, k: f64) -> f64 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

impl Piece {
    /// nearest distance per material at world point p, looking inside nested blends
    pub fn per_material(&self, p: V3, k: f64, out: &mut Vec<(Option<usize>, f64)>) {
        self.per_material_in(p, k, out, None)
    }
    /// `outer`: material of the blend or cut this piece sits in (used when it has none)
    fn per_material_in(&self, p: V3, k: f64, out: &mut Vec<(Option<usize>, f64)>, outer: Option<usize>) {
        let mat = self.mat.or(outer);
        if let Some(f) = self.shape.field() {
            let q = self.inv.point(p);
            for ip in &f.add {
                ip.per_material_in(q, k * self.k, out, mat);
            }
            return;
        }
        if let (Shape::Solid(s), None) = (self.shape.core(), mat) {
            for (m, d) in s.per_material(self.inv.point(p)) {
                let d = d * self.k * k;
                match out.iter_mut().find(|x| x.0 == m) {
                    Some(x) => x.1 = x.1.min(d),
                    None => out.push((m, d)),
                }
            }
            return;
        }
        let d = self.dist(p) * k;
        match out.iter_mut().find(|x| x.0 == mat) {
            Some(x) => x.1 = x.1.min(d),
            None => out.push((mat, d)),
        }
    }
    /// material at world point p (looks inside nested blends)
    pub fn material_at(&self, p: V3) -> Option<usize> {
        if let Some(f) = self.shape.field() {
            if let Some(m) = f.material(self.inv.point(p)) {
                return Some(m);
            }
        }
        if let (Shape::Solid(s), None) = (self.shape.core(), self.mat) {
            return s.material(self.inv.point(p)).flatten();
        }
        self.mat
    }
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Field({} parts)", self.add.len())
    }
}

/// The field to mesh: soft union of `add`, then soft cuts of `cut`.
pub struct Field {
    pub add: Vec<Piece>,
    pub cut: Vec<Piece>,
    boxes: Vec<(V3, V3)>,
    cut_boxes: Vec<(V3, V3)>,
    /// edge index for long extruded outlines (splines, gears), per added / cut piece
    fast: Vec<Option<Arc<PolyIndex>>>,
    cut_fast: Vec<Option<Arc<PolyIndex>>>,
    pub k: f64,
    pub kc: f64,
}

fn box_dist(p: V3, b: &(V3, V3)) -> f64 {
    let q = (b.0 - p).max(p - b.1).max(V3::ZERO);
    q.len()
}

impl Field {
    pub fn new(add: Vec<Piece>, cut: Vec<Piece>, k: f64, kc: f64) -> Field {
        let boxes = add.iter().map(|p| p.bounds()).collect();
        let cut_boxes = cut.iter().map(|p| p.bounds()).collect();
        let idx = |v: &Vec<Piece>| -> Vec<Option<Arc<PolyIndex>>> {
            v.iter()
                .map(|p| match &*p.shape {
                    Shape::Extrude { poly, .. } if poly.len() > 32 => Some(Arc::new(PolyIndex::new(poly))),
                    _ => None,
                })
                .collect()
        };
        let (fast, cut_fast) = (idx(&add), idx(&cut));
        Field { add, cut, boxes, cut_boxes, fast, cut_fast, k, kc }
    }
    #[inline]
    fn piece_dist(pc: &Piece, ix: &Option<Arc<PolyIndex>>, p: V3) -> f64 {
        match (ix, &*pc.shape) {
            (Some(ix), Shape::Extrude { hd, round, .. }) => {
                let q = pc.inv.point(p);
                let d2 = ix.query(q.x, q.y).0 + round;
                let wz = q.z.abs() - (hd - round);
                (len2(d2.max(0.0), wz.max(0.0)) + d2.max(wz).min(0.0) - round) * pc.k
            }
            _ => pc.dist(p),
        }
    }
    /// How much farther than the true distance `dist` may read (1 = never).
    pub fn slack(&self) -> f64 {
        fn of(s: &Shape) -> f64 {
            match s {
                Shape::Super { .. } => 2.5,
                Shape::Solid(_) => 1.3,
                Shape::Blend(f) => f.slack(),
                Shape::Edged { base, .. } => of(base),
                _ => 1.0,
            }
        }
        self.add.iter().chain(&self.cut).map(|p| of(&p.shape) / p.aniso.max(0.05)).fold(1.0, f64::max).min(4.0)
    }
    /// The soft union of the added pieces (before cuts).
    pub fn union_dist(&self, p: V3) -> f64 {
        let mut d = f64::INFINITY;
        for ((pc, b), ix) in self.add.iter().zip(&self.boxes).zip(&self.fast) {
            // a piece further away than the blend reach cannot change the result
            if box_dist(p, b) * pc.aniso > d + self.k {
                continue;
            }
            d = smin(d, Field::piece_dist(pc, ix, p), self.k);
        }
        d
    }
    pub fn dist(&self, p: V3) -> f64 {
        let mut d = self.union_dist(p);
        for ((pc, b), ix) in self.cut.iter().zip(&self.cut_boxes).zip(&self.cut_fast) {
            if box_dist(p, b) * pc.aniso > -d + self.kc {
                continue;
            }
            d = -smin(-d, Field::piece_dist(pc, ix, p), self.kc);
        }
        d
    }
    pub fn grad(&self, p: V3, e: f64) -> V3 {
        let dx = self.dist(p + v3(e, 0., 0.)) - self.dist(p - v3(e, 0., 0.));
        let dy = self.dist(p + v3(0., e, 0.)) - self.dist(p - v3(0., e, 0.));
        let dz = self.dist(p + v3(0., 0., e)) - self.dist(p - v3(0., 0., e));
        v3(dx, dy, dz) / (2.0 * e)
    }
    /// The material of the piece closest to p.
    pub fn material(&self, p: V3) -> Option<usize> {
        let mut best = (f64::INFINITY, None);
        for (pc, b) in self.add.iter().zip(&self.boxes) {
            if box_dist(p, b) * pc.aniso > best.0 {
                continue;
            }
            let d = pc.dist(p);
            if d < best.0 {
                best = (d, pc.material_at(p));
            }
        }
        best.1
    }
    pub fn bounds(&self) -> (V3, V3) {
        let mut a = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut b = -a;
        for x in &self.boxes {
            a = a.min(x.0);
            b = b.max(x.1);
        }
        (a, b)
    }
}

const B: usize = 8; // cells per block side

/// Turn the field into a closed triangle mesh with cells of size `h`.
pub fn mesh(f: &Field, h: f64, grain: usize) -> Mesh {
    let _ = grain;
    mesh_with(f, h, false)
}

/// Like `mesh`, but vertices sit on sharp edges and corners (dual contouring), so edges
/// that were not rounded stay crisp.
pub fn mesh_sharp(f: &Field, h: f64) -> Mesh {
    mesh_with(f, h, true)
}

/// Eigen pairs of a symmetric 3x3 matrix (Jacobi).
fn sym_eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    for _ in 0..12 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-14 {
                continue;
            }
            let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = th.signum() / (th.abs() + (th * th + 1.0).sqrt());
            let t = if th == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..3 {
                let (akp, akq) = (a[k][p], a[k][q]);
                a[k][p] = c * akp - s * akq;
                a[k][q] = s * akp + c * akq;
            }
            for k in 0..3 {
                let (apk, aqk) = (a[p][k], a[q][k]);
                a[p][k] = c * apk - s * aqk;
                a[q][k] = s * apk + c * aqk;
            }
            for k in 0..3 {
                let (vkp, vkq) = (v[k][p], v[k][q]);
                v[k][p] = c * vkp - s * vkq;
                v[k][q] = s * vkp + c * vkq;
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}

/// Point closest to all planes (x_i, n_i), measured from their mean; flat directions
/// are dropped so smooth areas stay at the mean. Returns the point and how many
/// directions were kept (1 = smooth, 2 = edge, 3 = corner).
fn qef(pts: &[(V3, V3)]) -> (V3, usize) {
    let c = pts.iter().fold(V3::ZERO, |a, x| a + x.0) / pts.len() as f64;
    let mut ata = [[0.0; 3]; 3];
    let mut atb = [0.0; 3];
    for (x, n) in pts {
        let nn = [n.x, n.y, n.z];
        let b = n.dot(*x - c);
        for i in 0..3 {
            for j in 0..3 {
                ata[i][j] += nn[i] * nn[j];
            }
            atb[i] += nn[i] * b;
        }
    }
    let (l, v) = sym_eigen(ata);
    let lmax = l.iter().fold(0.0f64, |m, x| m.max(*x));
    let mut y = V3::ZERO;
    let mut rank = 0;
    for i in 0..3 {
        if l[i] > 0.1 * lmax && l[i] > 1e-12 {
            let e = v3(v[0][i], v[1][i], v[2][i]);
            let k = (e.x * atb[0] + e.y * atb[1] + e.z * atb[2]) / l[i];
            y = y + e * k;
            rank += 1;
        }
    }
    (c + y, rank)
}

fn mesh_with(f: &Field, h: f64, sharp: bool) -> Mesh {
    let (lo, hi) = f.bounds();
    let pad = f.k + 2.0 * h;
    // sharp mode: shift the grid off round numbers, so flat faces and edges at even sizes
    // never sit exactly on grid planes (that makes zig-zag edges)
    let shift = if sharp { v3(0.318, 0.272, 0.141) * h } else { V3::ZERO };
    let lo = lo - v3(pad, pad, pad) - shift;
    let hi = hi + v3(pad, pad, pad);
    let n = [((hi.x - lo.x) / h).ceil() as i64 + 1, ((hi.y - lo.y) / h).ceil() as i64 + 1, ((hi.z - lo.z) / h).ceil() as i64 + 1];
    let nb = [(n[0] as usize).div_ceil(B), (n[1] as usize).div_ceil(B), (n[2] as usize).div_ceil(B)];
    let corner = |i: i64, j: i64, k: i64| lo + v3(i as f64 * h, j as f64 * h, k as f64 * h);
    // 1. blocks that may hold surface
    let mut blocks: Vec<([usize; 3], bool)> = Vec::new();
    for bz in 0..nb[2] {
        for by in 0..nb[1] {
            for bx in 0..nb[0] {
                blocks.push(([bx, by, bz], false));
            }
        }
    }
    let half_diag = (B as f64) * h * 0.5 * 3f64.sqrt();
    // the cushion's distance is an estimate that can read up to about twice too far near
    // flat, thin cushions: widen the test there so no block with surface is skipped
    let slack = f.slack();
    crate::par::chunks(&mut blocks, |_, ch| {
        for b in ch.iter_mut() {
            let c = corner((b.0[0] * B) as i64, (b.0[1] * B) as i64, (b.0[2] * B) as i64) + v3(1., 1., 1.) * (B as f64 * h * 0.5);
            b.1 = f.dist(c).abs() <= (half_diag + h) * slack;
        }
    });
    let nblocks = blocks.len();
    let active: Vec<[usize; 3]> = blocks.into_iter().filter(|b| b.1).map(|b| b.0).collect();
    let tdbg = crate::par::Tick::now();
    let nact = active.len();
    // 2. per block: corner values and one vertex per cell the surface crosses
    struct Out {
        verts: Vec<([i64; 3], V3)>,
        // edges that cross: (corner, axis, inside_at_start)
        edges: Vec<([i64; 3], usize, bool)>,
    }
    let mut work: Vec<([usize; 3], Option<Out>)> = active.into_iter().map(|b| (b, None)).collect();
    let s = B + 1;
    crate::par::chunks(&mut work, |_, ch| {
        for (b, o) in ch.iter_mut() {
            let base = [(b[0] * B) as i64, (b[1] * B) as i64, (b[2] * B) as i64];
            let mut v = vec![0f64; s * s * s];
            for z in 0..s {
                for y in 0..s {
                    for x in 0..s {
                        v[(z * s + y) * s + x] = f.dist(corner(base[0] + x as i64, base[1] + y as i64, base[2] + z as i64));
                    }
                }
            }
            let at = |x: usize, y: usize, z: usize| v[(z * s + y) * s + x];
            let mut out = Out { verts: Vec::new(), edges: Vec::new() };
            for z in 0..B {
                for y in 0..B {
                    for x in 0..B {
                        let g = [base[0] + x as i64, base[1] + y as i64, base[2] + z as i64];
                        if g[0] >= n[0] - 1 || g[1] >= n[1] - 1 || g[2] >= n[2] - 1 {
                            continue;
                        }
                        // edges owned by this corner
                        let d0 = at(x, y, z);
                        for (ax, (dx, dy, dz)) in [(1, 0, 0), (0, 1, 0), (0, 0, 1)].into_iter().enumerate() {
                            let d1 = at(x + dx, y + dy, z + dz);
                            if (d0 < 0.0) != (d1 < 0.0) {
                                out.edges.push((g, ax, d0 < 0.0));
                            }
                        }
                        // cell vertex: mean of the edge crossings
                        let mut acc = V3::ZERO;
                        let mut cnt = 0.0;
                        const E: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
                        let cd = |i: usize| at(x + (i & 1), y + ((i >> 1) & 1), z + ((i >> 2) & 1));
                        let cp = |i: usize| v3((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64);
                        for (a, bb) in E {
                            let (da, db) = (cd(a), cd(bb));
                            if (da < 0.0) != (db < 0.0) {
                                let t = da / (da - db);
                                acc = acc + cp(a).lerp(cp(bb), t);
                                cnt += 1.0;
                            }
                        }
                        let c0 = corner(g[0], g[1], g[2]);
                        if cnt > 0.0 && sharp {
                            // dual contouring: exact crossings and their normals
                            let mut pts: Vec<(V3, V3)> = Vec::new();
                            for (a, bb) in E {
                                let (da, db) = (cd(a), cd(bb));
                                if (da < 0.0) != (db < 0.0) {
                                    let (pa, pb) = (c0 + cp(a) * h, c0 + cp(bb) * h);
                                    let (mut t0, mut t1, mut d0, mut d1) = (0.0, 1.0, da, db);
                                    let mut t = d0 / (d0 - d1);
                                    for _ in 0..2 {
                                        let dm = f.dist(pa.lerp(pb, t));
                                        if (dm < 0.0) == (d0 < 0.0) {
                                            t0 = t;
                                            d0 = dm;
                                        } else {
                                            t1 = t;
                                            d1 = dm;
                                        }
                                        t = if (d0 - d1).abs() > 1e-300 { t0 + (t1 - t0) * d0 / (d0 - d1) } else { (t0 + t1) * 0.5 };
                                    }
                                    let x = pa.lerp(pb, t);
                                    let e = h * 0.02;
                                    let d0 = f.dist(x);
                                    let n = v3(f.dist(x + v3(e, 0., 0.)) - d0, f.dist(x + v3(0., e, 0.)) - d0, f.dist(x + v3(0., 0., e)) - d0);
                                    if n.len() > 1e-12 {
                                        pts.push((x, n.norm()));
                                    }
                                }
                            }
                            if !pts.is_empty() {
                                let (q, rank) = qef(&pts);
                                if rank >= 2 {
                                    // stay in the own cell, so neighbouring faces cannot fold over
                                    let mut q = q.max(c0).min(c0 + v3(h, h, h));
                                    // a clamped point may be off the surface: pull it back on
                                    for _ in 0..2 {
                                        let d = f.dist(q);
                                        if d.abs() < h * 0.01 {
                                            break;
                                        }
                                        let gr = f.grad(q, h * 0.02);
                                        let l2 = gr.dot(gr);
                                        if l2 < 1e-20 {
                                            break;
                                        }
                                        q = (q - gr * (d / l2)).max(c0 - v3(h, h, h) * 0.25).min(c0 + v3(h, h, h) * 1.25);
                                    }
                                    out.verts.push((g, q));
                                    continue;
                                }
                            }
                        }
                        if cnt > 0.0 {
                            let mut p = c0 + (acc / cnt) * h;
                            // project onto the surface (two Newton steps, kept inside the cell)
                            for _ in 0..2 {
                                let d = f.dist(p);
                                if d.abs() < h * 0.002 {
                                    break;
                                }
                                // one-sided differences: 4 field reads per step instead of 7
                                let e = h * 0.05;
                                let gr = v3(f.dist(p + v3(e, 0., 0.)) - d, f.dist(p + v3(0., e, 0.)) - d, f.dist(p + v3(0., 0., e)) - d) / e;
                                let l2 = gr.dot(gr);
                                if l2 < 1e-20 {
                                    break;
                                }
                                let q = p - gr * (d / l2);
                                p = q.max(c0 - v3(h, h, h) * 0.25).min(c0 + v3(h, h, h) * 1.25);
                            }
                            out.verts.push((g, p));
                        }
                    }
                }
            }
            *o = Some(out);
        }
    });
    if std::env::var_os("MESHORA_DEBUG").is_some() {
        eprintln!("  mesh: {nblocks} blocks, {nact} active, cells {:.0} ms", tdbg.ms());
    }
    // 3. join: one quad around every crossing edge
    let mut index: crate::par::FastMap<[i64; 3], usize> = Default::default();
    let mut pos: Vec<V3> = Vec::new();
    let mut edges = Vec::new();
    for (_, o) in work {
        let o = o.unwrap();
        for (g, p) in o.verts {
            index.insert(g, pos.len());
            pos.push(p);
        }
        edges.extend(o.edges);
    }
    let mut quads: Vec<[usize; 4]> = Vec::new();
    for (g, ax, inside) in edges {
        let (u, w) = match ax {
            0 => ([0, 1, 0], [0, 0, 1]),
            1 => ([0, 0, 1], [1, 0, 0]),
            _ => ([1, 0, 0], [0, 1, 0]),
        };
        let c = |du: i64, dw: i64| [g[0] - du * u[0] - dw * w[0], g[1] - du * u[1] - dw * w[1], g[2] - du * u[2] - dw * w[2]];
        let ids = [c(0, 0), c(1, 0), c(1, 1), c(0, 1)].map(|k| index.get(&k).copied());
        if ids.iter().any(|i| i.is_none()) {
            continue;
        }
        let mut q = ids.map(|i| i.unwrap());
        if !inside {
            q.reverse();
        }
        quads.push(q);
    }
    if std::env::var_os("MESHORA_DEBUG").is_some() {
        eprintln!("  mesh: joined {:.0} ms", tdbg.ms());
    }
    let mut m = Mesh::new();
    for q in quads {
        let (a, b, c, d) = (pos[q[0]], pos[q[1]], pos[q[2]], pos[q[3]]);
        // split along the shorter diagonal
        let vx = |p: V3| Vertex::new(p, V3::ZERO);
        let first = if sharp {
            // split so that each triangle lies on one face (not across a sharp edge)
            let flat = {
                let (n1, n2) = ((b - a).cross(c - a), (c - a).cross(d - a));
                n1.len() > 1e-30 && n2.len() > 1e-30 && n1.norm().dot(n2.norm()) > 0.9995
            };
            let err = |p0: V3, p1: V3, p2: V3| -> f64 {
                let fnn = (p1 - p0).cross(p2 - p0);
                let g = f.grad((p0 + p1 + p2) / 3.0, h * 0.05);
                if fnn.len() < 1e-30 || g.len() < 1e-12 {
                    return 0.5;
                }
                1.0 - fnn.norm().dot(g.norm())
            };
            if flat {
                (a - c).len() <= (b - d).len()
            } else {
            let ea = err(a, b, c).max(err(a, c, d));
            let eb = err(a, b, d).max(err(b, c, d));
            if (ea - eb).abs() > 1e-3 { ea < eb } else { (a - c).len() <= (b - d).len() }
            }
        } else {
            (a - c).len() <= (b - d).len()
        };
        if first {
            m.push(vx(a), vx(b), vx(c));
            m.push(vx(a), vx(c), vx(d));
        } else {
            m.push(vx(a), vx(b), vx(d));
            m.push(vx(b), vx(c), vx(d));
        }
    }
    m
}

/// Each part of the surface takes the material of the piece nearest to it. Triangles
/// where two materials meet are cut along the line where both pieces are equally near,
/// so stripes and panels get clean edges instead of a zigzag of whole triangles.
pub fn paint(f: &Field, m: &mut Mesh) {
    // nearest distance per material at a point
    let near = |p: V3| -> Vec<(Option<usize>, f64)> {
        let mut out: Vec<(Option<usize>, f64)> = Vec::new();
        for pc in &f.add {
            pc.per_material(p, 1.0, &mut out);
        }
        out
    };
    let best = |v: &[(Option<usize>, f64)]| v.iter().fold((None, f64::INFINITY), |b, x| if x.1 < b.1 { (x.0, x.1) } else { b }).0;
    let one_mat = f.add.iter().all(|p| p.mat == f.add[0].mat && p.shape.field().is_none() && !(p.mat.is_none() && matches!(p.shape.core(), Shape::Solid(_))));
    let mut tris = std::mem::take(&mut m.tris);
    let mut parts: Vec<Vec<Tri>> = Vec::new();
    // nearest distances once per shared corner (a corner sits in about six triangles)
    let key = |p: V3| [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
    let mut slot: crate::par::FastMap<[u64; 3], usize> = Default::default();
    let mut uniq: Vec<(V3, Vec<(Option<usize>, f64)>)> = Vec::new();
    if !one_mat {
        for t in &tris {
            for v in &t.v {
                let n = uniq.len();
                if *slot.entry(key(v.p)).or_insert(n) == n {
                    uniq.push((v.p, Vec::new()));
                }
            }
        }
        crate::par::chunks(&mut uniq, |_, ch| {
            for (p, n) in ch.iter_mut() {
                *n = near(*p);
            }
        });
    }
    let near_of = |p: V3| -> Vec<(Option<usize>, f64)> { slot.get(&key(p)).map(|&i| uniq[i].1.clone()).unwrap_or_else(|| near(p)) };
    {
        let mut chunks: Vec<(Vec<Tri>, Vec<Tri>)> = tris.chunks(512).map(|c| (c.to_vec(), Vec::new())).collect();
        crate::par::chunks(&mut chunks, |_, ch| {
            for (inp, out) in ch.iter_mut() {
                for t in inp.iter() {
                    if one_mat {
                        let mut t = t.clone();
                        t.mat = f.add[0].mat;
                        out.push(t);
                        continue;
                    }
                    let n: Vec<Vec<(Option<usize>, f64)>> = t.v.iter().map(|v| near_of(v.p)).collect();
                    let l: Vec<Option<usize>> = n.iter().map(|x| best(x)).collect();
                    if l[0] == l[1] && l[1] == l[2] {
                        let mut t = t.clone();
                        t.mat = l[0];
                        out.push(t);
                        continue;
                    }
                    // two materials: the odd corner is cut off along g = dA - dB = 0
                    let (a, b) = if l[0] == l[1] { (l[0], l[2]) } else if l[0] == l[2] { (l[0], l[1]) } else { (l[1], l[0]) };
                    let three = l[0] != l[1] && l[1] != l[2] && l[0] != l[2];
                    if three {
                        let mut t = t.clone();
                        t.mat = a;
                        out.push(t);
                        continue;
                    }
                    let g: Vec<f64> = n
                        .iter()
                        .map(|x| {
                            let da = x.iter().find(|y| y.0 == a).map(|y| y.1).unwrap_or(f64::INFINITY);
                            let db = x.iter().find(|y| y.0 == b).map(|y| y.1).unwrap_or(f64::INFINITY);
                            da - db
                        })
                        .collect();
                    let odd = (0..3).find(|&i| l[i] == b).unwrap();
                    let (i0, i1, i2) = (odd, (odd + 1) % 3, (odd + 2) % 3);
                    let cut = |i: usize, j: usize| -> Vertex {
                        let (gi, gj) = (g[i], g[j]);
                        let tt = if (gi - gj).abs() > 1e-15 && gi.is_finite() && gj.is_finite() { (gi / (gi - gj)).clamp(0.02, 0.98) } else { 0.5 };
                        let mut v = t.v[i].lerp(&t.v[j], tt);
                        let d = f.dist(v.p);
                        let gr = f.grad(v.p, 1e-4);
                        let l2 = gr.dot(gr);
                        if l2 > 1e-20 {
                            v.p = v.p - gr * (d / l2);
                        }
                        v
                    };
                    let (p01, p02) = (cut(i0, i1), cut(i0, i2));
                    let mk = |v: [Vertex; 3], mt: Option<usize>| Tri { v, mat: mt, wrap: [0.0; 2], part: 0, fine: 0.0, detail: 0.0 };
                    out.push(mk([t.v[i0], p01, p02], b));
                    out.push(mk([p01, t.v[i1], t.v[i2]], a));
                    out.push(mk([p01, t.v[i2], p02], a));
                }
            }
        });
        for (_, o) in chunks {
            parts.push(o);
        }
    }
    tris.clear();
    for p in parts {
        tris.extend(p);
    }
    m.tris = tris.into_iter().filter(|t| t.area() > 1e-14).collect();
}

/// Normals for a mesh with sharp edges: from the field a little inside each triangle,
/// or the flat face normal where the field turns sharply (so edges shade crisp).
pub fn finish_sharp(f: &Field, m: &mut Mesh, h: f64, grain: usize) {
    crate::par::chunks(&mut m.tris, |_, ch| {
        for t in ch.iter_mut() {
            let fnn = t.face_normal();
            let c = (t.v[0].p + t.v[1].p + t.v[2].p) / 3.0;
            let ps = [t.v[0].p, t.v[1].p, t.v[2].p];
            for v in t.v.iter_mut() {
                // normal just inside the triangle (on a sharp edge that is this face's side),
                // or the flat face where the field turns away
                let to_c = c - v.p;
                let l = to_c.len();
                let q = if l > 1e-12 { v.p + to_c * ((h * 0.1).min(l * 0.3) / l) } else { v.p };
                // keep the difference step inside the triangle (thin triangles run along edges)
                let mut inset = f64::INFINITY;
                for k in 0..3 {
                    let (a, b) = (ps[k], ps[(k + 1) % 3]);
                    let e = b - a;
                    if e.len() > 1e-15 {
                        inset = inset.min((q - a).cross(e).len() / e.len());
                    }
                }
                let n = f.grad(q, (inset * 0.3).min(h * 0.02).max(1e-8));
                let mut n = if n.len() > 1e-12 { n.norm() } else { fnn };
                if n.dot(fnn) < 0.75 {
                    n = fnn;
                }
                v.n = n;
                v.uv = box_uv(v.p, n, grain);
            }
        }
    });
}

/// Exact normals from the field and box UVs.
pub fn finish(f: &Field, m: &mut Mesh, h: f64, grain: usize) {
    // a mesh inside bends a little at each of its triangles: read the slope over a wider step
    fn meshed(f: &Field) -> bool {
        f.add.iter().chain(&f.cut).any(|p| match p.shape.core() {
            Shape::Solid(_) => true,
            Shape::Blend(f) => meshed(f),
            _ => false,
        })
    }
    let step = if meshed(f) { h * 0.6 } else { h * 0.1 };
    crate::par::chunks(&mut m.tris, |_, ch| {
        for t in ch.iter_mut() {
            let fallback = t.face_normal();
            for v in t.v.iter_mut() {
                let g = f.grad(v.p, step);
                v.n = if g.len() > 1e-12 { g.norm() } else { fallback };
                v.uv = box_uv(v.p, v.n, grain);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surface_quality() {
        let mut cap = Piece::new(Shape::Capsule { r: 0.05, half: 0.2 });
        cap = cap.transformed(&M4::rot_x(90.0).then(M4::translate(v3(0.24, 0.05, 0.0))));
        let seat = Piece::new(Shape::Super { a: v3(0.25, 0.05, 0.25), e: 0.4 });
        let f = Field::new(vec![seat, cap], vec![], 0.04, 0.02);
        let h = 0.006;
        let mut m = mesh(&f, h, 1);
        finish(&f, &mut m, h, 1);
        let mut far = 0;
        let mut bad = 0;
        for t in &m.tris {
            let fnn = t.face_normal();
            for v in &t.v {
                if f.dist(v.p).abs() > h * 0.2 {
                    far += 1;
                }
                if v.n.dot(fnn) < 0.5 {
                    bad += 1;
                }
            }
        }
        assert!(m.tris.len() > 1000);
        assert_eq!(far, 0, "vertices off the surface");
        assert_eq!(bad, 0, "normals against faces");
    }

    #[test]
    fn thin_flat_cushion_mesh_is_closed() {
        // a flat, thin cushion on a pad (the 0.8 gaming chair seat): the cushion distance
        // reads too far above its flat top, which used to skip whole blocks (holes)
        let pad = Piece::new(Shape::Super { a: v3(0.24, 0.05, 0.25), e: 0.28 });
        let mut top = Piece::new(Shape::Super { a: v3(0.08, 0.014, 0.22), e: 0.45 });
        top = top.transformed(&M4::translate(v3(0.0, 0.048, 0.015)));
        let f = Field::new(vec![pad, top], vec![], 0.02, 0.02);
        for h in [0.0049, 0.0064, 0.008] {
            let m = mesh(&f, h, 1);
            let key = |p: V3| [(p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, (p.z * 1e6).round() as i64];
            let mut edges: std::collections::HashMap<([i64; 3], [i64; 3]), i32> = Default::default();
            for t in &m.tris {
                for k in 0..3 {
                    let (a, b) = (key(t.v[k].p), key(t.v[(k + 1) % 3].p));
                    let e = if a < b { (a, b) } else { (b, a) };
                    *edges.entry(e).or_default() += 1;
                }
            }
            let open = edges.values().filter(|&&c| c != 2).count();
            assert_eq!(open, 0, "open edges at cell {h}");
        }
    }
}

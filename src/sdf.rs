//! Smooth blending of basic shapes: every primitive also remembers what it is (a distance
//! function), so `blend(...)` can melt parts together with soft fillets instead of
//! stacking them. The blended field is turned back into triangles with surface nets,
//! projected onto the exact surface and simplified where it is flat.
use crate::math::*;
use crate::mesh::*;
use std::collections::HashMap;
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
                let s: f64 = u.iter().map(|x| x.powf(pw)).sum();
                if s < 1e-24 {
                    return -a.x.min(a.y).min(a.z);
                }
                let fval = s.powf(e / 2.0);
                let c = s.powf(e / 2.0 - 1.0);
                let g = v3(c * u[0].powf(pw - 1.0) / a.x, c * u[1].powf(pw - 1.0) / a.y, c * u[2].powf(pw - 1.0) / a.z).len();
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
        if let Shape::Blend(f) = &*self.shape {
            let q = self.inv.point(p);
            for ip in &f.add {
                ip.per_material(q, k * self.k, out);
            }
            return;
        }
        let d = self.dist(p) * k;
        match out.iter_mut().find(|x| x.0 == self.mat) {
            Some(x) => x.1 = x.1.min(d),
            None => out.push((self.mat, d)),
        }
    }
    /// material at world point p (looks inside nested blends)
    pub fn material_at(&self, p: V3) -> Option<usize> {
        if let Shape::Blend(f) = &*self.shape {
            if let Some(m) = f.material(self.inv.point(p)) {
                return Some(m);
            }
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
        Field { add, cut, boxes, cut_boxes, k, kc }
    }
    pub fn dist(&self, p: V3) -> f64 {
        let mut d = f64::INFINITY;
        for (pc, b) in self.add.iter().zip(&self.boxes) {
            // a piece further away than the blend reach cannot change the result
            if box_dist(p, b) * pc.aniso > d + self.k {
                continue;
            }
            d = smin(d, pc.dist(p), self.k);
        }
        for (pc, b) in self.cut.iter().zip(&self.cut_boxes) {
            if box_dist(p, b) * pc.aniso > -d + self.kc {
                continue;
            }
            d = -smin(-d, pc.dist(p), self.kc);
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
    let (lo, hi) = f.bounds();
    let pad = f.k + 2.0 * h;
    let lo = lo - v3(pad, pad, pad);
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
    crate::par::chunks(&mut blocks, |_, ch| {
        for b in ch.iter_mut() {
            let c = corner((b.0[0] * B) as i64, (b.0[1] * B) as i64, (b.0[2] * B) as i64) + v3(1., 1., 1.) * (B as f64 * h * 0.5);
            b.1 = f.dist(c).abs() <= half_diag + h;
        }
    });
    let active: Vec<[usize; 3]> = blocks.into_iter().filter(|b| b.1).map(|b| b.0).collect();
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
                        if cnt > 0.0 {
                            let mut p = corner(g[0], g[1], g[2]) + (acc / cnt) * h;
                            // project onto the surface (two Newton steps, kept inside the cell)
                            let c0 = corner(g[0], g[1], g[2]);
                            for _ in 0..2 {
                                let d = f.dist(p);
                                let gr = f.grad(p, h * 0.05);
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
    // 3. join: one quad around every crossing edge
    let mut index: HashMap<[i64; 3], usize> = HashMap::new();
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
    let mut m = Mesh::new();
    for q in quads {
        let (a, b, c, d) = (pos[q[0]], pos[q[1]], pos[q[2]], pos[q[3]]);
        // split along the shorter diagonal
        let vx = |p: V3| Vertex::new(p, V3::ZERO);
        if (a - c).len() <= (b - d).len() {
            m.push(vx(a), vx(b), vx(c));
            m.push(vx(a), vx(c), vx(d));
        } else {
            m.push(vx(a), vx(b), vx(d));
            m.push(vx(b), vx(c), vx(d));
        }
    }
    let _ = grain;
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
    let one_mat = f.add.iter().all(|p| p.mat == f.add[0].mat && !matches!(&*p.shape, Shape::Blend(_)));
    let mut tris = std::mem::take(&mut m.tris);
    let mut parts: Vec<Vec<Tri>> = Vec::new();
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
                    let n: Vec<Vec<(Option<usize>, f64)>> = t.v.iter().map(|v| near(v.p)).collect();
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
                    let mk = |v: [Vertex; 3], mt: Option<usize>| Tri { v, mat: mt, wrap: [0.0; 2], part: 0, fine: 0.0 };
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

/// Exact normals from the field and box UVs.
pub fn finish(f: &Field, m: &mut Mesh, h: f64, grain: usize) {
    crate::par::chunks(&mut m.tris, |_, ch| {
        for t in ch.iter_mut() {
            let fallback = t.face_normal();
            for v in t.v.iter_mut() {
                let g = f.grad(v.p, h * 0.1);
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
}

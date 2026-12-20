//! Triangle-soup mesh with per-vertex normal/uv and per-triangle material.
use crate::math::*;

#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub p: V3,
    pub n: V3,
    pub uv: [f64; 2],
}

impl Vertex {
    pub fn new(p: V3, n: V3) -> Vertex {
        Vertex { p, n, uv: [0.0, 0.0] }
    }
    pub fn lerp(&self, o: &Vertex, t: f64) -> Vertex {
        Vertex {
            p: self.p.lerp(o.p, t),
            n: self.n.lerp(o.n, t).norm(),
            uv: [self.uv[0] + (o.uv[0] - self.uv[0]) * t, self.uv[1] + (o.uv[1] - self.uv[1]) * t],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tri {
    pub v: [Vertex; 3],
    pub mat: Option<usize>,
    /// circumference (m) of a wrapped u / v coordinate, 0 = not wrapped
    pub wrap: [f64; 2],
}

impl Tri {
    /// Texture coordinates in tiles for a material repeating every `size` meters.
    /// Wrapped coordinates are snapped to a whole number of repeats so they have no seam.
    pub fn tex_uv(&self, k: usize, size: f64) -> [f64; 2] {
        let uv = self.v[k].uv;
        let f = |x: f64, w: f64| {
            if w > 0.0 {
                let n = (w / size).round().max(1.0);
                x / w * n
            } else {
                x / size
            }
        };
        [f(uv[0], self.wrap[0]), f(uv[1], self.wrap[1])]
    }
}

impl Tri {
    pub fn face_normal(&self) -> V3 {
        (self.v[1].p - self.v[0].p).cross(self.v[2].p - self.v[0].p).norm()
    }
    pub fn area(&self) -> f64 {
        (self.v[1].p - self.v[0].p).cross(self.v[2].p - self.v[0].p).len() * 0.5
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub tris: Vec<Tri>,
}

/// Axis index from a name.
pub fn axis_index(s: &str) -> Option<usize> {
    match s {
        "x" | "X" => Some(0),
        "y" | "Y" => Some(1),
        "z" | "Z" => Some(2),
        _ => None,
    }
}

/// World-scale box projection: 1 uv unit == 1 meter.
/// `grain` is the axis that should run along u when it lies in the face plane.
pub fn box_uv(p: V3, n: V3, grain: usize) -> [f64; 2] {
    let a = [n.x.abs(), n.y.abs(), n.z.abs()];
    let dom = if a[1] >= a[0] && a[1] >= a[2] { 1 } else if a[0] >= a[2] { 0 } else { 2 };
    let (d1, d2) = match dom {
        0 => (2, 1),
        1 => (0, 2),
        _ => (0, 1),
    };
    let (u, v) = if grain == d2 { (d2, d1) } else { (d1, d2) };
    // flip u on negative-facing sides so text-like patterns are not mirrored
    let sign = if n.get(dom) < 0.0 && dom != 1 { -1.0 } else { 1.0 };
    let su = if u == 1 || v == 1 { sign } else { 1.0 };
    [p.get(u) * su, -p.get(v)]
}

impl Mesh {
    pub fn new() -> Mesh {
        Mesh { tris: Vec::new() }
    }
    pub fn push(&mut self, a: Vertex, b: Vertex, c: Vertex) {
        let t = Tri { v: [a, b, c], mat: None, wrap: [0.0; 2] };
        if t.area() > 1e-14 {
            self.tris.push(t);
        }
    }
    /// Quad a-b-c-d counter-clockwise (seen from outside).
    pub fn quad(&mut self, a: Vertex, b: Vertex, c: Vertex, d: Vertex) {
        self.push(a, b, c);
        self.push(a, c, d);
    }
    pub fn merge(&mut self, o: &Mesh) {
        self.tris.extend(o.tris.iter().cloned());
    }
    pub fn transformed(&self, m: &M4) -> Mesh {
        let flip = m.det3() < 0.0;
        let tris = self
            .tris
            .iter()
            .map(|t| {
                let mut v = t.v;
                for x in v.iter_mut() {
                    x.p = m.point(x.p);
                    x.n = m.normal(x.n);
                }
                if flip {
                    v.swap(1, 2);
                }
                Tri { v, mat: t.mat, wrap: t.wrap }
            })
            .collect();
        Mesh { tris }
    }
    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = -lo;
        for t in &self.tris {
            for v in &t.v {
                lo = lo.min(v.p);
                hi = hi.max(v.p);
            }
        }
        if self.tris.is_empty() {
            (V3::ZERO, V3::ZERO)
        } else {
            (lo, hi)
        }
    }
    pub fn set_material(&mut self, m: usize, only_unset: bool) {
        for t in self.tris.iter_mut() {
            if !only_unset || t.mat.is_none() {
                t.mat = Some(m);
            }
        }
    }
    /// Recompute box-projected UVs in current coordinates.
    pub fn reproject_uv(&mut self, grain: usize) {
        for t in self.tris.iter_mut() {
            t.wrap = [0.0; 2];
            let fnrm = t.face_normal();
            for v in t.v.iter_mut() {
                v.uv = box_uv(v.p, fnrm, grain);
            }
        }
    }
    /// Recompute normals: smooth across edges below `angle` degrees, hard above.
    pub fn smooth(&mut self, angle: f64) {
        use std::collections::HashMap;
        let q = |p: V3| ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
        let mut map: HashMap<(i64, i64, i64), Vec<(usize, V3, f64)>> = HashMap::new();
        let fns: Vec<V3> = self.tris.iter().map(|t| t.face_normal()).collect();
        for (i, t) in self.tris.iter().enumerate() {
            let a = t.area();
            for v in &t.v {
                map.entry(q(v.p)).or_default().push((i, fns[i], a));
            }
        }
        let cos_lim = angle.to_radians().cos();
        for (i, t) in self.tris.iter_mut().enumerate() {
            let fi = fns[i];
            for v in t.v.iter_mut() {
                let mut acc = V3::ZERO;
                if let Some(list) = map.get(&q(v.p)) {
                    for (_, fnm, a) in list {
                        if fnm.dot(fi) >= cos_lim {
                            acc = acc + *fnm * *a;
                        }
                    }
                }
                v.n = if acc.len() > 1e-12 { acc.norm() } else { fi };
            }
        }
    }
    pub fn flip(&mut self) {
        for t in self.tris.iter_mut() {
            t.v.swap(1, 2);
            for v in t.v.iter_mut() {
                v.n = -v.n;
            }
        }
    }
}

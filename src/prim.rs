//! Primitive shape generators. All shapes are centered on the origin, Y is up,
//! sizes are in meters. Normals are analytic; UVs are world-scale box projection.
use crate::math::*;
use crate::mesh::*;
use std::f64::consts::PI;

fn finish(mut m: Mesh, grain: usize) -> Mesh {
    for t in m.tris.iter_mut() {
        let fnrm = t.face_normal();
        for v in t.v.iter_mut() {
            v.uv = box_uv(v.p, fnrm, grain);
        }
    }
    m
}

fn vx(p: V3, n: V3) -> Vertex {
    Vertex::new(p, n)
}

pub fn cuboid(w: f64, h: f64, d: f64) -> Mesh {
    let (x, y, z) = (w / 2.0, h / 2.0, d / 2.0);
    let mut m = Mesh::new();
    let faces: [(V3, [V3; 4]); 6] = [
        (v3(1., 0., 0.), [v3(x, -y, z), v3(x, -y, -z), v3(x, y, -z), v3(x, y, z)]),
        (v3(-1., 0., 0.), [v3(-x, -y, -z), v3(-x, -y, z), v3(-x, y, z), v3(-x, y, -z)]),
        (v3(0., 1., 0.), [v3(-x, y, z), v3(x, y, z), v3(x, y, -z), v3(-x, y, -z)]),
        (v3(0., -1., 0.), [v3(-x, -y, -z), v3(x, -y, -z), v3(x, -y, z), v3(-x, -y, z)]),
        (v3(0., 0., 1.), [v3(-x, -y, z), v3(x, -y, z), v3(x, y, z), v3(-x, y, z)]),
        (v3(0., 0., -1.), [v3(x, -y, -z), v3(-x, -y, -z), v3(-x, y, -z), v3(x, y, -z)]),
    ];
    for (n, q) in faces.iter() {
        m.quad(vx(q[0], *n), vx(q[1], *n), vx(q[2], *n), vx(q[3], *n));
    }
    finish(m, 0)
}

/// Box with rounded edges and corners (radius r, `seg` segments per quarter arc).
pub fn rounded_box(w: f64, h: f64, d: f64, r: f64, seg: usize) -> Mesh {
    let r = r.min(w / 2.0).min(h / 2.0).min(d / 2.0);
    if r <= 1e-6 {
        return cuboid(w, h, d);
    }
    let seg = seg.max(1);
    let half = v3(w / 2.0, h / 2.0, d / 2.0);
    let inner = half - v3(r, r, r);
    let coords = |hx: f64, ix: f64| -> Vec<f64> {
        let mut c = Vec::new();
        for k in 0..=seg {
            let a = k as f64 / seg as f64 * PI / 2.0;
            c.push(-ix - r * a.cos());
        }
        for k in 0..=seg {
            let a = k as f64 / seg as f64 * PI / 2.0;
            let val = ix + r * a.sin();
            if ix < 1e-9 && k == 0 {
                continue;
            }
            c.push(val);
        }
        let _ = hx;
        c
    };
    let cx = coords(half.x, inner.x);
    let cy = coords(half.y, inner.y);
    let cz = coords(half.z, inner.z);
    let mut m = Mesh::new();
    let project = |p: V3| -> Vertex {
        let q = v3(clamp(p.x, -inner.x, inner.x), clamp(p.y, -inner.y, inner.y), clamp(p.z, -inner.z, inner.z));
        let d = (p - q).norm();
        vx(q + d * r, d)
    };
    // each face: (fixed axis, sign, axis u, axis v) with u x v == outward normal
    let faces: [(usize, f64, usize, usize); 6] =
        [(0, 1., 2, 1), (0, -1., 1, 2), (1, 1., 0, 2), (1, -1., 2, 0), (2, 1., 1, 0), (2, -1., 0, 1)];
    let cs = [&cx, &cy, &cz];
    for (ax, s, au, av) in faces.iter() {
        let us = cs[*au];
        let vs = cs[*av];
        let hv = half.get(*ax) * s;
        let grid: Vec<Vec<Vertex>> = us
            .iter()
            .map(|&u| {
                vs.iter()
                    .map(|&v| {
                        let mut p = V3::ZERO;
                        p.set(*ax, hv);
                        p.set(*au, u);
                        p.set(*av, v);
                        project(p)
                    })
                    .collect()
            })
            .collect();
        for i in 0..us.len() - 1 {
            for j in 0..vs.len() - 1 {
                let (a, b, c, d) = (grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]);
                // orientation check: (b-a)x(d-a) should point along outward normal
                let mut nrm = V3::ZERO;
                nrm.set(*ax, *s);
                let fn_ = (b.p - a.p).cross(d.p - a.p);
                if fn_.dot(nrm) >= 0.0 {
                    m.quad(a, b, c, d);
                } else {
                    m.quad(a, d, c, b);
                }
            }
        }
    }
    finish(m, 0)
}

pub fn sphere(r: f64, seg: usize) -> Mesh {
    let seg = seg.max(6);
    let rings = (seg / 2).max(3);
    let mut m = Mesh::new();
    let pt = |i: usize, j: usize| -> Vertex {
        let th = i as f64 / rings as f64 * PI;
        let ph = j as f64 / seg as f64 * 2.0 * PI;
        let n = v3(th.sin() * ph.cos(), th.cos(), -th.sin() * ph.sin());
        vx(n * r, n)
    };
    for i in 0..rings {
        for j in 0..seg {
            let (a, b, c, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
            m.quad(a, b, c, d);
        }
    }
    finish(m, 0)
}

/// Soft pillow: a superellipsoid filling a w x h x d box. `soft` near 0 gives a box with
/// slightly rounded corners, 1 gives an ellipsoid; 0.3 to 0.5 looks like a padded cushion.
pub fn cushion(w: f64, h: f64, d: f64, soft: f64, seg: usize) -> Mesh {
    let e = soft.clamp(0.05, 1.0);
    let (a, b, c) = (w / 2.0, h / 2.0, d / 2.0);
    let seg = seg.max(8);
    let rings = (seg / 2).max(4);
    let sp = |x: f64, p: f64| x.signum() * x.abs().powf(p);
    let pt = |i: usize, j: usize| -> Vertex {
        let th = i as f64 / rings as f64 * PI;
        let ph = j as f64 / seg as f64 * 2.0 * PI;
        let (st, ct, sph, cph) = (th.sin(), th.cos(), ph.sin(), ph.cos());
        let p = v3(a * sp(st, e) * sp(cph, e), b * sp(ct, e), -c * sp(st, e) * sp(sph, e));
        let n = v3(sp(st, 2.0 - e) * sp(cph, 2.0 - e) / a, sp(ct, 2.0 - e) / b, -sp(st, 2.0 - e) * sp(sph, 2.0 - e) / c);
        let n = if n.len() < 1e-12 { v3(0., ct.signum(), 0.) } else { n.norm() };
        vx(p, n)
    };
    let mut m = Mesh::new();
    for i in 0..rings {
        for j in 0..seg {
            m.quad(pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
        }
    }
    finish(m, 0)
}

/// Cylinder / frustum / cone along Y. r1 bottom, r2 top.
pub fn cylinder(r1: f64, r2: f64, h: f64, seg: usize, caps: bool) -> Mesh {
    let seg = seg.max(3);
    let y0 = -h / 2.0;
    let y1 = h / 2.0;
    let slope = (r1 - r2) / h;
    let mut m = Mesh::new();
    let ang = |j: usize| j as f64 / seg as f64 * 2.0 * PI;
    for j in 0..seg {
        let (a0, a1) = (ang(j), ang(j + 1));
        let d0 = v3(a0.cos(), 0.0, -a0.sin());
        let d1 = v3(a1.cos(), 0.0, -a1.sin());
        let n0 = v3(d0.x, slope, d0.z).norm();
        let n1 = v3(d1.x, slope, d1.z).norm();
        let b0 = vx(d0 * r1 + v3(0., y0, 0.), n0);
        let b1 = vx(d1 * r1 + v3(0., y0, 0.), n1);
        let t0 = vx(d0 * r2 + v3(0., y1, 0.), n0);
        let t1 = vx(d1 * r2 + v3(0., y1, 0.), n1);
        if r2 < 1e-9 {
            let dm = (d0 + d1).norm();
            let apex = vx(v3(0., y1, 0.), v3(dm.x, slope, dm.z).norm());
            m.push(b0, b1, apex);
        } else if r1 < 1e-9 {
            let dm = (d0 + d1).norm();
            let apex = vx(v3(0., y0, 0.), v3(dm.x, slope, dm.z).norm());
            m.push(apex, t1, t0);
        } else {
            m.quad(b0, b1, t1, t0);
        }
        if caps {
            let up = v3(0., 1., 0.);
            if r2 > 1e-9 {
                m.push(vx(v3(0., y1, 0.), up), vx(t0.p, up), vx(t1.p, up));
            }
            if r1 > 1e-9 {
                m.push(vx(v3(0., y0, 0.), -up), vx(b1.p, -up), vx(b0.p, -up));
            }
        }
    }
    finish(m, 1)
}

/// Hollow cylinder (pipe) along Y.
pub fn tube(r: f64, h: f64, thick: f64, seg: usize) -> Mesh {
    let ri = (r - thick).max(1e-4);
    let mut outer = cylinder(r, r, h, seg, false);
    let mut inner = cylinder(ri, ri, h, seg, false);
    inner.flip();
    outer.merge(&inner);
    let seg = seg.max(3);
    let (y0, y1) = (-h / 2.0, h / 2.0);
    let up = v3(0., 1., 0.);
    for j in 0..seg {
        let (a0, a1) = (j as f64 / seg as f64 * 2.0 * PI, (j + 1) as f64 / seg as f64 * 2.0 * PI);
        let d0 = v3(a0.cos(), 0.0, -a0.sin());
        let d1 = v3(a1.cos(), 0.0, -a1.sin());
        let yt = v3(0., y1, 0.);
        let yb = v3(0., y0, 0.);
        outer.quad(vx(d0 * ri + yt, up), vx(d0 * r + yt, up), vx(d1 * r + yt, up), vx(d1 * ri + yt, up));
        outer.quad(vx(d0 * r + yb, -up), vx(d0 * ri + yb, -up), vx(d1 * ri + yb, -up), vx(d1 * r + yb, -up));
    }
    finish(outer, 1)
}

pub fn torus(big: f64, small: f64, seg: usize, seg2: usize) -> Mesh {
    let seg = seg.max(3);
    let seg2 = seg2.max(3);
    let mut m = Mesh::new();
    let pt = |i: usize, j: usize| -> Vertex {
        let a = i as f64 / seg as f64 * 2.0 * PI;
        let b = j as f64 / seg2 as f64 * 2.0 * PI;
        let dir = v3(a.cos(), 0.0, -a.sin());
        let n = dir * b.cos() + v3(0., b.sin(), 0.);
        vx(dir * big + n * small, n)
    };
    for i in 0..seg {
        for j in 0..seg2 {
            m.quad(pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
        }
    }
    finish(m, 0)
}

pub fn plane(w: f64, d: f64) -> Mesh {
    let (x, z) = (w / 2.0, d / 2.0);
    let n = v3(0., 1., 0.);
    let mut m = Mesh::new();
    m.quad(vx(v3(-x, 0., z), n), vx(v3(x, 0., z), n), vx(v3(x, 0., -z), n), vx(v3(-x, 0., -z), n));
    finish(m, 0)
}

/// Signed area of a 2D polygon (positive = counter-clockwise).
pub fn signed_area(p: &[[f64; 2]]) -> f64 {
    area2(p)
}

fn area2(p: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let j = (i + 1) % p.len();
        a += p[i][0] * p[j][1] - p[j][0] * p[i][1];
    }
    a * 0.5
}

/// Ear-clipping triangulation of a simple polygon (CCW). Returns index triples.
pub fn triangulate(p: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let n = p.len();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut guard = 0;
    while idx.len() > 3 && guard < 10 * n * n + 10 {
        guard += 1;
        let k = idx.len();
        let mut clipped = false;
        for i in 0..k {
            let (ia, ib, ic) = (idx[(i + k - 1) % k], idx[i], idx[(i + 1) % k]);
            let (a, b, c) = (p[ia], p[ib], p[ic]);
            if cross(a, b, c) <= 1e-12 {
                continue;
            }
            let mut inside = false;
            for &j in idx.iter() {
                if j == ia || j == ib || j == ic {
                    continue;
                }
                let q = p[j];
                if cross(a, b, q) >= -1e-12 && cross(b, c, q) >= -1e-12 && cross(c, a, q) >= -1e-12 {
                    inside = true;
                    break;
                }
            }
            if !inside {
                out.push([ia, ib, ic]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // degenerate input; fall back to a fan
            for i in 1..idx.len() - 1 {
                out.push([idx[0], idx[i], idx[i + 1]]);
            }
            return out;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

pub fn dedup_points(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    dedup2(pts)
}

fn dedup2(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut v: Vec<[f64; 2]> = Vec::new();
    for p in pts {
        if let Some(l) = v.last() {
            if (l[0] - p[0]).abs() < 1e-9 && (l[1] - p[1]).abs() < 1e-9 {
                continue;
            }
        }
        v.push(*p);
    }
    while v.len() > 1 {
        let (f, l) = (v[0], v[v.len() - 1]);
        if (l[0] - f[0]).abs() < 1e-9 && (l[1] - f[1]).abs() < 1e-9 {
            v.pop();
        } else {
            break;
        }
    }
    v
}

/// Extrude a 2D profile (in the XY plane) along Z by `depth`, centered.
/// Side normals are smoothed where neighbouring edges bend less than `smooth_deg`.
pub fn extrude(points: &[[f64; 2]], depth: f64, smooth_deg: f64) -> Result<Mesh, String> {
    let mut p = dedup2(points);
    if p.len() < 3 {
        return Err("extrude needs at least 3 points".into());
    }
    if area2(&p) < 0.0 {
        p.reverse();
    }
    let n = p.len();
    let (z0, z1) = (-depth / 2.0, depth / 2.0);
    let mut m = Mesh::new();
    let tris = triangulate(&p);
    let fz = v3(0., 0., 1.);
    for t in &tris {
        let a = p[t[0]];
        let b = p[t[1]];
        let c = p[t[2]];
        m.push(vx(v3(a[0], a[1], z1), fz), vx(v3(b[0], b[1], z1), fz), vx(v3(c[0], c[1], z1), fz));
        m.push(vx(v3(a[0], a[1], z0), -fz), vx(v3(c[0], c[1], z0), -fz), vx(v3(b[0], b[1], z0), -fz));
    }
    // edge normals (outward for CCW polygon): (dy, -dx)
    let en: Vec<V3> = (0..n)
        .map(|i| {
            let a = p[i];
            let b = p[(i + 1) % n];
            v3(b[1] - a[1], -(b[0] - a[0]), 0.0).norm()
        })
        .collect();
    let cl = smooth_deg.to_radians().cos();
    for i in 0..n {
        let j = (i + 1) % n;
        let prev = en[(i + n - 1) % n];
        let next = en[j];
        let e = en[i];
        let na = if prev.dot(e) >= cl { (prev + e).norm() } else { e };
        let nb = if next.dot(e) >= cl { (next + e).norm() } else { e };
        let a = p[i];
        let b = p[j];
        m.quad(
            vx(v3(a[0], a[1], z0), na),
            vx(v3(b[0], b[1], z0), nb),
            vx(v3(b[0], b[1], z1), nb),
            vx(v3(a[0], a[1], z1), na),
        );
    }
    Ok(finish(m, 0))
}

/// Revolve a profile of [radius, y] points around the Y axis.
pub fn lathe(points: &[[f64; 2]], seg: usize, degrees: f64, smooth_deg: f64) -> Result<Mesh, String> {
    let p = dedup2(points);
    if p.len() < 2 {
        return Err("lathe needs at least 2 points".into());
    }
    let seg = seg.max(3);
    let full = degrees >= 359.999;
    let k = p.len();
    // 2D normals of each profile segment: profile goes along (dr, dy); outward normal (dy, -dr)
    let sn: Vec<[f64; 2]> = (0..k - 1)
        .map(|i| {
            let (dr, dy) = (p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]);
            let l = (dr * dr + dy * dy).sqrt().max(1e-12);
            [dy / l, -dr / l]
        })
        .collect();
    let cl = smooth_deg.to_radians().cos();
    let mut m = Mesh::new();
    let ang = |j: usize| j as f64 / seg as f64 * degrees.to_radians();
    for i in 0..k - 1 {
        let s = sn[i];
        let n_at = |vi: usize| -> [f64; 2] {
            let other = if vi == i { if i > 0 { Some(sn[i - 1]) } else { None } } else if i + 1 < k - 1 { Some(sn[i + 1]) } else { None };
            match other {
                Some(o) if o[0] * s[0] + o[1] * s[1] >= cl => {
                    let (x, y) = (o[0] + s[0], o[1] + s[1]);
                    let l = (x * x + y * y).sqrt().max(1e-12);
                    [x / l, y / l]
                }
                _ => s,
            }
        };
        let na = n_at(i);
        let nb = n_at(i + 1);
        for j in 0..seg {
            let (a0, a1) = (ang(j), ang(j + 1));
            let d0 = v3(a0.cos(), 0.0, -a0.sin());
            let d1 = v3(a1.cos(), 0.0, -a1.sin());
            let mk = |pt: [f64; 2], nn: [f64; 2], d: V3| vx(d * pt[0] + v3(0., pt[1], 0.), (d * nn[0] + v3(0., nn[1], 0.)).norm());
            let a = mk(p[i], na, d0);
            let b = mk(p[i], na, d1);
            let c = mk(p[i + 1], nb, d1);
            let dd = mk(p[i + 1], nb, d0);
            // profile going up with r>0 and angle increasing CCW from above gives outward winding a,b,c,d reversed
            m.push(a, dd, c);
            m.push(a, c, b);
        }
    }
    let _ = full;
    let mut out = finish(m, 1);
    // make sure faces point outward: check against vertex normals
    for t in out.tris.iter_mut() {
        let fnrm = t.face_normal();
        let avg = t.v[0].n + t.v[1].n + t.v[2].n;
        if fnrm.dot(avg) < 0.0 {
            t.v.swap(1, 2);
        }
    }
    Ok(out)
}

pub fn capsule(r: f64, h: f64, seg: usize) -> Mesh {
    let h = h.max(2.0 * r);
    let half = h / 2.0 - r;
    let q = (seg / 4).max(2);
    let mut prof = Vec::new();
    for i in 0..=q {
        let a = -PI / 2.0 + i as f64 / q as f64 * PI / 2.0;
        prof.push([r * a.cos(), -half + r * a.sin()]);
    }
    for i in 0..=q {
        let a = i as f64 / q as f64 * PI / 2.0;
        prof.push([r * a.cos(), half + r * a.sin()]);
    }
    lathe(&prof, seg, 360.0, 60.0).unwrap_or_default()
}

pub fn wedge(w: f64, h: f64, d: f64) -> Mesh {
    // right triangle in the ZY plane, extruded along X; slope faces +Z/+Y
    let prof = [[-d / 2.0, -h / 2.0], [d / 2.0, -h / 2.0], [-d / 2.0, h / 2.0]];
    let m = extrude(&prof, w, 0.0).unwrap_or_default();
    // extrude works in XY; map (x,y,z) -> (z,y,x) then fix winding
    let swap = M4 { m: [[0., 0., 1., 0.], [0., 1., 0., 0.], [1., 0., 0., 0.]] };
    let mut out = m.transformed(&swap);
    out.reproject_uv(0);
    out
}

pub fn regular_polygon(sides: usize, r: f64) -> Vec<[f64; 2]> {
    (0..sides)
        .map(|i| {
            let a = i as f64 / sides as f64 * 2.0 * PI + PI / 2.0;
            [r * a.cos(), r * a.sin()]
        })
        .collect()
}

/// Prism with `sides` flat sides, standing along Y.
pub fn prism(sides: usize, r: f64, h: f64) -> Mesh {
    let prof = regular_polygon(sides.max(3), r);
    let m = extrude(&prof, h, 0.0).unwrap_or_default();
    let mut out = m.transformed(&M4::rot_x(-90.0));
    out.reproject_uv(1);
    out
}

/// Offset a CCW polygon inward by d (miter joins, clamped).
pub fn inset_polygon(p: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let n = p.len();
    let en: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let a = p[i];
            let b = p[(i + 1) % n];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = (dx * dx + dy * dy).sqrt().max(1e-12);
            [dy / l, -dx / l]
        })
        .collect();
    (0..n)
        .map(|i| {
            let e0 = en[(i + n - 1) % n];
            let e1 = en[i];
            let (mx, my) = (e0[0] + e1[0], e0[1] + e1[1]);
            let ml = (mx * mx + my * my).sqrt().max(1e-12);
            let (mx, my) = (mx / ml, my / ml);
            let c = (mx * e1[0] + my * e1[1]).max(0.3);
            let k = d / c;
            [p[i][0] - mx * k, p[i][1] - my * k]
        })
        .collect()
}

/// Extrude with rounded (filleted) front and back edges of radius r.
pub fn extrude_round(points: &[[f64; 2]], depth: f64, r: f64, seg: usize, smooth_deg: f64) -> Result<Mesh, String> {
    if r <= 1e-9 {
        return extrude(points, depth, smooth_deg);
    }
    let mut p = dedup2(points);
    if p.len() < 3 {
        return Err("extrude needs at least 3 points".into());
    }
    if area2(&p) < 0.0 {
        p.reverse();
    }
    let r = r.min(depth / 2.0);
    let seg = seg.max(1);
    let n = p.len();
    let (z0, z1) = (-depth / 2.0, depth / 2.0);
    let en: Vec<V3> = (0..n)
        .map(|i| {
            let a = p[i];
            let b = p[(i + 1) % n];
            v3(b[1] - a[1], -(b[0] - a[0]), 0.0).norm()
        })
        .collect();
    let cl = smooth_deg.to_radians().cos();
    // rings: list of (inset, z, normal-z weight sign) from back cap to front cap
    let mut rings: Vec<(f64, f64, f64, f64)> = Vec::new(); // inset, z, cos, sin(signed)
    for k in 0..=seg {
        let th = std::f64::consts::FRAC_PI_2 * (1.0 - k as f64 / seg as f64);
        rings.push((r - r * th.cos(), z0 + r - r * th.sin(), th.cos(), -th.sin()));
    }
    for k in 0..=seg {
        let th = std::f64::consts::FRAC_PI_2 * k as f64 / seg as f64;
        rings.push((r - r * th.cos(), z1 - r + r * th.sin(), th.cos(), th.sin()));
    }
    let profs: Vec<Vec<[f64; 2]>> = rings.iter().map(|(ins, _, _, _)| if *ins < 1e-12 { p.clone() } else { inset_polygon(&p, *ins) }).collect();
    let mut m = Mesh::new();
    for ri in 0..rings.len() - 1 {
        let (pa, pb) = (&profs[ri], &profs[ri + 1]);
        let (_, za, ca, sa) = rings[ri];
        let (_, zb, cb, sb) = rings[ri + 1];
        for i in 0..n {
            let j = (i + 1) % n;
            let prev = en[(i + n - 1) % n];
            let next = en[j];
            let e = en[i];
            let n_i = if prev.dot(e) >= cl { (prev + e).norm() } else { e };
            let n_j = if next.dot(e) >= cl { (next + e).norm() } else { e };
            let mk = |pt: [f64; 2], z: f64, nn: V3, c: f64, s: f64| vx(v3(pt[0], pt[1], z), (nn * c + v3(0., 0., s)).norm());
            let a = mk(pa[i], za, n_i, ca, sa);
            let b = mk(pa[j], za, n_j, ca, sa);
            let c = mk(pb[j], zb, n_j, cb, sb);
            let d = mk(pb[i], zb, n_i, cb, sb);
            m.quad(a, b, c, d);
        }
    }
    let cap = &profs[profs.len() - 1];
    let fz = v3(0., 0., 1.);
    for t in triangulate(cap) {
        let (a, b, c) = (cap[t[0]], cap[t[1]], cap[t[2]]);
        m.push(vx(v3(a[0], a[1], z1), fz), vx(v3(b[0], b[1], z1), fz), vx(v3(c[0], c[1], z1), fz));
        m.push(vx(v3(a[0], a[1], z0), -fz), vx(v3(c[0], c[1], z0), -fz), vx(v3(b[0], b[1], z0), -fz));
    }
    Ok(finish(m, 0))
}


#[derive(Clone, Copy, PartialEq)]
pub enum Wrap {
    /// u = along Y (grain runs along the axis), v = around Y
    Cylinder,
    /// u = around Y, v = from the north pole down
    Sphere,
}

/// Seamless mapping for shapes of revolution around Y. Caps (faces pointing up/down)
/// keep planar mapping. `r` is the reference radius whose circumference is wrapped.
pub fn wrap_uv(mut m: Mesh, kind: Wrap, r: f64) -> Mesh {
    let circ = 2.0 * PI * r.max(1e-6);
    for t in m.tris.iter_mut() {
        let fnrm = t.face_normal();
        if kind == Wrap::Cylinder && fnrm.y.abs() > 0.95 {
            continue;
        }
        let mut fr = [0.0f64; 3];
        let mut has = [false; 3];
        for (k, v) in t.v.iter().enumerate() {
            if v.p.x.hypot(v.p.z) > 1e-7 {
                let a = (-v.p.z).atan2(v.p.x);
                fr[k] = if a < 0.0 { a / (2.0 * PI) + 1.0 } else { a / (2.0 * PI) };
                has[k] = true;
            }
        }
        // fix the seam: a triangle spanning 0/1 gets its small values lifted
        let known: Vec<f64> = (0..3).filter(|&k| has[k]).map(|k| fr[k]).collect();
        if known.is_empty() {
            continue;
        }
        let mx = known.iter().cloned().fold(f64::MIN, f64::max);
        let mn = known.iter().cloned().fold(f64::MAX, f64::min);
        if mx - mn > 0.5 {
            for k in 0..3 {
                if has[k] && fr[k] < 0.5 {
                    fr[k] += 1.0;
                }
            }
        }
        let avg = (0..3).filter(|&k| has[k]).map(|k| fr[k]).sum::<f64>() / known.len() as f64;
        for k in 0..3 {
            if !has[k] {
                fr[k] = avg; // pole / apex
            }
        }
        for (k, v) in t.v.iter_mut().enumerate() {
            match kind {
                Wrap::Cylinder => v.uv = [v.p.y, fr[k] * circ],
                Wrap::Sphere => {
                    let rr = v.p.len().max(1e-9);
                    v.uv = [fr[k] * circ, (v.p.y / rr).clamp(-1.0, 1.0).acos() * rr];
                }
            }
        }
        t.wrap = match kind {
            Wrap::Cylinder => [0.0, circ],
            Wrap::Sphere => [circ, 0.0],
        };
    }
    m
}

/// Cylinder with rounded top and bottom edges (radius `round`), built as a lathe.
pub fn rounded_cylinder(r: f64, h: f64, round: f64, seg: usize) -> Mesh {
    let rr = round.min(r * 0.999).min(h / 2.0 * 0.999).max(0.0);
    let q = 4;
    let mut prof = vec![[0.0, -h / 2.0]];
    for i in 0..=q {
        let a = -PI / 2.0 + i as f64 / q as f64 * PI / 2.0;
        prof.push([r - rr + rr * a.cos(), -h / 2.0 + rr + rr * a.sin()]);
    }
    for i in 0..=q {
        let a = i as f64 / q as f64 * PI / 2.0;
        prof.push([r - rr + rr * a.cos(), h / 2.0 - rr + rr * a.sin()]);
    }
    prof.push([0.0, h / 2.0]);
    wrap_uv(lathe(&prof, seg, 360.0, 50.0).unwrap_or_default(), Wrap::Cylinder, r)
}

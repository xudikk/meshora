//! Sweep a 2D profile along a 3D path, loft between sections, Loop subdivision,
//! and small helpers that make paths (splines, bezier curves, arcs).
use crate::math::*;
use crate::mesh::*;
use crate::prim::{dedup_points, signed_area, triangulate};
use std::collections::HashMap;

fn vx(p: V3, n: V3) -> Vertex {
    Vertex::new(p, n)
}

/// Rotation-minimizing frames (double reflection) along a polyline.
fn frames(path: &[V3], closed: bool) -> Vec<(V3, V3, V3)> {
    let n = path.len();
    let tangent = |i: usize| -> V3 {
        let prev = if i > 0 { path[i - 1] } else if closed { path[n - 1] } else { path[i] };
        let next = if i + 1 < n { path[i + 1] } else if closed { path[0] } else { path[i] };
        (next - prev).norm()
    };
    let t0 = tangent(0);
    let up = if t0.y.abs() > 0.9 { v3(0., 0., -1.) } else { v3(0., 1., 0.) };
    let mut nrm = (up - t0 * up.dot(t0)).norm();
    let mut out = vec![(t0, nrm, t0.cross(nrm))];
    for i in 1..n {
        let (tp, np, _) = out[i - 1];
        let ti = tangent(i);
        let v1 = path[i] - path[i - 1];
        let c1 = v1.dot(v1);
        if c1 < 1e-18 {
            out.push((ti, np, ti.cross(np)));
            continue;
        }
        let rl = np - v1 * (2.0 / c1 * v1.dot(np));
        let tl = tp - v1 * (2.0 / c1 * v1.dot(tp));
        let v2 = ti - tl;
        let c2 = v2.dot(v2);
        nrm = if c2 < 1e-18 { rl } else { rl - v2 * (2.0 / c2 * v2.dot(rl)) };
        nrm = (nrm - ti * nrm.dot(ti)).norm();
        out.push((ti, nrm, ti.cross(nrm)));
    }
    out
}

fn perimeter(p: &[[f64; 2]]) -> Vec<f64> {
    let mut acc = vec![0.0];
    for i in 0..p.len() {
        let a = p[i];
        let b = p[(i + 1) % p.len()];
        acc.push(acc[i] + ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt());
    }
    acc
}

/// Outward 2D normals at each profile vertex for a CCW polygon, hard above `smooth_deg`.
fn profile_normals(p: &[[f64; 2]], smooth_deg: f64) -> Vec<([f64; 2], [f64; 2])> {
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
    let cl = smooth_deg.to_radians().cos();
    let avg = |a: [f64; 2], b: [f64; 2]| {
        let (x, y) = (a[0] + b[0], a[1] + b[1]);
        let l = (x * x + y * y).sqrt().max(1e-12);
        [x / l, y / l]
    };
    // for each edge i: (normal at its start, normal at its end)
    (0..n)
        .map(|i| {
            let e = en[i];
            let prev = en[(i + n - 1) % n];
            let next = en[(i + 1) % n];
            let s = if prev[0] * e[0] + prev[1] * e[1] >= cl { avg(prev, e) } else { e };
            let t = if next[0] * e[0] + next[1] * e[1] >= cl { avg(next, e) } else { e };
            (s, t)
        })
        .collect()
}

pub struct SweepOpts {
    pub closed: bool,
    pub twist: f64,
    pub scale_end: f64,
    pub smooth: f64,
    pub caps: bool,
}

/// Sweep a closed 2D profile (x -> frame normal, y -> frame binormal) along a 3D path.
pub fn sweep(profile: &[[f64; 2]], path: &[V3], o: &SweepOpts) -> Result<Mesh, String> {
    let mut prof = dedup_points(profile);
    if prof.len() < 3 {
        return Err("sweep: the profile needs at least 3 points".into());
    }
    if signed_area(&prof) < 0.0 {
        prof.reverse();
    }
    let mut path: Vec<V3> = path.to_vec();
    path.dedup_by(|a, b| (*a - *b).len() < 1e-9);
    if o.closed && path.len() > 2 && (path[0] - path[path.len() - 1]).len() < 1e-9 {
        path.pop();
    }
    if path.len() < 2 {
        return Err("sweep: the path needs at least 2 different points".into());
    }
    // twist and taper need rings along straight runs too
    if o.twist.abs() > 1e-9 || (o.scale_end - 1.0).abs() > 1e-9 {
        let total: f64 = path.windows(2).map(|w| (w[1] - w[0]).len()).sum();
        let step = total / 64.0;
        let mut dense = vec![path[0]];
        for w in path.windows(2) {
            let n = ((w[1] - w[0]).len() / step).ceil().max(1.0) as usize;
            for k in 1..=n {
                dense.push(w[0].lerp(w[1], k as f64 / n as f64));
            }
        }
        path = dense;
    }
    let fr = frames(&path, o.closed);
    let np = path.len();
    // length along the path
    let mut along = vec![0.0];
    for i in 1..np {
        along.push(along[i - 1] + (path[i] - path[i - 1]).len());
    }
    let total = along[np - 1] + if o.closed { (path[0] - path[np - 1]).len() } else { 0.0 };
    // closed paths: correct the frame drift so the end meets the start
    let drift = if o.closed {
        let (_, n_end, b_end) = fr[np - 1];
        let (_, n0, _) = fr[0];
        n0.dot(b_end).atan2(n0.dot(n_end))
    } else {
        0.0
    };
    let pn = profile_normals(&prof, o.smooth);
    let per = perimeter(&prof);
    let plen = per[prof.len()];
    let ring = |i: usize, k: usize, nrm2: [f64; 2]| -> Vertex {
        let t = if total > 0.0 { along[i.min(np - 1)] / total } else { 0.0 };
        let ang = (o.twist.to_radians() + drift) * t;
        let s = 1.0 + (o.scale_end - 1.0) * t;
        let (_, n, b) = fr[i % np];
        let (ca, sa) = (ang.cos(), ang.sin());
        let nn = n * ca + b * sa;
        let bb = b * ca - n * sa;
        let q = prof[k % prof.len()];
        let p = path[i % np] + nn * (q[0] * s) + bb * (q[1] * s);
        let nv = (nn * nrm2[0] + bb * nrm2[1]).norm();
        let mut v = vx(p, nv);
        v.uv = [along.get(i).copied().unwrap_or(total), per[k]];
        v
    };
    let mut m = Mesh::new();
    let segs = if o.closed { np } else { np - 1 };
    for i in 0..segs {
        let j = i + 1;
        for k in 0..prof.len() {
            let (ns, ne) = pn[k];
            let a = ring(i, k, ns);
            let b = ring(i, k + 1, ne);
            let mut c = ring(j, k + 1, ne);
            let mut d = ring(j, k, ns);
            if o.closed && j == np {
                c.uv[0] = total;
                d.uv[0] = total;
            }
            let mut tb = b;
            tb.uv[1] = per[k + 1];
            m.push(a, d, c);
            m.push(a, c, tb);
            let l = m.tris.len();
            for t in m.tris[l.saturating_sub(2)..].iter_mut() {
                t.wrap = [if o.closed { total } else { 0.0 }, plen];
            }
        }
    }
    // caps
    if !o.closed && o.caps {
        let tris = triangulate(&prof);
        for (end, sign) in [(0usize, -1.0), (np - 1, 1.0)] {
            let t = fr[end].0 * sign;
            let mut cap = Vec::new();
            for k in 0..prof.len() {
                let mut v = ring(end, k, [0.0, 0.0]);
                v.n = t;
                v.uv = box_uv(v.p, t, 0);
                cap.push(v);
            }
            for tri in &tris {
                if sign > 0.0 {
                    m.push(cap[tri[0]], cap[tri[1]], cap[tri[2]]);
                } else {
                    m.push(cap[tri[0]], cap[tri[2]], cap[tri[1]]);
                }
            }
        }
    }
    orient(&mut m);
    Ok(m)
}

/// Make triangle winding agree with vertex normals.
pub fn orient(m: &mut Mesh) {
    for t in m.tris.iter_mut() {
        let f = t.face_normal();
        let avg = t.v[0].n + t.v[1].n + t.v[2].n;
        if f.dot(avg) < 0.0 {
            t.v.swap(1, 2);
        }
    }
}

/// Resample a closed polygon to `n` points at evenly spaced angles around the origin
/// (sections centered on the axis line up without twisting). Falls back to spacing along
/// the outline when a ray misses the outline (shapes not centered on the origin).
pub fn resample(p: &[[f64; 2]], n: usize) -> Vec<[f64; 2]> {
    let mut p = dedup_points(p);
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    let m = p.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let th = i as f64 / n as f64 * std::f64::consts::TAU;
        let (dx, dy) = (th.cos(), th.sin());
        let mut best: Option<f64> = None;
        for k in 0..m {
            let a = p[k];
            let b = p[(k + 1) % m];
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let den = dx * ey - dy * ex;
            if den.abs() < 1e-12 {
                continue;
            }
            let t = (a[0] * ey - a[1] * ex) / den; // distance along the ray
            let u = (a[0] * dy - a[1] * dx) / den; // position on the edge
            if t > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&u) {
                best = Some(best.map_or(t, |x: f64| x.max(t)));
            }
        }
        match best {
            Some(t) => out.push([dx * t, dy * t]),
            None => return resample_outline(&p, n),
        }
    }
    out
}

fn resample_outline(p: &[[f64; 2]], n: usize) -> Vec<[f64; 2]> {
    let per = perimeter(p);
    let total = per[p.len()];
    (0..n)
        .map(|i| {
            let d = total * i as f64 / n as f64;
            let mut k = 0;
            while k + 1 < per.len() && per[k + 1] < d {
                k += 1;
            }
            let a = p[k % p.len()];
            let b = p[(k + 1) % p.len()];
            let seg = (per[k + 1] - per[k]).max(1e-12);
            let t = (d - per[k]) / seg;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        })
        .collect()
}

/// Loft between closed 2D sections placed at heights along Y.
pub fn loft(sections: &[Vec<[f64; 2]>], heights_in: &[f64], caps: bool, smooth: bool) -> Result<Mesh, String> {
    if sections.len() < 2 || sections.len() != heights_in.len() {
        return Err("loft: give at least 2 sections and one height per section".into());
    }
    let n = (sections.iter().map(|s| s.len()).max().unwrap_or(3) * 2).clamp(32, 128);
    let base: Vec<Vec<[f64; 2]>> = sections.iter().map(|s| resample(s, n)).collect();
    // smooth: curve every outline point through the sections (Catmull-Rom), 8 rings per span
    let (rs, heights): (Vec<Vec<[f64; 2]>>, Vec<f64>) = if smooth && base.len() > 2 {
        let per = 8;
        let mut rings = Vec::new();
        let mut hs = Vec::new();
        let cols: Vec<Vec<V3>> = (0..n).map(|k| (0..base.len()).map(|s| v3(base[s][k][0], heights_in[s], base[s][k][1])).collect()).collect();
        let curves: Vec<Vec<V3>> = cols.iter().map(|c| spline(c, per, false)).collect();
        for r in 0..curves[0].len() {
            rings.push((0..n).map(|k| [curves[k][r].x, curves[k][r].z]).collect());
            hs.push(curves[0][r].y);
        }
        (rings, hs)
    } else {
        (base, heights_in.to_vec())
    };
    let heights = &heights[..];
    let mut m = Mesh::new();
    let mut perim = 0.0f64;
    for s in &rs {
        perim = perim.max(perimeter(s)[n]);
    }
    for (si, h) in heights.iter().enumerate().take(rs.len() - 1) {
        let (a, b) = (&rs[si], &rs[si + 1]);
        let h2 = heights[si + 1];
        for k in 0..n {
            let k2 = (k + 1) % n;
            let mut q = [
                vx(v3(a[k][0], *h, -a[k][1]), V3::ZERO),
                vx(v3(a[k2][0], *h, -a[k2][1]), V3::ZERO),
                vx(v3(b[k2][0], h2, -b[k2][1]), V3::ZERO),
                vx(v3(b[k][0], h2, -b[k][1]), V3::ZERO),
            ];
            let uvk = perim * k as f64 / n as f64;
            let uvk2 = perim * (k + 1) as f64 / n as f64;
            q[0].uv = [*h, uvk];
            q[1].uv = [*h, uvk2];
            q[2].uv = [h2, uvk2];
            q[3].uv = [h2, uvk];
            m.push(q[0], q[1], q[2]);
            m.push(q[0], q[2], q[3]);
            let l = m.tris.len();
            for t in m.tris[l.saturating_sub(2)..].iter_mut() {
                t.wrap = [0.0, perim];
            }
        }
    }
    // outward winding (sections are CCW in XY, mapped to X/-Z, so check against centroid)
    let mut c = V3::ZERO;
    let mut cnt: f64 = 0.0;
    for t in &m.tris {
        for v in &t.v {
            c = c + v.p;
            cnt += 1.0;
        }
    }
    let c = c / cnt.max(1.0);
    for t in m.tris.iter_mut() {
        let f = t.face_normal();
        let mid = (t.v[0].p + t.v[1].p + t.v[2].p) / 3.0;
        let out = v3(mid.x - c.x, 0.0, mid.z - c.z);
        if f.dot(out) < 0.0 {
            t.v.swap(1, 2);
        }
    }
    let wraps: Vec<[f64; 2]> = m.tris.iter().map(|t| t.wrap).collect();
    let uvs: Vec<[[f64; 2]; 3]> = m.tris.iter().map(|t| [t.v[0].uv, t.v[1].uv, t.v[2].uv]).collect();
    m.smooth(40.0);
    for (i, t) in m.tris.iter_mut().enumerate() {
        t.wrap = wraps[i];
        for k in 0..3 {
            t.v[k].uv = uvs[i][k];
        }
    }
    if caps {
        for (sec, h, up) in [(&rs[0], heights[0], -1.0), (&rs[rs.len() - 1], heights[heights.len() - 1], 1.0)] {
            let nrm = v3(0., up, 0.);
            for tri in triangulate(sec) {
                let mk = |i: usize| {
                    let mut v = vx(v3(sec[i][0], h, -sec[i][1]), nrm);
                    v.uv = box_uv(v.p, nrm, 0);
                    v
                };
                let (a, b, cc) = (mk(tri[0]), mk(tri[1]), mk(tri[2]));
                let t = Tri { v: [a, b, cc], mat: None, wrap: [0.0; 2], part: 0, fine: 0.0, detail: 0.0 };
                if t.face_normal().y * up > 0.0 {
                    m.push(a, b, cc);
                } else {
                    m.push(a, cc, b);
                }
            }
        }
    }
    Ok(m)
}

/// Skin over closed rings of 3D points, joined point to point (all rings the same length).
/// `caps` closes the two ends; the result faces outward when it is closed.
pub fn skin(rings: &[Vec<V3>], caps: bool) -> Result<Mesh, String> {
    let n = rings.first().map(|r| r.len()).unwrap_or(0);
    if rings.len() < 2 || n < 3 {
        return Err("loft: give at least 2 rings of 3 or more 3D points".into());
    }
    if let Some(i) = rings.iter().position(|r| r.len() != n) {
        return Err(format!("loft: every ring needs the same number of points (ring 0 has {n}, ring {i} has {})", rings[i].len()));
    }
    // texture coordinates are lengths on the surface: along the ring from its first point
    // (both ways, so the seam is on the far side) and from ring to ring
    let across: Vec<Vec<f64>> = rings
        .iter()
        .map(|r| {
            let mut c = vec![0.0];
            for k in 0..n {
                c.push(c[k] + (r[(k + 1) % n] - r[k]).len());
            }
            c
        })
        .collect();
    let far = across[rings.len() / 2].iter().position(|c| *c > 0.62 * across[rings.len() / 2][n]).unwrap_or(n - 1);
    let mut along = vec![0.0];
    for (i, w) in rings.windows(2).enumerate() {
        along.push(along[i] + (0..n).map(|k| (w[1][k] - w[0][k]).len()).sum::<f64>() / n as f64);
    }
    let v = |p: V3| vx(p, V3::ZERO);
    let at = |i: usize, k: usize, wrap: bool| {
        let mut x = vx(rings[i][k % n], V3::ZERO);
        x.uv = [if wrap { across[i][k] - across[i][n] } else { across[i][k] }, -along[i]];
        x
    };
    let mut m = Mesh::new();
    for i in 0..rings.len() - 1 {
        let w = &rings[i..i + 2];
        for k in 0..n {
            let k2 = (k + 1) % n;
            let far = k >= far;
            let (va, vb, vc, vd) = (at(i, k, far), at(i, k + 1, far), at(i + 1, k + 1, far), at(i + 1, k, far));
            // split along the shorter diagonal, so tight curves keep their shape
            let (a, b, c, d) = (w[0][k], w[0][k2], w[1][k2], w[1][k]);
            if (a - c).len() <= (b - d).len() {
                m.push(va, vb, vc);
                m.push(va, vc, vd);
            } else {
                m.push(va, vb, vd);
                m.push(vb, vc, vd);
            }
        }
    }
    let sides = m.tris.len();
    if caps {
        for (r, flip) in [(&rings[0], true), (&rings[rings.len() - 1], false)] {
            let mid = r.iter().fold(V3::ZERO, |s, p| s + *p) / n as f64;
            for k in 0..n {
                let (a, b) = (r[k], r[(k + 1) % n]);
                if flip {
                    m.push(v(b), v(a), v(mid));
                } else {
                    m.push(v(a), v(b), v(mid));
                }
            }
        }
    }
    let vol: f64 = m.tris.iter().map(|t| t.v[0].p.dot(t.v[1].p.cross(t.v[2].p))).sum();
    if vol < 0.0 {
        for t in m.tris.iter_mut() {
            t.v.swap(1, 2);
        }
    }
    m.smooth(50.0);
    for t in m.tris[sides..].iter_mut() {
        let f = t.face_normal();
        for x in t.v.iter_mut() {
            x.uv = box_uv(x.p, f, 0);
        }
    }
    // padded panels and creases are detail the compact pass must not smooth away
    for t in m.tris.iter_mut() {
        t.fine = 2.5e-4;
    }
    Ok(m)
}

/// Loop subdivision (smooths and refines a triangle mesh). Boundaries stay in place.
pub fn subdivide(m: &Mesh, levels: usize) -> Mesh {
    let mut cur = m.clone();
    for _ in 0..levels.min(4) {
        cur = loop_once(&cur);
    }
    cur.smooth(75.0);
    cur
}

fn loop_once(m: &Mesh) -> Mesh {
    let key = |p: V3| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, (p.z * 1e6).round() as i64);
    let mut ids: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut pos: Vec<V3> = Vec::new();
    let mut tri_ids: Vec<[usize; 3]> = Vec::new();
    for t in &m.tris {
        let mut ix = [0usize; 3];
        for (k, v) in t.v.iter().enumerate() {
            let len = pos.len();
            let id = *ids.entry(key(v.p)).or_insert(len);
            if id == len {
                pos.push(v.p);
            }
            ix[k] = id;
        }
        tri_ids.push(ix);
    }
    let ek = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
    let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new(); // -> opposite vertices
    for ix in &tri_ids {
        for k in 0..3 {
            edges.entry(ek(ix[k], ix[(k + 1) % 3])).or_default().push(ix[(k + 2) % 3]);
        }
    }
    let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); pos.len()];
    let mut bnd: Vec<Vec<usize>> = vec![Vec::new(); pos.len()];
    // in a fixed order: sums of the same numbers in another order differ in the last digit,
    // and the same script must give the same file
    let mut sorted: Vec<_> = edges.iter().collect();
    sorted.sort_unstable_by_key(|e| *e.0);
    for (&(a, b), opp) in sorted {
        nbrs[a].push(b);
        nbrs[b].push(a);
        if opp.len() != 2 {
            bnd[a].push(b);
            bnd[b].push(a);
        }
    }
    let newpos: Vec<V3> = (0..pos.len())
        .map(|i| {
            if !bnd[i].is_empty() {
                if bnd[i].len() == 2 {
                    pos[i] * 0.75 + (pos[bnd[i][0]] + pos[bnd[i][1]]) * 0.125
                } else {
                    pos[i]
                }
            } else {
                let k = nbrs[i].len() as f64;
                if k < 3.0 {
                    return pos[i];
                }
                let beta = if k == 3.0 { 3.0 / 16.0 } else { 3.0 / (8.0 * k) };
                let mut s = V3::ZERO;
                for &j in &nbrs[i] {
                    s = s + pos[j];
                }
                pos[i] * (1.0 - k * beta) + s * beta
            }
        })
        .collect();
    let edge_pt = |a: usize, b: usize| -> V3 {
        let opp = &edges[&ek(a, b)];
        if opp.len() == 2 {
            (pos[a] + pos[b]) * 0.375 + (pos[opp[0]] + pos[opp[1]]) * 0.125
        } else {
            (pos[a] + pos[b]) * 0.5
        }
    };
    let mut out = Mesh::new();
    for (t, ix) in m.tris.iter().zip(tri_ids.iter()) {
        let mid = |a: usize, b: usize| -> Vertex {
            let mut v = t.v[a].lerp(&t.v[b], 0.5);
            v.p = edge_pt(ix[a], ix[b]);
            v
        };
        let corner = |a: usize| -> Vertex {
            let mut v = t.v[a];
            v.p = newpos[ix[a]];
            v
        };
        let (m01, m12, m20) = (mid(0, 1), mid(1, 2), mid(2, 0));
        let (c0, c1, c2) = (corner(0), corner(1), corner(2));
        for v in [[c0, m01, m20], [m01, c1, m12], [m20, m12, c2], [m01, m12, m20]] {
            out.tris.push(Tri { v, mat: t.mat, wrap: t.wrap, part: t.part, fine: t.fine, detail: t.detail });
        }
    }
    out
}

/// Catmull-Rom spline through points (2D or 3D), `seg` samples per span.
pub fn spline(pts: &[V3], seg: usize, closed: bool) -> Vec<V3> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let get = |i: isize| -> V3 {
        if closed {
            pts[((i % n as isize) + n as isize) as usize % n]
        } else {
            pts[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let spans = if closed { n } else { n - 1 };
    let mut out = Vec::new();
    for i in 0..spans as isize {
        let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        for s in 0..seg {
            let t = s as f64 / seg as f64;
            let t2 = t * t;
            let t3 = t2 * t;
            let p = (p1 * 2.0 + (p2 - p0) * t + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2 + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3) * 0.5;
            out.push(p);
        }
    }
    if !closed {
        out.push(pts[n - 1]);
    }
    out
}

/// Cubic bezier from p0 to p3 with control points p1, p2.
pub fn bezier(p: [V3; 4], seg: usize) -> Vec<V3> {
    (0..=seg)
        .map(|i| {
            let t = i as f64 / seg as f64;
            let u = 1.0 - t;
            p[0] * (u * u * u) + p[1] * (3.0 * u * u * t) + p[2] * (3.0 * u * t * t) + p[3] * (t * t * t)
        })
        .collect()
}

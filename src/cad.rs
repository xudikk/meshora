//! Engineering exports: an SVG drawing (front, top and side views with hidden lines
//! removed, an isometric view and overall dimensions) and a STEP file (AP214, one solid
//! per named part, flat faces merged, colours kept) for CAD programs.
use crate::lang::Scene;
use crate::math::*;
use crate::mesh::Tri;
use std::collections::HashMap;
use std::fmt::Write as _;

fn to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn weld(p: V3) -> (i64, i64, i64) {
    ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64)
}

/// Every part of the scene: (name, triangles), named like the parts in the .glb.
fn scene_parts(scene: &Scene) -> Vec<(String, Vec<&Tri>)> {
    crate::glb::split_parts(scene).into_iter().map(|(n, _, t, _)| (n, t)).collect()
}

/// Welded vertices and triangles (as vertex ids) of one part.
fn indexed(tris: &[&Tri]) -> (Vec<V3>, Vec<[usize; 3]>, Vec<Option<usize>>) {
    let mut ids: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut pos = Vec::new();
    let mut out = Vec::new();
    let mut mats = Vec::new();
    for t in tris {
        let mut f = [0usize; 3];
        for k in 0..3 {
            let n = pos.len();
            f[k] = *ids.entry(weld(t.v[k].p)).or_insert(n);
            if f[k] == n {
                pos.push(t.v[k].p);
            }
        }
        if f[0] != f[1] && f[1] != f[2] && f[0] != f[2] {
            out.push(f);
            mats.push(t.mat);
        }
    }
    (pos, out, mats)
}

// ------------------------------------------------------------------ SVG drawing

struct View {
    d: V3,
    r: V3,
    u: V3,
}

impl View {
    fn new(d: V3, up: V3) -> View {
        let d = d.norm();
        let r = up.cross(d).norm();
        let u = d.cross(r);
        View { d, r, u }
    }
    fn uv(&self, p: V3) -> (f64, f64) {
        (p.dot(self.r), p.dot(self.u))
    }
}

/// Visible edges of the scene seen along `view`, as 2D segments in meters (u right, v up).
fn visible_edges(parts: &[(String, Vec<&Tri>)], view: &View, res: usize) -> (Vec<[(f64, f64); 2]>, Vec<[(f64, f64); 2]>, (f64, f64, f64, f64)) {
    // bounds in view space
    let (mut u0, mut u1, mut v0, mut v1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (_, ts) in parts {
        for t in ts {
            for v in &t.v {
                let (u, w) = view.uv(v.p);
                u0 = u0.min(u);
                u1 = u1.max(u);
                v0 = v0.min(w);
                v1 = v1.max(w);
            }
        }
    }
    if u0 > u1 {
        return (Vec::new(), Vec::new(), (0.0, 0.0, 0.0, 0.0));
    }
    let span = (u1 - u0).max(v1 - v0).max(1e-6);
    let px = span / res as f64;
    let (w, h) = (((u1 - u0) / px).ceil() as usize + 3, ((v1 - v0) / px).ceil() as usize + 3);
    let mut zb = vec![f64::NEG_INFINITY; w * h];
    let to_px = |u: f64, v: f64| ((u - u0) / px + 1.0, (v - v0) / px + 1.0);
    // depth buffer (bigger = nearer the viewer)
    for (_, ts) in parts {
        for t in ts {
            let p: Vec<(f64, f64, f64)> = t.v.iter().map(|v| {
                let (u, w) = view.uv(v.p);
                let (x, y) = to_px(u, w);
                (x, y, v.p.dot(view.d))
            }).collect();
            let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
            if area.abs() < 1e-12 {
                continue;
            }
            let xmin = p.iter().map(|q| q.0).fold(f64::MAX, f64::min).floor().max(0.0) as usize;
            let xmax = (p.iter().map(|q| q.0).fold(f64::MIN, f64::max).ceil() as usize).min(w - 1);
            let ymin = p.iter().map(|q| q.1).fold(f64::MAX, f64::min).floor().max(0.0) as usize;
            let ymax = (p.iter().map(|q| q.1).fold(f64::MIN, f64::max).ceil() as usize).min(h - 1);
            for y in ymin..=ymax {
                for x in xmin..=xmax {
                    let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                    let e = |a: (f64, f64, f64), b: (f64, f64, f64)| (b.0 - a.0) * (cy - a.1) - (b.1 - a.1) * (cx - a.0);
                    let (w0, w1, w2) = (e(p[1], p[2]) / area, e(p[2], p[0]) / area, e(p[0], p[1]) / area);
                    if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                        continue;
                    }
                    let z = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                    let c = &mut zb[y * w + x];
                    if z > *c {
                        *c = z;
                    }
                }
            }
        }
    }
    let eps = 2.5 * px;
    let mut strong = Vec::new();
    let mut thin = Vec::new();
    for (_, ts) in parts {
        let (pos, faces, mats) = indexed(ts);
        let fnrm: Vec<V3> = faces.iter().map(|f| (pos[f[1]] - pos[f[0]]).cross(pos[f[2]] - pos[f[0]]).norm()).collect();
        let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (fi, f) in faces.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                edges.entry(if a < b { (a, b) } else { (b, a) }).or_default().push(fi);
            }
        }
        let mut keys: Vec<(usize, usize)> = edges.keys().copied().collect();
        keys.sort_unstable();
        for (a, b) in keys {
            let fs = &edges[&(a, b)];
            // 0 = not drawn, 1 = material border (thin), 2 = outline / crease (strong)
            let kind = if fs.len() != 2 {
                2
            } else {
                let (n0, n1) = (fnrm[fs[0]], fnrm[fs[1]]);
                let (s0, s1) = (n0.dot(view.d), n1.dot(view.d));
                if (s0 > 0.0) != (s1 > 0.0) || n0.dot(n1) < 0.82 {
                    2
                } else if mats[fs[0]] != mats[fs[1]] {
                    1
                } else {
                    0
                }
            };
            if kind == 0 {
                continue;
            }
            let (pa, pb) = (pos[a], pos[b]);
            let (ua, va) = view.uv(pa);
            let (ub, vb) = view.uv(pb);
            let len_px = (((ub - ua).powi(2) + (vb - va).powi(2)).sqrt() / px).max(1e-9);
            let n = (len_px * 2.0).ceil().max(1.0) as usize;
            let mut run: Option<f64> = None;
            let mut push = |t0: f64, t1: f64| {
                let s = [(ua + (ub - ua) * t0, va + (vb - va) * t0), (ua + (ub - ua) * t1, va + (vb - va) * t1)];
                if kind == 2 { strong.push(s) } else { thin.push(s) }
            };
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let p = pa.lerp(pb, t);
                let (u, v) = view.uv(p);
                let (x, y) = to_px(u, v);
                let z = p.dot(view.d);
                let (xi, yi) = (x as i64, y as i64);
                let mut near = f64::INFINITY;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (xx, yy) = (xi + dx, yi + dy);
                        if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h {
                            near = near.min(zb[yy as usize * w + xx as usize]);
                        }
                    }
                }
                let vis = z >= near - eps;
                match (vis, run) {
                    (true, None) => run = Some(t),
                    (false, Some(t0)) => {
                        push(t0, t);
                        run = None;
                    }
                    _ => {}
                }
            }
            if let Some(t0) = run {
                if t0 < 1.0 {
                    push(t0, 1.0);
                }
            }
        }
    }
    (strong, thin, (u0, u1, v0, v1))
}

/// A drawing sheet (A3 landscape, millimeters): top view above the front view, right
/// side view to its right (third-angle projection), an isometric view, overall sizes
/// and a title block.
pub fn svg(scene: &Scene) -> String {
    let parts = scene_parts(scene);
    let views = [
        ("FRONT", View::new(v3(0., 0., 1.), v3(0., 1., 0.))),
        ("TOP", View::new(v3(0., 1., 0.), v3(0., 0., -1.))),
        ("RIGHT", View::new(v3(1., 0., 0.), v3(0., 1., 0.))),
        ("ISO", View::new(v3(1., 0.8, 1.2), v3(0., 1., 0.))),
    ];
    let edges: Vec<_> = views.iter().map(|(_, v)| visible_edges(&parts, v, 1400)).collect();
    // model size
    let (mut lo, mut hi) = (v3(f64::MAX, f64::MAX, f64::MAX), v3(f64::MIN, f64::MIN, f64::MIN));
    for (_, ts) in &parts {
        for t in ts {
            for v in &t.v {
                lo = lo.min(v.p);
                hi = hi.max(v.p);
            }
        }
    }
    let size = if lo.x <= hi.x { hi - lo } else { V3::ZERO };
    // sheet layout: cells for front (bottom left), top (top left), right (bottom right), iso (top right)
    let (pw, ph) = (420.0, 297.0);
    let (cw, ch) = (180.0, 115.0);
    let need = |e: &(f64, f64, f64, f64)| ((e.1 - e.0) * 1000.0 / cw).max((e.3 - e.2) * 1000.0 / ch);
    let raw = need(&edges[0].2).max(need(&edges[1].2)).max(need(&edges[2].2)).max(1e-6);
    let scales = [0.1, 0.2, 0.5, 1.0, 2.0, 2.5, 5.0, 10.0, 15.0, 20.0, 25.0, 50.0, 75.0, 100.0, 200.0, 500.0, 1000.0];
    let den = scales.iter().copied().find(|&s| s >= raw).unwrap_or(raw.ceil());
    let k = 1000.0 / den; // mm on paper per meter
    let scale_txt = if den >= 1.0 { format!("1:{}", den) } else { format!("{}:1", (1.0 / den).round()) };
    let mut s = String::new();
    let _ = write!(
        s,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{pw}mm\" height=\"{ph}mm\" viewBox=\"0 0 {pw} {ph}\" font-family=\"Helvetica, Arial, sans-serif\">\n\
         <rect x=\"0\" y=\"0\" width=\"{pw}\" height=\"{ph}\" fill=\"#fff\"/>\n\
         <rect x=\"10\" y=\"10\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#000\" stroke-width=\"0.5\"/>\n",
        pw - 20.0,
        ph - 20.0
    );
    let cells = [(20.0, 160.0), (20.0, 25.0), (215.0, 160.0), (215.0, 42.0)];
    for (vi, (label, _)) in views.iter().enumerate() {
        let (strong, thin, b) = &edges[vi];
        let (cx, cy) = cells[vi];
        let kk = if vi == 3 { (cw / (b.1 - b.0).max(1e-6)).min((ch - 17.0) / (b.3 - b.2).max(1e-6)) * 0.9 } else { k };
        let ch = if vi == 3 { ch - 17.0 } else { ch };
        let (ox, oy) = (cx + (cw - (b.1 - b.0) * kk) / 2.0, cy + (ch - (b.3 - b.2) * kk) / 2.0);
        let map = |p: (f64, f64)| (ox + (p.0 - b.0) * kk, oy + (b.3 - p.1) * kk);
        for (list, width, colour) in [(thin, 0.18, "#555"), (strong, 0.35, "#000")] {
            if list.is_empty() {
                continue;
            }
            let _ = write!(s, "<path fill=\"none\" stroke=\"{colour}\" stroke-width=\"{width}\" stroke-linecap=\"round\" d=\"");
            for seg in list.iter() {
                let (a, c) = (map(seg[0]), map(seg[1]));
                let _ = write!(s, "M{:.2} {:.2}L{:.2} {:.2}", a.0, a.1, c.0, c.1);
            }
            s.push_str("\"/>\n");
        }
        let _ = writeln!(s, "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"4\" fill=\"#000\">{label}{}</text>", cx, cy + ch + 9.0, "");
        // overall sizes: width under the front view, height left of it, depth under the right view
        let dim = |s: &mut String, x0: f64, y0: f64, x1: f64, y1: f64, val: f64, vertical: bool| {
            let _ = write!(s, "<g stroke=\"#000\" stroke-width=\"0.2\" fill=\"#000\" font-size=\"3.2\"><line x1=\"{x0:.2}\" y1=\"{y0:.2}\" x2=\"{x1:.2}\" y2=\"{y1:.2}\"/>");
            let a = 1.6;
            if vertical {
                let _ = write!(s, "<path stroke=\"none\" d=\"M{x0:.2} {y0:.2}l{} {a}h{}zM{x1:.2} {y1:.2}l{} -{a}h{}z\"/>", -a / 3.0, 2.0 * a / 3.0, -a / 3.0, 2.0 * a / 3.0);
                let (tx, ty) = (x0 - 2.0, (y0 + y1) / 2.0);
                let _ = write!(s, "<text stroke=\"none\" x=\"{tx:.2}\" y=\"{ty:.2}\" text-anchor=\"middle\" transform=\"rotate(-90 {tx:.2} {ty:.2})\">{:.0}</text></g>\n", val * 1000.0);
            } else {
                let _ = write!(s, "<path stroke=\"none\" d=\"M{x0:.2} {y0:.2}l{a} {}v{}zM{x1:.2} {y1:.2}l-{a} {}v{}z\"/>", -a / 3.0, 2.0 * a / 3.0, -a / 3.0, 2.0 * a / 3.0);
                let _ = write!(s, "<text stroke=\"none\" x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"middle\">{:.0}</text></g>\n", (x0 + x1) / 2.0, y0 - 1.5, val * 1000.0);
            }
        };
        if vi == 0 || vi == 2 {
            let (x0, x1) = (map((b.0, b.2)).0, map((b.1, b.2)).0);
            let ybot = map((b.0, b.2)).1 + 6.0;
            dim(&mut s, x0, ybot, x1, ybot, if vi == 0 { size.x } else { size.z }, false);
        }
        if vi == 0 {
            let (ytop, ybot) = (map((b.0, b.3)).1, map((b.0, b.2)).1);
            let x = map((b.0, b.2)).0 - 6.0;
            dim(&mut s, x, ybot, x, ytop, size.y, true);
        }
    }
    // title block
    let _ = write!(
        s,
        "<g font-size=\"3.5\" fill=\"#000\"><rect x=\"290\" y=\"10\" width=\"120\" height=\"25\" fill=\"none\" stroke=\"#000\" stroke-width=\"0.35\"/>\
         <line x1=\"290\" y1=\"20\" x2=\"410\" y2=\"20\" stroke=\"#000\" stroke-width=\"0.25\"/>\
         <text x=\"293\" y=\"17\" font-size=\"5\">{}</text>\
         <text x=\"293\" y=\"26\">Scale {scale_txt}   Units mm   Third-angle projection</text>\
         <text x=\"293\" y=\"32\">{:.0} x {:.0} x {:.0} mm (W x H x D)   Meshora {}</text></g>\n</svg>\n",
        xml(&scene.name),
        size.x * 1000.0,
        size.y * 1000.0,
        size.z * 1000.0,
        env!("CARGO_PKG_VERSION")
    );
    s
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

// ------------------------------------------------------------------ STEP (AP214)

struct Step {
    out: String,
    n: usize,
}

impl Step {
    fn add(&mut self, body: String) -> usize {
        self.n += 1;
        let _ = writeln!(self.out, "#{}={};", self.n, body);
        self.n
    }
}

fn f(x: f64) -> String {
    let x = if x.abs() < 1e-12 { 0.0 } else { x };
    let s = format!("{:.6}", x);
    let s = s.trim_end_matches('0');
    if s.ends_with('.') { s.to_string() } else { s.to_string() }
}

fn step_str(s: &str) -> String {
    // STEP strings are ISO 8859-1 with '' for a quote; keep plain ASCII
    s.chars().map(|c| if c.is_ascii() && c != '\\' { c } else { '_' }).collect::<String>().replace('\'', "''")
}

/// Flat faces of a part: coplanar neighbouring triangles merged into polygons
/// (each a list of loops of vertex ids, outer loop first) and the face normal.
fn planar_faces(pos: &[V3], faces: &[[usize; 3]]) -> Vec<(Vec<Vec<usize>>, V3)> {
    let fnrm: Vec<V3> = faces.iter().map(|f| (pos[f[1]] - pos[f[0]]).cross(pos[f[2]] - pos[f[0]]).norm()).collect();
    let mut edge_faces: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (fi, f) in faces.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            edge_faces.entry(if a < b { (a, b) } else { (b, a) }).or_default().push(fi);
        }
    }
    let mut done = vec![false; faces.len()];
    let mut out = Vec::new();
    for start in 0..faces.len() {
        if done[start] {
            continue;
        }
        let n = fnrm[start];
        let d = n.dot(pos[faces[start][0]]);
        let mut region = vec![start];
        done[start] = true;
        let mut i = 0;
        while i < region.len() {
            let f = faces[region[i]];
            i += 1;
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                let key = if a < b { (a, b) } else { (b, a) };
                let fs = &edge_faces[&key];
                if fs.len() != 2 {
                    continue;
                }
                for &g in fs {
                    if !done[g] && fnrm[g].dot(n) > 0.999999 && faces[g].iter().all(|&v| (n.dot(pos[v]) - d).abs() < 1e-7) {
                        done[g] = true;
                        region.push(g);
                    }
                }
            }
        }
        // boundary of the region: directed edges whose reverse is not inside it
        let mut dir: HashMap<(usize, usize), usize> = HashMap::new();
        for &fi in &region {
            let f = faces[fi];
            for k in 0..3 {
                *dir.entry((f[k], f[(k + 1) % 3])).or_default() += 1;
            }
        }
        let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut bkeys: Vec<(usize, usize)> = dir.keys().copied().filter(|&(a, b)| !dir.contains_key(&(b, a))).collect();
        bkeys.sort_unstable();
        for (a, b) in bkeys {
            next.entry(a).or_default().push(b);
        }
        let simple = region.len() > 1 && next.values().all(|v| v.len() == 1);
        let mut loops: Vec<Vec<usize>> = Vec::new();
        if simple {
            let mut starts: Vec<usize> = next.keys().copied().collect();
            starts.sort_unstable();
            let mut used: std::collections::HashSet<usize> = Default::default();
            let mut ok = true;
            for s0 in starts {
                if used.contains(&s0) {
                    continue;
                }
                let mut lp = vec![s0];
                used.insert(s0);
                let mut cur = next[&s0][0];
                while cur != s0 {
                    if !used.insert(cur) || lp.len() > 100_000 {
                        ok = false;
                        break;
                    }
                    lp.push(cur);
                    cur = match next.get(&cur) {
                        Some(v) => v[0],
                        None => {
                            ok = false;
                            break;
                        }
                    };
                }
                if !ok {
                    break;
                }
                loops.push(lp);
            }
            if ok && !loops.is_empty() {
                // outer loop = biggest signed area around the normal
                let area = |lp: &Vec<usize>| {
                    let mut a = V3::ZERO;
                    for i in 0..lp.len() {
                        a = a + pos[lp[i]].cross(pos[lp[(i + 1) % lp.len()]]);
                    }
                    a.dot(n)
                };
                loops.sort_by(|x, y| area(y).partial_cmp(&area(x)).unwrap_or(std::cmp::Ordering::Equal));
                out.push((loops, n));
                continue;
            }
        }
        for &fi in &region {
            out.push((vec![faces[fi].to_vec()], fnrm[fi]));
        }
    }
    out
}

/// STEP (ISO 10303-21, AP214) with one solid per named part, sizes in millimeters.
/// Closed parts become solids (MANIFOLD_SOLID_BREP), open ones surface models.
/// A part that is exactly one curved basic shape (world meters).
enum Exact {
    /// frustum: centre of the first end, unit axis towards the second end, reference
    /// direction, radius at each end, length
    Cyl { c: V3, a: V3, x: V3, r0: f64, r1: f64, len: f64 },
    Sphere { c: V3, a: V3, x: V3, r: f64 },
    Torus { c: V3, a: V3, x: V3, big: f64, small: f64 },
    /// box with rounded edges: centre, unit axes, half sizes of the inner (unrounded) box, radius
    RoundBox { c: V3, e: [V3; 3], inner: [f64; 3], r: f64 },
    /// cylinder with rounded rims: centre, axis, reference direction, radius, half height,
    /// rim radius (rho = r for a capsule-like end is not allowed: then it is a Capsule)
    RoundCyl { c: V3, a: V3, x: V3, r: f64, hh: f64, rho: f64 },
    /// capsule: centre, axis, reference direction, radius, half length of the straight part
    Capsule { c: V3, a: V3, x: V3, r: f64, half: f64 },
}

/// Is this part exactly a cylinder, frustum, sphere or torus (not cut, bent or blended)?
/// Then CAD programs get true curved surfaces instead of facets.
fn analytic(scene: &Scene, ts: &[&Tri]) -> Option<Exact> {
    use crate::sdf::Shape;
    use std::f64::consts::PI;
    let area: f64 = ts.iter().map(|t| t.area()).sum();
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for t in ts {
        for v in &t.v {
            lo = lo.min(v.p);
            hi = hi.max(v.p);
        }
    }
    let size = (hi - lo).len();
    if ts.is_empty() || size <= 0.0 {
        return None;
    }
    let eps = size * 2e-3 + 2e-6;
    // a lone piece inside a blend (`.fillet(r)` on one shape) counts as that piece
    let flat = |p: &crate::sdf::Piece| -> crate::sdf::Piece {
        let mut p = p.clone();
        loop {
            let inner = match &*p.shape {
                Shape::Blend(f) if f.add.len() == 1 && f.cut.is_empty() => f.add[0].clone(),
                _ => return p,
            };
            p = crate::sdf::Piece { shape: inner.shape.clone(), inv: p.inv.then(inner.inv), k: p.k * inner.k, aniso: p.aniso * inner.aniso, mat: inner.mat.or(p.mat) };
        }
    };
    for (_, m) in &scene.nodes {
        for p in m.pieces.iter().map(flat) {
            let p = &p;
            if p.aniso < 0.999 {
                continue;
            }
            let fwd = crate::sdf::inverse(&p.inv);
            let o = fwd.point(V3::ZERO);
            let dir = |d: V3| (fwd.point(d) - o).norm();
            let k = p.k;
            let (exact, want) = match &*p.shape {
                Shape::Cyl { r1, r2, hh, round } if *round <= 0.0 && *r1 > 0.0 && *r2 > 0.0 => {
                    let (a, x) = (dir(v3(0.0, 1.0, 0.0)), dir(v3(1.0, 0.0, 0.0)));
                    let (r0, r1, h) = (r1 * k, r2 * k, hh * k);
                    let slant = (2.0 * h).hypot(r1 - r0);
                    (Exact::Cyl { c: o - a * h, a, x, r0, r1, len: 2.0 * h }, PI * (r0 + r1) * slant + PI * (r0 * r0 + r1 * r1))
                }
                Shape::Sphere { r } => (Exact::Sphere { c: o, a: dir(v3(0.0, 1.0, 0.0)), x: dir(v3(1.0, 0.0, 0.0)), r: r * k }, 4.0 * PI * (r * k) * (r * k)),
                Shape::Torus { big, small } if big > small => (Exact::Torus { c: o, a: dir(v3(0.0, 1.0, 0.0)), x: dir(v3(1.0, 0.0, 0.0)), big: big * k, small: small * k }, 4.0 * PI * PI * big * small * k * k),
                // rounded edges (box(..., round:), .fillet(r) on a box): planes, quarter
                // cylinders and sphere corners
                Shape::Box { h, r } if *r > 0.0 => {
                    let r = r.min(h.x).min(h.y).min(h.z);
                    let inner = [(h.x - r) * k, (h.y - r) * k, (h.z - r) * k];
                    if inner.iter().any(|&q| q < size * 1e-3) {
                        continue;
                    }
                    let (a, b, c) = (inner[0], inner[1], inner[2]);
                    let rk = r * k;
                    let area = 8.0 * (a * b + b * c + c * a) + 4.0 * PI * rk * (a + b + c) + 4.0 * PI * rk * rk;
                    (Exact::RoundBox { c: o, e: [dir(v3(1.0, 0.0, 0.0)), dir(v3(0.0, 1.0, 0.0)), dir(v3(0.0, 0.0, 1.0))], inner, r: rk }, area)
                }
                Shape::Cyl { r1, r2, hh, round } if *round > 0.0 && (r1 - r2).abs() < 1e-12 => {
                    let rho = round.min(*r1).min(*hh);
                    let (rr, hk, pk) = (r1 * k, hh * k, rho * k);
                    if rr - pk < size * 1e-3 || hk - pk < size * 1e-3 {
                        continue;
                    }
                    let big = rr - pk;
                    let area = 2.0 * PI * big * big + 2.0 * PI * rr * 2.0 * (hk - pk) + 2.0 * (2.0 * PI * pk * (big * PI / 2.0 + pk));
                    (Exact::RoundCyl { c: o, a: dir(v3(0.0, 1.0, 0.0)), x: dir(v3(1.0, 0.0, 0.0)), r: rr, hh: hk, rho: pk }, area)
                }
                Shape::Capsule { r, half } if *half > 0.0 => {
                    let (rk, hk) = (r * k, half * k);
                    (Exact::Capsule { c: o, a: dir(v3(0.0, 1.0, 0.0)), x: dir(v3(1.0, 0.0, 0.0)), r: rk, half: hk }, 4.0 * PI * rk * rk + 2.0 * PI * rk * 2.0 * hk)
                }
                _ => continue,
            };
            // the facets cover the whole shape and every corner lies on its surface
            if (area / want - 1.0).abs() > 0.06 {
                continue;
            }
            if ts.iter().all(|t| t.v.iter().all(|v| p.dist(v.p).abs() <= eps)) {
                return Some(exact);
            }
        }
    }
    None
}

/// Write the faces of an exact shape (points in millimeters); returns the face ids.
fn write_analytic(w: &mut Step, e: &Exact) -> Vec<usize> {
    let mm = |p: V3| v3(p.x * 1000.0, p.y * 1000.0, p.z * 1000.0);
    let pt = |w: &mut Step, p: V3| {
        let p = mm(p);
        w.add(format!("CARTESIAN_POINT('',({},{},{}))", f(p.x), f(p.y), f(p.z)))
    };
    let dirn = |w: &mut Step, d: V3| w.add(format!("DIRECTION('',({},{},{}))", f(d.x), f(d.y), f(d.z)));
    let ax = |w: &mut Step, c: V3, a: V3, x: V3| {
        let (cp, da, dx) = (pt(w, c), dirn(w, a), dirn(w, x));
        w.add(format!("AXIS2_PLACEMENT_3D('',#{cp},#{da},#{dx})"))
    };
    let vert = |w: &mut Step, p: V3| {
        let cp = pt(w, p);
        w.add(format!("VERTEX_POINT('',#{cp})"))
    };
    let circle = |w: &mut Step, c: V3, a: V3, x: V3, r: f64| {
        let pl = ax(w, c, a, x);
        w.add(format!("CIRCLE('',#{pl},{})", f(r * 1000.0)))
    };
    let oe = |w: &mut Step, e: usize, fwd: bool| w.add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if fwd { ".T." } else { ".F." }));
    let face = |w: &mut Step, edges: &[usize], surf: usize| {
        let list = edges.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(",");
        let el = w.add(format!("EDGE_LOOP('',({list}))"));
        let b = w.add(format!("FACE_OUTER_BOUND('',#{el},.T.)"));
        w.add(format!("ADVANCED_FACE('',(#{b}),#{surf},.T.)"))
    };
    match *e {
        Exact::Cyl { c, a, x, r0, r1, len } => {
            // run the axis towards the wider end so the cone angle is positive
            let (c, a, r0, r1) = if r1 + 1e-12 < r0 { (c + a * len, -a, r1, r0) } else { (c, a, r0, r1) };
            let c1 = c + a * len;
            let (v0, v1) = (vert(w, c + x * r0), vert(w, c1 + x * r1));
            let k0 = circle(w, c, a, x, r0);
            let k1 = circle(w, c1, a, x, r1);
            let e0 = w.add(format!("EDGE_CURVE('',#{v0},#{v0},#{k0},.T.)"));
            let e1 = w.add(format!("EDGE_CURVE('',#{v1},#{v1},#{k1},.T.)"));
            let sd = ((c1 + x * r1) - (c + x * r0)).norm();
            let (sp, sdir) = (pt(w, c + x * r0), dirn(w, sd));
            let sl = ((c1 + x * r1) - (c + x * r0)).len();
            let sv = w.add(format!("VECTOR('',#{sdir},{})", f(sl * 1000.0)));
            let line = w.add(format!("LINE('',#{sp},#{sv})"));
            let es = w.add(format!("EDGE_CURVE('',#{v0},#{v1},#{line},.T.)"));
            let pa = ax(w, c, a, x);
            let surf = if (r1 - r0).abs() < 1e-12 {
                w.add(format!("CYLINDRICAL_SURFACE('',#{pa},{})", f(r0 * 1000.0)))
            } else {
                w.add(format!("CONICAL_SURFACE('',#{pa},{},{})", f(r0 * 1000.0), f(((r1 - r0) / len).atan())))
            };
            let s0 = oe(w, e0, true);
            let s1 = oe(w, es, true);
            let s2 = oe(w, e1, false);
            let s3 = oe(w, es, false);
            let side = face(w, &[s0, s1, s2, s3], surf);
            let p0 = ax(w, c, -a, x);
            let pl0 = w.add(format!("PLANE('',#{p0})"));
            let b0 = oe(w, e0, false);
            let cap0 = face(w, &[b0], pl0);
            let p1 = ax(w, c1, a, x);
            let pl1 = w.add(format!("PLANE('',#{p1})"));
            let b1 = oe(w, e1, true);
            let cap1 = face(w, &[b1], pl1);
            vec![side, cap0, cap1]
        }
        Exact::Sphere { c, a, x, r } => {
            // one face bounded by a seam: half a great circle from pole to pole, both ways
            let (vs, vn) = (vert(w, c - a * r), vert(w, c + a * r));
            let y = a.cross(x);
            let k = circle(w, c, -y, x, r);
            let e = w.add(format!("EDGE_CURVE('',#{vs},#{vn},#{k},.T.)"));
            let pa = ax(w, c, a, x);
            let surf = w.add(format!("SPHERICAL_SURFACE('',#{pa},{})", f(r * 1000.0)));
            let s0 = oe(w, e, true);
            let s1 = oe(w, e, false);
            vec![face(w, &[s0, s1], surf)]
        }
        Exact::RoundBox { c, e, inner, r } => {
            // corner centres s = (+-1, +-1, +-1); vertex of corner s on axis i: where the
            // corner ball meets the flat face across axis i
            let cen = |s: [f64; 3]| c + e[0] * (s[0] * inner[0]) + e[1] * (s[1] * inner[1]) + e[2] * (s[2] * inner[2]);
            let corners: Vec<[f64; 3]> = (0..8).map(|i| [if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 }]).collect();
            let ci = |s: [f64; 3]| ((s[0] > 0.0) as usize) | (((s[1] > 0.0) as usize) << 1) | (((s[2] > 0.0) as usize) << 2);
            let vpos = |s: [f64; 3], i: usize| cen(s) + e[i] * (s[i] * r);
            let mut vid = vec![[0usize; 3]; 8];
            for s in &corners {
                for i in 0..3 {
                    vid[ci(*s)][i] = vert(w, vpos(*s, i));
                }
            }
            // edges, keyed by their two (corner, axis) ends
            let mut edges: HashMap<((usize, usize), (usize, usize)), usize> = HashMap::new();
            let mut line = |w: &mut Step, a: (usize, usize), b: (usize, usize)| -> usize {
                let (pa, pb) = (vpos(corners[a.0], a.1), vpos(corners[b.0], b.1));
                let (sp, sd) = (pt(w, pa), dirn(w, (pb - pa).norm()));
                let sv = w.add(format!("VECTOR('',#{sd},{})", f((pb - pa).len() * 1000.0)));
                let ln = w.add(format!("LINE('',#{sp},#{sv})"));
                let ed = w.add(format!("EDGE_CURVE('',#{},#{},#{ln},.T.)", vid[a.0][a.1], vid[b.0][b.1]));
                edges.insert((a, b), ed);
                ed
            };
            // straight edges: on face (axis i, side si) along axis j, between the two corners
            for s in &corners {
                for i in 0..3 {
                    for j in 0..3 {
                        if j != i && s[j] < 0.0 {
                            let mut t = *s;
                            t[j] = 1.0;
                            line(w, (ci(*s), i), (ci(t), i));
                        }
                    }
                }
            }
            // arcs: at corner s between its vertices on axes i < k, around the third axis
            let mut arcs: HashMap<(usize, usize, usize), usize> = HashMap::new();
            for s in &corners {
                for i in 0..3 {
                    for kk in (i + 1)..3 {
                        let (u, v) = (e[i] * s[i], e[kk] * s[kk]);
                        let n = u.cross(v);
                        let k = circle(w, cen(*s), n, u, r);
                        let ed = w.add(format!("EDGE_CURVE('',#{},#{},#{k},.T.)", vid[ci(*s)][i], vid[ci(*s)][kk]));
                        arcs.insert((ci(*s), i, kk), ed);
                    }
                }
            }
            // a loop is a list of (corner, axis) ends; edges found in either direction; the
            // loop is turned so it runs counter-clockwise seen from outside (`out`)
            let lp = |w: &mut Step, ends: &[(usize, usize)], out: V3| -> Vec<usize> {
                let pts: Vec<V3> = ends.iter().map(|&(cc, i)| vpos(corners[cc], i)).collect();
                let mut nn = V3::ZERO;
                for q in 0..pts.len() {
                    let (p0, p1) = (pts[q], pts[(q + 1) % pts.len()]);
                    nn = nn + p0.cross(p1);
                }
                let mut ends = ends.to_vec();
                if nn.dot(out) < 0.0 {
                    ends.reverse();
                }
                let mut oes = Vec::new();
                for q in 0..ends.len() {
                    let (a, b) = (ends[q], ends[(q + 1) % ends.len()]);
                    let found = if a.0 == b.0 {
                        let (i, kk) = (a.1.min(b.1), a.1.max(b.1));
                        let ed = arcs[&(a.0, i, kk)];
                        Some((ed, a.1 == i))
                    } else if let Some(&ed) = edges.get(&(a, b)) {
                        Some((ed, true))
                    } else {
                        edges.get(&(b, a)).map(|&ed| (ed, false))
                    };
                    let (ed, fw) = found.expect("round box edge");
                    oes.push(oe(w, ed, fw));
                }
                oes
            };
            let mut out_faces = Vec::new();
            // six flat faces
            for i in 0..3 {
                for si in [-1.0, 1.0] {
                    let (j, kk) = ((i + 1) % 3, (i + 2) % 3);
                    let mk = |a: f64, b: f64| {
                        let mut t = [0.0; 3];
                        t[i] = si;
                        t[j] = a;
                        t[kk] = b;
                        (ci(t), i)
                    };
                    let ends = [mk(-1.0, -1.0), mk(1.0, -1.0), mk(1.0, 1.0), mk(-1.0, 1.0)];
                    let nrm = e[i] * si;
                    let oes = lp(w, &ends, nrm);
                    let p0 = c + nrm * (inner[i] + r);
                    let refd = e[j];
                    let pa = ax(w, p0, nrm, refd);
                    let pl = w.add(format!("PLANE('',#{pa})"));
                    out_faces.push(face(w, &oes, pl));
                }
            }
            // twelve quarter cylinders along axis j, at sides (si on axis i, sk on axis k)
            for j in 0..3 {
                let (i, kk) = ((j + 1) % 3, (j + 2) % 3);
                for si in [-1.0, 1.0] {
                    for sk in [-1.0, 1.0] {
                        let corner = |sj: f64| {
                            let mut t = [0.0; 3];
                            t[i] = si;
                            t[kk] = sk;
                            t[j] = sj;
                            ci(t)
                        };
                        let (c0, c1) = (corner(-1.0), corner(1.0));
                        let ends = [(c0, i), (c1, i), (c1, kk), (c0, kk)];
                        let outd = (e[i] * si + e[kk] * sk).norm();
                        let oes = lp(w, &ends, outd);
                        let axis_pt = c + e[i] * (si * inner[i]) + e[kk] * (sk * inner[kk]);
                        let pa = ax(w, axis_pt, e[j], e[i] * si);
                        let cy = w.add(format!("CYLINDRICAL_SURFACE('',#{pa},{})", f(r * 1000.0)));
                        out_faces.push(face(w, &oes, cy));
                    }
                }
            }
            // eight sphere corners
            for s in &corners {
                let cc = ci(*s);
                let ends = [(cc, 0), (cc, 1), (cc, 2)];
                let outd = (e[0] * s[0] + e[1] * s[1] + e[2] * s[2]).norm();
                let oes = lp(w, &ends, outd);
                let pa = ax(w, cen(*s), e[1], e[0]);
                let sp = w.add(format!("SPHERICAL_SURFACE('',#{pa},{})", f(r * 1000.0)));
                out_faces.push(face(w, &oes, sp));
            }
            out_faces
        }
        Exact::RoundCyl { c, a, x, r, hh, rho } => {
            // five faces: two discs, two quarter-torus rims and the straight side, joined by
            // four circles, each with a seam where the faces wrap round
            let big = r - rho;
            let y = a.cross(x);
            let lvl = [c - a * hh, c - a * (hh - rho), c + a * (hh - rho), c + a * hh];
            let rad = [big, r, r, big];
            let vs: Vec<usize> = (0..4).map(|q| vert(w, lvl[q] + x * rad[q])).collect();
            let cs: Vec<usize> = (0..4)
                .map(|q| {
                    let k = circle(w, lvl[q], a, x, rad[q]);
                    w.add(format!("EDGE_CURVE('',#{},#{},#{k},.T.)", vs[q], vs[q]))
                })
                .collect();
            // seams: rim arcs (meridian quarter circles) and the side line
            let arc = |w: &mut Step, from: usize, to: usize, centre: V3| {
                // meridian circle in the plane of a and x, normal -y turns x towards a
                let n = if (lvl[to] - lvl[from]).dot(a) > 0.0 { -y } else { y };
                let k = circle(w, centre, n, x, rho);
                w.add(format!("EDGE_CURVE('',#{},#{},#{k},.T.)", vs[from], vs[to]))
            };
            let s_bot = arc(w, 0, 1, lvl[1] + x * big);
            let s_top = arc(w, 2, 3, lvl[2] + x * big);
            let (sp, sd) = (pt(w, lvl[1] + x * r), dirn(w, a));
            let sv = w.add(format!("VECTOR('',#{sd},{})", f(2.0 * (hh - rho) * 1000.0)));
            let ln = w.add(format!("LINE('',#{sp},#{sv})"));
            let s_side = w.add(format!("EDGE_CURVE('',#{},#{},#{ln},.T.)", vs[1], vs[2]));
            let band = |w: &mut Step, lo: usize, hi: usize, seam: usize, surf: usize| {
                let e0 = oe(w, cs[lo], true);
                let e1 = oe(w, seam, true);
                let e2 = oe(w, cs[hi], false);
                let e3 = oe(w, seam, false);
                face(w, &[e0, e1, e2, e3], surf)
            };
            let pa0 = ax(w, lvl[1], a, x);
            let t0 = w.add(format!("TOROIDAL_SURFACE('',#{pa0},{},{})", f(big * 1000.0), f(rho * 1000.0)));
            let pa1 = ax(w, lvl[2], a, x);
            let t1 = w.add(format!("TOROIDAL_SURFACE('',#{pa1},{},{})", f(big * 1000.0), f(rho * 1000.0)));
            let pac = ax(w, c, a, x);
            let cy = w.add(format!("CYLINDRICAL_SURFACE('',#{pac},{})", f(r * 1000.0)));
            let f_bot = band(w, 0, 1, s_bot, t0);
            let f_side = band(w, 1, 2, s_side, cy);
            let f_top = band(w, 2, 3, s_top, t1);
            let pb = ax(w, lvl[0], -a, x);
            let plb = w.add(format!("PLANE('',#{pb})"));
            let bb = oe(w, cs[0], false);
            let cap0 = face(w, &[bb], plb);
            let pt1 = ax(w, lvl[3], a, x);
            let plt = w.add(format!("PLANE('',#{pt1})"));
            let bt = oe(w, cs[3], true);
            let cap1 = face(w, &[bt], plt);
            vec![f_bot, f_side, f_top, cap0, cap1]
        }
        Exact::Capsule { c, a, x, r, half } => {
            // straight side between two circles, closed by two half spheres
            let (l0, l1) = (c - a * half, c + a * half);
            let (v0, v1) = (vert(w, l0 + x * r), vert(w, l1 + x * r));
            let k0 = circle(w, l0, a, x, r);
            let k1 = circle(w, l1, a, x, r);
            let e0 = w.add(format!("EDGE_CURVE('',#{v0},#{v0},#{k0},.T.)"));
            let e1 = w.add(format!("EDGE_CURVE('',#{v1},#{v1},#{k1},.T.)"));
            let (sp, sd) = (pt(w, l0 + x * r), dirn(w, a));
            let sv = w.add(format!("VECTOR('',#{sd},{})", f(2.0 * half * 1000.0)));
            let ln = w.add(format!("LINE('',#{sp},#{sv})"));
            let es = w.add(format!("EDGE_CURVE('',#{v0},#{v1},#{ln},.T.)"));
            let pac = ax(w, c, a, x);
            let cy = w.add(format!("CYLINDRICAL_SURFACE('',#{pac},{})", f(r * 1000.0)));
            let s0 = oe(w, e0, true);
            let s1 = oe(w, es, true);
            let s2 = oe(w, e1, false);
            let s3 = oe(w, es, false);
            let side = face(w, &[s0, s1, s2, s3], cy);
            let pa0 = ax(w, l0, -a, x);
            let sp0 = w.add(format!("SPHERICAL_SURFACE('',#{pa0},{})", f(r * 1000.0)));
            let b0 = oe(w, e0, false);
            let cap0 = face(w, &[b0], sp0);
            let pa1 = ax(w, l1, a, x);
            let sp1 = w.add(format!("SPHERICAL_SURFACE('',#{pa1},{})", f(r * 1000.0)));
            let b1 = oe(w, e1, true);
            let cap1 = face(w, &[b1], sp1);
            vec![side, cap0, cap1]
        }
        Exact::Torus { c, a, x, big, small } => {
            let p = c + x * (big + small);
            let v = vert(w, p);
            let y = a.cross(x);
            let ku = circle(w, c, a, x, big + small); // outer equator
            let kv = circle(w, c + x * big, -y, x, small); // meridian
            let eu = w.add(format!("EDGE_CURVE('',#{v},#{v},#{ku},.T.)"));
            let ev = w.add(format!("EDGE_CURVE('',#{v},#{v},#{kv},.T.)"));
            let pa = ax(w, c, a, x);
            let surf = w.add(format!("TOROIDAL_SURFACE('',#{pa},{},{})", f(big * 1000.0), f(small * 1000.0)));
            let s0 = oe(w, eu, true);
            let s1 = oe(w, ev, true);
            let s2 = oe(w, eu, false);
            let s3 = oe(w, ev, false);
            vec![face(w, &[s0, s1, s2, s3], surf)]
        }
    }
}

pub fn step(scene: &Scene, file_name: &str) -> String {
    let parts = scene_parts(scene);
    let mats = crate::glb::material_table(scene);
    let mut w = Step { out: String::new(), n: 0 };
    let name = step_str(&scene.name);
    let app = w.add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')".into());
    w.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"));
    let pc = w.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let prod = w.add(format!("PRODUCT('{name}','{name}','made with Meshora',(#{pc}))"));
    let pdc = w.add(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
    let pdf = w.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pd = w.add(format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
    let pds = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    w.add(format!("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{prod}))"));
    let lu = w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
    let au = w.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
    let su = w.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into());
    let unc = w.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-04),#{lu},'distance_accuracy_value','confusion accuracy')"));
    let ctx = w.add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{lu},#{au},#{su}))REPRESENTATION_CONTEXT('Context #1','3D Context with UNIT and UNCERTAINTY'))"));
    let o = w.add("CARTESIAN_POINT('',(0.,0.,0.))".into());
    let dz = w.add("DIRECTION('',(0.,0.,1.))".into());
    let dx = w.add("DIRECTION('',(1.,0.,0.))".into());
    let origin = w.add(format!("AXIS2_PLACEMENT_3D('',#{o},#{dz},#{dx})"));
    // the model is an assembly: one product per named part, so CAD programs list them by name
    let root_rep = w.add(format!("SHAPE_REPRESENTATION('{name}',(#{origin}),#{ctx})"));
    w.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{root_rep})"));
    let mut styled = Vec::new();
    let mut colour_cache: HashMap<usize, usize> = HashMap::new();
    let mm = |p: V3| v3(p.x * 1000.0, p.y * 1000.0, p.z * 1000.0);
    for (pname, ts) in &parts {
        let (pos, faces, fmats) = indexed(ts);
        if faces.is_empty() {
            continue;
        }
        // closed = every edge used exactly twice, once in each direction
        let mut dir: HashMap<(usize, usize), i32> = HashMap::new();
        for f in &faces {
            for k in 0..3 {
                *dir.entry((f[k], f[(k + 1) % 3])).or_default() += 1;
            }
        }
        let mut closed = dir.iter().all(|(&(a, b), &c)| c == 1 && dir.get(&(b, a)) == Some(&1));
        let mut vpt: HashMap<usize, usize> = HashMap::new();
        let mut edge_ids: HashMap<(usize, usize), usize> = HashMap::new();
        let mut face_ids = Vec::new();
        let exact = analytic(scene, ts);
        if let Some(a) = &exact {
            face_ids = write_analytic(&mut w, a);
            closed = true;
        }
        for (loops, n) in if exact.is_some() { Vec::new() } else { planar_faces(&pos, &faces) } {
            let mut bounds = Vec::new();
            for (li, lp) in loops.iter().enumerate() {
                let mut oes = Vec::new();
                for i in 0..lp.len() {
                    let (a, b) = (lp[i], lp[(i + 1) % lp.len()]);
                    for v in [a, b] {
                        if !vpt.contains_key(&v) {
                            let p = mm(pos[v]);
                            let cp = w.add(format!("CARTESIAN_POINT('',({},{},{}))", f(p.x), f(p.y), f(p.z)));
                            let vp = w.add(format!("VERTEX_POINT('',#{cp})"));
                            vpt.insert(v, vp);
                        }
                    }
                    let key = if a < b { (a, b) } else { (b, a) };
                    let e = match edge_ids.get(&key) {
                        Some(&e) => e,
                        None => {
                            let (p0, p1) = (mm(pos[key.0]), mm(pos[key.1]));
                            let dv = p1 - p0;
                            let len = dv.len().max(1e-9);
                            let dn = dv * (1.0 / len);
                            let cp = w.add(format!("CARTESIAN_POINT('',({},{},{}))", f(p0.x), f(p0.y), f(p0.z)));
                            let di = w.add(format!("DIRECTION('',({},{},{}))", f(dn.x), f(dn.y), f(dn.z)));
                            let ve = w.add(format!("VECTOR('',#{di},{})", f(len)));
                            let ln = w.add(format!("LINE('',#{cp},#{ve})"));
                            let e = w.add(format!("EDGE_CURVE('',#{},#{},#{ln},.T.)", vpt[&key.0], vpt[&key.1]));
                            edge_ids.insert(key, e);
                            e
                        }
                    };
                    oes.push(w.add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if a < b { ".T." } else { ".F." })));
                }
                let el = w.add(format!("EDGE_LOOP('',({}))", oes.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(",")));
                bounds.push(w.add(format!("{}('',#{el},.T.)", if li == 0 { "FACE_OUTER_BOUND" } else { "FACE_BOUND" })));
            }
            let p0 = mm(pos[loops[0][0]]);
            let refd = if n.x.abs() < 0.9 { v3(1., 0., 0.) } else { v3(0., 1., 0.) };
            let refd = (refd - n * n.dot(refd)).norm();
            let cp = w.add(format!("CARTESIAN_POINT('',({},{},{}))", f(p0.x), f(p0.y), f(p0.z)));
            let dn = w.add(format!("DIRECTION('',({},{},{}))", f(n.x), f(n.y), f(n.z)));
            let dr = w.add(format!("DIRECTION('',({},{},{}))", f(refd.x), f(refd.y), f(refd.z)));
            let ax = w.add(format!("AXIS2_PLACEMENT_3D('',#{cp},#{dn},#{dr})"));
            let pl = w.add(format!("PLANE('',#{ax})"));
            face_ids.push(w.add(format!("ADVANCED_FACE('',({}),#{pl},.T.)", bounds.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(","))));
        }
        let list = face_ids.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(",");
        let item = if closed {
            let sh = w.add(format!("CLOSED_SHELL('',({list}))"));
            w.add(format!("MANIFOLD_SOLID_BREP('{}',#{sh})", step_str(pname)))
        } else {
            let sh = w.add(format!("OPEN_SHELL('',({list}))"));
            w.add(format!("SHELL_BASED_SURFACE_MODEL('{}',(#{sh}))", step_str(pname)))
        };
        let pn = step_str(pname);
        let cprod = w.add(format!("PRODUCT('{pn}','{pn}','',(#{pc}))"));
        w.add(format!("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{cprod}))"));
        let cpdf = w.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{cprod})"));
        let cpd = w.add(format!("PRODUCT_DEFINITION('design','',#{cpdf},#{pdc})"));
        let cpds = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{cpd})"));
        let cax = w.add(format!("AXIS2_PLACEMENT_3D('',#{o},#{dz},#{dx})"));
        let crep = w.add(format!("{}('{pn}',(#{cax},#{item}),#{ctx})", if closed { "ADVANCED_BREP_SHAPE_REPRESENTATION" } else { "MANIFOLD_SURFACE_SHAPE_REPRESENTATION" }));
        w.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{cpds},#{crep})"));
        let nauo = w.add(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('{pn}','{pn}','',#{pd},#{cpd},$)"));
        let npds = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{nauo})"));
        let idt = w.add(format!("ITEM_DEFINED_TRANSFORMATION('','',#{cax},#{origin})"));
        let rr = w.add(format!("(REPRESENTATION_RELATIONSHIP('','',#{crep},#{root_rep})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{idt})SHAPE_REPRESENTATION_RELATIONSHIP())"));
        w.add(format!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rr},#{npds})"));
        // colour of the part's main material
        let mut count: HashMap<usize, usize> = HashMap::new();
        for m in &fmats {
            *count.entry(m.unwrap_or(mats.len() - 1)).or_default() += 1;
        }
        let main = count.into_iter().max_by_key(|&(i, c)| (c, usize::MAX - i)).map(|(i, _)| i).unwrap_or(mats.len() - 1);
        let psa = match colour_cache.get(&main) {
            Some(&p) => p,
            None => {
                let c = mats[main].color;
                let col = w.add(format!("COLOUR_RGB('{}',{},{},{})", step_str(&mats[main].name), f(to_srgb(c[0])), f(to_srgb(c[1])), f(to_srgb(c[2]))));
                let fsc = w.add(format!("FILL_AREA_STYLE_COLOUR('',#{col})"));
                let fas = w.add(format!("FILL_AREA_STYLE('',(#{fsc}))"));
                let ssfa = w.add(format!("SURFACE_STYLE_FILL_AREA(#{fas})"));
                let sss = w.add(format!("SURFACE_SIDE_STYLE('',(#{ssfa}))"));
                let ssu = w.add(format!("SURFACE_STYLE_USAGE(.BOTH.,#{sss})"));
                let p = w.add(format!("PRESENTATION_STYLE_ASSIGNMENT((#{ssu}))"));
                colour_cache.insert(main, p);
                p
            }
        };
        styled.push(w.add(format!("STYLED_ITEM('color',(#{psa}),#{item})")));
    }
    if !styled.is_empty() {
        w.add(format!("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),#{ctx})", styled.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(",")));
    }
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Meshora model'),'2;1');\nFILE_NAME('{}','',(''),(''),'Meshora {}','Meshora','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        step_str(file_name),
        env!("CARGO_PKG_VERSION"),
        w.out
    )
}

/// Binary STL of the whole model in millimeters (for slicers and 3D printing).
pub fn stl(scene: &Scene) -> Vec<u8> {
    let parts = scene_parts(scene);
    let tris: Vec<&Tri> = parts.iter().flat_map(|(_, t)| t.iter().copied()).collect();
    let mut b = Vec::with_capacity(84 + tris.len() * 50);
    let mut head = format!("Meshora {} (mm)", scene.name).into_bytes();
    head.resize(80, b' ');
    b.extend_from_slice(&head);
    b.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    let f = |b: &mut Vec<u8>, v: V3| {
        for x in [v.x, v.y, v.z] {
            b.extend_from_slice(&(x as f32).to_le_bytes());
        }
    };
    // Y up (glTF) -> Z up (printers): (x, y, z) -> (x, -z, y)
    let zup = |p: V3| v3(p.x * 1000.0, -p.z * 1000.0, p.y * 1000.0);
    for t in tris {
        let (a, c, d) = (zup(t.v[0].p), zup(t.v[1].p), zup(t.v[2].p));
        f(&mut b, (c - a).cross(d - a).norm());
        f(&mut b, a);
        f(&mut b, c);
        f(&mut b, d);
        b.extend_from_slice(&[0, 0]);
    }
    b
}

/// 3MF (zip with one object per part, millimeters, base colours), the modern 3D-print file.
pub fn threemf(scene: &Scene) -> Vec<u8> {
    use std::fmt::Write;
    let parts = scene_parts(scene);
    let mats = crate::glb::material_table(scene);
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <metadata name=\"Application\">Meshora</metadata>\n <resources>\n");
    // one base material per scene material
    let mut used: Vec<usize> = Vec::new();
    for (_, ts) in &parts {
        for t in ts {
            if let Some(m) = t.mat {
                if !used.contains(&m) {
                    used.push(m);
                }
            }
        }
    }
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let hexc = |c: [f64; 3]| format!("#{:02X}{:02X}{:02X}", (crate::material::lin_to_srgb(c[0]) * 255.0).round() as u8, (crate::material::lin_to_srgb(c[1]) * 255.0).round() as u8, (crate::material::lin_to_srgb(c[2]) * 255.0).round() as u8);
    let _ = writeln!(x, "  <basematerials id=\"1\">");
    let _ = writeln!(x, "   <base name=\"default\" displaycolor=\"#B4B4B4\"/>");
    for m in &used {
        let (name, col) = mats.get(*m).map(|mm| (mm.name.clone(), mm.color)).unwrap_or(("material".into(), [0.7, 0.7, 0.7]));
        let _ = writeln!(x, "   <base name=\"{}\" displaycolor=\"{}\"/>", esc(&name), hexc(col));
    }
    let _ = writeln!(x, "  </basematerials>");
    let zup = |p: V3| v3(p.x * 1000.0, -p.z * 1000.0, p.y * 1000.0);
    let mut ids = Vec::new();
    for (i, (pname, ts)) in parts.iter().enumerate() {
        let (pos, faces, fm) = indexed(ts);
        if faces.is_empty() {
            continue;
        }
        let id = i + 2;
        ids.push(id);
        let _ = writeln!(x, "  <object id=\"{id}\" name=\"{}\" type=\"model\" pid=\"1\" pindex=\"0\">\n   <mesh>\n    <vertices>", esc(pname));
        for p in &pos {
            let q = zup(*p);
            let _ = writeln!(x, "     <vertex x=\"{:.4}\" y=\"{:.4}\" z=\"{:.4}\"/>", q.x, q.y, q.z);
        }
        let _ = writeln!(x, "    </vertices>\n    <triangles>");
        for (f, m) in faces.iter().zip(&fm) {
            let pi = m.and_then(|m| used.iter().position(|u| *u == m)).map(|k| k + 1).unwrap_or(0);
            let _ = writeln!(x, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" pid=\"1\" p1=\"{pi}\"/>", f[0], f[1], f[2]);
        }
        let _ = writeln!(x, "    </triangles>\n   </mesh>\n  </object>");
    }
    let _ = writeln!(x, " </resources>\n <build>");
    for id in ids {
        let _ = writeln!(x, "  <item objectid=\"{id}\"/>");
    }
    let _ = writeln!(x, " </build>\n</model>");
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("[Content_Types].xml", b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>".to_vec()),
        ("_rels/.rels", b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>".to_vec()),
        ("3D/3dmodel.model", x.into_bytes()),
    ];
    zip(&files)
}

/// Minimal zip writer (deflate).
fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, data) in files {
        let crc = crc32fast::hash(data);
        let comp = miniz_oxide::deflate::compress_to_vec(data, 6);
        let off = out.len() as u32;
        le32(&mut out, 0x04034b50);
        le16(&mut out, 20);
        le16(&mut out, 0);
        le16(&mut out, 8);
        le16(&mut out, 0);
        le16(&mut out, 0x21);
        le32(&mut out, crc);
        le32(&mut out, comp.len() as u32);
        le32(&mut out, data.len() as u32);
        le16(&mut out, name.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&comp);
        le32(&mut central, 0x02014b50);
        le16(&mut central, 20);
        le16(&mut central, 20);
        le16(&mut central, 0);
        le16(&mut central, 8);
        le16(&mut central, 0);
        le16(&mut central, 0x21);
        le32(&mut central, crc);
        le32(&mut central, comp.len() as u32);
        le32(&mut central, data.len() as u32);
        le16(&mut central, name.len() as u16);
        for _ in 0..4 {
            le16(&mut central, 0);
        }
        le32(&mut central, 0);
        le32(&mut central, off);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, 0x06054b50);
    le16(&mut out, 0);
    le16(&mut out, 0);
    le16(&mut out, files.len() as u16);
    le16(&mut out, files.len() as u16);
    le32(&mut out, central.len() as u32);
    le32(&mut out, cd_off);
    le16(&mut out, 0);
    out
}

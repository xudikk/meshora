//! Mechanical parts: involute spur/helical gears, ISO metric threads, bolts, nuts and
//! washers. Every part is one closed (watertight) solid, ready for 3D printing, with the
//! axis along Y and its box centred on the origin like the other shapes.
use crate::math::*;
use crate::mesh::*;
use std::f64::consts::PI;

/// Point at radius r, angle a (radians, counter-clockwise seen from above), height y.
fn polar(r: f64, a: f64, y: f64) -> V3 {
    v3(r * a.cos(), y, -r * a.sin())
}

/// Add a triangle, turned so its face points along `out`.
fn tri(m: &mut Mesh, a: V3, b: V3, c: V3, out: V3) {
    let n = (b - a).cross(c - a);
    if n.dot(out) < 0.0 {
        m.push(Vertex::new(a, out), Vertex::new(c, out), Vertex::new(b, out));
    } else {
        m.push(Vertex::new(a, out), Vertex::new(b, out), Vertex::new(c, out));
    }
}

fn radial(p: V3) -> V3 {
    v3(p.x, 0.0, p.z).norm()
}

/// Two rings of equal length joined by quads (closed around), faces pointing along `side`
/// (1 = away from the axis, -1 = towards it, 0 = use `out`).
fn strip(m: &mut Mesh, a: &[V3], b: &[V3], side: f64, out: V3) {
    let n = a.len();
    for k in 0..n {
        let (p, q, r, s) = (a[k], a[(k + 1) % n], b[(k + 1) % n], b[k]);
        let o = if side != 0.0 { radial((p + q + r + s) * 0.25) * side } else { out };
        tri(m, p, q, r, o);
        tri(m, p, r, s, o);
    }
}

/// Flat disc from the centre (at height y) to a ring.
fn fan(m: &mut Mesh, ring: &[V3], y: f64, up: f64) {
    let c = v3(0.0, y, 0.0);
    let n = ring.len();
    for k in 0..n {
        tri(m, c, ring[k], ring[(k + 1) % n], v3(0.0, up, 0.0));
    }
}

/// Radius of a regular hexagon (corner radius rc, a corner at angle 0) at angle a.
fn hex_r(rc: f64, a: f64) -> f64 {
    let s = PI / 3.0;
    let t = a.rem_euclid(s) - s / 2.0;
    rc * (PI / 6.0).cos() / t.cos()
}

fn ring(n: usize, y: f64, r: impl Fn(f64) -> f64) -> Vec<V3> {
    (0..n).map(|k| {
        let a = 2.0 * PI * k as f64 / n as f64;
        polar(r(a), a, y)
    }).collect()
}

/// ISO metric coarse pitch for a diameter (m).
pub fn coarse_pitch(d: f64) -> f64 {
    const T: &[(f64, f64)] = &[(1.0, 0.25), (1.2, 0.25), (1.6, 0.35), (2.0, 0.4), (2.5, 0.45), (3.0, 0.5), (4.0, 0.7), (5.0, 0.8), (6.0, 1.0), (8.0, 1.25), (10.0, 1.5), (12.0, 1.75), (14.0, 2.0), (16.0, 2.0), (20.0, 2.5), (24.0, 3.0), (30.0, 3.5), (36.0, 4.0), (42.0, 4.5), (48.0, 5.0), (56.0, 5.5), (64.0, 6.0)];
    let mm = d * 1000.0;
    if mm <= T[0].0 {
        return T[0].1 * mm / T[0].0 / 1000.0;
    }
    for w in T.windows(2) {
        if mm <= w[1].0 {
            let t = (mm - w[0].0) / (w[1].0 - w[0].0);
            return (w[0].1 + (w[1].1 - w[0].1) * t) / 1000.0;
        }
    }
    mm * 6.0 / 64.0 / 1000.0
}

/// Segments around a thread of diameter d.
fn thread_segs(d: f64) -> usize {
    let mm = d * 1000.0;
    ((((12.0 + mm * 2.0) / 4.0).round() * 4.0) as usize).clamp(24, 64)
}

/// A helical ISO thread surface from y0 to y1 (radius `base` rings at both ends), joined to
/// the rings it returns. `internal` = the threaded hole of a nut (faces towards the axis).
fn thread_band(m: &mut Mesh, maj: f64, min: f64, pitch: f64, y0: f64, y1: f64, n: usize, internal: bool) -> (Vec<V3>, Vec<V3>) {
    let base = if internal { maj } else { min };
    let side = if internal { -1.0 } else { 1.0 };
    let bot = ring(n, y0, |_| base);
    let top = ring(n, y1, |_| base);
    let g = pitch * 0.2;
    let turns = ((y1 - y0 - 2.0 * g) / pitch).floor() as i64 - 1;
    if turns < 1 {
        strip(m, &bot, &top, side, V3::ZERO);
        return (bot, top);
    }
    let rows = 4 * turns as usize;
    let ys = y0 + g;
    // ISO profile over one pitch: crest p/8, flank, root p/4, flank
    let f = [0.0, 0.125, 0.4375, 0.6875];
    let rr = [maj, maj, min, min];
    let ramp_lo = ys + pitch;
    let ramp_hi = ys + pitch * turns as f64;
    let pos = |k: usize, j: usize| -> V3 {
        let (k, j) = if k == n { (0, j + 4) } else { (k, j) };
        let t = k as f64 / n as f64;
        let (turn, q) = (j / 4, j % 4);
        let y = ys + pitch * (turn as f64 + f[q] + t);
        let ramp = ((y - ramp_lo).min(ramp_hi - y) / (pitch * 0.5)).clamp(0.0, 1.0);
        let r = base + (rr[q] - base) * ramp;
        polar(r, 2.0 * PI * t, y)
    };
    let out = |p: V3| radial(p) * side;
    for k in 0..n {
        for j in 0..rows {
            let (a, b, c, d) = (pos(k, j), pos(k + 1, j), pos(k + 1, j + 1), pos(k, j + 1));
            tri(m, a, b, c, out(a + c));
            tri(m, a, c, d, out(a + c));
        }
    }
    // bottom: ring to the first helical row; the last cell also closes the seam
    for k in 0..n - 1 {
        let (a, b, c, d) = (bot[k], bot[k + 1], pos(k + 1, 0), pos(k, 0));
        tri(m, a, b, c, out(a + c));
        tri(m, a, c, d, out(a + c));
    }
    let apex = bot[n - 1];
    let mut poly = vec![bot[0]];
    poly.extend((0..=4).map(|j| pos(0, j)));
    poly.push(pos(n - 1, 0));
    for w in poly.windows(2) {
        tri(m, apex, w[0], w[1], out(apex + w[1]));
    }
    // top: helical row to the ring; the first cell closes the seam
    for k in 1..n {
        let (a, b, c, d) = (pos(k, rows), pos(k + 1, rows), top[(k + 1) % n], top[k]);
        tri(m, a, b, c, out(a + c));
        tri(m, a, c, d, out(a + c));
    }
    let apex = pos(1, rows);
    let mut poly = vec![top[1], top[0]];
    poly.extend((1..=4).rev().map(|j| pos(0, rows + j)));
    poly.push(pos(0, rows));
    for w in poly.windows(2) {
        tri(m, apex, w[0], w[1], out(apex + w[1]));
    }
    (bot, top)
}

/// ISO basic profile: minor radius of an external thread.
fn minor_r(d: f64, pitch: f64) -> f64 {
    d / 2.0 - 0.5413 * pitch
}

/// Mechanical parts must keep their size: the compact pass may move them at most 0.02 mm.
pub fn precise(m: &mut Mesh) {
    for t in m.tris.iter_mut() {
        t.fine = 2e-5;
    }
}

fn finish(mut m: Mesh, r: f64) -> Mesh {
    m.smooth(32.0);
    precise(&mut m);
    let (lo, hi) = m.bounds();
    let c = (lo + hi) * 0.5;
    let m = m.transformed(&M4::translate(-c));
    crate::prim::wrap_uv(m, crate::prim::Wrap::Cylinder, r)
}

/// Threaded rod: diameter d, length h.
pub fn thread_rod(d: f64, h: f64, pitch: f64) -> Mesh {
    let mut m = Mesh::new();
    let n = thread_segs(d);
    let (bot, top) = thread_band(&mut m, d / 2.0, minor_r(d, pitch), pitch, 0.0, h, n, false);
    fan(&mut m, &bot, 0.0, -1.0);
    fan(&mut m, &top, h, 1.0);
    finish(m, d / 2.0)
}

/// Head styles of a bolt.
#[derive(Clone, Copy, PartialEq)]
pub enum Head {
    Hex,
    Socket,
}

/// Bolt: diameter d, length (under the head) l, threaded for `thread` from the tip.
pub fn bolt(d: f64, l: f64, pitch: f64, thread: f64, head: Head) -> Mesh {
    let mut m = Mesh::new();
    let n = thread_segs(d) / 12 * 12; // hexagon corners fall on segments
    let n = n.max(24);
    let maj = d / 2.0;
    let lt = thread.clamp(pitch * 3.0, l);
    let (bot, top) = thread_band(&mut m, maj, minor_r(d, pitch), pitch, 0.0, lt, n, false);
    fan(&mut m, &bot, 0.0, -1.0);
    let down = v3(0.0, -1.0, 0.0);
    let up = v3(0.0, 1.0, 0.0);
    // plain shank between the thread and the head
    let under = if l - lt > 1e-6 {
        let a = ring(n, lt, |_| maj);
        strip(&mut m, &top, &a, 0.0, down);
        let b = ring(n, l, |_| maj);
        strip(&mut m, &a, &b, 1.0, V3::ZERO);
        b
    } else {
        top
    };
    match head {
        Head::Hex => {
            let s = 1.5 * d + 0.001; // across flats (ISO 4017: M8 -> 13 mm)
            let rc = s / 2.0 / (PI / 6.0).cos();
            let k = 0.65 * d;
            let ch = (0.08 * d).min(k * 0.3);
            let h0 = ring(n, l, |a| hex_r(rc, a));
            strip(&mut m, &under, &h0, 0.0, down);
            let h1 = ring(n, l + k - ch, |a| hex_r(rc, a));
            strip(&mut m, &h0, &h1, 1.0, V3::ZERO);
            let h2 = ring(n, l + k, |a| hex_r(rc, a).min(s / 2.0 * 0.98));
            strip(&mut m, &h1, &h2, 1.0, V3::ZERO);
            fan(&mut m, &h2, l + k, 1.0);
        }
        Head::Socket => {
            let rk = 0.75 * d; // head diameter 1.5 d (ISO 4762)
            let k = d;
            let ch = 0.06 * d;
            let s = 0.75 * d; // socket across flats
            let rc = s / 2.0 / (PI / 6.0).cos();
            let depth = 0.5 * d;
            let h0 = ring(n, l, |_| rk);
            strip(&mut m, &under, &h0, 0.0, down);
            let h1 = ring(n, l + k - ch, |_| rk);
            strip(&mut m, &h0, &h1, 1.0, V3::ZERO);
            let h2 = ring(n, l + k, |_| rk - ch);
            strip(&mut m, &h1, &h2, 1.0, V3::ZERO);
            let s0 = ring(n, l + k, |a| hex_r(rc, a));
            strip(&mut m, &h2, &s0, 0.0, up);
            let s1 = ring(n, l + k - depth, |a| hex_r(rc, a));
            strip(&mut m, &s0, &s1, -1.0, V3::ZERO);
            fan(&mut m, &s1, l + k - depth, 1.0);
        }
    }
    finish(m, maj)
}

/// Hex nut for a bolt of diameter d; `clear` widens the hole (3D printing fit).
pub fn nut(d: f64, pitch: f64, clear: f64, height: f64) -> Mesh {
    let mut m = Mesh::new();
    let n = (thread_segs(d) / 12 * 12).max(24);
    let s = 1.5 * d + 0.001;
    let rc = s / 2.0 / (PI / 6.0).cos();
    let ch = (0.08 * d).min(height * 0.2);
    let (bot, top) = thread_band(&mut m, d / 2.0 + clear, minor_r(d, pitch) + clear, pitch, 0.0, height, n, true);
    let o0 = ring(n, 0.0, |a| hex_r(rc, a).min(s / 2.0 * 0.98));
    let o1 = ring(n, ch, |a| hex_r(rc, a));
    let o2 = ring(n, height - ch, |a| hex_r(rc, a));
    let o3 = ring(n, height, |a| hex_r(rc, a).min(s / 2.0 * 0.98));
    strip(&mut m, &o0, &o1, 1.0, V3::ZERO);
    strip(&mut m, &o1, &o2, 1.0, V3::ZERO);
    strip(&mut m, &o2, &o3, 1.0, V3::ZERO);
    strip(&mut m, &bot, &o0, 0.0, v3(0.0, -1.0, 0.0));
    strip(&mut m, &top, &o3, 0.0, v3(0.0, 1.0, 0.0));
    finish(m, s / 2.0)
}

fn inv(a: f64) -> f64 {
    a.tan() - a
}

/// Outline of an involute spur gear in the XY plane (counter-clockwise, angles rising).
pub fn gear_outline(z: usize, module: f64, pressure_deg: f64, clear: f64) -> Vec<[f64; 2]> {
    let zf = z as f64;
    let alpha = pressure_deg.to_radians();
    let rp = module * zf / 2.0;
    let rb = rp * alpha.cos();
    let mut ra = rp + module;
    let rf = (rp - 1.25 * module).max(module * 0.5);
    // half the tooth thickness at the pitch circle, as an angle
    let psi_p = ((PI * module / 2.0 - clear).max(module * 0.2)) / (2.0 * rp);
    let psi = |r: f64| -> f64 {
        let ar = (rb / r.max(rb)).min(1.0).acos();
        psi_p + inv(alpha) - inv(ar)
    };
    // pointed teeth: lower the tip until it has some width left
    while psi(ra) < psi_p * 0.15 && ra > rp {
        ra -= module * 0.02;
    }
    let r0 = rf.max(rb);
    let flank = 7;
    let mut half: Vec<(f64, f64)> = Vec::new(); // (radius, half angle) from root to tip
    if rf < rb {
        let gap = PI / zf - psi(rb);
        let delta = 0.3 * gap;
        for i in 0..3 {
            let r = rf + (rb - rf) * i as f64 / 3.0;
            let u = (rb - r) / (rb - rf);
            half.push((r, psi(rb) + delta * u * u));
        }
    }
    for i in 0..=flank {
        let t = i as f64 / flank as f64;
        let r = r0 + (ra - r0) * t.powf(1.4);
        half.push((r, psi(r)));
    }
    let mut out = Vec::new();
    let step = 2.0 * PI / zf;
    for i in 0..z {
        let c = step * i as f64;
        // root arc up to this tooth (from the previous tooth's left flank)
        let (_, h0) = half[0];
        let a0 = c - step + h0;
        let a1 = c - h0;
        for s in 1..4 {
            let a = a0 + (a1 - a0) * s as f64 / 4.0;
            out.push([rf * a.cos(), rf * a.sin()]);
        }
        for &(r, h) in half.iter() {
            out.push([r * (c - h).cos(), r * (c - h).sin()]);
        }
        let (rt, ht) = *half.last().unwrap();
        for s in 1..3 {
            let a = c - ht + 2.0 * ht * s as f64 / 3.0;
            out.push([rt * a.cos(), rt * a.sin()]);
        }
        for &(r, h) in half.iter().rev() {
            out.push([r * (c + h).cos(), r * (c + h).sin()]);
        }
    }
    out
}

/// Gear: outline extruded along Y by `thick`, with a round hole of diameter `hole`
/// and an optional helix angle (degrees) that twists the teeth.
pub fn gear(z: usize, module: f64, thick: f64, hole: f64, pressure_deg: f64, helix_deg: f64, clear: f64) -> Mesh {
    let outline = gear_outline(z, module, pressure_deg, clear);
    let rp = module * z as f64 / 2.0;
    let twist = if helix_deg.abs() > 1e-9 { thick * helix_deg.to_radians().tan() / rp } else { 0.0 };
    let layers = ((twist.abs().to_degrees() / 2.5).ceil() as usize).max(1);
    let mut m = Mesh::new();
    let n = outline.len();
    let at = |q: [f64; 2], y: f64, rot: f64| -> V3 {
        let (r, a) = (q[0].hypot(q[1]), q[1].atan2(q[0]) + rot);
        polar(r, a, y)
    };
    let hn = if hole > 0.0 { ((hole * 1000.0 * 1.5).round() as usize).clamp(16, 64) } else { 0 };
    let hole_pts: Vec<[f64; 2]> = (0..hn).map(|k| {
        let a = 2.0 * PI * k as f64 / hn as f64;
        [hole / 2.0 * a.cos(), hole / 2.0 * a.sin()]
    }).collect();
    for l in 0..layers {
        let (y0, y1) = (thick * l as f64 / layers as f64, thick * (l + 1) as f64 / layers as f64);
        let (t0, t1) = (twist * l as f64 / layers as f64, twist * (l + 1) as f64 / layers as f64);
        for i in 0..n {
            let (p, q) = (outline[i], outline[(i + 1) % n]);
            let (a, b, c, d) = (at(p, y0, t0), at(q, y0, t0), at(q, y1, t1), at(p, y1, t1));
            // outward = edge direction turned right: the outline runs counter-clockwise
            let o = (b - a).cross(v3(0.0, 1.0, 0.0)).norm();
            tri(&mut m, a, b, c, o);
            tri(&mut m, a, c, d, o);
        }
        for k in 0..hn {
            let (p, q) = (hole_pts[k], hole_pts[(k + 1) % hn]);
            let (a, b, c, d) = (at(p, y0, t0), at(q, y0, t0), at(q, y1, t1), at(p, y1, t1));
            let o = -radial((a + c) * 0.5);
            tri(&mut m, a, b, c, o);
            tri(&mut m, a, c, d, o);
        }
    }
    // caps: the outline joined to a circle just inside the roots (same angles, so every
    // quad stays inside the outline), then that circle zipped to the hole
    let rmin = outline.iter().map(|q| q[0].hypot(q[1])).fold(f64::INFINITY, f64::min);
    let rr = (rmin * 0.97).max(hole / 2.0 + (rmin - hole / 2.0) * 0.5);
    let inner: Vec<[f64; 2]> = outline.iter().map(|q| {
        let a = q[1].atan2(q[0]);
        [rr * a.cos(), rr * a.sin()]
    }).collect();
    for (y, rot, up) in [(0.0, 0.0, -1.0), (thick, twist, 1.0)] {
        let o = v3(0.0, up, 0.0);
        let ring_o: Vec<V3> = outline.iter().map(|&p| at(p, y, rot)).collect();
        let ring_m: Vec<V3> = inner.iter().map(|&p| at(p, y, rot)).collect();
        strip(&mut m, &ring_o, &ring_m, 0.0, o);
        if hn == 0 {
            let c = v3(0.0, y, 0.0);
            for i in 0..n {
                tri(&mut m, c, ring_m[i], ring_m[(i + 1) % n], o);
            }
            continue;
        }
        let ang = |q: [f64; 2]| q[1].atan2(q[0]);
        let a0 = ang(inner[0]);
        let unwrap = |a: f64| a0 + (a - a0).rem_euclid(2.0 * PI);
        let oa: Vec<f64> = inner.iter().map(|&q| unwrap(ang(q))).collect();
        let mut j0 = 0;
        let mut best = f64::MAX;
        for (k, &q) in hole_pts.iter().enumerate() {
            let back = (a0 - ang(q)).rem_euclid(2.0 * PI);
            if back < best {
                best = back;
                j0 = k;
            }
        }
        let ia: Vec<f64> = (0..=hn).map(|s| a0 - best + 2.0 * PI * s as f64 / hn as f64).collect();
        let ring_i: Vec<V3> = (0..=hn).map(|s| at(hole_pts[(j0 + s) % hn], y, rot)).collect();
        let oang = |i: usize| if i == n { oa[0] + 2.0 * PI } else { oa[i] };
        let opt = |i: usize| ring_m[i % n];
        let (mut i, mut j) = (0, 0);
        while i < n || j < hn {
            if i < n && (j == hn || oang(i + 1) <= ia[j + 1]) {
                tri(&mut m, opt(i), opt(i + 1), ring_i[j], o);
                i += 1;
            } else {
                tri(&mut m, opt(i), ring_i[j + 1], ring_i[j], o);
                j += 1;
            }
        }
    }
    m.smooth(35.0);
    precise(&mut m);
    let m = m.transformed(&M4::translate(v3(0.0, -thick / 2.0, 0.0)));
    crate::prim::wrap_uv(m, crate::prim::Wrap::Cylinder, rp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    /// edges not used exactly once in each direction
    pub fn open_edges(m: &Mesh) -> Vec<(V3, V3, i32)> {
        let key = |p: V3| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, (p.z * 1e6).round() as i64);
        let mut e: HashMap<((i64, i64, i64), (i64, i64, i64)), (i32, V3, V3)> = HashMap::new();
        for t in &m.tris {
            for k in 0..3 {
                let (a, b) = (t.v[k].p, t.v[(k + 1) % 3].p);
                let (ka, kb) = (key(a), key(b));
                let (k0, k1, s) = if ka < kb { (ka, kb, 1) } else { (kb, ka, 1000) };
                let x = e.entry((k0, k1)).or_insert((0, a, b));
                x.0 += s;
            }
        }
        e.into_values().filter(|x| x.0 != 1001).map(|x| (x.1, x.2, x.0)).collect()
    }
    #[test]
    fn parts_are_closed() {
        for (name, m) in [
            ("gear", gear(20, 0.002, 0.008, 0.0, 20.0, 0.0, 0.0)),
            ("gear hole", gear(20, 0.002, 0.008, 0.008, 20.0, 0.0, 0.0)),
            ("small gear", gear(8, 0.001, 0.005, 0.002, 20.0, 0.0, 0.0)),
            ("helical", gear(16, 0.0015, 0.01, 0.005, 20.0, 20.0, 0.0)),
            ("bolt", bolt(0.008, 0.03, 0.00125, 0.022, Head::Hex)),
            ("socket", bolt(0.006, 0.02, 0.001, 0.02, Head::Socket)),
            ("nut", nut(0.008, 0.00125, 0.0002, 0.0064)),
            ("rod", thread_rod(0.005, 0.02, 0.0008)),
        ] {
            let o = open_edges(&m);
            assert!(o.is_empty(), "{name}: {} open edges, e.g. {:?}", o.len(), &o[..o.len().min(3)]);
        }
    }
}

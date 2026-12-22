//! Text as geometry: letters from a built-in font (Inter Bold, SIL OFL 1.1), as solid
//! extruded letters or as a flat decal. Covers Latin (with Uzbek and Turkish letters),
//! Cyrillic (with Uzbek letters), digits and common signs like $ € № ° ©.
use crate::math::*;
use crate::mesh::{box_uv, Mesh, Tri, Vertex};
use std::sync::OnceLock;

struct Glyph {
    adv: f64,
    contours: Vec<Vec<[f64; 2]>>,
}

struct Font {
    upm: f64,
    glyphs: std::collections::HashMap<char, Glyph>,
    cap: f64,
}

static FONT_BIN: &[u8] = include_bytes!("font/inter_bold.bin");

fn font() -> &'static Font {
    static F: OnceLock<Font> = OnceLock::new();
    F.get_or_init(|| {
        let b = FONT_BIN;
        let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
        let i16_at = |o: usize| i16::from_le_bytes([b[o], b[o + 1]]);
        let upm = u16_at(0) as f64;
        let n = u16_at(4) as usize;
        let mut o = 6;
        let mut glyphs = std::collections::HashMap::new();
        for _ in 0..n {
            let cp = u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            let adv = i16_at(o + 4) as f64;
            let nc = u16_at(o + 6) as usize;
            o += 8;
            let mut contours = Vec::with_capacity(nc);
            for _ in 0..nc {
                let np = u16_at(o) as usize;
                o += 2;
                let mut c = Vec::with_capacity(np);
                for _ in 0..np {
                    c.push([i16_at(o) as f64, i16_at(o + 2) as f64]);
                    o += 4;
                }
                contours.push(c);
            }
            if let Some(ch) = char::from_u32(cp) {
                glyphs.insert(ch, Glyph { adv, contours });
            }
        }
        let cap = glyphs.get(&'H').and_then(|g| g.contours.iter().flatten().map(|p| p[1]).reduce(f64::max)).unwrap_or(upm * 0.73);
        Font { upm, glyphs, cap }
    })
}

fn area(p: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (q, r) = (p[i], p[(i + 1) % p.len()]);
        a += q[0] * r[1] - r[0] * q[1];
    }
    a * 0.5
}

fn inside(pt: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut c = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > pt[1]) != (b[1] > pt[1]) && pt[0] < (b[0] - a[0]) * (pt[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

fn seg_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let o = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Join holes into their outer ring with zero-width bridges so ear clipping can work.
fn bridge(mut outer: Vec<[f64; 2]>, mut holes: Vec<Vec<[f64; 2]>>) -> Vec<[f64; 2]> {
    holes.sort_by(|a, b| {
        let ma = a.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        let mb = b.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        mb.partial_cmp(&ma).unwrap()
    });
    for h in 0..holes.len() {
        let hole = holes[h].clone();
        let (mi, m) = hole.iter().enumerate().max_by(|a, b| a.1[0].partial_cmp(&b.1[0]).unwrap()).map(|(i, p)| (i, *p)).unwrap();
        // closest outer vertex that can be seen from m without crossing any edge
        let mut best: Option<(usize, f64)> = None;
        for (oi, &v) in outer.iter().enumerate() {
            let d = (v[0] - m[0]).powi(2) + (v[1] - m[1]).powi(2);
            if best.map_or(false, |(_, bd)| d >= bd) {
                continue;
            }
            let mut blocked = false;
            let n = outer.len();
            for k in 0..n {
                let (a, b) = (outer[k], outer[(k + 1) % n]);
                if seg_cross(m, v, a, b) {
                    blocked = true;
                    break;
                }
            }
            if !blocked {
                for other in holes.iter() {
                    let n2 = other.len();
                    for k in 0..n2 {
                        if seg_cross(m, v, other[k], other[(k + 1) % n2]) {
                            blocked = true;
                            break;
                        }
                    }
                    if blocked {
                        break;
                    }
                }
            }
            if !blocked {
                best = Some((oi, d));
            }
        }
        let Some((oi, _)) = best else { continue };
        let mut merged = Vec::with_capacity(outer.len() + hole.len() + 2);
        merged.extend_from_slice(&outer[..=oi]);
        for k in 0..=hole.len() {
            merged.push(hole[(mi + k) % hole.len()]);
        }
        merged.push(outer[oi]);
        merged.extend_from_slice(&outer[oi + 1..]);
        outer = merged;
        holes[h].clear();
    }
    outer
}

/// Ear clipping that tolerates the duplicated bridge points.
fn ears(p: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let n = p.len();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
    let mut guard = 0;
    while idx.len() > 3 && guard < 4 * n * n + 10 {
        guard += 1;
        let k = idx.len();
        let mut clipped = false;
        for i in 0..k {
            let (ia, ib, ic) = (idx[(i + k - 1) % k], idx[i], idx[(i + 1) % k]);
            let (a, b, c) = (p[ia], p[ib], p[ic]);
            if cross(a, b, c) <= 1e-12 {
                continue;
            }
            let mut blocked = false;
            for &j in idx.iter() {
                let q = p[j];
                if j == ia || j == ib || j == ic || same(q, a) || same(q, b) || same(q, c) {
                    continue;
                }
                if cross(a, b, q) >= -1e-12 && cross(b, c, q) >= -1e-12 && cross(c, a, q) >= -1e-12 {
                    blocked = true;
                    break;
                }
            }
            if !blocked {
                out.push([ia, ib, ic]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // drop a degenerate vertex and keep going
            let k = idx.len();
            let worst = (0..k).min_by(|&x, &y| {
                let ax = cross(p[idx[(x + k - 1) % k]], p[idx[x]], p[idx[(x + 1) % k]]).abs();
                let ay = cross(p[idx[(y + k - 1) % k]], p[idx[y]], p[idx[(y + 1) % k]]).abs();
                ax.partial_cmp(&ay).unwrap()
            });
            match worst {
                Some(w) => {
                    idx.remove(w);
                }
                None => break,
            }
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

pub struct TextOpts {
    pub size: f64,
    pub depth: f64,
    pub align: i32,
    pub spacing: f64,
    pub line: f64,
}

/// Build text centred on the origin in the XY plane, facing +Z. `size` is the height of
/// capital letters in metres. depth 0 gives a one-sided decal.
pub fn text(s: &str, o: &TextOpts) -> Result<Mesh, String> {
    let f = font();
    let k = o.size / f.cap;
    let lines: Vec<&str> = s.split('\n').collect();
    let mut polys: Vec<(Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>)> = Vec::new();
    let mut missing = Vec::new();
    let line_h = f.upm * 1.2 * o.line;
    let widths: Vec<f64> = lines
        .iter()
        .map(|l| {
            l.chars().map(|c| f.glyphs.get(&c).or_else(|| f.glyphs.get(&'?')).map(|g| g.adv).unwrap_or(0.0) + o.spacing * f.upm).sum::<f64>() - o.spacing * f.upm
        })
        .collect();
    let total_w = widths.iter().cloned().fold(0.0, f64::max);
    for (li, l) in lines.iter().enumerate() {
        let mut x = match o.align {
            -1 => -total_w / 2.0,
            1 => total_w / 2.0 - widths[li],
            _ => -widths[li] / 2.0,
        };
        let y = -(li as f64) * line_h;
        for c in l.chars() {
            let g = match f.glyphs.get(&c) {
                Some(g) => g,
                None => {
                    if !c.is_whitespace() {
                        missing.push(c);
                    }
                    match f.glyphs.get(&'?') {
                        Some(g) => g,
                        None => continue,
                    }
                }
            };
            // sort this glyph's contours into outer rings and holes
            let cs: Vec<Vec<[f64; 2]>> = g.contours.iter().map(|c| c.iter().map(|p| [p[0] + x, p[1] + y]).collect()).collect();
            let depth_of = |i: usize| cs.iter().enumerate().filter(|(j, o2)| *j != i && inside(cs[i][0], o2)).count();
            let mut outers: Vec<(Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>)> = Vec::new();
            let mut holes = Vec::new();
            for i in 0..cs.len() {
                let mut c = cs[i].clone();
                if depth_of(i) % 2 == 0 {
                    if area(&c) < 0.0 {
                        c.reverse();
                    }
                    outers.push((c, Vec::new()));
                } else {
                    if area(&c) > 0.0 {
                        c.reverse();
                    }
                    holes.push(c);
                }
            }
            for h in holes {
                if let Some(o2) = outers.iter_mut().filter(|(oc, _)| inside(h[0], oc)).min_by(|a, b| area(&a.0).abs().partial_cmp(&area(&b.0).abs()).unwrap()) {
                    o2.1.push(h);
                }
            }
            polys.extend(outers);
            x += g.adv + o.spacing * f.upm;
        }
    }
    if !missing.is_empty() {
        let mut m: Vec<String> = missing.iter().map(|c| c.to_string()).collect();
        m.dedup();
        return Err(format!("text: the built-in font has no {}", m.join(" ")));
    }
    // centre vertically on the capital height of the first line
    let lines_n = lines.len() as f64;
    let dy = -(f.cap / 2.0) + (lines_n - 1.0) * line_h / 2.0;
    let mut m = Mesh::new();
    let (z0, z1) = (-o.depth / 2.0, o.depth / 2.0);
    let fz = v3(0., 0., 1.);
    let vx = |p: [f64; 2], z: f64, n: V3| {
        let pp = v3(p[0] * k, (p[1] + dy) * k, z);
        let mut v = Vertex::new(pp, n);
        v.uv = box_uv(pp, n, 0);
        v
    };
    for (outer, holes) in &polys {
        let ring = bridge(outer.clone(), holes.clone());
        for t in ears(&ring) {
            let (a, b, c) = (ring[t[0]], ring[t[1]], ring[t[2]]);
            m.tris.push(Tri { v: [vx(a, z1, fz), vx(b, z1, fz), vx(c, z1, fz)], mat: None, wrap: [0.0; 2], part: 0, fine: 0.0, detail: 0.0 });
            if o.depth > 0.0 {
                m.tris.push(Tri { v: [vx(a, z0, -fz), vx(c, z0, -fz), vx(b, z0, -fz)], mat: None, wrap: [0.0; 2], part: 0, fine: 0.0, detail: 0.0 });
            }
        }
        if o.depth > 0.0 {
            for ring2 in std::iter::once(outer).chain(holes.iter()) {
                let n = ring2.len();
                for i in 0..n {
                    let (a, b) = (ring2[i], ring2[(i + 1) % n]);
                    let e = v3(b[0] - a[0], b[1] - a[1], 0.0);
                    if e.len() < 1e-9 {
                        continue;
                    }
                    let nn = v3(e.y, -e.x, 0.0).norm();
                    m.quad(vx(a, z0, nn), vx(b, z0, nn), vx(b, z1, nn), vx(a, z1, nn));
                }
            }
        }
    }
    m.tris.retain(|t| t.area() > 1e-14);
    Ok(m)
}

//! Software PBR preview renderer (no GPU needed): shadow-mapped key light,
//! studio environment, textured materials with mipmaps, SSAA, ACES tonemap.
use crate::glb::{material_table, TexCache};
use crate::lang::Scene;
use crate::material::{lin_to_srgb, srgb_to_lin, Material};
use crate::math::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Iso,
    Front,
    Side,
    Back,
    Top,
    Low,
}

impl View {
    pub fn parse(s: &str) -> Option<View> {
        Some(match s {
            "iso" | "3/4" | "persp" => View::Iso,
            "front" => View::Front,
            "side" | "right" => View::Side,
            "back" => View::Back,
            "top" => View::Top,
            "low" => View::Low,
            _ => return None,
        })
    }
    fn angles(self) -> (f64, f64) {
        match self {
            View::Iso => (35.0, 22.0),
            View::Front => (0.0, 6.0),
            View::Side => (90.0, 6.0),
            View::Back => (200.0, 18.0),
            View::Top => (0.0, 88.0),
            View::Low => (-30.0, 4.0),
        }
    }
}

pub struct Opts {
    pub width: usize,
    pub height: usize,
    pub view: View,
    pub ssaa: usize,
    pub ground: bool,
    /// custom (azimuth, elevation) in degrees
    pub angles: Option<(f64, f64)>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { width: 1024, height: 768, view: View::Iso, ssaa: 2, ground: true, angles: None }
    }
}

pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 3]>,
}

impl Image {
    pub fn png(&self) -> Vec<u8> {
        crate::material::png_rgb(&self.px, self.w, self.h)
    }
}

struct Mip {
    size: usize,
    a: Vec<[f32; 3]>,
    o: Vec<[f32; 3]>,
    n: Vec<[f32; 3]>,
}

struct MatS {
    m: Material,
    mips: Vec<Mip>,
    emissive: [f64; 3],
}

fn build_mips(ts: &crate::material::TexSet) -> Vec<Mip> {
    let n = ts.size;
    let lut: Vec<f32> = (0..256).map(|i| srgb_to_lin(i as f64 / 255.0) as f32).collect();
    let mut cur = Mip {
        size: n,
        a: ts.albedo.iter().map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]]).collect(),
        o: ts.orm.iter().map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]).collect(),
        n: ts.normal.iter().map(|p| [p[0] as f32 / 127.5 - 1.0, p[1] as f32 / 127.5 - 1.0, p[2] as f32 / 127.5 - 1.0]).collect(),
    };
    let mut out = Vec::new();
    while cur.size > 1 {
        let s = cur.size / 2;
        let avg = |v: &Vec<[f32; 3]>, x: usize, y: usize| -> [f32; 3] {
            let mut r = [0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = v[(y * 2 + dy) * cur.size + x * 2 + dx];
                for k in 0..3 {
                    r[k] += p[k] * 0.25;
                }
            }
            r
        };
        let mut next = Mip { size: s, a: vec![[0.0; 3]; s * s], o: vec![[0.0; 3]; s * s], n: vec![[0.0; 3]; s * s] };
        for y in 0..s {
            for x in 0..s {
                next.a[y * s + x] = avg(&cur.a, x, y);
                let mut oo = avg(&cur.o, x, y);
                // roughness grows as normals average out (Toksvig-like)
                let nn = avg(&cur.n, x, y);
                let len = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt().max(1e-4);
                oo[1] = (oo[1] * oo[1] + (1.0 - len) * 0.6).sqrt().min(1.0);
                next.o[y * s + x] = oo;
                next.n[y * s + x] = [nn[0] / len, nn[1] / len, nn[2] / len];
            }
        }
        out.push(std::mem::replace(&mut cur, next));
    }
    out.push(cur);
    out
}

fn tex(m: &Mip, v: &Vec<[f32; 3]>, u: f64, w: f64) -> [f64; 3] {
    let n = m.size as f64;
    let x = u * n - 0.5;
    let y = w * n - 0.5;
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let s = m.size as i64;
    let wrap = |i: f64| (((i as i64) % s + s) % s) as usize;
    let (xa, xb, ya, yb) = (wrap(x0), wrap(x0 + 1.0), wrap(y0), wrap(y0 + 1.0));
    let p = |xx: usize, yy: usize| v[yy * m.size + xx];
    let (a, b, c, d) = (p(xa, ya), p(xb, ya), p(xa, yb), p(xb, yb));
    let mut r = [0.0; 3];
    for k in 0..3 {
        let top = a[k] as f64 * (1.0 - fx) + b[k] as f64 * fx;
        let bot = c[k] as f64 * (1.0 - fx) + d[k] as f64 * fx;
        r[k] = top * (1.0 - fy) + bot * fy;
    }
    r
}

struct RT {
    p: [V3; 3],
    n: [V3; 3],
    uv: [[f64; 2]; 3],
    mat: usize,
    t: V3,
    b: V3,
    lod: f64,
}

#[derive(Clone, Copy)]
struct Cam {
    eye: V3,
    r: V3,
    u: V3,
    f: V3,
    focal: f64,
    ox: f64,
    oy: f64,
    w: f64,
    h: f64,
}

impl Cam {
    fn project(&self, p: V3) -> (f64, f64, f64) {
        let d = p - self.eye;
        let z = d.dot(self.f);
        let x = d.dot(self.r) / z;
        let y = d.dot(self.u) / z;
        (self.w * 0.5 + (x * self.focal + self.ox) * self.h * 0.5, self.h * 0.5 - (y * self.focal + self.oy) * self.h * 0.5, z)
    }
}

fn edge(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn aces(x: f64) -> f64 {
    let (a, b, c, d, e) = (2.51, 0.03, 2.43, 0.59, 0.14);
    clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0)
}

/// Analytic studio environment radiance in direction d (blurred by roughness).
fn env(d: V3, rough: f64) -> V3 {
    let y = d.y;
    let sky = v3(0.82, 0.85, 0.9) * (0.55 + 0.45 * smoothstep(-0.2, 0.8, y));
    let floor = v3(0.32, 0.31, 0.3);
    let base = floor.lerp(sky, smoothstep(-0.25, 0.1, y));
    // softboxes: large key box up-left-front, strip light right
    let w = 0.12 + rough * 0.9;
    let box1 = v3(-0.45, 0.75, 0.48).norm();
    let box2 = v3(0.85, 0.35, -0.4).norm();
    let k1 = smoothstep(1.0 - w * 0.35, 1.0 - w * 0.05, d.dot(box1)) * 3.2 / (1.0 + rough * 4.0);
    let k2 = smoothstep(1.0 - w * 0.25, 1.0 - w * 0.03, d.dot(box2)) * 1.6 / (1.0 + rough * 4.0);
    base + v3(1.0, 0.98, 0.95) * (k1 + k2)
}

fn ggx(nh: f64, a: f64) -> f64 {
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    a2 / (std::f64::consts::PI * d * d).max(1e-9)
}

fn smith(nv: f64, nl: f64, a: f64) -> f64 {
    let k = (a + 1.0).powi(2) / 8.0;
    let g1 = |x: f64| x / (x * (1.0 - k) + k);
    g1(nv) * g1(nl)
}

/// Karis' analytic approximation of the split-sum environment BRDF.
fn env_brdf(f0: V3, rough: f64, nv: f64) -> V3 {
    let c0 = [-1.0, -0.0275, -0.572, 0.022];
    let c1 = [1.0, 0.0425, 1.04, -0.04];
    let r = [rough * c0[0] + c1[0], rough * c0[1] + c1[1], rough * c0[2] + c1[2], rough * c0[3] + c1[3]];
    let a004 = (r[0] * r[0]).min((-9.28 * nv).exp2()) * r[0] + r[1];
    let a = a004 * -1.04 + r[2];
    let b = a004 * 1.04 + r[3];
    f0 * a + v3(b, b, b)
}

struct Shadow {
    size: usize,
    depth: Vec<f32>,
    r: V3,
    u: V3,
    f: V3,
    c: V3,
    ext: f64,
}

impl Shadow {
    fn coords(&self, p: V3) -> (f64, f64, f64) {
        let d = p - self.c;
        let x = (d.dot(self.r) / self.ext * 0.5 + 0.5) * self.size as f64;
        let y = (0.5 - d.dot(self.u) / self.ext * 0.5) * self.size as f64;
        (x, y, d.dot(self.f))
    }
    fn lit(&self, p: V3, n: V3, radius: f64) -> f64 {
        let bias = self.ext * 0.004 * (1.0 + 2.0 * (1.0 - n.dot(-self.f).abs()));
        let (x, y, z) = self.coords(p + n * self.ext * 0.002);
        let mut lit = 0.0;
        let mut cnt = 0.0;
        let r = radius.max(1.0);
        let taps = [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7), (0.5, 0.0), (-0.5, 0.0), (0.0, 0.5), (0.0, -0.5)];
        for (dx, dy) in taps {
            let sx = (x + dx * r) as i64;
            let sy = (y + dy * r) as i64;
            cnt += 1.0;
            if sx < 0 || sy < 0 || sx >= self.size as i64 || sy >= self.size as i64 {
                lit += 1.0;
                continue;
            }
            let d = self.depth[sy as usize * self.size + sx as usize] as f64;
            if z - bias <= d {
                lit += 1.0;
            }
        }
        lit / cnt
    }
}

pub fn render(scene: &Scene, cache: &mut TexCache, o: &Opts) -> Image {
    let mats_raw = material_table(scene);
    let default_idx = mats_raw.len() - 1;
    let mut mats: Vec<MatS> = Vec::new();
    for (i, m) in mats_raw.iter().enumerate() {
        let mips = if m.has_texture() { build_mips(cache.get(i, m, scene.texsize)) } else { Vec::new() };
        mats.push(MatS { m: m.clone(), mips, emissive: m.emissive() });
    }
    let ss = o.ssaa.max(1);
    let (w, h) = (o.width * ss, o.height * ss);
    // gather triangles
    let mut tris: Vec<RT> = Vec::new();
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for (_, mesh) in &scene.nodes {
        for t in &mesh.tris {
            let mi = t.mat.unwrap_or(default_idx);
            let tile = if mats[mi].mips.is_empty() { 1.0 } else { mats[mi].m.size };
            let p = [t.v[0].p, t.v[1].p, t.v[2].p];
            for q in &p {
                lo = lo.min(*q);
                hi = hi.max(*q);
            }
            let uv = [
                [t.v[0].uv[0] / tile, t.v[0].uv[1] / tile],
                [t.v[1].uv[0] / tile, t.v[1].uv[1] / tile],
                [t.v[2].uv[0] / tile, t.v[2].uv[1] / tile],
            ];
            // tangent frame from uv derivatives (T = dP/du, B = -dP/dv)
            let e1 = p[1] - p[0];
            let e2 = p[2] - p[0];
            let (du1, dv1, du2, dv2) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1], uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
            let det = du1 * dv2 - du2 * dv1;
            let (tt, bb) = if det.abs() > 1e-14 {
                let r = 1.0 / det;
                ((e1 * dv2 - e2 * dv1) * r, -((e2 * du1 - e1 * du2) * r))
            } else {
                (v3(1., 0., 0.), v3(0., 1., 0.))
            };
            tris.push(RT { p, n: [t.v[0].n, t.v[1].n, t.v[2].n], uv, mat: mi, t: tt, b: bb, lod: 0.0 });
        }
    }
    if tris.is_empty() {
        lo = v3(-0.5, -0.5, -0.5);
        hi = v3(0.5, 0.5, 0.5);
    }
    let center = (lo + hi) * 0.5;
    let radius = ((hi - lo).len() * 0.5).max(1e-3);
    let ground_y = lo.y;
    // camera
    let (az, el) = o.angles.unwrap_or(o.view.angles());
    let (az, el) = (az.to_radians(), el.to_radians());
    let dir = v3(az.sin() * el.cos(), el.sin(), az.cos() * el.cos());
    let fov = 30f64.to_radians();
    let dist = radius / (fov / 2.0).sin() * 1.1;
    let eye = center + dir * dist;
    let f = (center - eye).norm();
    let upv = if f.y.abs() > 0.99 { v3(0., 0., -1.) } else { v3(0., 1., 0.) };
    let r = f.cross(upv).norm();
    let u = r.cross(f);
    let mut cam = Cam { eye, r, u, f, focal: 1.0 / (fov / 2.0).tan(), ox: 0.0, oy: 0.0, w: w as f64, h: h as f64 };
    // fit: compute projected bounds of corners & adjust focal / offset
    {
        let mut sx = (f64::INFINITY, f64::NEG_INFINITY);
        let mut sy = (f64::INFINITY, f64::NEG_INFINITY);
        for t in &tris {
            for p in &t.p {
                let d = *p - eye;
                let z = d.dot(f);
                let x = d.dot(r) / z;
                let y = d.dot(u) / z;
                sx = (sx.0.min(x), sx.1.max(x));
                sy = (sy.0.min(y), sy.1.max(y));
            }
        }
        if sx.0.is_finite() {
            let aspect = w as f64 / h as f64;
            let span_x = (sx.1 - sx.0).max(1e-6);
            let span_y = (sy.1 - sy.0).max(1e-6);
            let focal = (0.84 * 2.0 * aspect / span_x).min(0.84 * 2.0 / span_y);
            cam.focal = focal;
            cam.ox = -(sx.0 + sx.1) * 0.5 * focal;
            cam.oy = -(sy.0 + sy.1) * 0.5 * focal + 0.04;
        }
    }
    // key light (relative to the camera so lighting is consistent in every view)
    let key_dir = (r * -0.55 + v3(0., 1.15, 0.) + -f * 0.55).norm(); // direction TO the light
    let fill_dir = (r * 0.9 + v3(0., 0.35, 0.) + -f * 0.6).norm();
    let rim_dir = (r * 0.2 + v3(0., 0.8, 0.) + f * 0.9).norm();
    // shadow map
    let sm_size = 2048;
    let sf = -key_dir;
    let sup = if sf.y.abs() > 0.99 { v3(0., 0., 1.) } else { v3(0., 1., 0.) };
    let sr = sf.cross(sup).norm();
    let su = sr.cross(sf);
    let ext = radius * 1.6;
    let mut shadow = Shadow { size: sm_size, depth: vec![f32::INFINITY; sm_size * sm_size], r: sr, u: su, f: sf, c: center, ext };
    for t in &tris {
        let s: Vec<(f64, f64, f64)> = t.p.iter().map(|p| shadow.coords(*p)).collect();
        let (a, b, c) = ((s[0].0, s[0].1), (s[1].0, s[1].1), (s[2].0, s[2].1));
        let area = edge(a, b, c);
        if area.abs() < 1e-12 {
            continue;
        }
        let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
        let x1 = (a.0.max(b.0).max(c.0).ceil() as i64).min(sm_size as i64 - 1);
        let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
        let y1 = (a.1.max(b.1).max(c.1).ceil() as i64).min(sm_size as i64 - 1);
        if x1 < 0 || y1 < 0 {
            continue;
        }
        for y in y0..=y1 as usize {
            for x in x0..=x1 as usize {
                let pp = (x as f64 + 0.5, y as f64 + 0.5);
                let w0 = edge(b, c, pp) / area;
                let w1 = edge(c, a, pp) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = (w0 * s[0].2 + w1 * s[1].2 + w2 * s[2].2) as f32;
                let id = y * sm_size + x;
                if z < shadow.depth[id] {
                    shadow.depth[id] = z;
                }
            }
        }
    }
    // top-down occupancy for ground contact shadow
    let ao_n = 256;
    let ao_ext = radius * 1.8;
    let mut occ = vec![f32::INFINITY; ao_n * ao_n];
    for t in &tris {
        for k in 0..3 {
            for s in 0..=6 {
                let p = t.p[k].lerp(t.p[(k + 1) % 3], s as f64 / 6.0).lerp((t.p[0] + t.p[1] + t.p[2]) / 3.0, 0.0);
                let gx = ((p.x - center.x) / ao_ext * 0.5 + 0.5) * ao_n as f64;
                let gz = ((p.z - center.z) / ao_ext * 0.5 + 0.5) * ao_n as f64;
                if gx >= 0.0 && gz >= 0.0 && (gx as usize) < ao_n && (gz as usize) < ao_n {
                    let id = gz as usize * ao_n + gx as usize;
                    occ[id] = occ[id].min((p.y - ground_y) as f32);
                }
            }
        }
    }
    // blur occupancy into an AO factor
    let mut ground_ao = vec![0f32; ao_n * ao_n];
    let kr = 6i64;
    for y in 0..ao_n as i64 {
        for x in 0..ao_n as i64 {
            let mut acc = 0.0f32;
            let mut wsum = 0.0f32;
            for dy in -kr..=kr {
                for dx in -kr..=kr {
                    let (xx, yy) = (x + dx, y + dy);
                    let wgt = (-(dx * dx + dy * dy) as f32 / (kr * kr) as f32 * 2.0).exp();
                    wsum += wgt;
                    if xx < 0 || yy < 0 || xx >= ao_n as i64 || yy >= ao_n as i64 {
                        continue;
                    }
                    let hgt = occ[yy as usize * ao_n + xx as usize];
                    if hgt.is_finite() {
                        acc += wgt * (-(hgt.max(0.0)) / (radius as f32 * 0.25)).exp();
                    }
                }
            }
            ground_ao[y as usize * ao_n + x as usize] = (acc / wsum).min(1.0);
        }
    }
    // rasterize visibility buffer
    let mut depth = vec![f32::INFINITY; w * h];
    let mut tid = vec![u32::MAX; w * h];
    let mut bary = vec![[0f32; 2]; w * h];
    let mut transparent: Vec<usize> = Vec::new();
    let near = dist * 0.02;
    for (ti, t) in tris.iter_mut().enumerate() {
        let s: Vec<(f64, f64, f64)> = t.p.iter().map(|p| cam.project(*p)).collect();
        if s.iter().any(|q| q.2 < near) {
            continue;
        }
        let (a, b, c) = ((s[0].0, s[0].1), (s[1].0, s[1].1), (s[2].0, s[2].1));
        let area = edge(a, b, c);
        if area.abs() < 1e-9 {
            continue;
        }
        // mip level from texel/pixel ratio
        let uv_area = ((t.uv[1][0] - t.uv[0][0]) * (t.uv[2][1] - t.uv[0][1]) - (t.uv[2][0] - t.uv[0][0]) * (t.uv[1][1] - t.uv[0][1])).abs() * 0.5;
        let msz = mats[t.mat].mips.first().map(|m| m.size).unwrap_or(1) as f64;
        let ratio = (uv_area * msz * msz / (area.abs() * 0.5)).max(1e-12);
        t.lod = (0.5 * ratio.log2()).max(0.0);
        if mats[t.mat].m.is_transparent() {
            transparent.push(ti);
            continue;
        }
        let iz = [1.0 / s[0].2, 1.0 / s[1].2, 1.0 / s[2].2];
        let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as i64;
        let x1 = (a.0.max(b.0).max(c.0).ceil() as i64).min(w as i64 - 1);
        let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as i64;
        let y1 = (a.1.max(b.1).max(c.1).ceil() as i64).min(h as i64 - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let pp = (x as f64 + 0.5, y as f64 + 0.5);
                let w0 = edge(b, c, pp) / area;
                let w1 = edge(c, a, pp) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-7 || w1 < -1e-7 || w2 < -1e-7 {
                    continue;
                }
                let izp = w0 * iz[0] + w1 * iz[1] + w2 * iz[2];
                let z = (1.0 / izp) as f32;
                let id = y as usize * w + x as usize;
                if z < depth[id] {
                    depth[id] = z;
                    tid[id] = ti as u32;
                    let p0 = w0 * iz[0] / izp;
                    let p1 = w1 * iz[1] / izp;
                    bary[id] = [p0 as f32, p1 as f32];
                }
            }
        }
    }
    // shading
    let ctx = ShadeCtx { tris: &tris, mats: &mats, shadow: &shadow, key: key_dir, fill: fill_dir, rim: rim_dir, eye, ground_y, center, radius, ground: o.ground, ao: &ground_ao, ao_n, ao_ext, cam };
    let mut color = vec![V3::ZERO; w * h];
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).min(16);
    let rows = h.div_ceil(threads);
    std::thread::scope(|sc| {
        for (ci, chunk) in color.chunks_mut(rows * w).enumerate() {
            let ctx = &ctx;
            let tid = &tid;
            let bary = &bary;
            sc.spawn(move || {
                for (k, c) in chunk.iter_mut().enumerate() {
                    let id = ci * rows * w + k;
                    let (x, y) = (id % w, id / w);
                    *c = if tid[id] == u32::MAX {
                        ctx.background(x as f64 + 0.5, y as f64 + 0.5)
                    } else {
                        let b = bary[id];
                        ctx.shade_surface(tid[id] as usize, b[0] as f64, b[1] as f64)
                    };
                }
            });
        }
    });
    // transparent pass (back to front)
    transparent.sort_by(|&a, &b| {
        let ca = (tris[a].p[0] + tris[a].p[1] + tris[a].p[2]) / 3.0;
        let cb = (tris[b].p[0] + tris[b].p[1] + tris[b].p[2]) / 3.0;
        (cb - eye).len().partial_cmp(&(ca - eye).len()).unwrap_or(std::cmp::Ordering::Equal)
    });
    for &ti in &transparent {
        let t = &tris[ti];
        let s: Vec<(f64, f64, f64)> = t.p.iter().map(|p| cam.project(*p)).collect();
        if s.iter().any(|q| q.2 < near) {
            continue;
        }
        let (a, b, c) = ((s[0].0, s[0].1), (s[1].0, s[1].1), (s[2].0, s[2].1));
        let area = edge(a, b, c);
        if area.abs() < 1e-9 {
            continue;
        }
        let iz = [1.0 / s[0].2, 1.0 / s[1].2, 1.0 / s[2].2];
        let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as i64;
        let x1 = (a.0.max(b.0).max(c.0).ceil() as i64).min(w as i64 - 1);
        let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as i64;
        let y1 = (a.1.max(b.1).max(c.1).ceil() as i64).min(h as i64 - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let pp = (x as f64 + 0.5, y as f64 + 0.5);
                let w0 = edge(b, c, pp) / area;
                let w1 = edge(c, a, pp) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let izp = w0 * iz[0] + w1 * iz[1] + w2 * iz[2];
                let z = (1.0 / izp) as f32;
                let id = y as usize * w + x as usize;
                if z >= depth[id] {
                    continue;
                }
                let p0 = w0 * iz[0] / izp;
                let p1 = w1 * iz[1] / izp;
                color[id] = ctx.shade_glass(ti, p0, p1, color[id]);
            }
        }
    }
    // tonemap + downsample
    let mut px = vec![[0u8; 3]; o.width * o.height];
    for y in 0..o.height {
        for x in 0..o.width {
            let mut acc = V3::ZERO;
            for sy in 0..ss {
                for sx in 0..ss {
                    let c = color[(y * ss + sy) * w + x * ss + sx];
                    acc = acc + v3(aces(c.x), aces(c.y), aces(c.z));
                }
            }
            acc = acc / (ss * ss) as f64;
            px[y * o.width + x] = [
                (lin_to_srgb(acc.x) * 255.0).round() as u8,
                (lin_to_srgb(acc.y) * 255.0).round() as u8,
                (lin_to_srgb(acc.z) * 255.0).round() as u8,
            ];
        }
    }
    Image { w: o.width, h: o.height, px }
}

struct ShadeCtx<'a> {
    tris: &'a [RT],
    mats: &'a [MatS],
    shadow: &'a Shadow,
    key: V3,
    fill: V3,
    rim: V3,
    eye: V3,
    ground_y: f64,
    center: V3,
    radius: f64,
    ground: bool,
    ao: &'a [f32],
    ao_n: usize,
    ao_ext: f64,
    cam: Cam,
}

struct Surf {
    p: V3,
    n: V3,
    albedo: V3,
    rough: f64,
    metal: f64,
    ao: f64,
}

impl<'a> ShadeCtx<'a> {
    fn surface(&self, ti: usize, b0: f64, b1: f64) -> (Surf, &MatS) {
        let t = &self.tris[ti];
        let b2 = 1.0 - b0 - b1;
        let p = t.p[0] * b0 + t.p[1] * b1 + t.p[2] * b2;
        let mut n = (t.n[0] * b0 + t.n[1] * b1 + t.n[2] * b2).norm();
        let v = (self.eye - p).norm();
        if n.dot(v) < 0.0 && (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]).dot(v) < 0.0 {
            n = -n; // back face (open surfaces like planes)
        }
        let m = &self.mats[t.mat];
        let mut s = Surf { p, n, albedo: v3(m.m.color[0], m.m.color[1], m.m.color[2]), rough: m.m.rough, metal: m.m.metal, ao: 1.0 };
        if !m.mips.is_empty() {
            let uu = t.uv[0][0] * b0 + t.uv[1][0] * b1 + t.uv[2][0] * b2;
            let vv = t.uv[0][1] * b0 + t.uv[1][1] * b1 + t.uv[2][1] * b2;
            let lod = t.lod.min((m.mips.len() - 1) as f64);
            let l0 = lod.floor() as usize;
            let l1 = (l0 + 1).min(m.mips.len() - 1);
            let fr = lod - l0 as f64;
            let samp = |sel: u8| -> [f64; 3] {
                let (ma, mb) = (&m.mips[l0], &m.mips[l1]);
                let pick = |mm: &'a Mip| match sel {
                    0 => &mm.a,
                    1 => &mm.o,
                    _ => &mm.n,
                };
                let a = tex(ma, pick(ma), uu, vv);
                let b = tex(mb, pick(mb), uu, vv);
                [mix(a[0], b[0], fr), mix(a[1], b[1], fr), mix(a[2], b[2], fr)]
            };
            let a = samp(0);
            let orm = samp(1);
            let nm = samp(2);
            s.albedo = v3(a[0], a[1], a[2]);
            s.ao = orm[0];
            s.rough = orm[1].max(0.03);
            s.metal = orm[2];
            // tangent frame (Gram-Schmidt)
            let tt = (t.t - n * n.dot(t.t)).norm();
            let mut bb = (t.b - n * n.dot(t.b) - tt * tt.dot(t.b)).norm();
            if bb.len() < 0.5 {
                bb = n.cross(tt);
            }
            s.n = (tt * nm[0] + bb * nm[1] + n * nm[2].max(0.05)).norm();
        }
        (s, m)
    }

    fn light(&self, s: &Surf, v: V3, l: V3, col: V3, f0: V3, diff: V3) -> V3 {
        let nl = s.n.dot(l);
        if nl <= 0.0 {
            return V3::ZERO;
        }
        let nv = s.n.dot(v).max(1e-4);
        let hv = (l + v).norm();
        let nh = s.n.dot(hv).max(0.0);
        let a = (s.rough * s.rough).max(0.002);
        let fres = f0 + (v3(1., 1., 1.) - f0) * (1.0 - hv.dot(v).max(0.0)).powi(5);
        let spec = fres * (ggx(nh, a) * smith(nv, nl, a) / (4.0 * nv * nl).max(1e-4));
        let kd = (v3(1., 1., 1.) - fres).mul(diff) * (1.0 / std::f64::consts::PI);
        (kd + spec).mul(col) * nl
    }

    fn shade_surface(&self, ti: usize, b0: f64, b1: f64) -> V3 {
        let (s, m) = self.surface(ti, b0, b1);
        let v = (self.eye - s.p).norm();
        let f0 = v3(0.04, 0.04, 0.04).lerp(s.albedo, s.metal);
        let diff = s.albedo * (1.0 - s.metal);
        let sh = self.shadow.lit(s.p, s.n, 1.6);
        let mut c = self.light(&s, v, self.key, v3(1.0, 0.96, 0.9) * 2.7 * sh, f0, diff);
        c = c + self.light(&s, v, self.fill, v3(0.85, 0.9, 1.0) * 0.6, f0, diff);
        c = c + self.light(&s, v, self.rim, v3(1.0, 1.0, 1.0) * 1.0, f0, diff);
        // ambient: hemisphere diffuse + environment specular
        let cav = s.ao;
        let hemi = v3(0.36, 0.34, 0.32).lerp(v3(0.78, 0.82, 0.9), s.n.y * 0.5 + 0.5) * 0.55;
        // simple self-occlusion: faces pointing down near the ground get darker
        let near_ground = smoothstep(0.0, self.radius * 0.35, s.p.y - self.ground_y);
        let occl = mix(0.55, 1.0, near_ground.max((s.n.y + 1.0) * 0.5));
        c = c + diff.mul(hemi) * (cav * occl);
        let nv = s.n.dot(v).max(1e-4);
        let rdir = s.n * (2.0 * s.n.dot(v)) - v;
        let envc = env(rdir, s.rough);
        let spec_occ = mix(0.4, 1.0, sh) * cav * occl;
        c = c + envc.mul(env_brdf(f0, s.rough, nv)) * spec_occ;
        let e = m.emissive;
        c + v3(e[0], e[1], e[2])
    }

    fn shade_glass(&self, ti: usize, b0: f64, b1: f64, behind: V3) -> V3 {
        let (s, m) = self.surface(ti, b0, b1);
        let v = (self.eye - s.p).norm();
        let nv = s.n.dot(v).abs().max(1e-4);
        let f = 0.04 + 0.96 * (1.0 - nv).powi(5);
        let rdir = s.n * (2.0 * s.n.dot(v)) - v;
        let refl = env(rdir, s.rough) * f;
        let tint = s.albedo;
        let op = m.m.opacity;
        let base = behind.mul(tint.lerp(v3(1., 1., 1.), 0.3)) * (1.0 - op) + tint * 0.6 * op;
        let spec = self.light(&s, v, self.key, v3(1.0, 0.96, 0.9) * 3.0, v3(0.04, 0.04, 0.04), V3::ZERO);
        base + refl + spec
    }

    fn background(&self, x: f64, y: f64) -> V3 {
        let gy = y / self.cam.h;
        let top = v3(0.86, 0.87, 0.89);
        let bot = v3(0.66, 0.67, 0.69);
        let bg = top.lerp(bot, smoothstep(0.0, 1.0, gy));
        if !self.ground {
            return bg;
        }
        // ray through pixel -> ground plane
        let nx = ((x - self.cam.w * 0.5) / (self.cam.h * 0.5) - self.cam.ox) / self.cam.focal;
        let ny = ((self.cam.h * 0.5 - y) / (self.cam.h * 0.5) - self.cam.oy) / self.cam.focal;
        let d = (self.cam.f + self.cam.r * nx + self.cam.u * ny).norm();
        if d.y >= -1e-6 {
            return bg;
        }
        let t = (self.ground_y - self.eye.y) / d.y;
        let p = self.eye + d * t;
        let dist = ((p.x - self.center.x).powi(2) + (p.z - self.center.z).powi(2)).sqrt();
        let fade = 1.0 - smoothstep(self.radius * 1.2, self.radius * 3.0, dist);
        let sh = self.shadow.lit(p, v3(0., 1., 0.), 3.5);
        let gx = ((p.x - self.center.x) / self.ao_ext * 0.5 + 0.5) * self.ao_n as f64;
        let gz = ((p.z - self.center.z) / self.ao_ext * 0.5 + 0.5) * self.ao_n as f64;
        let ao = if gx >= 0.0 && gz >= 0.0 && (gx as usize) < self.ao_n && (gz as usize) < self.ao_n { self.ao[gz as usize * self.ao_n + gx as usize] as f64 } else { 0.0 };
        let dark = (1.0 - 0.45 * (1.0 - sh)) * (1.0 - 0.5 * ao);
        bg * mix(1.0, dark, fade)
    }
}

/// 2x2 grid: iso, front, side, top.
pub fn render_grid(scene: &Scene, cache: &mut TexCache, w: usize, h: usize, ssaa: usize) -> Image {
    let views = [View::Iso, View::Front, View::Side, View::Top];
    let (tw, th) = (w / 2, h / 2);
    let mut out = Image { w: tw * 2, h: th * 2, px: vec![[0; 3]; tw * 2 * th * 2] };
    for (i, v) in views.iter().enumerate() {
        let img = render(scene, cache, &Opts { width: tw, height: th, view: *v, ssaa, ground: true, angles: None });
        let (ox, oy) = ((i % 2) * tw, (i / 2) * th);
        for y in 0..th {
            for x in 0..tw {
                out.px[(oy + y) * out.w + ox + x] = img.px[y * tw + x];
            }
        }
    }
    out
}

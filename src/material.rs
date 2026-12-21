//! PBR materials and procedural, tileable texture generation.
use crate::math::*;
use crate::noise::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Plain,
    Plastic,
    Wood,
    Leather,
    Fabric,
    Metal,
    Concrete,
    Marble,
    Rubber,
    Glass,
    Emissive,
    Brick,
    Tiles,
}

#[derive(Clone, Debug)]
pub enum Param {
    Num(f64),
    Color([f64; 3]),
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub kind: Kind,
    /// linear RGB
    pub color: [f64; 3],
    pub color2: [f64; 3],
    pub rough: f64,
    pub metal: f64,
    /// meters per texture repeat
    pub size: f64,
    pub bump: f64,
    pub opacity: f64,
    pub glow: f64,
    pub detail: f64,
    pub seed: u32,
    pub planks: f64,
    /// photo texture set name (from the texture library); None = procedural
    pub photo: Option<String>,
    /// "auto": pick a photo set that matches the kind when the library has one
    pub photo_auto: bool,
    pub user_color: bool,
    pub user_size: bool,
    pub user_bump: bool,
    /// albedo is brightened by this factor so that baked vertex colour (dirt below 1,
    /// worn edges at 1) averages out to the intended colour
    pub lift: f64,
}

pub fn srgb_to_lin(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
pub fn lin_to_srgb(c: f64) -> f64 {
    let c = clamp(c, 0.0, 1.0);
    if c <= 0.0031308 {
        return c * 12.92;
    }
    // table with linear steps (within 2e-6 of powf: the same 8-bit values), because a
    // texture converts every pixel and WebAssembly's powf is slow
    static T: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| (0..=8192).map(|i| 1.055 * (i as f64 / 8192.0).powf(1.0 / 2.4) - 0.055).collect());
    let x = c * 8192.0;
    let i = (x as usize).min(8191);
    let f = x - i as f64;
    if i < 64 {
        // steep near black: exact
        return 1.055 * c.powf(1.0 / 2.4) - 0.055;
    }
    t[i] + (t[i + 1] - t[i]) * f
}

pub fn parse_hex(s: &str) -> Option<[f64; 3]> {
    let s = s.trim_start_matches('#');
    let s = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect::<String>() } else { s.to_string() };
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(&s, 16).ok()?;
    let f = |x: u32| srgb_to_lin(((v >> x) & 255) as f64 / 255.0);
    Some([f(16), f(8), f(0)])
}

pub fn named_color(s: &str) -> Option<[f64; 3]> {
    let hex = match s {
        "white" => "#f2f2f2",
        "black" => "#151515",
        "gray" | "grey" => "#808080",
        "red" => "#c0281f",
        "green" => "#2f8f3a",
        "blue" => "#2456c8",
        "yellow" => "#e8c020",
        "orange" => "#e07020",
        "purple" => "#7a3fb0",
        "pink" => "#e85aa0",
        "cyan" => "#20c0d0",
        "brown" => "#6b4428",
        "beige" => "#d8c7a4",
        "cream" => "#efe6d0",
        "navy" => "#1b2a52",
        "gold" => "#d4a640",
        "silver" => "#c8c8cc",
        "oak" => "#b48a5a",
        "walnut" => "#5c3b24",
        "pine" => "#d4a874",
        "cherry" => "#8a4a2e",
        "ash" => "#cdb592",
        _ => return None,
    };
    parse_hex(hex)
}

pub const PRESETS: &[(&str, &str)] = &[
    ("plain", "flat color, no texture: color, rough, metal"),
    ("plastic", "molded plastic with faint orange-peel: color, rough"),
    ("wood", "wood grain with rings and pores: color, color2 (dark), rings, planks, size, rough"),
    ("leather", "pebbled leather: color, detail (pebbles per tile), size, rough"),
    ("fabric", "woven fabric: color, color2 (weft), detail (threads per tile), size"),
    ("metal", "brushed metal: color, rough, detail (0 = smooth, 1 = brushed)"),
    ("chrome", "polished metal: color, rough"),
    ("concrete", "concrete / plaster: color, size"),
    ("marble", "veined marble: color, color2 (veins), size, rough"),
    ("rubber", "matte rubber: color"),
    ("glass", "transparent glass: color, opacity, rough"),
    ("neon", "glowing emissive (neon, LEDs, screens): color, glow (strength)"),
    ("brick", "brick wall: color, color2 (mortar), detail (rows per tile), size"),
    ("tiles", "square ceramic tiles: color, color2 (grout), detail (tiles per tile), size"),
];

impl Material {
    pub fn default_grey() -> Material {
        let mut m = Material::preset("plain").unwrap();
        m.name = "default".into();
        m.color = parse_hex("#9a9a9a").unwrap();
        m.rough = 0.6;
        m
    }

    pub fn preset(name: &str) -> Option<Material> {
        let c = |h: &str| parse_hex(h).unwrap();
        let mut m = Material {
            name: name.to_string(),
            kind: Kind::Plain,
            color: c("#b0b0b0"),
            color2: c("#505050"),
            rough: 0.5,
            metal: 0.0,
            size: 1.0,
            bump: 1.0,
            opacity: 1.0,
            glow: 0.0,
            detail: 0.0,
            seed: 7,
            planks: 0.0,
            photo: None,
            photo_auto: true,
            user_color: false,
            user_size: false,
            user_bump: false,
            lift: 1.0,
        };
        match name {
            "plain" | "paint" => {}
            "plastic" => {
                m.kind = Kind::Plastic;
                m.color = c("#d23c32");
                m.rough = 0.38;
                m.size = 0.25;
                m.bump = 0.5;
            }
            "wood" => {
                m.kind = Kind::Wood;
                m.color = c("#b98a58");
                m.color2 = c("#6e4527");
                m.rough = 0.55;
                m.detail = 14.0;
                m.size = 1.0;
            }
            "leather" => {
                m.kind = Kind::Leather;
                m.color = c("#5a3220");
                m.rough = 0.5;
                m.detail = 90.0;
                m.size = 0.12;
                m.bump = 0.3;
            }
            "fabric" => {
                m.kind = Kind::Fabric;
                m.color = c("#56606e");
                m.color2 = c("#46505c");
                m.rough = 0.9;
                m.detail = 72.0;
                m.size = 0.12;
            }
            "metal" => {
                m.kind = Kind::Metal;
                m.color = c("#c4c6c8");
                m.rough = 0.32;
                m.metal = 1.0;
                m.detail = 1.0;
                m.size = 0.5;
                m.bump = 0.6;
            }
            "chrome" => {
                m.kind = Kind::Metal;
                m.color = c("#e2e4e6");
                m.rough = 0.07;
                m.metal = 1.0;
                m.detail = 0.0;
                m.size = 0.5;
                m.bump = 0.0;
            }
            "concrete" => {
                m.kind = Kind::Concrete;
                m.color = c("#9a978f");
                m.rough = 0.9;
                m.size = 1.0;
            }
            "marble" => {
                m.kind = Kind::Marble;
                m.color = c("#ecebe6");
                m.color2 = c("#6f6d6a");
                m.rough = 0.12;
                m.size = 1.0;
                m.bump = 0.3;
            }
            "rubber" => {
                m.kind = Kind::Rubber;
                m.color = c("#222222");
                m.rough = 0.88;
                m.size = 0.2;
                m.bump = 0.5;
            }
            "glass" => {
                m.kind = Kind::Glass;
                m.color = c("#dfeef0");
                m.rough = 0.04;
                m.opacity = 0.22;
            }
            "neon" | "emissive" | "glow" => {
                m.kind = Kind::Emissive;
                m.color = c("#25d8ff");
                m.glow = 4.0;
                m.rough = 0.4;
            }
            "brick" => {
                m.kind = Kind::Brick;
                m.color = c("#9a4a32");
                m.color2 = c("#c9c2b4");
                m.rough = 0.85;
                m.detail = 12.0;
                m.size = 1.0;
            }
            "tiles" => {
                m.kind = Kind::Tiles;
                m.color = c("#e8e6e0");
                m.color2 = c("#9a968e");
                m.rough = 0.15;
                m.detail = 4.0;
                m.size = 1.0;
            }
            _ => return None,
        }
        Some(m)
    }

    pub fn keys() -> &'static [&'static str] {
        &["color", "color2", "rough", "metal", "size", "bump", "opacity", "glow", "detail", "rings", "planks", "seed", "brushed", "photo"]
    }

    pub fn apply(&mut self, key: &str, p: &Param) -> Result<(), String> {
        let num = |p: &Param| match p {
            Param::Num(n) => Ok(*n),
            _ => Err(format!("'{key}' needs a number")),
        };
        let col = |p: &Param| match p {
            Param::Color(c) => Ok(*c),
            Param::Text(t) => named_color(t).ok_or(format!("unknown color '{t}' (use #rrggbb or a name like white, oak, walnut)")),
            _ => Err(format!("'{key}' needs a color like #aa5533")),
        };
        match key {
            "color" => {
                self.color = col(p)?;
                self.user_color = true;
            }
            "photo" => match p {
                Param::Num(n) if *n == 0.0 => {
                    self.photo = None;
                    self.photo_auto = false;
                }
                Param::Num(_) => self.photo_auto = true,
                Param::Text(t) if t == "none" || t == "off" => {
                    self.photo = None;
                    self.photo_auto = false;
                }
                Param::Text(t) => {
                    self.photo = Some(t.clone());
                    self.photo_auto = false;
                }
                _ => return Err("'photo' takes a set name like \"leather\", or 0 to turn photos off".into()),
            },
            "color2" => self.color2 = col(p)?,
            "rough" | "roughness" => self.rough = clamp(num(p)?, 0.02, 1.0),
            "metal" | "metallic" => self.metal = clamp(num(p)?, 0.0, 1.0),
            "size" | "scale" => {
                self.size = num(p)?.max(0.005);
                self.user_size = true;
            }
            "bump" => {
                self.bump = num(p)?.max(0.0);
                self.user_bump = true;
            }
            "opacity" => self.opacity = clamp(num(p)?, 0.0, 1.0),
            "glow" | "strength" => self.glow = num(p)?.max(0.0),
            "detail" | "rings" | "brushed" => self.detail = num(p)?.max(0.0),
            "planks" => self.planks = num(p)?.max(0.0).round(),
            "seed" => self.seed = num(p)? as u32,
            _ => return Err(format!("unknown material option '{key}'. Valid: {}", Material::keys().join(", "))),
        }
        Ok(())
    }

    /// The photo set this material would use by default.
    pub fn auto_photo_name(&self) -> Option<&'static str> {
        Some(match self.kind {
            Kind::Leather => "leather",
            Kind::Fabric => "fabric",
            Kind::Wood => if self.planks >= 1.0 { "planks" } else { "wood" },
            Kind::Metal if self.rough >= 0.15 && self.detail > 0.0 => "metal",
            Kind::Concrete => "concrete",
            Kind::Marble => "marble",
            Kind::Brick => "brick",
            Kind::Tiles => "tiles",
            Kind::Rubber => "rubber",
            _ => return None,
        })
    }

    /// Decide on a photo set once all options are known; adopts the set's tile size
    /// unless the script gave one. Returns a warning when a named set is missing.
    pub fn resolve_photo(&mut self) -> Option<String> {
        if self.photo_auto {
            if let Some(n) = self.auto_photo_name() {
                if crate::photo::tile_size(n).is_some() {
                    self.photo = Some(n.to_string());
                }
            }
        }
        let name = self.photo.clone()?;
        match crate::photo::tile_size(&name) {
            Some(sz) => {
                if !self.user_size {
                    self.size = sz;
                }
                None
            }
            None => {
                self.photo = None;
                Some(format!("photo set '{name}' not found (have: {}); using the procedural texture", crate::photo::available().join(", ")))
            }
        }
    }

    pub fn has_texture(&self) -> bool {
        if self.photo.is_some() {
            return true;
        }
        !matches!(self.kind, Kind::Plain | Kind::Glass | Kind::Emissive)
            && !(self.kind == Kind::Metal && self.detail <= 0.0 && self.bump <= 0.0)
    }

    pub fn is_transparent(&self) -> bool {
        self.opacity < 0.999
    }

    pub fn emissive(&self) -> [f64; 3] {
        if self.kind == Kind::Emissive || self.glow > 0.0 {
            let g = if self.kind == Kind::Emissive { self.glow.max(0.0) } else { self.glow };
            [self.color[0] * g, self.color[1] * g, self.color[2] * g]
        } else {
            [0.0; 3]
        }
    }
}

/// Generated texture set (tileable). albedo is sRGB, orm = (ao, rough, metal), normal is tangent-space.
#[derive(Clone)]
pub struct TexSet {
    pub size: usize,
    pub albedo: Vec<[u8; 3]>,
    pub orm: Vec<[u8; 3]>,
    pub normal: Vec<[u8; 3]>,
    /// for a tinted photo: the same albedo as a grey (sRGB) image plus the linear
    /// factor that multiplies it, so materials that share a photo share one image
    pub grey: Option<(Vec<u8>, [f64; 3])>,
}

struct Sample {
    col: [f64; 3],
    rough: f64,
    metal: f64,
    ao: f64,
    h: f64,
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}
fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn fract(x: f64) -> f64 {
    x - x.floor()
}

fn sample(m: &Material, u: f64, v: f64) -> Sample {
    let s = m.seed;
    let base = Sample { col: m.color, rough: m.rough, metal: m.metal, ao: 1.0, h: 0.0 };
    match m.kind {
        Kind::Plain | Kind::Glass | Kind::Emissive => base,
        Kind::Plastic => {
            let n = fbm(u, v, 24, 24, 3, s);
            Sample { h: n * 0.15, rough: m.rough + n * 0.03, ..base }
        }
        Kind::Rubber => {
            let n = fbm(u, v, 40, 40, 3, s);
            let speck = fbm(u, v, 8, 8, 2, s + 3);
            Sample { h: n * 0.25, col: scale3(m.color, 0.92 + 0.08 * speck), rough: m.rough + 0.05 * n, ..base }
        }
        Kind::Wood => {
            let planks = m.planks.max(1.0);
            let (mut pu, mut pv) = (u, v);
            let mut plank_tint = 1.0;
            let mut gap = 0.0;
            let mut seed = s;
            if m.planks >= 1.0 {
                let row = (v * planks).floor();
                let fv = fract(v * planks);
                let offs = rnd(row as i64, 3, s);
                pu = fract(u + offs);
                pv = fv;
                seed = s.wrapping_add((row as u32).wrapping_mul(17));
                plank_tint = 0.85 + 0.3 * rnd(row as i64, 9, s);
                let e = 0.012 * planks;
                gap = 1.0 - smoothstep(0.0, e, fv) * smoothstep(0.0, e, 1.0 - fv);
            }
            let rings = m.detail.max(1.0).round() as i64;
            let d = fbm(pu, pv, 1, 2, 4, seed) * 0.55 + fbm(pu, pv, 2, 7, 3, seed + 5) * 0.12;
            let r = fract(pv * rings as f64 + d * 2.2 + 0.12 * (pu * std::f64::consts::TAU).sin());
            let late = smoothstep(0.62, 0.88, r) * (1.0 - smoothstep(0.9, 0.99, r));
            let pores = fbm(pu, pv, 3, 140, 3, seed + 11);
            let streak = fbm(pu, pv, 1, 18, 3, seed + 21);
            let t = clamp(0.5 * late + 0.22 * (pores * 0.5 + 0.5) + 0.3 * (streak * 0.5 + 0.5) - 0.12, 0.0, 1.0);
            let mut col = scale3(lerp3(m.color, m.color2, t), plank_tint);
            col = scale3(col, 1.0 - 0.75 * gap);
            Sample {
                col,
                rough: clamp(m.rough + 0.12 * late - 0.04 * pores + 0.3 * gap, 0.05, 1.0),
                metal: 0.0,
                ao: 1.0 - 0.5 * gap,
                // dense rings would otherwise turn into steep ridges in the normal map
                h: (-0.35 * late) * (14.0 / rings as f64).min(1.0) + 0.25 * pores - 1.5 * gap,
            }
        }
        Kind::Leather => {
            let n = m.detail.max(2.0).round() as i64;
            let (f1, f2, id) = worley(u, v, n, s);
            let edge = smoothstep(0.0, 0.32, f2 - f1);
            let fine = fbm(u, v, 64, 64, 2, s + 4);
            let big = fbm(u, v, 3, 3, 3, s + 9);
            let col = scale3(m.color, 0.78 + 0.22 * edge + 0.06 * (id - 0.5) + 0.08 * big);
            Sample {
                col,
                rough: clamp(m.rough + 0.18 * (1.0 - edge) + 0.04 * fine, 0.05, 1.0),
                metal: 0.0,
                ao: 0.7 + 0.3 * edge,
                h: edge * 0.7 + fine * 0.08 - f1 * 0.15,
            }
        }
        Kind::Fabric => {
            let n = m.detail.max(4.0).round();
            let x = u * n;
            let y = v * n;
            let (cx, cy) = (x.floor() as i64, y.floor() as i64);
            let (fx, fy) = (fract(x), fract(y));
            let warp_top = (cx + cy) % 2 == 0;
            let pi = std::f64::consts::PI;
            let warp = (pi * fy).sin().max(0.0).powf(0.6) * (0.75 + 0.25 * (pi * fx).sin());
            let weft = (pi * fx).sin().max(0.0).powf(0.6) * (0.75 + 0.25 * (pi * fy).sin());
            let (h, is_warp) = if warp_top { (warp, true) } else { (weft, false) };
            let fuzz = fbm(u, v, 128, 128, 2, s + 1);
            let slub = fbm(u, v, 6, (n as i64) * 2, 2, s + 7);
            let c = if is_warp { m.color } else { m.color2 };
            let col = scale3(c, 0.72 + 0.28 * h + 0.06 * fuzz + 0.06 * slub);
            Sample { col, rough: clamp(m.rough + 0.05 * fuzz, 0.3, 1.0), metal: 0.0, ao: 0.65 + 0.35 * h, h: h * 0.8 + fuzz * 0.1 }
        }
        Kind::Metal => {
            let brushed = clamp(m.detail, 0.0, 1.0);
            let streak = fbm(u, v, 2, 260, 3, s);
            let scratch = fbm(u, v, 1, 600, 2, s + 2);
            let blot = fbm(u, v, 3, 3, 3, s + 5);
            let col = scale3(m.color, 0.94 + 0.05 * streak * brushed + 0.03 * blot);
            Sample {
                col,
                rough: clamp(m.rough + brushed * (0.07 * streak + 0.04 * scratch) + 0.03 * blot, 0.02, 1.0),
                metal: m.metal,
                ao: 1.0,
                h: brushed * (streak * 0.2 + scratch * 0.1),
            }
        }
        Kind::Concrete => {
            let big = fbm(u, v, 3, 3, 5, s);
            let mid = fbm(u, v, 24, 24, 3, s + 1);
            let (f1, _, _) = worley(u, v, 90, s + 2);
            let pit = 1.0 - smoothstep(0.0, 0.18, f1);
            let speck = rnd((u * 1024.0) as i64, (v * 1024.0) as i64, s + 3);
            let col = scale3(m.color, 0.86 + 0.1 * big + 0.05 * mid - 0.25 * pit + 0.04 * (speck - 0.5));
            Sample { col, rough: clamp(m.rough + 0.05 * mid, 0.0, 1.0), metal: 0.0, ao: 1.0 - 0.4 * pit, h: mid * 0.25 + big * 0.2 - pit * 0.8 }
        }
        Kind::Marble => {
            let t = fbm(u, v, 3, 3, 6, s);
            let w = (std::f64::consts::TAU * (2.0 * u + v + 2.2 * t)).sin();
            let vein = (1.0 - w.abs()).powf(9.0);
            let t2 = fbm(u, v, 5, 5, 5, s + 3);
            let w2 = (std::f64::consts::TAU * (u - 3.0 * v + 1.7 * t2)).sin();
            let vein2 = (1.0 - w2.abs()).powf(24.0);
            let cloud = fbm(u, v, 2, 2, 4, s + 8);
            let mut col = lerp3(m.color, m.color2, clamp(vein * 0.85 + vein2 * 0.45, 0.0, 1.0));
            col = scale3(col, 0.95 + 0.05 * cloud);
            Sample { col, rough: m.rough + 0.04 * vein, metal: 0.0, ao: 1.0, h: -0.08 * vein }
        }
        Kind::Brick => {
            let rows = (m.detail.max(2.0) / 2.0).round() * 2.0;
            let cols = (rows / 3.0).round().max(1.0);
            let y = v * rows;
            let row = y.floor();
            let x = u * cols + if (row as i64) % 2 == 1 { 0.5 } else { 0.0 };
            let col_i = x.floor();
            let (fx, fy) = (fract(x), fract(y));
            let mw = 0.07;
            let mx = mw * rows / cols / 3.0;
            let brick = smoothstep(0.0, mw, fy) * smoothstep(0.0, mw, 1.0 - fy) * smoothstep(0.0, mx, fx) * smoothstep(0.0, mx, 1.0 - fx);
            let ci = wrap_i(col_i as i64, cols as i64);
            let tint = 0.78 + 0.4 * rnd(ci, row as i64, s);
            let grit = fbm(u, v, 32, 32, 3, s + 4);
            let bc = scale3(m.color, tint * (0.92 + 0.08 * grit));
            let mc = scale3(m.color2, 0.95 + 0.05 * grit);
            Sample {
                col: lerp3(mc, bc, brick),
                rough: mix(0.95, m.rough, brick),
                metal: 0.0,
                ao: 0.65 + 0.35 * brick,
                h: brick * 1.0 + grit * 0.15,
            }
        }
        Kind::Tiles => {
            let n = m.detail.max(1.0).round();
            let (x, y) = (u * n, v * n);
            let (fx, fy) = (fract(x), fract(y));
            let g = 0.035;
            let tile = smoothstep(0.0, g, fx) * smoothstep(0.0, g, 1.0 - fx) * smoothstep(0.0, g, fy) * smoothstep(0.0, g, 1.0 - fy);
            let id = rnd(x.floor() as i64, y.floor() as i64, s);
            let cloud = fbm(u, v, 4, 4, 3, s + 1);
            let tc = scale3(m.color, 0.95 + 0.05 * id + 0.03 * cloud);
            Sample { col: lerp3(m.color2, tc, tile), rough: mix(0.85, m.rough, tile), metal: 0.0, ao: 0.7 + 0.3 * tile, h: tile }
        }
    }
}


const KINDS: [Kind; 13] = [Kind::Plain, Kind::Plastic, Kind::Wood, Kind::Leather, Kind::Fabric, Kind::Metal, Kind::Concrete, Kind::Marble, Kind::Rubber, Kind::Glass, Kind::Emissive, Kind::Brick, Kind::Tiles];

impl Material {
    /// Everything the texture depends on, as one JSON line (to hand a texture job to
    /// another WebAssembly instance; `from_spec` reads it back).
    pub fn to_spec(&self) -> String {
        let kind = KINDS.iter().position(|k| *k == self.kind).unwrap_or(0);
        serde_json::json!({
            "name": self.name, "kind": kind, "color": self.color, "color2": self.color2, "rough": self.rough,
            "metal": self.metal, "size": self.size, "bump": self.bump, "opacity": self.opacity, "glow": self.glow,
            "detail": self.detail, "seed": self.seed, "planks": self.planks, "photo": self.photo, "photo_auto": self.photo_auto,
            "user_color": self.user_color, "user_size": self.user_size, "user_bump": self.user_bump, "lift": self.lift,
        })
        .to_string()
    }
    pub fn from_spec(s: &str) -> Option<Material> {
        let j: serde_json::Value = serde_json::from_str(s).ok()?;
        let f = |k: &str| j.get(k).and_then(|v| v.as_f64());
        let c3 = |k: &str| -> Option<[f64; 3]> {
            let a = j.get(k)?.as_array()?;
            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
        };
        let b = |k: &str| j.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        Some(Material {
            name: j.get("name")?.as_str()?.to_string(),
            kind: *KINDS.get(j.get("kind")?.as_u64()? as usize)?,
            color: c3("color")?,
            color2: c3("color2")?,
            rough: f("rough")?,
            metal: f("metal")?,
            size: f("size")?,
            bump: f("bump")?,
            opacity: f("opacity")?,
            glow: f("glow")?,
            detail: f("detail")?,
            seed: j.get("seed")?.as_u64()? as u32,
            planks: f("planks")?,
            photo: j.get("photo").and_then(|v| v.as_str()).map(|s| s.to_string()),
            photo_auto: b("photo_auto"),
            user_color: b("user_color"),
            user_size: b("user_size"),
            user_bump: b("user_bump"),
            lift: f("lift")?,
        })
    }
}

/// A host that can spread work over threads where this build cannot (WebAssembly in
/// Node.js: worker threads): given a material spec and the texture size, returns the
/// rows of samples (`sample_rows` for all rows), or None to do it here.
pub type Sampler = fn(&str, usize) -> Option<Vec<f64>>;
static SAMPLER: std::sync::OnceLock<Sampler> = std::sync::OnceLock::new();

/// Install the host's sampler (first call wins).
pub fn set_sampler(f: Sampler) {
    let _ = SAMPLER.set(f);
}

/// Procedural samples for rows y0..y1 of an n x n texture: per pixel linear colour (3),
/// occlusion, roughness, metal (0..255) and height = 7 numbers.
pub fn sample_rows(m: &Material, n: usize, y0: usize, y1: usize) -> Vec<f64> {
    let mut out = vec![0.0; (y1 - y0) * n * 7];
    crate::par::chunks(&mut out.chunks_mut(7).collect::<Vec<_>>(), |first, ch| {
        for (k, o) in ch.iter_mut().enumerate() {
            let id = y0 * n + first + k;
            let (x, y) = (id % n, id / n);
            let s = sample(m, (x as f64 + 0.5) / n as f64, (y as f64 + 0.5) / n as f64);
            o.copy_from_slice(&[
                s.col[0],
                s.col[1],
                s.col[2],
                (clamp(s.ao, 0.0, 1.0) * 255.0).round(),
                (clamp(s.rough, 0.0, 1.0) * 255.0).round(),
                (clamp(s.metal, 0.0, 1.0) * 255.0).round(),
                s.h,
            ]);
        }
    });
    out
}

fn wrap_i(i: i64, p: i64) -> i64 {
    ((i % p) + p) % p
}

pub fn generate(m: &Material, size: usize) -> TexSet {
    let k = crate::cache::key(&[format!("{m:?}|{size}").as_bytes()]);
    if let Some(t) = crate::cache::get("tex", k).and_then(|b| TexSet::from_bytes(&b)) {
        return t;
    }
    let t = generate_fresh(m, size);
    crate::cache::put("tex", k, &t.to_bytes());
    t
}

impl TexSet {
    fn to_bytes(&self) -> Vec<u8> {
        let n = self.size * self.size;
        let mut b = Vec::with_capacity(16 + n * 10);
        b.extend_from_slice(&(self.size as u32).to_le_bytes());
        for img in [&self.albedo, &self.orm, &self.normal] {
            for p in img.iter() {
                b.extend_from_slice(p);
            }
        }
        if let Some((g, f)) = &self.grey {
            b.push(1);
            b.extend_from_slice(g);
            for x in f {
                b.extend_from_slice(&x.to_le_bytes());
            }
        } else {
            b.push(0);
        }
        b
    }
    fn from_bytes(b: &[u8]) -> Option<TexSet> {
        let size = u32::from_le_bytes(b.get(0..4)?.try_into().ok()?) as usize;
        let n = size * size;
        let mut at = 4;
        let mut img = || -> Option<Vec<[u8; 3]>> {
            let s = b.get(at..at + 3 * n)?;
            at += 3 * n;
            Some(s.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
        };
        let (albedo, orm, normal) = (img()?, img()?, img()?);
        let grey = match *b.get(at)? {
            0 => None,
            _ => {
                let g = b.get(at + 1..at + 1 + n)?.to_vec();
                let mut f = [0.0; 3];
                for (i, x) in f.iter_mut().enumerate() {
                    let o = at + 1 + n + 8 * i;
                    *x = f64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?);
                }
                Some((g, f))
            }
        };
        Some(TexSet { size, albedo, orm, normal, grey })
    }
}

fn generate_fresh(m: &Material, size: usize) -> TexSet {
    let mut t = generate_raw(m, size);
    if (m.lift - 1.0).abs() > 1e-6 {
        let mut lut = [0u8; 256];
        for (i, v) in lut.iter_mut().enumerate() {
            *v = (lin_to_srgb(srgb_to_lin(i as f64 / 255.0) * m.lift) * 255.0).round() as u8;
        }
        for p in t.albedo.iter_mut() {
            *p = [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]];
        }
    }
    t
}

fn generate_raw(m: &Material, size: usize) -> TexSet {
    if let Some(p) = m.photo.as_deref().and_then(crate::photo::find) {
        return photo_texset(m, &p, size);
    }
    let n = size;
    // big textures go to the host's threads when it offers them (WebAssembly in Node.js)
    let raw = SAMPLER.get().filter(|_| n >= 128).and_then(|f| f(&m.to_spec(), n)).filter(|v| v.len() == n * n * 7).unwrap_or_else(|| sample_rows(m, n, 0, n));
    let px: Vec<([f64; 3], [u8; 3], f64)> = raw.chunks_exact(7).map(|o| ([o[0], o[1], o[2]], [o[3] as u8, o[4] as u8, o[5] as u8], o[6])).collect();
    let col: Vec<[f64; 3]> = px.iter().map(|p| p.0).collect();
    let orm: Vec<[u8; 3]> = px.iter().map(|p| p.1).collect();
    let hgt: Vec<f64> = px.iter().map(|p| p.2).collect();
    let albedo: Vec<[u8; 3]> = col
        .iter()
        .map(|c| {
            [
                (lin_to_srgb(c[0]) * 255.0).round() as u8,
                (lin_to_srgb(c[1]) * 255.0).round() as u8,
                (lin_to_srgb(c[2]) * 255.0).round() as u8,
            ]
        })
        .collect();
    // normal from height (wrapping), OpenGL convention (+Y = up in the image)
    let k = m.bump * (n as f64 / 512.0) * 3.0;
    let at = |x: isize, y: isize| -> f64 {
        let xx = ((x % n as isize) + n as isize) as usize % n;
        let yy = ((y % n as isize) + n as isize) as usize % n;
        hgt[yy * n + xx]
    };
    let mut normal = vec![[128u8, 128, 255]; n * n];
    for y in 0..n as isize {
        for x in 0..n as isize {
            let dx = at(x + 1, y) - at(x - 1, y);
            let dy = at(x, y + 1) - at(x, y - 1);
            let nv = crate::math::v3(-dx * k, dy * k, 1.0).norm();
            normal[y as usize * n + x as usize] = [
                ((nv.x * 0.5 + 0.5) * 255.0).round() as u8,
                ((nv.y * 0.5 + 0.5) * 255.0).round() as u8,
                ((nv.z * 0.5 + 0.5) * 255.0).round() as u8,
            ];
        }
    }
    TexSet { size: n, albedo, orm, normal, grey: None }
}

/// Texture set from a photo scan: tinted to the material colour (when the script gave
/// one), roughness re-centred on the material's rough value, normals scaled by bump.
fn photo_texset(m: &Material, p: &crate::photo::Photo, n: usize) -> TexSet {
    let strength = if m.user_bump { m.bump } else { 1.0 };
    let tint = m.user_color;
    let metal = (clamp(m.metal, 0.0, 1.0) * 255.0).round() as u8;
    // one pass per pixel, rows spread over threads
    let mut px: Vec<([u8; 3], [u8; 3], [u8; 3], f64)> = vec![([0; 3], [0; 3], [128, 128, 255], 0.0); n * n];
    crate::par::chunks(&mut px, |first, ch| {
        for (k, o) in ch.iter_mut().enumerate() {
            let i = first + k;
            let (x, y) = (i % n, i / n);
            let c = p.color.area(x, y, n);
            let lin = [srgb_to_lin(c[0]), srgb_to_lin(c[1]), srgb_to_lin(c[2])];
            let mut f = 0.0;
            let out = if tint {
                let l = 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
                f = (l / p.mean_lum).min(3.0);
                [m.color[0] * f, m.color[1] * f, m.color[2] * f]
            } else {
                lin
            };
            let alb = [
                (lin_to_srgb(out[0]) * 255.0).round() as u8,
                (lin_to_srgb(out[1]) * 255.0).round() as u8,
                (lin_to_srgb(out[2]) * 255.0).round() as u8,
            ];
            let r = p.rough.as_ref().map(|r| r.area(x, y, n)[0]).unwrap_or(p.mean_rough);
            let r = clamp(r - p.mean_rough + m.rough, 0.03, 1.0);
            let ao = p.ao.as_ref().map(|a| a.area(x, y, n)[0]).unwrap_or(1.0);
            let nn = p.normal.area(x, y, n);
            let v = crate::math::v3((nn[0] * 2.0 - 1.0) * strength, (nn[1] * 2.0 - 1.0) * strength, (nn[2] * 2.0 - 1.0).max(0.05)).norm();
            *o = (
                alb,
                [(ao * 255.0).round() as u8, (r * 255.0).round() as u8, metal],
                [((v.x * 0.5 + 0.5) * 255.0).round() as u8, ((v.y * 0.5 + 0.5) * 255.0).round() as u8, ((v.z * 0.5 + 0.5) * 255.0).round() as u8],
                f,
            );
        }
    });
    let albedo: Vec<[u8; 3]> = px.iter().map(|p| p.0).collect();
    let orm: Vec<[u8; 3]> = px.iter().map(|p| p.1).collect();
    let normal: Vec<[u8; 3]> = px.iter().map(|p| p.2).collect();
    let fs: Vec<f64> = if tint { px.iter().map(|p| p.3).collect() } else { Vec::new() };
    // grey + factor form, exact when no pixel of the tinted image clips
    let grey = if tint {
        // the brightest half percent may clip, as it does in the tinted image
        let mut sorted = fs.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let fmax = sorted[((sorted.len() as f64 * 0.995) as usize).min(sorted.len() - 1)].max(1e-6);
        let k = m.color.iter().cloned().fold(0.0, f64::max) * fmax * m.lift;
        if k <= 1.0 {
            let g: Vec<u8> = fs.iter().map(|&f| (lin_to_srgb((f / fmax).min(1.0)) * 255.0).round() as u8).collect();
            Some((g, [m.color[0] * fmax * m.lift, m.color[1] * fmax * m.lift, m.color[2] * fmax * m.lift]))
        } else {
            None
        }
    } else {
        None
    };
    TexSet { size: n, albedo, orm, normal, grey }
}

pub fn jpeg_grey(data: &[u8], w: usize, h: usize, quality: u8) -> Vec<u8> {
    let k = crate::cache::key(&[b"jg", data, &[quality], &(w as u64).to_le_bytes()]);
    crate::cache::bytes("img", k, || jpeg_grey_raw(data, w, h, quality))
}
fn jpeg_grey_raw(data: &[u8], w: usize, h: usize, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = jpeg_encoder::Encoder::new(&mut out, quality);
    enc.encode(data, w as u16, h as u16, jpeg_encoder::ColorType::Luma).expect("jpeg encode");
    out
}

pub fn png_grey(data: &[u8], w: usize, h: usize) -> Vec<u8> {
    let k = crate::cache::key(&[b"pg", data, &(w as u64).to_le_bytes()]);
    crate::cache::bytes("img", k, || png_grey_raw(data, w, h))
}
fn png_grey_raw(data: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Best);
        let mut wr = enc.write_header().unwrap();
        wr.write_image_data(data).unwrap();
    }
    out
}

pub fn png_rgb(data: &[[u8; 3]], w: usize, h: usize) -> Vec<u8> {
    let k = crate::cache::key(&[b"pc", data.as_flattened(), &(w as u64).to_le_bytes()]);
    crate::cache::bytes("img", k, || png_rgb_raw(data, w, h))
}
fn png_rgb_raw(data: &[[u8; 3]], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Best);
        let mut wr = enc.write_header().unwrap();
        let flat: Vec<u8> = data.iter().flat_map(|p| p.iter().copied()).collect();
        wr.write_image_data(&flat).unwrap();
    }
    out
}

pub fn jpeg_rgb(data: &[[u8; 3]], w: usize, h: usize, quality: u8, keep_color: bool) -> Vec<u8> {
    let k = crate::cache::key(&[b"jc", data.as_flattened(), &[quality, keep_color as u8], &(w as u64).to_le_bytes()]);
    crate::cache::bytes("img", k, || jpeg_rgb_raw(data, w, h, quality, keep_color))
}
fn jpeg_rgb_raw(data: &[[u8; 3]], w: usize, h: usize, quality: u8, keep_color: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality);
    if keep_color {
        enc.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_4_4);
    }
    let flat: Vec<u8> = data.iter().flat_map(|p| p.iter().copied()).collect();
    enc.encode(&flat, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).expect("jpeg encode");
    out
}

/// 2x box downsample of a square RGB image.
pub fn half(data: &[[u8; 3]], n: usize) -> Vec<[u8; 3]> {
    let s = n / 2;
    let mut out = vec![[0u8; 3]; s * s];
    for y in 0..s {
        for x in 0..s {
            let mut acc = [0u32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = data[(y * 2 + dy) * n + x * 2 + dx];
                for k in 0..3 {
                    acc[k] += p[k] as u32;
                }
            }
            out[y * s + x] = [((acc[0] + 2) / 4) as u8, ((acc[1] + 2) / 4) as u8, ((acc[2] + 2) / 4) as u8];
        }
    }
    out
}

/// Re-normalize an encoded normal map after filtering.
pub fn renorm(data: &[[u8; 3]]) -> Vec<[u8; 3]> {
    data.iter()
        .map(|p| {
            let v = crate::math::v3(p[0] as f64 / 127.5 - 1.0, p[1] as f64 / 127.5 - 1.0, p[2] as f64 / 127.5 - 1.0).norm();
            [((v.x * 0.5 + 0.5) * 255.0).round() as u8, ((v.y * 0.5 + 0.5) * 255.0).round() as u8, ((v.z * 0.5 + 0.5) * 255.0).round() as u8]
        })
        .collect()
}

#[cfg(test)]
mod srgb_tests {
    #[test]
    fn table_matches_powf() {
        for i in 0..100000 {
            let c = i as f64 / 99999.0;
            let exact = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
            assert!((super::lin_to_srgb(c) - exact).abs() < 2e-6, "{c}");
        }
    }
}

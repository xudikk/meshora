//! Photo texture sets (CC0 scans) that replace the procedural patterns when present.
//!
//! A library folder holds `<name>/color.jpg`, `normal.jpg` (OpenGL convention),
//! optional `rough.jpg` and `ao.jpg`, plus `manifest.json` with the metres one tile
//! covers. `tools/fetch_textures.py` downloads the default library from ambientCG.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 3]>,
}

pub struct Photo {
    pub name: String,
    pub size: f64,
    pub color: Img,
    pub normal: Img,
    pub rough: Option<Img>,
    pub ao: Option<Img>,
    /// mean linear luminance of the colour map (for tinting)
    pub mean_lum: f64,
    /// mean roughness 0..1
    pub mean_rough: f64,
}

/// Folders searched for a texture library, first match wins.
pub fn dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(d) = std::env::var("MESHORA_TEXTURES") {
        v.push(PathBuf::from(d));
    }
    v.push(PathBuf::from("textures"));
    if let Ok(exe) = std::env::current_exe() {
        let mut p = exe.parent().map(|p| p.to_path_buf());
        for _ in 0..4 {
            if let Some(d) = p {
                v.push(d.join("textures"));
                p = d.parent().map(|q| q.to_path_buf());
            }
        }
    }
    if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        v.push(PathBuf::from(h).join(".meshora").join("textures"));
    }
    v
}

fn library() -> Option<(PathBuf, serde_json::Value)> {
    for d in dirs() {
        let m = d.join("manifest.json");
        if let Ok(t) = std::fs::read_to_string(&m) {
            if let Ok(j) = serde_json::from_str::<serde_json::Value>(&t) {
                return Some((d, j));
            }
        }
    }
    None
}

fn load_jpg(p: &std::path::Path) -> Option<Img> {
    let bytes = std::fs::read(p).ok()?;
    let mut dec = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    let data = dec.decode().ok()?;
    let info = dec.info()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let px: Vec<[u8; 3]> = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => data.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        jpeg_decoder::PixelFormat::L8 => data.iter().map(|&g| [g, g, g]).collect(),
        jpeg_decoder::PixelFormat::L16 => data.chunks_exact(2).map(|c| [c[0], c[0], c[0]]).collect(),
        jpeg_decoder::PixelFormat::CMYK32 => return None,
    };
    if px.len() != w * h {
        return None;
    }
    Some(Img { w, h, px })
}

fn cache() -> &'static Mutex<HashMap<String, Option<Arc<Photo>>>> {
    static C: OnceLock<Mutex<HashMap<String, Option<Arc<Photo>>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Names of the sets in the library that can be found from here.
pub fn available() -> Vec<String> {
    match library() {
        Some((_, j)) => j.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default(),
        None => Vec::new(),
    }
}

/// Metres one tile of a set covers, without loading its images.
pub fn tile_size(name: &str) -> Option<f64> {
    let (_, j) = library()?;
    j.get(name)?.get("size")?.as_f64()
}

pub fn find(name: &str) -> Option<Arc<Photo>> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    if let Some(v) = cache().lock().ok()?.get(name) {
        return v.clone();
    }
    let got = (|| {
        let (dir, man) = library()?;
        let e = man.get(name)?;
        let d = dir.join(name);
        let color = load_jpg(&d.join("color.jpg"))?;
        let normal = load_jpg(&d.join("normal.jpg"))?;
        let rough = load_jpg(&d.join("rough.jpg"));
        let ao = load_jpg(&d.join("ao.jpg"));
        let lum = |c: [u8; 3]| {
            let l = |v: u8| crate::material::srgb_to_lin(v as f64 / 255.0);
            0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2])
        };
        let mean_lum = color.px.iter().map(|&c| lum(c)).sum::<f64>() / color.px.len() as f64;
        let mean_rough = rough.as_ref().map(|r| r.px.iter().map(|c| c[0] as f64 / 255.0).sum::<f64>() / r.px.len() as f64).unwrap_or(0.5);
        Some(Arc::new(Photo {
            name: name.to_string(),
            size: e.get("size").and_then(|s| s.as_f64()).unwrap_or(1.0),
            color,
            normal,
            rough,
            ao,
            mean_lum: mean_lum.max(1e-4),
            mean_rough,
        }))
    })();
    cache().lock().ok()?.insert(name.to_string(), got.clone());
    got
}

impl Img {
    /// average of the source pixels under target pixel (x, y) of an n x n image, wrapping
    pub fn area(&self, x: usize, y: usize, n: usize) -> [f64; 3] {
        let (sx0, sx1) = (x * self.w / n, ((x + 1) * self.w / n).max(x * self.w / n + 1));
        let (sy0, sy1) = (y * self.h / n, ((y + 1) * self.h / n).max(y * self.h / n + 1));
        let mut acc = [0.0; 3];
        let mut k = 0.0;
        for yy in sy0..sy1 {
            for xx in sx0..sx1 {
                let p = self.px[(yy % self.h) * self.w + (xx % self.w)];
                acc[0] += p[0] as f64;
                acc[1] += p[1] as f64;
                acc[2] += p[2] as f64;
                k += 1.0;
            }
        }
        [acc[0] / k / 255.0, acc[1] / k / 255.0, acc[2] / k / 255.0]
    }
}

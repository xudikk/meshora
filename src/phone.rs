//! Phone profile (`--phone`, `set profile = phone`): near, mid and far copies of a model
//! from one build. Parts are joined so each copy is a handful of draw calls, textures get
//! smaller with distance, and the far copy has no pictures at all: every material becomes
//! one flat colour in a tiny shared palette, drawn in one call.
use crate::lang::Scene;
use crate::motion;
use crate::mesh::Mesh;
use crate::optimize;

pub struct Level {
    pub name: &'static str,
    /// at most this share of the model's triangles
    pub ratio: f64,
    /// ... but a lean model keeps at least this many
    pub min: usize,
    /// how far the surface may move, as a fraction of the model's size
    pub err: f64,
    /// loose pieces smaller than this fraction of the model are left out (stitches, screws)
    pub drop: f64,
    /// shown from this many model sizes away: there the changes stay under about one pixel
    /// on a 1080 pixel high phone screen (60 degree view)
    pub from: f64,
    /// largest texture
    pub tex: usize,
    /// 1 = materials without a visible pattern share the palette, 2 = all of them
    pub flat: u8,
}

/// near: as built, only joined. mid and far: see `from`.
pub const LEVELS: [Level; 3] = [
    Level { name: "near", ratio: 1.0, min: 0, err: 0.0, drop: 0.0, from: 0.0, tex: 512, flat: 1 },
    Level { name: "mid", ratio: 0.35, min: 2000, err: 0.0030, drop: 0.006, from: 3.0, tex: 256, flat: 1 },
    Level { name: "far", ratio: 0.10, min: 600, err: 0.010, drop: 0.02, from: 9.0, tex: 64, flat: 2 },
];

/// The scene as one joined mesh, thinned out for a level. Each moving part stays a mesh of
/// its own, so its clips work in every copy.
pub fn level(scene: &Scene, l: &Level) -> Scene {
    let mut s = scene.clone_shallow();
    let mut all = Mesh::new();
    for (_, m) in s.nodes.drain(..) {
        all.tris.extend(m.tris);
    }
    let mut own = motion::owners(scene);
    for t in all.tris.iter_mut() {
        t.part = own.get(&t.part).map_or(0, |&j| scene.joints[j].parts[0]);
    }
    if !own.is_empty() {
        for j in s.joints.iter_mut() {
            j.parts.truncate(1);
        }
        own = motion::owners(&s);
        s.split = false;
    }
    if l.ratio < 1.0 && !all.tris.is_empty() {
        let (lo, hi) = all.bounds();
        let diag = (hi - lo).len().max(1e-6);
        let before = all.tris.len() as f64;
        if own.is_empty() {
            optimize::drop_small(&mut all, l.drop * diag);
        } else {
            let mut kept = Mesh::new();
            for (j, mut g) in motion::split_mesh(all, &own) {
                let whole = if j.is_some() { g.clone() } else { Mesh::new() };
                optimize::drop_small(&mut g, l.drop * diag);
                // a small moving part (a key, a knob) is not left out: its clip needs it
                kept.tris.extend(if g.tris.is_empty() { whole.tris } else { g.tris });
            }
            all = kept;
        }
        // the budget counts from the full model, so dropped pieces leave room for the rest
        let ratio = ((before * l.ratio).max(l.min as f64) / all.tris.len().max(1) as f64).min(1.0);
        all = motion::simplify(&all, &own, ratio, diag * l.err);
    }
    s.nodes.push((scene.name.clone(), all));
    s.instances = Vec::new();
    s.merge = true;
    s.texsize = scene.texsize.min(l.tex);
    s.quality = if scene.quality > 0 { scene.quality.min(80) } else { 0 };
    s.flat = l.flat;
    s
}

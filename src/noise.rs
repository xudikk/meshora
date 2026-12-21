//! Tileable procedural noise (gradient noise, fBm, cellular).

#[inline]
pub fn hash3(x: i64, y: i64, s: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ s.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    h
}

#[inline]
pub fn rnd(x: i64, y: i64, s: u32) -> f64 {
    hash3(x, y, s) as f64 / u32::MAX as f64
}

#[inline]
fn wrap(i: i64, p: i64) -> i64 {
    ((i % p) + p) % p
}

fn grads() -> &'static [[f64; 2]; 4096] {
    static G: std::sync::OnceLock<Box<[[f64; 2]; 4096]>> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        let mut g = Box::new([[0.0; 2]; 4096]);
        for (i, d) in g.iter_mut().enumerate() {
            let a = (i as f64 + 0.5) / 4096.0 * std::f64::consts::TAU;
            *d = [a.cos(), a.sin()];
        }
        g
    })
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Gradient noise in [-1,1] (roughly), periodic with period (px, py) lattice cells.
pub fn gnoise(x: f64, y: f64, px: i64, py: i64, s: u32) -> f64 {
    let (px, py) = (px.max(1), py.max(1));
    let xi = x.floor() as i64;
    let yi = y.floor() as i64;
    let xf = x - xi as f64;
    let yf = y - yi as f64;
    let dirs = grads();
    let g = |ix: i64, iy: i64, dx: f64, dy: f64| {
        // gradient direction from a table of 4096 (same as the angle hash/2^32 * 2pi to
        // within 0.1 degree; no sin/cos per corner, which WebAssembly computes slowly)
        let d = dirs[(hash3(wrap(ix, px), wrap(iy, py), s) >> 20) as usize];
        d[0] * dx + d[1] * dy
    };
    let n00 = g(xi, yi, xf, yf);
    let n10 = g(xi + 1, yi, xf - 1.0, yf);
    let n01 = g(xi, yi + 1, xf, yf - 1.0);
    let n11 = g(xi + 1, yi + 1, xf - 1.0, yf - 1.0);
    let (u, v) = (fade(xf), fade(yf));
    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    (a + (b - a) * v) * 1.41
}

/// fBm over uv in [0,1): base frequency (fx, fy) cells per tile.
pub fn fbm(u: f64, v: f64, fx: i64, fy: i64, oct: u32, s: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let (mut ax, mut ay) = (fx.max(1), fy.max(1));
    for o in 0..oct {
        sum += gnoise(u * ax as f64, v * ay as f64, ax, ay, s.wrapping_add(o * 101)) * amp;
        norm += amp;
        amp *= 0.5;
        ax *= 2;
        ay *= 2;
    }
    sum / norm
}

/// Cellular noise over uv in [0,1) with n x n cells. Returns (f1, f2, cell hash in 0..1).
pub fn worley(u: f64, v: f64, n: i64, s: u32) -> (f64, f64, f64) {
    let n = n.max(1);
    let x = u * n as f64;
    let y = v * n as f64;
    let xi = x.floor() as i64;
    let yi = y.floor() as i64;
    let mut f1 = 9.0;
    let mut f2 = 9.0;
    let mut id = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = xi + dx;
            let cy = yi + dy;
            let (wx, wy) = (wrap(cx, n), wrap(cy, n));
            let jx = rnd(wx, wy, s) * 0.85 + 0.075;
            let jy = rnd(wx, wy, s ^ 0x9e37) * 0.85 + 0.075;
            let px = cx as f64 + jx;
            let py = cy as f64 + jy;
            let d = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            if d < f1 {
                f2 = f1;
                f1 = d;
                id = rnd(wx, wy, s ^ 0x51ed);
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f1, f2, id)
}

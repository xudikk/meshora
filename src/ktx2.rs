//! KTX2 textures (BasisLZ / ETC1S) for phones: the picture stays compressed in the graphics
//! memory (4 bits per pixel instead of 32), in one file every phone GPU can use.
//! Written from the published Basis Universal and KTX 2.0 format descriptions.
use std::collections::HashMap;

/// How bright the four steps of each ETC1 intensity table are.
const INTEN: [[i32; 4]; 8] = [[-8, -2, 2, 8], [-17, -5, 5, 17], [-29, -9, 9, 29], [-42, -13, 13, 42], [-60, -18, 18, 60], [-80, -24, 24, 80], [-106, -33, 33, 106], [-183, -47, 47, 183]];

type Px = [i32; 3];

/// A base colour (5 bits per channel) and an intensity table: the colours of a block.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
struct End {
    inten: u8,
    c: [u8; 3],
}

impl End {
    fn colours(&self) -> [Px; 4] {
        let b = self.c.map(|v| ((v << 3) | (v >> 2)) as i32);
        INTEN[self.inten as usize].map(|d| b.map(|v| (v + d).clamp(0, 255)))
    }
}

/// Channel weights: eyes see green most; data maps weigh every channel the same.
type Weight = [i32; 3];

fn err(a: &Px, b: &Px, w: &Weight) -> i32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] * w[0] + d[1] * d[1] * w[1] + d[2] * d[2] * w[2]
}

/// Best selectors of a block for given colours, and the error.
fn select(px: &[Px; 16], cols: &[Px; 4], w: &Weight) -> ([u8; 16], i64) {
    let mut s = [0u8; 16];
    let mut e = 0i64;
    for i in 0..16 {
        let mut best = i32::MAX;
        for (k, c) in cols.iter().enumerate() {
            let x = err(&px[i], c, w);
            if x < best {
                best = x;
                s[i] = k as u8;
            }
        }
        e += best as i64;
    }
    (s, e)
}

/// Best base colour and intensity table for one block.
fn fit(px: &[Px; 16], w: &Weight) -> End {
    let mut mean = [0f64; 3];
    for p in px {
        for k in 0..3 {
            mean[k] += p[k] as f64 / 16.0;
        }
    }
    let q = |m: [f64; 3]| m.map(|v| ((v * 31.0 / 255.0).round().clamp(0.0, 31.0)) as u8);
    // the spread of the block tells which tables are worth a try
    let spread = px.iter().map(|p| (0..3).map(|k| (p[k] as f64 - mean[k]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
    let first = INTEN.iter().position(|t| t[3] as f64 >= spread * 0.6).unwrap_or(7).min(7);
    let mut best = (i64::MAX, End { inten: 0, c: q(mean) });
    for inten in first.saturating_sub(2)..=(first + 1).min(7) {
        let mut e = End { inten: inten as u8, c: q(mean) };
        for _ in 0..3 {
            let (s, x) = select(px, &e.colours(), w);
            if x < best.0 {
                best = (x, e);
            }
            // the base colour that suits these selectors best
            let mut m = [0f64; 3];
            for i in 0..16 {
                for k in 0..3 {
                    m[k] += (px[i][k] - INTEN[inten][s[i] as usize]) as f64 / 16.0;
                }
            }
            let n = End { inten: inten as u8, c: q(m) };
            if n == e {
                break;
            }
            e = n;
        }
    }
    best.1
}

/// Cluster weighted points into at most `k` groups: split the widest group until there are
/// enough, then settle with a few rounds. Returns the group of each point.
fn cluster<const D: usize>(pts: &[([f32; D], f32)], k: usize, rounds: usize) -> (Vec<[f32; D]>, Vec<u32>) {
    struct Box_<const D: usize> {
        idx: Vec<u32>,
        axis: usize,
        cost: f64,
        mean: [f32; D],
    }
    let make = |idx: Vec<u32>| -> Box_<D> {
        let (mut m, mut v, mut n) = ([0f64; D], [0f64; D], 0f64);
        for &i in &idx {
            let (p, w) = &pts[i as usize];
            n += *w as f64;
            for d in 0..D {
                m[d] += p[d] as f64 * *w as f64;
                v[d] += (p[d] * p[d]) as f64 * *w as f64;
            }
        }
        let n = n.max(1e-9);
        let mut axis = 0;
        let mut top = -1.0;
        let mut cost = 0.0;
        for d in 0..D {
            m[d] /= n;
            let var = (v[d] - m[d] * m[d] * n).max(0.0);
            cost += var;
            if var > top {
                top = var;
                axis = d;
            }
        }
        Box_ { idx, axis, cost, mean: m.map(|x| x as f32) }
    };
    let mut boxes = vec![make((0..pts.len() as u32).collect())];
    let mut heap = std::collections::BinaryHeap::new();
    let key = |c: f64| (c * 16.0) as u64;
    heap.push((key(boxes[0].cost), 0usize));
    while boxes.len() < k {
        let Some((c, b)) = heap.pop() else { break };
        if c == 0 {
            break;
        }
        let (axis, at) = (boxes[b].axis, boxes[b].mean[boxes[b].axis]);
        let (lo, hi): (Vec<u32>, Vec<u32>) = std::mem::take(&mut boxes[b].idx).into_iter().partition(|&i| pts[i as usize].0[axis] <= at);
        if lo.is_empty() || hi.is_empty() {
            boxes[b].idx = if lo.is_empty() { hi } else { lo };
            continue;
        }
        boxes[b] = make(lo);
        heap.push((key(boxes[b].cost), b));
        boxes.push(make(hi));
        heap.push((key(boxes[boxes.len() - 1].cost), boxes.len() - 1));
    }
    let mut cent: Vec<[f32; D]> = boxes.iter().map(|b| b.mean).collect();
    let mut of = vec![0u32; pts.len()];
    for (bi, b) in boxes.iter().enumerate() {
        for &i in &b.idx {
            of[i as usize] = bi as u32;
        }
    }
    for _ in 0..rounds {
        crate::par::chunks(&mut of, |at, ch| {
            for (j, o) in ch.iter_mut().enumerate() {
                *o = nearest(&cent, &pts[at + j].0) as u32;
            }
        });
        let mut sum = vec![([0f64; D], 0f64); cent.len()];
        for (i, &o) in of.iter().enumerate() {
            let s = &mut sum[o as usize];
            for d in 0..D {
                s.0[d] += (pts[i].0[d] * pts[i].1) as f64;
            }
            s.1 += pts[i].1 as f64;
        }
        for (c, s) in cent.iter_mut().zip(&sum) {
            if s.1 > 0.0 {
                *c = s.0.map(|x| (x / s.1) as f32);
            }
        }
    }
    (cent, of)
}

fn dist<const D: usize>(a: &[f32; D], b: &[f32; D]) -> f32 {
    let mut s = 0.0;
    for d in 0..D {
        s += (a[d] - b[d]) * (a[d] - b[d]);
    }
    s
}

fn nearest<const D: usize>(c: &[[f32; D]], p: &[f32; D]) -> usize {
    let mut b = (f32::MAX, 0);
    for (i, x) in c.iter().enumerate() {
        let d = dist(x, p);
        if d < b.0 {
            b = (d, i);
        }
    }
    b.1
}

/// The `n` nearest entries, closest first.
fn nearest_n<const D: usize>(c: &[[f32; D]], p: &[f32; D], n: usize, out: &mut Vec<(f32, u32)>) {
    out.clear();
    for (i, x) in c.iter().enumerate() {
        let d = dist(x, p);
        if out.len() < n || d < out[out.len() - 1].0 {
            let at = out.partition_point(|e| e.0 <= d);
            out.insert(at, (d, i as u32));
            out.truncate(n);
        }
    }
}

// ---------------------------------------------------------------- bits and Huffman codes

#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    fn done(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
    fn vlc(&mut self, mut v: u32, bits: u32) {
        loop {
            let s = v & ((1 << bits) - 1);
            v >>= bits;
            self.put(s | if v > 0 { 1 << bits } else { 0 }, bits + 1);
            if v == 0 {
                return;
            }
        }
    }
}

struct Huff {
    len: Vec<u8>,
    code: Vec<u32>,
}

impl Huff {
    fn new(freq: &[u32], limit: usize) -> Huff {
        let mut freq = freq.to_vec();
        if freq.iter().all(|&f| f == 0) {
            freq[0] = 1;
        }
        let mut syms: Vec<usize> = (0..freq.len()).filter(|&i| freq[i] > 0).collect();
        syms.sort_by_key(|&i| (freq[i], i));
        let n = syms.len();
        let mut len = vec![0u8; freq.len()];
        if n == 1 {
            len[syms[0]] = 1;
        } else {
            // two-queue Huffman: leaves in order, inner nodes come out in order
            let mut w: Vec<u64> = syms.iter().map(|&i| freq[i] as u64).collect();
            let mut parent = vec![0usize; 2 * n - 1];
            let (mut a, mut b) = (0, n);
            for m in n..2 * n - 1 {
                let mut take = || {
                    if b >= m || (a < n && w[a] <= w[b]) {
                        a += 1;
                        a - 1
                    } else {
                        b += 1;
                        b - 1
                    }
                };
                let (x, y) = (take(), take());
                parent[x] = m;
                parent[y] = m;
                w.push(w[x] + w[y]);
            }
            let mut depth = vec![0usize; 2 * n - 1];
            for i in (0..2 * n - 2).rev() {
                depth[i] = depth[parent[i]] + 1;
            }
            // keep codes within the limit: shorten the longest, then pay with shorter ones
            let mut count = vec![0u64; limit + 1];
            for d in &depth[..n] {
                count[(*d).min(limit)] += 1;
            }
            let mut total: u64 = (1..=limit).map(|l| count[l] << (limit - l)).sum();
            while total > 1 << limit {
                count[limit] -= 1;
                let l = (1..limit).rev().find(|&l| count[l] > 0).unwrap();
                count[l] -= 1;
                count[l + 1] += 2;
                total -= 1;
            }
            let mut at = 0;
            for l in (1..=limit).rev() {
                for _ in 0..count[l] {
                    len[syms[at]] = l as u8;
                    at += 1;
                }
            }
        }
        // canonical codes, sent lowest bit first
        let mut next = vec![0u32; limit + 2];
        for l in 1..=limit {
            let c = len.iter().filter(|&&x| x as usize == l).count() as u32;
            next[l + 1] = (next[l] + c) << 1;
        }
        let code = len
            .iter()
            .map(|&l| {
                if l == 0 {
                    return 0;
                }
                let c = next[l as usize];
                next[l as usize] += 1;
                c.reverse_bits() >> (32 - l as u32)
            })
            .collect();
        Huff { len, code }
    }
    fn put(&self, b: &mut Bits, s: usize) {
        debug_assert!(self.len[s] > 0);
        b.put(self.code[s], self.len[s] as u32);
    }
    /// Code lengths, run-length coded like Deflate does.
    fn write(&self, b: &mut Bits) {
        let used = self.len.iter().rposition(|&l| l > 0).unwrap_or(0) + 1;
        let l = &self.len[..used];
        let mut ops: Vec<(usize, u32, u32)> = Vec::new();
        let mut i = 0;
        while i < used {
            let run = l[i..].iter().take_while(|&&x| x == l[i]).count();
            if l[i] == 0 {
                let r = run.min(138);
                match r {
                    0..=2 => ops.extend((0..r).map(|_| (0, 0, 0))),
                    3..=10 => ops.push((17, r as u32 - 3, 3)),
                    _ => ops.push((18, r as u32 - 11, 7)),
                }
                i += r;
            } else {
                ops.push((l[i] as usize, 0, 0));
                i += 1;
                let mut left = run - 1;
                while left >= 3 {
                    let r = left.min(134);
                    if r >= 7 { ops.push((20, r as u32 - 7, 7)) } else { ops.push((19, r as u32 - 3, 2)) }
                    left -= r;
                    i += r;
                }
            }
        }
        let mut f = [0u32; 21];
        for o in &ops {
            f[o.0] += 1;
        }
        let h = Huff::new(&f, 7);
        const ORDER: [usize; 21] = [17, 18, 19, 20, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 16];
        let n = ORDER.iter().rposition(|&s| h.len[s] > 0).unwrap() + 1;
        b.put(used as u32, 14);
        b.put(n as u32, 5);
        for &s in &ORDER[..n] {
            b.put(h.len[s] as u32, 3);
        }
        for (s, x, bits) in ops {
            h.put(b, s);
            if bits > 0 {
                b.put(x, bits);
            }
        }
    }
}

// ---------------------------------------------------------------- encoder

struct Level {
    bw: usize,
    bh: usize,
    /// first block in the shared block list
    at: usize,
    w: usize,
}

/// Half-size copy of an image (`lin` = colour, averaged in linear light).
fn shrink(d: &[[u8; 3]], n: usize, kind: Map) -> Vec<[u8; 3]> {
    if kind == Map::Normal {
        return crate::material::renorm(&crate::material::half(d, n));
    }
    if kind == Map::Data {
        return crate::material::half(d, n);
    }
    let lut: Vec<f64> = (0..256).map(|i| crate::material::srgb_to_lin(i as f64 / 255.0)).collect();
    let h = n / 2;
    (0..h * h)
        .map(|i| {
            let (x, y) = (i % h * 2, i / h * 2);
            [0, 1, 2].map(|k| {
                let s = lut[d[y * n + x][k] as usize] + lut[d[y * n + x + 1][k] as usize] + lut[d[(y + 1) * n + x][k] as usize] + lut[d[(y + 1) * n + x + 1][k] as usize];
                (crate::material::lin_to_srgb(s / 4.0) * 255.0).round() as u8
            })
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Map {
    /// sRGB colours
    Color,
    /// occlusion / roughness / metal
    Data,
    /// tangent-space normals
    Normal,
}

/// Encode a square picture (side a power of two, at least 4) with all its mip levels.
pub fn encode(img: &[[u8; 3]], size: usize, kind: Map) -> Vec<u8> {
    let k = crate::cache::key(&[format!("ktx2-2|{size}|{kind:?}").as_bytes(), img.as_flattened()]);
    crate::cache::bytes("img", k, || encode_fresh(img, size, kind))
}

fn encode_fresh(img: &[[u8; 3]], size: usize, kind: Map) -> Vec<u8> {
    assert!(size.is_power_of_two() && img.len() == size * size);
    let w: Weight = if kind == Map::Color { [3, 6, 1] } else { [1, 1, 1] };
    // every 4 x 4 block of every mip level
    let mut levels = Vec::new();
    let mut blocks: Vec<[Px; 16]> = Vec::new();
    let mut cur = img.to_vec();
    let mut n = size;
    loop {
        let b = n.div_ceil(4);
        levels.push(Level { bw: b, bh: b, at: blocks.len(), w: n });
        for by in 0..b {
            for bx in 0..b {
                blocks.push(std::array::from_fn(|i| cur[(by * 4 + i / 4).min(n - 1) * n + (bx * 4 + i % 4).min(n - 1)].map(|v| v as i32)));
            }
        }
        if n == 1 {
            break;
        }
        cur = shrink(&cur, n, kind);
        n /= 2;
    }
    let nb = blocks.len();
    let mut ends = vec![End { inten: 0, c: [0; 3] }; nb];
    crate::par::chunks(&mut ends, |at, ch| {
        for (i, e) in ch.iter_mut().enumerate() {
            *e = fit(&blocks[at + i], &w);
        }
    });

    // endpoint codebook: groups of blocks with alike darkest and lightest colours
    let sw = w.map(|x| (x as f32).sqrt());
    let vec6 = |e: &End| -> [f32; 6] {
        let c = e.colours();
        std::array::from_fn(|i| c[if i < 3 { 0 } else { 3 }][i % 3] as f32 * sw[i % 3])
    };
    let mut uniq: HashMap<End, f32> = HashMap::new();
    for e in &ends {
        *uniq.entry(*e).or_default() += 1.0;
    }
    let mut uniq: Vec<(End, f32)> = uniq.into_iter().collect();
    uniq.sort_by(|a, b| a.0.cmp(&b.0));
    let max_e = (nb / 12).clamp(16, 1024);
    let mut book: Vec<End> = if uniq.len() <= max_e {
        uniq.iter().map(|u| u.0).collect()
    } else {
        let pts: Vec<([f32; 6], f32)> = uniq.iter().map(|(e, n)| (vec6(e), *n)).collect();
        let (cent, _) = cluster(&pts, max_e, 3);
        // back from the two colours to a base colour and a table
        cent.iter()
            .map(|c| {
                let half = (0..3).map(|k| (c[k + 3] - c[k]) / sw[k] / 2.0).fold(0.0f32, f32::max);
                let inten = (0..8).min_by(|&a, &b| (INTEN[a][3] as f32 - half).abs().total_cmp(&(INTEN[b][3] as f32 - half).abs())).unwrap();
                End { inten: inten as u8, c: std::array::from_fn(|k| ((c[k] + c[k + 3]) / 2.0 / sw[k] * 31.0 / 255.0).round().clamp(0.0, 31.0) as u8) }
            })
            .collect()
    };
    // neighbours in the book should look alike: small steps cost few bits
    book.sort();
    book.dedup();
    chain(&mut book, |a, b| (0..3).map(|k| (a.c[k] as i32 - b.c[k] as i32).abs()).sum::<i32>() + 2 * (a.inten as i32 - b.inten as i32).abs());
    let bvec: Vec<[f32; 6]> = book.iter().map(vec6).collect();
    let bcol: Vec<[Px; 4]> = book.iter().map(|e| e.colours()).collect();

    // each block picks the entry with the smallest true error among the nearest few
    let mut pick: Vec<(u32, i64)> = vec![(0, 0); nb];
    crate::par::chunks(&mut pick, |at, ch| {
        let mut near = Vec::new();
        for (i, p) in ch.iter_mut().enumerate() {
            nearest_n(&bvec, &vec6(&ends[at + i]), 12, &mut near);
            *p = near.iter().map(|&(_, j)| (j, select(&blocks[at + i], &bcol[j as usize], &w).1)).min_by_key(|x| (x.1, x.0)).unwrap();
        }
    });
    // reuse the left / upper / upper-left block's entry when that is nearly as good
    let slack = |e: i64| e + e / 8 + 48 * (w[0] + w[1] + w[2]) as i64;
    for l in &levels {
        for y in 0..l.bh {
            for x in 0..l.bw {
                let i = l.at + y * l.bw + x;
                let cand = [(x > 0).then(|| i - 1), (y > 0).then(|| i - l.bw), (x > 0 && y > 0).then(|| i - l.bw - 1)];
                let mut best: Option<(u32, i64)> = None;
                for c in cand.into_iter().flatten() {
                    let e = pick[c].0;
                    let x = if e == pick[i].0 { pick[i].1 } else { select(&blocks[i], &bcol[e as usize], &w).1 };
                    if x <= slack(pick[i].1) && best.is_none_or(|b| x < b.1) {
                        best = Some((e, x));
                    }
                }
                if let Some((e, _)) = best {
                    pick[i].0 = e;
                }
            }
        }
    }

    // selector codebook
    let mut sel: Vec<[u8; 16]> = vec![[0; 16]; nb];
    crate::par::chunks(&mut sel, |at, ch| {
        for (i, s) in ch.iter_mut().enumerate() {
            *s = select(&blocks[at + i], &bcol[pick[at + i].0 as usize], &w).0;
        }
    });
    let mut us: HashMap<[u8; 16], f32> = HashMap::new();
    for (i, s) in sel.iter().enumerate() {
        // errors matter more where the block's colours are far apart
        *us.entry(*s).or_default() += (INTEN[book[pick[i].0 as usize].inten as usize][3] as f32 / 8.0).powi(2);
    }
    let mut us: Vec<([u8; 16], f32)> = us.into_iter().collect();
    us.sort_by(|a, b| a.0.cmp(&b.0));
    let max_s = (nb / 8).clamp(16, 2048);
    let mut sbook: Vec<[u8; 16]> = if us.len() <= max_s {
        us.iter().map(|u| u.0).collect()
    } else {
        let pts: Vec<([f32; 16], f32)> = us.iter().map(|(s, n)| (s.map(|v| v as f32), *n)).collect();
        let (cent, _) = cluster(&pts, max_s, 2);
        cent.iter().map(|c| c.map(|v| v.round().clamp(0.0, 3.0) as u8)).collect()
    };
    sbook.sort();
    sbook.dedup();
    let bytes = |s: &[u8; 16]| -> [u8; 4] { std::array::from_fn(|j| s[j * 4] | s[j * 4 + 1] << 2 | s[j * 4 + 2] << 4 | s[j * 4 + 3] << 6) };
    chain(&mut sbook, |a, b| {
        let (a, b) = (bytes(a), bytes(b));
        (0..4).map(|k| if a[k] == b[k] { 0 } else { 8 + (a[k] ^ b[k]).count_ones() as i32 }).sum()
    });
    let svec: Vec<[f32; 16]> = sbook.iter().map(|s| s.map(|v| v as f32)).collect();
    let serr = |i: usize, s: usize| -> i64 {
        let c = &bcol[pick[i].0 as usize];
        (0..16).map(|k| err(&blocks[i][k], &c[sbook[s][k] as usize], &w) as i64).sum()
    };
    let mut spick: Vec<(u32, i64)> = vec![(0, 0); nb];
    crate::par::chunks(&mut spick, |at, ch| {
        let mut near = Vec::new();
        for (i, p) in ch.iter_mut().enumerate() {
            nearest_n(&svec, &sel[at + i].map(|v| v as f32), 8, &mut near);
            *p = near.iter().map(|&(_, j)| (j, serr(at + i, j as usize))).min_by_key(|x| (x.1, x.0)).unwrap();
        }
    });

    // slices: one list of symbols per level, counted first, then written
    const HIST: usize = 64;
    let (ne, ns) = (book.len(), sbook.len());
    enum Op {
        Pred(usize),
        PredRun(u32),
        Delta(usize),
        Sel(usize),
        Run(u32),
        Skip,
    }
    fn pack_run(ops: &mut [Op], run: &mut Vec<usize>) {
        if run.len() >= 3 {
            run.iter().for_each(|&i| ops[i] = Op::Skip);
            ops[run[0]] = Op::Run(run.len() as u32);
        }
        run.clear();
    }
    let mut slices: Vec<Vec<Op>> = Vec::new();
    for l in &levels {
        let mut ops = Vec::new();
        let e = |x: usize, y: usize| pick[l.at + y * l.bw + x].0;
        let pred = |x: usize, y: usize| -> usize {
            if x >= l.bw || y >= l.bh {
                return 3;
            }
            let v = e(x, y);
            if x > 0 && e(x - 1, y) == v {
                0
            } else if y > 0 && e(x, y - 1) == v {
                1
            } else if x > 0 && y > 0 && e(x - 1, y - 1) == v {
                2
            } else {
                3
            }
        };
        let group = |g: usize| {
            let gw = l.bw.div_ceil(2);
            let (x, y) = (g % gw * 2, g / gw * 2);
            pred(x, y) | pred(x + 1, y) << 2 | pred(x, y + 1) << 4 | pred(x + 1, y + 1) << 6
        };
        let groups = l.bw.div_ceil(2) * l.bh.div_ceil(2);
        let (mut g, mut skip, mut last) = (0, 0u32, 0usize);
        let mut prev = 0usize;
        let mut hist = [0u32; HIST];
        let mut rover = HIST / 2;
        // where the current run of "same selector as before" sits; its length goes to the front
        let mut run: Vec<usize> = Vec::new();
        for y in 0..l.bh {
            for x in 0..l.bw {
                if x % 2 == 0 && y % 2 == 0 {
                    if skip > 0 {
                        skip -= 1;
                    } else {
                        let v = group(g);
                        let same = if v == last { (g..groups).take_while(|&h| group(h) == last).count() as u32 } else { 0 };
                        if same >= 3 {
                            ops.push(Op::PredRun(same - 3));
                            skip = same - 1;
                        } else {
                            ops.push(Op::Pred(v));
                            last = v;
                        }
                    }
                    g += 1;
                }
                let v = e(x, y) as usize;
                if pred(x, y) == 3 {
                    ops.push(Op::Delta((v + ne - prev) % ne));
                }
                prev = v;
                let i = l.at + y * l.bw + x;
                // a recently used selector that is nearly as good costs far fewer bits
                let limit = slack(spick[i].1);
                let mut s = (spick[i].0, None::<usize>, i64::MAX);
                for (h, &c) in hist.iter().enumerate() {
                    let er = serr(i, c as usize) + (h as i64) * 6;
                    if er <= limit && er < s.2 {
                        s = (c, Some(h), er);
                    }
                }
                match s.1 {
                    Some(0) => {
                        run.push(ops.len());
                        ops.push(Op::Sel(ns));
                    }
                    o => {
                        pack_run(&mut ops, &mut run);
                        if let Some(h) = o {
                            ops.push(Op::Sel(ns + h));
                            hist.swap(h / 2, h);
                        } else {
                            ops.push(Op::Sel(s.0 as usize));
                            hist[rover] = s.0;
                            rover = if rover + 1 == HIST { HIST / 2 } else { rover + 1 };
                        }
                    }
                }
            }
        }
        pack_run(&mut ops, &mut run);
        slices.push(ops);
    }
    let (mut fp, mut fd, mut fs, mut fr) = (vec![0u32; 257], vec![0u32; ne], vec![0u32; ns + HIST + 1], vec![0u32; 64]);
    for o in slices.iter().flatten() {
        match o {
            Op::Pred(v) => fp[*v] += 1,
            Op::PredRun(_) => fp[256] += 1,
            Op::Delta(v) => fd[*v] += 1,
            Op::Sel(v) => fs[*v] += 1,
            Op::Skip => {}
            Op::Run(n) => {
                fs[ns + HIST] += 1;
                fr[(*n as usize - 3).min(63)] += 1;
            }
        }
    }
    let (hp, hd, hs, hr) = (Huff::new(&fp, 16), Huff::new(&fd, 16), Huff::new(&fs, 16), Huff::new(&fr, 16));
    let mut t = Bits::default();
    for h in [&hp, &hd, &hs, &hr] {
        h.write(&mut t);
    }
    t.put(HIST as u32, 13);
    let tables = t.done();
    let data: Vec<Vec<u8>> = slices
        .iter()
        .map(|ops| {
            let mut b = Bits::default();
            for o in ops {
                match o {
                    Op::Pred(v) => hp.put(&mut b, *v),
                    Op::PredRun(n) => {
                        hp.put(&mut b, 256);
                        b.vlc(*n, 4);
                    }
                    Op::Delta(v) => hd.put(&mut b, *v),
                    Op::Sel(v) => hs.put(&mut b, *v),
                    Op::Skip => {}
                    Op::Run(n) => {
                        hs.put(&mut b, ns + HIST);
                        let r = n - 3;
                        hr.put(&mut b, (r as usize).min(63));
                        if r >= 63 {
                            b.vlc(r, 7);
                        }
                    }
                }
            }
            b.done()
        })
        .collect();

    // codebooks
    let endpoints = {
        let which = |p: u8| if p <= 9 { 0 } else if p <= 21 { 1 } else { 2 };
        let mut syms = Vec::new();
        let (mut pc, mut pi) = ([16u8; 3], 0u8);
        let mut f = vec![vec![0u32; 32]; 3];
        f.push(vec![0u32; 8]);
        for e in &book {
            syms.push((3, ((e.inten + 8 - pi) & 7) as usize));
            pi = e.inten;
            for k in 0..3 {
                syms.push((which(pc[k]), ((e.c[k] + 32 - pc[k]) & 31) as usize));
                pc[k] = e.c[k];
            }
        }
        for (t, s) in &syms {
            f[*t][*s] += 1;
        }
        let h: Vec<Huff> = f.iter().map(|f| Huff::new(f, 16)).collect();
        let mut b = Bits::default();
        h.iter().for_each(|h| h.write(&mut b));
        b.put(0, 1); // colour, not grey
        syms.iter().for_each(|(t, s)| h[*t].put(&mut b, *s));
        b.done()
    };
    let selectors = {
        let raw: Vec<[u8; 4]> = sbook.iter().map(bytes).collect();
        let mut f = vec![0u32; 256];
        for p in raw.windows(2) {
            (0..4).for_each(|k| f[(p[0][k] ^ p[1][k]) as usize] += 1);
        }
        let h = Huff::new(&f, 16);
        let mut b = Bits::default();
        b.put(0, 3); // own codebook, not hybrid, not raw
        h.write(&mut b);
        raw[0].iter().for_each(|&x| b.put(x as u32, 8));
        for p in raw.windows(2) {
            (0..4).for_each(|k| h.put(&mut b, (p[0][k] ^ p[1][k]) as usize));
        }
        b.done()
    };
    container(&levels, size, kind, ne, ns, &endpoints, &selectors, &tables, &data)
}

/// Order a list so that each entry is followed by a close one (greedy).
fn chain<T: Copy>(v: &mut [T], cost: impl Fn(&T, &T) -> i32) {
    for i in 1..v.len() {
        let last = v[i - 1];
        let mut b = (i32::MAX, i);
        for (j, x) in v.iter().enumerate().skip(i) {
            let c = cost(&last, x);
            if c < b.0 {
                b = (c, j);
                if c <= 1 {
                    break;
                }
            }
        }
        v.swap(i, b.1);
    }
}

#[allow(clippy::too_many_arguments)]
fn container(levels: &[Level], size: usize, kind: Map, ne: usize, ns: usize, endpoints: &[u8], selectors: &[u8], tables: &[u8], data: &[Vec<u8>]) -> Vec<u8> {
    let nl = levels.len();
    let mut o: Vec<u8> = vec![0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, 0x0D, 0x0A, 0x1A, 0x0A];
    let u32s = |o: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|x| o.extend_from_slice(&x.to_le_bytes()));
    // format from the descriptor, 2D, no layers, one face, BasisLZ
    u32s(&mut o, &[0, 1, size as u32, size as u32, 0, 0, 1, nl as u32, 1]);
    let dfd_at = 80 + 24 * nl;
    let mut kv = Vec::new();
    let mut add = |k: &str, v: &str| {
        kv.extend_from_slice(&((k.len() + v.len() + 2) as u32).to_le_bytes());
        kv.extend_from_slice(k.as_bytes());
        kv.push(0);
        kv.extend_from_slice(v.as_bytes());
        kv.push(0);
        while kv.len() % 4 != 0 {
            kv.push(0);
        }
    };
    add("KTXorientation", "rd");
    add("KTXwriter", concat!("meshora ", env!("CARGO_PKG_VERSION")));
    let kv_at = dfd_at + 44;
    let gd_at = (kv_at + kv.len()).next_multiple_of(8);
    let gd_len = 20 + 20 * nl + endpoints.len() + selectors.len() + tables.len();
    u32s(&mut o, &[dfd_at as u32, 44, kv_at as u32, kv.len() as u32]);
    o.extend_from_slice(&(gd_at as u64).to_le_bytes());
    o.extend_from_slice(&(gd_len as u64).to_le_bytes());
    // levels are stored smallest first
    let mut at = gd_at + gd_len;
    let mut offs = vec![0usize; nl];
    for i in (0..nl).rev() {
        offs[i] = at;
        at += data[i].len();
    }
    for i in 0..nl {
        for v in [offs[i], data[i].len(), 0] {
            o.extend_from_slice(&(v as u64).to_le_bytes());
        }
    }
    // data format descriptor: ETC1S, BT.709, sRGB or linear, 4 x 4 blocks, one RGB sample
    let transfer = if kind == Map::Color { 2 } else { 1 };
    u32s(&mut o, &[44, 0, 2 | 40 << 16, 163 | 1 << 8 | transfer << 16, 3 | 3 << 8, 0, 0, 63 << 16, 0, 0, u32::MAX]);
    o.extend_from_slice(&kv);
    o.resize(gd_at, 0);
    o.extend_from_slice(&(ne as u16).to_le_bytes());
    o.extend_from_slice(&(ns as u16).to_le_bytes());
    u32s(&mut o, &[endpoints.len() as u32, selectors.len() as u32, tables.len() as u32, 0]);
    for d in data {
        u32s(&mut o, &[0, 0, d.len() as u32, 0, 0]);
    }
    for p in [endpoints, selectors, tables] {
        o.extend_from_slice(p);
    }
    for d in data.iter().rev() {
        o.extend_from_slice(d);
    }
    debug_assert_eq!(levels[0].w, size);
    o
}

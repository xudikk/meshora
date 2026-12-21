//! Tiny data-parallel helper: splits a buffer into chunks and fills them on threads.
//! On WebAssembly (no threads) it runs inline.

/// Call `f(first_index, chunk)` for chunks of `data`, in parallel where threads exist.
pub fn chunks<T: Send>(data: &mut [T], f: impl Fn(usize, &mut [T]) + Sync) {
    #[cfg(target_arch = "wasm32")]
    {
        f(0, data);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).min(16);
        let per = data.len().div_ceil(threads).max(1);
        let f = &f;
        std::thread::scope(|sc| {
            for (ci, ch) in data.chunks_mut(per).enumerate() {
                sc.spawn(move || f(ci * per, ch));
            }
        });
    }
}

/// Like `chunks`, but hands out `per` items at a time to whichever thread is free
/// (for uneven work such as mesh regions).
pub fn chunks_n<T: Send>(data: &mut [T], per: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = per;
        f(0, data);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).min(16);
        let per = per.max(1);
        let items: Vec<(usize, &mut [T])> = data.chunks_mut(per).enumerate().map(|(i, c)| (i * per, c)).collect();
        let queue = std::sync::Mutex::new(items.into_iter());
        let f = &f;
        let queue = &queue;
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(move || loop {
                    let next = queue.lock().unwrap().next();
                    match next {
                        Some((i, c)) => f(i, c),
                        None => break,
                    }
                });
            }
        });
    }
}

/// Stopwatch that also compiles on WebAssembly (where it always reads 0).
pub struct Tick {
    #[cfg(not(target_arch = "wasm32"))]
    t: std::time::Instant,
}

impl Tick {
    pub fn now() -> Tick {
        Tick {
            #[cfg(not(target_arch = "wasm32"))]
            t: std::time::Instant::now(),
        }
    }
    /// milliseconds since `now()`
    pub fn ms(&self) -> f64 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.t.elapsed().as_secs_f64() * 1000.0
        }
        #[cfg(target_arch = "wasm32")]
        {
            0.0
        }
    }
}

/// Fast hasher for integer keys (grid cells, welded positions). Not for untrusted keys.
#[derive(Default, Clone, Copy)]
pub struct Fx(u64);

impl std::hash::Hasher for Fx {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            self.write_u64(u64::from_le_bytes(b));
        }
    }
    #[inline]
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    #[inline]
    fn write_i64(&mut self, x: i64) {
        self.write_u64(x as u64);
    }
    #[inline]
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        // spread the high bits down (hashbrown takes the top 7 bits as a tag)
        self.0 ^ (self.0 >> 29)
    }
}

pub type FastMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<Fx>>;
pub type FastSet<K> = std::collections::HashSet<K, std::hash::BuildHasherDefault<Fx>>;

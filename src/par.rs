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

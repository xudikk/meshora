//! Small on-disk cache for slow, repeatable work (material textures and their JPEG/PNG
//! files). An agent usually builds the same model several times while fixing it; with
//! the cache only the first build pays for the textures. Off when MESHORA_NO_CACHE is
//! set. On WebAssembly the host hands in a store (`set_hooks`; the npm package uses the
//! same folder), else entries stay in memory. Lives in MESHORA_CACHE, else the user cache folder.

/// FNV-1a over bytes, then mixed: stable across runs and platforms.
pub fn key(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for b in p.iter() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^ (h >> 29)
}

#[cfg(not(target_arch = "wasm32"))]
fn dir() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    if std::env::var_os("MESHORA_NO_CACHE").is_some() {
        return None;
    }
    let base = if let Some(d) = std::env::var_os("MESHORA_CACHE") {
        PathBuf::from(d)
    } else if let Some(d) = std::env::var_os("XDG_CACHE_HOME") {
        PathBuf::from(d).join("meshora")
    } else if let Some(d) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(d).join("meshora").join("cache")
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".cache").join("meshora")
    };
    Some(base.join(env!("CARGO_PKG_VERSION")))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn get(ns: &str, k: u64) -> Option<Vec<u8>> {
    std::fs::read(dir()?.join(format!("{ns}-{k:016x}"))).ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn put(ns: &str, k: u64, data: &[u8]) {
    let Some(d) = dir() else { return };
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let tmp = d.join(format!(".{ns}-{k:016x}-{}", std::process::id()));
    if std::fs::write(&tmp, data).is_ok() {
        let _ = std::fs::rename(&tmp, d.join(format!("{ns}-{k:016x}")));
    }
    // keep the folder small: past 400 files, drop the oldest half
    if let Ok(rd) = std::fs::read_dir(&d) {
        let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = rd.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        if files.len() > 400 {
            files.sort();
            for (_, p) in files.iter().take(files.len() / 2) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Where a host without a file system (WebAssembly) keeps cache entries: read and write
/// by file name (`tex-<hex>`); the npm package stores them in the same folder as the
/// native program.
pub struct Hooks {
    pub get: fn(&str) -> Option<Vec<u8>>,
    pub put: fn(&str, &[u8]),
}

#[cfg(target_arch = "wasm32")]
static HOOKS: std::sync::OnceLock<Hooks> = std::sync::OnceLock::new();

/// Install the host's cache (first call wins). Without it WebAssembly keeps entries in
/// memory for the life of the module.
pub fn set_hooks(h: Hooks) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = HOOKS.set(h);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = h;
    }
}

#[cfg(target_arch = "wasm32")]
fn mem() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>> {
    static M: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>> = std::sync::OnceLock::new();
    M.get_or_init(Default::default)
}

#[cfg(target_arch = "wasm32")]
pub fn get(ns: &str, k: u64) -> Option<Vec<u8>> {
    let name = format!("{ns}-{k:016x}");
    if let Some(b) = mem().lock().ok()?.get(&name) {
        return Some(b.clone());
    }
    let b = (HOOKS.get()?.get)(&name)?;
    remember(name, &b);
    Some(b)
}

#[cfg(target_arch = "wasm32")]
fn remember(name: String, b: &[u8]) {
    if let Ok(mut m) = mem().lock() {
        // keep memory bounded: about 64 MB of textures and images
        let total: usize = m.values().map(|v| v.len()).sum();
        if total + b.len() > 64 << 20 {
            m.clear();
        }
        m.insert(name, b.to_vec());
    }
}

#[cfg(target_arch = "wasm32")]
pub fn put(ns: &str, k: u64, data: &[u8]) {
    let name = format!("{ns}-{k:016x}");
    if let Some(h) = HOOKS.get() {
        (h.put)(&name, data);
    }
    remember(name, data);
}

/// Cached result of `make`, stored under `ns` and `k`.
pub fn bytes(ns: &str, k: u64, make: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
    if let Some(b) = get(ns, k) {
        return b;
    }
    let b = make();
    put(ns, k, &b);
    b
}

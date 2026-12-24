'use strict';
// Meshora for Node.js: build(script, {preview, view, profile, ktx2, lods, pose}) -> {ok, report, info, glb, lods, png}
const fs = require('fs');
const os = require('os');
const path = require('path');

// Texture and image cache, shared with the native program: the same folder and file names
// (MESHORA_CACHE, else the user cache folder, one subfolder per version). Off with
// MESHORA_NO_CACHE. Repeat builds of a model skip making its textures again.
function cacheDir() {
  if (process.env.MESHORA_NO_CACHE) return null;
  let base;
  if (process.env.MESHORA_CACHE) base = process.env.MESHORA_CACHE;
  else if (process.env.XDG_CACHE_HOME) base = path.join(process.env.XDG_CACHE_HOME, 'meshora');
  else if (process.env.LOCALAPPDATA) base = path.join(process.env.LOCALAPPDATA, 'meshora', 'cache');
  else base = path.join(os.homedir(), '.cache', 'meshora');
  return path.join(base, require('./package.json').version);
}
const CACHE = cacheDir();
globalThis.__meshoraCacheGet = (name) => {
  if (!CACHE) return undefined;
  try { return new Uint8Array(fs.readFileSync(path.join(CACHE, name))); } catch (e) { return undefined; }
};
globalThis.__meshoraCachePut = (name, data) => {
  if (!CACHE) return;
  try {
    fs.mkdirSync(CACHE, { recursive: true });
    const tmp = path.join(CACHE, '.' + name + '-' + process.pid);
    fs.writeFileSync(tmp, data);
    fs.renameSync(tmp, path.join(CACHE, name));
    // keep the folder small: past 400 files, drop the oldest half
    const files = fs.readdirSync(CACHE);
    if (files.length > 400) {
      const st = files.map((f) => { try { return [fs.statSync(path.join(CACHE, f)).mtimeMs, f]; } catch (e) { return [0, f]; } }).sort((a, b) => a[0] - b[0]);
      for (const [, f] of st.slice(0, st.length >> 1)) { try { fs.unlinkSync(path.join(CACHE, f)); } catch (e) { /* gone */ } }
    }
  } catch (e) { /* a cache that cannot be written is only slower */ }
};

// Procedural textures on several threads: WebAssembly here runs on one thread, so the
// pixel rows of a big texture are shared out to worker threads (each with its own copy
// of the module) and collected in shared memory. MESHORA_THREADS=1 turns this off.
let pool = null;
function workers() {
  if (pool) return pool;
  const { Worker } = require('worker_threads');
  const want = Number(process.env.MESHORA_THREADS) || Math.min(8, (os.availableParallelism ? os.availableParallelism() : os.cpus().length));
  pool = [];
  for (let i = 0; i < want - 1 && want > 1; i++) {
    const w = new Worker(path.join(__dirname, 'worker.js'));
    w.unref();
    pool.push(w);
  }
  return pool;
}
globalThis.__meshoraSample = (spec, n) => {
  const ws = workers();
  if (ws.length === 0) return undefined;
  const sab = new SharedArrayBuffer(n * n * 7 * 8);
  const ctr = new Int32Array(new SharedArrayBuffer(8));
  // bands of 32 rows, handed round the workers; this thread waits for all of them
  const bands = [];
  for (let y = 0; y < n; y += 32) bands.push([y, Math.min(n, y + 32)]);
  bands.forEach(([y0, y1], i) => ws[i % ws.length].postMessage({ spec, n, y0, y1, sab, ctr: ctr.buffer }));
  const deadline = Date.now() + 60000;
  let done;
  while ((done = Atomics.load(ctr, 0)) < bands.length) {
    if (Atomics.wait(ctr, 0, done, Math.max(1, deadline - Date.now())) === 'timed-out' && Date.now() >= deadline) return undefined;
  }
  if (Atomics.load(ctr, 1) !== 0) return undefined;
  return new Float64Array(sab);
};

const wasm = require('./pkg/meshora_wasm.js');
wasm.use_host_cache();
wasm.use_host_threads();
// start the workers now: they load while the first script runs (unref'd, so they never
// keep the process alive)
try { workers(); } catch (e) { pool = []; }

const SETS = ['leather', 'fabric', 'wood', 'planks', 'metal', 'painted', 'concrete', 'marble', 'brick', 'tiles', 'plastic', 'rubber'];
const RAW = 'https://raw.githubusercontent.com/xudikk/meshora/main/textures/';

/** Folders searched for the photo texture library, first match wins. */
function textureDirs() {
  const d = [];
  if (process.env.MESHORA_TEXTURES) d.push(process.env.MESHORA_TEXTURES);
  d.push(path.join(process.cwd(), 'textures'));
  d.push(path.join(os.homedir(), '.meshora', 'textures'));
  return d;
}

/** Load a texture library folder (manifest.json + <set>/color.jpg ...). Returns the set names. */
function loadTextures(dir) {
  const man = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8'));
  const done = [];
  for (const [name, e] of Object.entries(man)) {
    const f = (n) => { const p = path.join(dir, name, n); return fs.existsSync(p) ? fs.readFileSync(p) : undefined; };
    const color = f('color.jpg'), normal = f('normal.jpg');
    if (!color || !normal) continue;
    wasm.add_photo(name, Number(e.size) || 1, color, normal, f('rough.jpg'), f('ao.jpg'));
    done.push(name);
  }
  return done;
}

let loaded = null;
function autoload() {
  if (loaded) return loaded;
  loaded = [];
  for (const d of textureDirs()) {
    if (fs.existsSync(path.join(d, 'manifest.json'))) {
      try { loaded = loadTextures(d); } catch (e) { loaded = []; }
      break;
    }
  }
  return loaded;
}

/** Download the CC0 photo library (about 35 MB) from the Meshora repository. */
async function downloadTextures(dir = path.join(os.homedir(), '.meshora', 'textures'), log = () => {}) {
  fs.mkdirSync(dir, { recursive: true });
  const get = async (rel) => { const r = await fetch(RAW + rel); if (!r.ok) throw new Error(rel + ': HTTP ' + r.status); return Buffer.from(await r.arrayBuffer()); };
  const man = JSON.parse((await get('manifest.json')).toString('utf8'));
  for (const name of Object.keys(man)) {
    fs.mkdirSync(path.join(dir, name), { recursive: true });
    for (const f of ['color.jpg', 'normal.jpg', 'rough.jpg', 'ao.jpg']) {
      try { fs.writeFileSync(path.join(dir, name, f), await get(name + '/' + f)); } catch (e) { if (f === 'color.jpg' || f === 'normal.jpg') throw e; }
    }
    log(name);
  }
  fs.writeFileSync(path.join(dir, 'manifest.json'), JSON.stringify(man, null, 1));
  try { fs.writeFileSync(path.join(dir, 'CREDITS.md'), await get('CREDITS.md')); } catch (e) { /* optional */ }
  loaded = null;
  return dir;
}

function build(script, opts = {}) {
  if (opts.textures !== false) autoload();
  const o = wasm.build_with(String(script), !!opts.preview, opts.view || null, opts.profile || null, opts.ktx2 == null ? null : !!opts.ktx2, opts.lods == null ? null : Number(opts.lods), opts.pose || null);
  const out = {
    ok: o.ok,
    report: o.report,
    info: JSON.parse(o.json),
    glb: Buffer.from(o.glb),
    png: o.png.length ? Buffer.from(o.png) : null,
    lods: [],
  };
  for (let i = 0; i < o.lod_count; i++) out.lods.push({ name: out.info.lods[i].name, glb: Buffer.from(o.lod(i)) });
  o.free();
  if (out.ok && opts.svg) out.svg = wasm.cad(String(script), 'svg');
  if (out.ok && opts.step) out.step = wasm.cad(String(script), 'step');
  if (out.ok && opts.stl) out.stl = Buffer.from(wasm.print_file(String(script), 'stl'));
  if (out.ok && opts['3mf']) out['3mf'] = Buffer.from(wasm.print_file(String(script), '3mf'));
  return out;
}

/** Ready models: library() lists them, library('car_sedan') returns that script (or null). */
function library(name) {
  return name ? wasm.library_script(String(name)) || null : wasm.library_list();
}

module.exports = { build, reference: wasm.reference, cheatsheet: wasm.cheatsheet, library, loadTextures, downloadTextures, textureDirs, SETS };

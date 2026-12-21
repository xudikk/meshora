'use strict';
// Meshora for Node.js: build(script, {preview, view}) -> {ok, report, info, glb, png}
const fs = require('fs');
const os = require('os');
const path = require('path');
const wasm = require('./pkg/meshora_wasm.js');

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
  const o = wasm.build(String(script), !!opts.preview, opts.view || null);
  const out = {
    ok: o.ok,
    report: o.report,
    info: JSON.parse(o.json),
    glb: Buffer.from(o.glb),
    png: o.png.length ? Buffer.from(o.png) : null,
  };
  o.free();
  if (out.ok && opts.svg) out.svg = wasm.cad(String(script), 'svg');
  if (out.ok && opts.step) out.step = wasm.cad(String(script), 'step');
  if (out.ok && opts.stl) out.stl = Buffer.from(wasm.print_file(String(script), 'stl'));
  if (out.ok && opts['3mf']) out['3mf'] = Buffer.from(wasm.print_file(String(script), '3mf'));
  return out;
}

module.exports = { build, reference: wasm.reference, cheatsheet: wasm.cheatsheet, loadTextures, downloadTextures, textureDirs, SETS };

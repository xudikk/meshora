'use strict';
// Meshora for Node.js: build(script, {preview, view}) -> {ok, report, info, glb, png}
const wasm = require('./pkg/meshora_wasm.js');

function build(script, opts = {}) {
  const o = wasm.build(String(script), !!opts.preview, opts.view || null);
  const out = {
    ok: o.ok,
    report: o.report,
    info: JSON.parse(o.json),
    glb: Buffer.from(o.glb),
    png: o.png.length ? Buffer.from(o.png) : null,
  };
  o.free();
  return out;
}

module.exports = { build, reference: wasm.reference, cheatsheet: wasm.cheatsheet };

'use strict';
// Texture worker: makes procedural texture samples for a band of rows (see index.js).
const { parentPort } = require('worker_threads');
const wasm = require('./pkg/meshora_wasm.js');

parentPort.on('message', (j) => {
  let ok = 0;
  try {
    const v = wasm.sample_rows(j.spec, j.n, j.y0, j.y1);
    if (v.length === (j.y1 - j.y0) * j.n * 7) {
      new Float64Array(j.sab).set(v, j.y0 * j.n * 7);
      ok = 1;
    }
  } catch (e) { ok = 0; }
  const ctr = new Int32Array(j.ctr);
  if (!ok) Atomics.store(ctr, 1, 1);
  Atomics.add(ctr, 0, 1);
  Atomics.notify(ctr, 0);
});

#!/usr/bin/env node
'use strict';
// meshora build <file|-> [-o out.glb] [--preview out.png] [--view iso] [--json]
// meshora docs [--short]
// meshora library [name]
// meshora mcp          (MCP server on stdio: tools `meshora` and `meshora_docs`)
const fs = require('fs');
const path = require('path');
const { build, reference, cheatsheet, downloadTextures, textureDirs, library } = require('./index.js');

function usage() {
  console.error('usage:\n  meshora build <script.meshora | -> [-o out.glb] [--preview out.png] [--view iso|front|side|back|top|grid] [--svg out.svg] [--step out.step] [--stl out.stl] [--3mf out.3mf] [--web] [--phone] [--ktx2] [--lod N] [--pose open:0.5] [--json]\n    --phone: near, mid and far copies in one go (out.glb, out.mid.glb, out.far.glb); --ktx2: textures stay compressed in graphics memory; --pose: show moving parts in this pose in the preview\n  meshora library [name] [-o file.meshora]   ready models: list, or the script of one\n  meshora docs [--short]\n  meshora textures [download]   photo texture library (CC0 scans)\n  meshora mcp');
  process.exit(2);
}

function readScript(p) {
  return p === '-' ? fs.readFileSync(0, 'utf8') : fs.readFileSync(p, 'utf8');
}

function saveLods(out, r) {
  return r.lods.map((l) => {
    const p = out.replace(/\.glb$/, '') + '.' + l.name + '.glb';
    fs.writeFileSync(p, l.glb);
    return p;
  });
}

function mcp() {
  const tools = [
    {
      name: 'meshora',
      description: 'Build a 3D model from a Meshora script. Returns a short report (size, triangles, warnings, or the error line) and a PNG preview. Give `save` to write the .glb file.\n\n' + cheatsheet(),
      inputSchema: { type: 'object', properties: {
        script: { type: 'string' },
        save: { type: 'string', description: 'path of the .glb to write; omit to only preview' },
        view: { type: 'string', enum: ['iso', 'front', 'side', 'back', 'top', 'grid'], description: 'camera, default iso' },
        image: { type: 'boolean', description: 'return the PNG preview, default true' },
        profile: { type: 'string', enum: ['full', 'web', 'phone', 'phone-web'], description: 'web: smaller file for three.js (needs MeshoptDecoder); phone: also saves name.mid.glb and name.far.glb, few draw calls (phone-web: the same for three.js); full: any viewer (default)' },
        pose: { type: 'string', description: 'show moving parts (.hinge, .slide, .spin) in this pose in the image: clip name and 0 to 1, e.g. open or open:0.5,spin:0.1; the .glb keeps the closed pose and its clips' },
        ktx2: { type: 'boolean', description: 'KTX2 textures: 3 to 8 times less graphics memory (three.js needs KTX2Loader)' },
        lods: { type: 'integer', minimum: 0, maximum: 3, description: 'also save this many lower-detail copies' },
      }, required: ['script'] },
    },
    { name: 'meshora_docs', description: 'Full Meshora reference: every shape, method, material option and modeling tips.', inputSchema: { type: 'object', properties: {} } },
    { name: 'meshora_library', description: 'Ready scripts (furniture, cars, trees, buildings, street, shop, electronics): without a name lists them, with a name returns that script to build as it is or to change. Look here before modeling a common object from nothing.', inputSchema: { type: 'object', properties: { name: { type: 'string' } } } },
  ];
  const send = (m) => process.stdout.write(JSON.stringify(m) + '\n');
  const text = (t, isError) => ({ content: [{ type: 'text', text: t }], isError });
  const call = (name, a = {}) => {
    if (name === 'meshora_docs') return text(reference(), false);
    if (name === 'meshora_library') { const s = library(a.name); return s ? text(s, false) : text(`no ready model '${a.name}'; call without a name for the list`, true); }
    if (name !== 'meshora') return text('unknown tool ' + name, true);
    const r = build(a.script || '', { preview: a.image !== false, view: a.view || 'iso', profile: a.profile, ktx2: a.ktx2, lods: a.lods, pose: a.pose });
    if (!r.ok) return text(r.report, true);
    let report = r.report;
    if (a.save) {
      const p = a.save.endsWith('.glb') ? a.save : a.save + '.glb';
      try { fs.writeFileSync(p, r.glb); saveLods(p, r); report += 'saved ' + path.resolve(p) + '\n'; }
      catch (e) { return text(report + 'error: cannot write ' + p + ': ' + e.message, true); }
    }
    const content = [{ type: 'text', text: report }];
    if (r.png) content.push({ type: 'image', mimeType: 'image/png', data: r.png.toString('base64') });
    return { content, isError: false };
  };
  let buf = '';
  process.stdin.setEncoding('utf8');
  process.stdin.on('data', (chunk) => {
    buf += chunk;
    let i;
    while ((i = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, i).trim();
      buf = buf.slice(i + 1);
      if (!line) continue;
      let msg;
      try { msg = JSON.parse(line); } catch { send({ jsonrpc: '2.0', id: null, error: { code: -32700, message: 'parse error' } }); continue; }
      const { id, method, params = {} } = msg;
      if (id === undefined || id === null) continue;
      if (method === 'initialize') send({ jsonrpc: '2.0', id, result: { protocolVersion: params.protocolVersion || '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'meshora', version: require('./package.json').version } } });
      else if (method === 'ping') send({ jsonrpc: '2.0', id, result: {} });
      else if (method === 'tools/list') send({ jsonrpc: '2.0', id, result: { tools } });
      else if (method === 'tools/call') send({ jsonrpc: '2.0', id, result: call(params.name, params.arguments) });
      else send({ jsonrpc: '2.0', id, error: { code: -32601, message: 'method not found: ' + method } });
    }
  });
}

const args = process.argv.slice(2);
const cmd = args[0];
if (!cmd) usage();
if (cmd === 'mcp') mcp();
else if (cmd === 'textures') {
  if (args[1] === 'download') {
    downloadTextures(args[2], (n) => console.log('got ' + n)).then((d) => console.log('photo textures in ' + d)).catch((e) => { console.error('download failed: ' + e.message); process.exit(1); });
  } else {
    const found = textureDirs().find((d) => fs.existsSync(path.join(d, 'manifest.json')));
    console.log(found ? 'photo texture library: ' + found : 'no photo texture library found (procedural patterns are used); get it with: npx meshora textures download');
  }
}
else if (cmd === 'library') {
  const o = args.indexOf('-o');
  const name = args[1] && !args[1].startsWith('-') ? args[1] : undefined;
  const s = library(name);
  if (!s) { console.error(`error: no ready model '${name}'; "meshora library" lists them`); process.exit(1); }
  if (name && o > 0 && args[o + 1]) { fs.writeFileSync(args[o + 1], s); console.log('wrote ' + args[o + 1]); } else process.stdout.write(s);
}
else if (cmd === 'docs') console.log(args.includes('--short') ? cheatsheet() : reference());
else if (cmd === 'build' || cmd === 'check') {
  let input, out, preview, svg, step, stl, tmf, view = 'iso', json = false, web = false, phone = false, ktx2, lods, pose;
  for (let i = 1; i < args.length; i++) {
    const a = args[i];
    if (a === '-o' || a === '--out') out = args[++i];
    else if (a === '--preview' || a === '-p') preview = args[++i];
    else if (a === '--view') view = args[++i];
    else if (a === '--svg') svg = args[++i];
    else if (a === '--step') step = args[++i];
    else if (a === '--stl') stl = args[++i];
    else if (a === '--3mf') tmf = args[++i];
    else if (a === '--png') preview = args[++i];
    else if (a === '--json') json = true;
    else if (a === '--web') web = true;
    else if (a === '--phone') phone = true;
    else if (a === '--ktx2') ktx2 = true;
    else if (a === '--pose') pose = args[++i];
    else if (a === '--lod') lods = Number(args[++i]);
    else if (a === '-' || !a.startsWith('-')) input = a;
    else usage();
  }
  if (!input) usage();
  const r = build(readScript(input), { preview: !!preview, view, svg: !!svg, step: !!step, stl: !!stl, '3mf': !!tmf, ktx2, lods, pose, profile: phone ? (web ? 'phone-web' : 'phone') : web ? 'web' : undefined });
  if (!r.ok) { console.log(json ? JSON.stringify(r.info) : r.report.trimEnd()); process.exit(1); }
  let copies = [];
  if (cmd === 'build') {
    out = out || (input === '-' ? 'model.glb' : input.replace(/\.[^./]+$/, '') + '.glb');
    fs.writeFileSync(out, r.glb);
    copies = saveLods(out, r);
    r.info.glb = out;
    if (preview) { fs.writeFileSync(preview, r.png); r.info.preview = preview; }
    if (svg) { fs.writeFileSync(svg, r.svg); r.info.svg = svg; }
    if (step) { fs.writeFileSync(step, r.step); r.info.step = step; }
    if (stl) { fs.writeFileSync(stl, r.stl); r.info.stl = stl; }
    if (tmf) { fs.writeFileSync(tmf, r['3mf']); r.info['3mf'] = tmf; }
  }
  if (json) console.log(JSON.stringify(r.info));
  else { process.stdout.write(r.report); if (cmd === 'build') console.log(['wrote ' + out].concat([...copies, preview, svg, step, stl, tmf].filter(Boolean).map((p) => 'wrote ' + p)).join('\n')); }
} else usage();

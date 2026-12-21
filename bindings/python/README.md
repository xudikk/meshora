# Meshora

**A 3D modeling engine for AI agents.** Write a short script, get a textured `.glb` model
(glTF 2.0, PBR materials) that drops straight into Godot, three.js, Blender or any game engine,
plus a PNG preview to check the result. One small Rust binary, no GPU, no Blender.

![Meshora: a short script becomes a textured 3D model. A sofa, barrel and crate, gear train, gaming PC, brick house and shield, all built with Meshora](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/hero.png)

```
oak   = wood(color: #b98a58)
steel = metal(color: #2a2a2c, rough: 0.4)
top   = box(1.2, 0.04, 0.7, round: 6mm).move(0, 0.74, 0).mat(oak)
leg   = box(0.04, 0.72, 0.04, round: 3mm).move(0.55, 0.36, 0.3).mat(steel)
legs  = leg.mirror(x).mirror(z)
export top, legs
```

```
meshora build table.meshora -o table.glb --preview table.png
```

## Why

AI agents are good at writing short, structured code and bad at driving a mouse. Meshora gives
them a small language built for that: plain function calls, meters, Y-up, one statement per line,
and error messages that point to the line and suggest the fix (`unknown method '.mov'. Did you mean 'move'?`).

## Features

- **Shapes:** box (with rounded edges), sphere, cylinder (rounded edges, frustum), cone, tube, torus,
  capsule, plane, wedge, prism, `extrude` of any 2D profile (with soft rounded edges), `lathe`
  (revolve), `sweep` (a profile along a 3D path, with twist and taper), `loft` (smooth skin through
  stacked sections) and `.subdivide()` smoothing. Paths from `spline`, `bezier` and `arc`.
  Soft goods: `cushion` pillows, `.bend`, `.taper`, `.wrinkle`; bars between points with `beam`/`rod`.
- **Moulded shapes:** `blend(seat, bolsters, stripe, r: 3cm)` melts basic shapes into one smooth
  surface with soft fillets where they touch, keeping each part's material with a clean border;
  `cut:` carves soft grooves and slots. Cushions, car bodies, handles and creatures stop looking
  like blocks stacked on blocks.
- **Text and details:** `text("SALE $99")` builds solid letters or flat decals from a built-in font
  (Latin with Uzbek o' g', Cyrillic, $ € № ©); `stitches(path)` lays thread along seams.
- **Placement:** move, rotate, scale, mirror, flip, linear `array`, `radial` copies, ground, center.
- **Booleans:** `a - b` cut, `a & b` intersect, `union(a, b)`, built on a BSP solid modeler.
- **Materials (the strong part):** 14 presets: wood (rings, pores, planks), leather, fabric weave,
  brushed metal, chrome, concrete, marble, brick, tiles, plastic, rubber, glass, neon.
  Each textured preset generates **tileable base color, ORM (occlusion / roughness / metallic) and
  normal maps** at real-world scale, with automatic box-projected UVs. With the CC0 photo library
  in `textures/` they use real scans instead, tinted to your colour. Every model also gets baked
  dirt in creases and lightly rubbed edges (vertex colour). Godot imports all of it as ready
  StandardMaterial3D, nothing to set up.
- **Preview renderer:** software PBR renderer with soft shadows, studio lighting and mipmapped
  textures (iso / front / side / back / top views or a 4-view grid).
- **For agents:** `meshora mcp` is an MCP server with just two tools: `meshora` (script in, report and
  preview out, `save` writes the .glb) and `meshora_docs`. The short language guide lives inside the
  tool description, so an agent can model after one call. Headless use: `meshora build - --json`
  reads the script from stdin and prints one JSON line. `llms.txt` is the short guide an agent
  reads first (about 730 tokens); `llms-full.txt` holds every option.
- **Light output:** JPEG textures, identical maps stored once, automatic circle and rounding
  resolution, booleans that only touch faces near the cut, no stored tangents (viewers compute them;
  `set tangents = on` adds them). Output passes the Khronos glTF validator with 0 errors.

| Example | Size | Triangles | Build |
|---|---|---|---|
| Gaming chair | 1.0 MB (0.1.0: 4.9 MB) | 15 820 (23 916) | 0.7 s (2.8 s) |
| Sofa | 0.8 MB (3.1 MB) | 11 776 | 0.4 s (1.5 s) |
| Desk with cut holes | 0.2 MB (0.7 MB) | 3 664 (12 124) | 0.5 s (1.1 s) |

An agent needs about 530 tokens (tool list plus one build) to make its first model, down from
about 2 250 with the five tools of 0.1.0.

![Material presets](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/materials.png)

![Sweep, loft, subdivision](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/shapes.png)

## Install

```
cargo install meshora      # Rust: native binary
pip install meshora        # Python: library + `meshora` command
npx meshora --help         # Node.js: WebAssembly build, nothing else to install
```

Until the first release reaches the registries: `cargo install --git https://github.com/xudikk/meshora`.
Prebuilt binaries for Linux, macOS and Windows are attached to each GitHub Release.

```python
import meshora
meshora.save(open("table.meshora").read(), "table.glb")
```

```js
const { build } = require('meshora');
require('fs').writeFileSync('table.glb', build(script).glb);
```

## Commands

```
meshora build <script.meshora> [-o out.glb] [--preview out.png] [--view iso|front|side|back|top|low] [--grid]
meshora check <script.meshora>          # stats, warnings or the first error
meshora render <model.glb|script> -o out.png
meshora docs                             # language reference
meshora materials                        # material presets
meshora mcp                              # MCP server on stdio
```

### Godot

Meshora models import into Godot 4 as regular `.glb` scenes with all PBR maps (base color,
roughness / metallic / occlusion, normal, emission). For a live workflow, copy
[`godot/addons/meshora`](godot/addons/meshora) into your project: `.meshora` scripts then import
like models and re-import when you edit them.

![The four example models rendered in Godot 4.3](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/godot.jpg)

### Use from Claude / other MCP clients

```json
{ "mcpServers": { "meshora": { "command": "meshora", "args": ["mcp"] } } }
```

Without installing anything: `"command": "npx", "args": ["-y", "meshora", "mcp"]`.

## Examples

`examples/` and `examples/library/` hold 20 ready scripts: furniture (gaming chair, sofa, desk,
table, bookshelf, bed, floor lamp), weapons (sword, axe, shield), buildings (house, watchtower,
street lantern), neon shop fittings (PC case, drinks fridge, display table, glass rack), props, curved shapes and a material sheet. Browse them in 3D on the
[documentation site](https://xudikk.github.io/meshora/).

![Example library](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/library.jpg)

| | |
|---|---|
| ![sofa](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/sofa.png) | ![desk](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/desk.png) |

JPEG encoding uses the `jpeg-encoder` crate, which is based in part on the work of the Independent JPEG Group.

## Status

Version 0.2, early. Spheres, cylinders, cones, tubes, capsules and lathe shapes get seamless
wrapped UVs; flat parts use world-scale box projection. Known limits: no general edge bevel on
arbitrary meshes (use `round:` on boxes, cylinders and extrusions, or `.subdivide()`), heavy booleans
with large spheres take close to a second. Planned: KTX2 textures, a WASM build.

## License

Free for any use, including commercial: dual-licensed under either of
[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Models you create with Meshora are entirely yours.

The built-in font is derived from Inter (SIL Open Font License 1.1, see
[src/font/OFL.txt](src/font/OFL.txt)). The photo textures in `textures/` are CC0 scans from [ambientCG](https://ambientcg.com)
(public domain, see [textures/CREDITS.md](textures/CREDITS.md)). Models also get baked dirt in
creases and near the floor, exported as vertex colour; `set dirt = 0` turns it off.

---

**O'zbekcha qisqacha:** Meshora AI agentlar uchun 3D modellash dvigateli. Qisqa skript yozasiz,
Godot'ga to'g'ridan-to'g'ri tushadigan teksturali GLB model va PNG ko'rinish olasiz.
Hamma uchun ochiq, tijoratda ham bepul ishlatish mumkin (MIT yoki Apache-2.0). Muallif: Xudoyberdi Egamberdiyev.

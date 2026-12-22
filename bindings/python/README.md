# Meshora

**A 3D modeling engine for AI agents.** Write a short script, get a textured `.glb` model
(glTF 2.0, PBR materials) that drops straight into Godot, three.js, Blender or any game engine,
plus a PNG preview to check the result. One small Rust binary, no GPU, no Blender.

<p align="center">
  <img src="https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/hero.png" alt="Meshora: a short script becomes a textured 3D model. A gaming chair, lounge sofa, standing desk, bookshelf, drinks cooler and gaming PC, all built with Meshora" width="100%" />
</p>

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
- **Moulded shapes:** `blend(seat, bolsters, stripe, r: 3cm)` melts closed shapes, lofts and sweeps included, into one smooth
  surface with soft fillets where they touch, keeping each part's material with a clean border;
  `cut:` carves soft grooves and slots. Cushions, car bodies, handles and creatures stop looking
  like blocks stacked on blocks.
- **Loops and your own shapes:** `wall = for i in 12: bag(i * 0.5, 0)` repeats a shape (counts,
  `2..8`, lists, `range()`, nested loops), and `bag(x, z, a: 0) = cushion(...).move(x, 0, z)` defines
  a reusable shape with parameters. Long lines continue on the next line when it starts with `.`,
  `+`, `-` or `&`. A 12-bag sandbag wall: 17 lines -> 9 lines, half the characters.
- **Mechanical parts:** involute `gear(teeth, m, thick, hole:, helix:)` (spur and helical),
  ISO metric `thread`, `bolt(8mm, 30mm, head: hex|socket)`, `nut(8mm, clear: 0.2mm)` and `washer`,
  plus `.fillet(r)` that rounds every edge of shapes, cuts and gears (hole rims, slot corners),
  and `.fillet(r, edges: top)` / `.chamfer(c, edges: [top, y])` for chosen edges only (the rest
  stay sharp).
  All of them are closed solids, ready for a slicer; `--step` writes cylinders, cones, spheres,
  tori, capsules, rounded boxes and rounded cylinders (their fillets included) as true curved CAD
  surfaces.
- **Self-check:** every build reports parts that float (with the move that makes them touch),
  parts in the same place, parts hidden inside others, a model below the floor and parts that are
  not closed solids. `meshora check` adds front, side, top and iso views in one image, so an agent
  sees and fixes mistakes without another try.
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
- **For agents:** `meshora mcp` is an MCP server with four tools: `meshora` (script in, report,
  self-check and preview out, `save` writes the .glb), `meshora_check` (problems plus a 4-view image),
  `meshora_library` (ready scripts) and `meshora_docs`. The short language guide lives inside the
  tool description, so an agent can model after one call. Headless use: `meshora build - --json`
  reads the script from stdin and prints one JSON line. `llms.txt` is the short guide an agent
  reads first; `llms-full.txt` holds every option.
- **Light output:** JPEG textures, identical maps stored once, automatic circle and rounding
  resolution, booleans that only touch faces near the cut, no stored tangents (viewers compute them;
  `set tangents = on` adds them), faces buried inside other parts removed. Output passes the
  Khronos glTF validator with 0 errors.
- **Compact geometry:** each part is simplified on its own before export: flat areas keep a few
  large triangles, curves keep what they need (at most about 0.8 mm of change on a 30 cm part).
  The gaming chair drops from 33,630 to 10,319 triangles and looks the same.
- **Separate, named parts:** every named shape, mirror side and array copy is its own mesh
  (`arm_l`, `arm_r`, `caster_1` ...) under a group node, ready to pick and edit in Godot or
  Blender. Exact copies are stored once and placed by their node, so five casters cost one.
- **Drawings and CAD:** `--svg` writes an A3 drawing (front, top, side and iso views, hidden lines
  removed, sizes in mm); `--step` writes a STEP assembly with one named solid per part for
  FreeCAD, Fusion 360, SolidWorks or Onshape. `--stl` and `--3mf` write 3D-printing files (millimeters,
  Z up, 3MF with one named object per part). Cuts and `union()` are robust booleans, so a part
  made with `-` is always one closed solid.
- **Web profile:** `--web` writes about half the size for three.js (16-bit geometry, meshopt
  compression, see-through glass); `--lod 2` adds two low-detail files; `--merge` makes one mesh
  so many copies render with one draw call per material. Godot keeps the full profile.

- **Phone profile:** `--phone` writes near, mid and far copies in one go (`x.glb`, `x.mid.glb`,
  `x.far.glb`): parts joined, small materials on one shared palette, smaller textures, the far copy
  in one draw call. `--ktx2` keeps textures compressed in graphics memory (own encoder, nothing to
  install). `.detail(high)` or `.detail(low)` on a shape keeps it finer or lighter than the rest.

| Example | Full (Godot) | Web | Phone near | Phone mid | Phone far |
|---|---|---|---|---|---|
| Gaming chair | 854 KB, 16,108 triangles | 476 KB, 104 draw calls | 406 KB, 10 | 155 KB, 7 | 38 KB, 1 |
| City hatchback | 579 KB, 18,125 | 326 KB, 109 | 346 KB, 10 | 113 KB, 2 | 38 KB, 1 |
| Three-seat sofa | 593 KB, 4,802 | 394 KB, 18 | 285 KB, 6 | 93 KB, 6 | 14 KB, 1 |
| Bookshelf with books | 521 KB, 5,063 | 389 KB, 88 | 275 KB, 10 | 82 KB, 7 | 12 KB, 1 |
| Apartment block | 436 KB, 9,822 | 320 KB, 410 | 353 KB, 15 | 107 KB, 8 | 25 KB, 1 |

Phone columns: `--phone --web --ktx2`, file size and draw calls. All 59 ready models together:
11.6 MB and 3,890 draw calls with `--web`; 1.1 MB for the far copies.

### Speed, memory and CAD (0.9)

Measured with `tools/bench.py` on the same 4-core Linux machine (best of 3; first build of a
model in brackets, before the texture cache has it). CI runs the same script on every push.

| | Meshora 0.8 | Meshora 0.9 | Sculta 0.4.7 (npm) |
|---|---|---|---|
| Start-up (`--help`) | 2.4 ms, 10 MB | 2.3 ms, 10 MB | 49 ms, 46 MB |
| Gaming chair (soft cushions) | 1.15 s (1.4 s), 63 MB | 0.23 s (0.42 s), 44 MB | 0.24 s, 132 MB |
| Chair triangles / closed parts | 5,328 / 30 | 3,785 / 30 | 2,296 / 20 |
| Gear with hub, bore, keyway, set screw, 0.5 mm chamfers | 0.30 s (0.66 s), 31 MB | 0.21 s (0.44 s), 39 MB | 0.33 s, 124 MB |
| Gear triangles / closed | 4,022 / yes | 4,022 / yes | 3,106 / yes |
| Gear file, full (web) | 414 KB (83 KB) | 414 KB (83 KB) | 106 KB |
| Bolt, nut and washer | 0.08 s (0.24 s), 15 MB | 0.06 s (0.16 s), 14 MB | |
| npm, textured gear, first build in a new process | 3.9 s | 1.2 s (0.5 s cached) | |

Meshora files carry PBR textures (Sculta's have none), which is most of the full-profile size;
the web profile is smaller than Sculta's file. Sculta still makes fewer triangles (its chair has
no soft cushions). Sculta's own figures for its native build (15-26 ms, 6-14 MB) were not
measured here; its npm package was.

### Same chair: Meshora, Sculta and Blender

The gaming chair of the token test below, measured in the files each tool wrote:

| | Sculta | Blender (bpy) | Meshora 0.3 | Meshora 0.4 |
|---|---|---|---|---|
| Vertices | 3,180 | 5,533 | 9,119 | 1,967 |
| Triangles stored | 2,508 | 7,128 | 15,667 | 2,733 |
| Triangles drawn | 2,508 | 7,128 | 15,667 | 3,797 |
| Separate parts | 16 | 42 | 9 | 18 |
| Textures (PBR) | none | none | 9 maps | 9 maps |
| File, full profile | 105 KB | 219 KB | 507 KB | 190 KB |
| File, web profile | | | | 96 KB |
| SVG drawing / STEP | yes / yes | no / no | no / no | yes / yes |

An agent needs about 530 tokens (tool list plus one build) to make its first model, down from
about 2 250 with the five tools of 0.1.0.

![Material presets](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/materials.png)

![Sweep, loft, subdivision](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/shapes.png)

## Agent token test

The same gaming chair, built from scratch by a fresh AI agent that learns each tool only from its
own docs (tokens counted as characters / 4; written code counted 5 times in the cost column,
because output tokens cost about 5 times more):

| Tool | Docs read | Code written | Tool output | Tries | Tokens | Cost |
|---|---|---|---|---|---|---|
| Meshora 0.3 | 731 | 442 | 77 | 1 | about 1,800 | about 3,600 |
| Meshora 0.2 | 3,394 | 540 | 63 | 1 | about 4,540 | about 6,700 |
| Blender (bpy) | 0 | 2,069 | 181 | 2 | about 3,340 | about 11,600 |

Each tool was tried once, so chance plays a part. Image views (one 640 px render each) are in the
totals. 0.4 adds one line to `llms.txt` (about 50 tokens) and builds the same 0.3 script into
the smaller file above.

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
meshora.save(meshora.library("car_sedan"), "car.glb", profile="phone")   # car.glb, car.mid.glb, car.far.glb
```

```js
const { build } = require('meshora');
require('fs').writeFileSync('table.glb', build(script).glb);
```

## Commands

```
meshora build <script.meshora> [-o out.glb] [--preview out.png] [--view iso|front|side|back|top|low] [--grid]
meshora check <script.meshora>          # stats, self-check (with fixes) and a 4-view image, or the first error
meshora render <model.glb|script> -o out.png
meshora library [name]                   # ready models: list them, or print one script
meshora docs                             # language reference
meshora materials                        # material presets
meshora mcp                              # MCP server on stdio
```

### Godot

Meshora models import into Godot 4 as regular `.glb` scenes with all PBR maps (base color,
roughness / metallic / occlusion, normal, emission). For a live workflow, copy
[`godot/addons/meshora`](https://github.com/xudikk/meshora/blob/main/godot/addons/meshora) into your project: `.meshora` scripts then import
like models and re-import when you edit them.

### Use from Claude / other MCP clients

```json
{ "mcpServers": { "meshora": { "command": "meshora", "args": ["mcp"] } } }
```

Without installing anything: `"command": "npx", "args": ["-y", "meshora", "mcp"]`.

## Examples

59 ready scripts come with Meshora, without brands, free to use and change like the engine:
street (cars, buildings, plane tree, bench, lamp, bin), furniture (chair, sofas, desks, tables, bed),
electronics (gaming PC, monitors, keyboard), shop fittings (cooler, shelves, doors, lights) and props.

```
meshora library                          # list them
meshora library car_sedan -o car.meshora # save one, change it, build it
```

They are the files of `examples/` and `examples/library/`. Browse them in 3D on the
[documentation site](https://xudikk.github.io/meshora/).

![Example library](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/library.jpg)

| | | |
|---|---|---|
| ![Gaming chair](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/gaming_chair.png) | ![Lounge sofa](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/sofa.png) | ![Standing desk](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/desk.png) |

JPEG encoding uses the `jpeg-encoder` crate, which is based in part on the work of the Independent JPEG Group.

## Status

Version 0.10, early. Spheres, cylinders, cones, tubes, capsules and lathe shapes get seamless
wrapped UVs; flat parts use world-scale box projection. Known limits: `.fillet()` works on basic shapes, their
cuts and gears, not on bent, swept or text shapes (use `round:` there or `.subdivide()`), heavy booleans
with large spheres take close to a second.

## License

Free for any use, including commercial: dual-licensed under either of
[MIT](https://github.com/xudikk/meshora/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/xudikk/meshora/blob/main/LICENSE-APACHE), at your option.
Models you create with Meshora are entirely yours.

Meshora uses [boolmesh](https://crates.io/crates/boolmesh) for its mesh booleans, which is under
the MPL-2.0 (file-level copyleft: changes to boolmesh's own files stay MPL-2.0; Meshora's code and
your models are not affected).

The built-in font is derived from Inter (SIL Open Font License 1.1, see
[src/font/OFL.txt](https://github.com/xudikk/meshora/blob/main/src/font/OFL.txt)). The photo textures in `textures/` are CC0 scans from [ambientCG](https://ambientcg.com)
(public domain, see [textures/CREDITS.md](https://github.com/xudikk/meshora/blob/main/textures/CREDITS.md)). Models also get baked dirt in
creases and near the floor, exported as vertex colour; `set dirt = 0` turns it off.

---

**O'zbekcha qisqacha:** Meshora AI agentlar uchun 3D modellash dvigateli. Qisqa skript yozasiz,
Godot'ga to'g'ridan-to'g'ri tushadigan teksturali GLB model va PNG ko'rinish olasiz.
Hamma uchun ochiq, tijoratda ham bepul ishlatish mumkin (MIT yoki Apache-2.0). Muallif: Xudoyberdi Egamberdiyev.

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
- **Moving parts:** `door.hinge(left, to: -110)`, `drawer.slide(0, 0, 0.35)`, `wheel.spin(x)`: pivot nodes
  and named glTF animations (`open`, `spin`) in the .glb, kept by `--web`, `--phone` and `--merge`.
  The self-check says when a door or drawer hits something; `--pose open:0.5` shows it in the preview.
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
  The gaming chair example drops from 42,549 to 16,108 triangles.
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

Phone columns: `--phone --web --ktx2`, file size and draw calls. The 59 ready models of 0.10.0 together:
11.6 MB and 3,890 draw calls with `--web`; 1.1 MB for the far copies.

### Meshora, Sculta and Blender: speed, memory, size

Two tasks, a gaming chair and a spur gear with hub, bore, keyway, set screw and 0.5 mm chamfers.
Fresh AI agents wrote a script for each tool, two agents per tool and task (12 scripts). The table
is the average of the two. Each script was built in a new process, best of 3, on the same 4-core
Linux machine, December 22, 2026: Meshora 0.10.0 (native binary), Sculta 0.4.7 (its npm package),
Blender 5.3.1 (the `bpy` module). **Bold** is the best in the row.

| | Meshora 0.10 | Sculta 0.4.7 | Blender 5.3.1 |
|---|---|---|---|
| Start-up | **3 ms, 11 MB** | 65 ms, 47 MB | 643 ms, 275 MB |
| Chair: build time | **0.42 s** (first build 0.69 s) | 0.54 s | 1.04 s |
| Chair: peak memory | **44 MB** | 159 MB | 296 MB |
| Chair: triangles | **4,373** | 9,940 | 30,112 |
| Chair: file | 194 KB, **120 KB** with `--web` | 263 KB | 499 KB |
| Gear: build time | **0.25 s** (first build 0.54 s) | 0.39 s | 1.29 s |
| Gear: peak memory | **31 MB** | 130 MB | 309 MB |
| Gear: triangles | 3,922 | **2,901** | 6,405 |
| Gear: file | 314 KB, **79 KB** with `--web` | 93 KB | 203 KB |
| Gear is one closed solid | yes | yes | yes |
| PBR textures in the file | yes | no | no |

Where Meshora is behind:

- **First build:** before its textures are cached, Meshora is slower than Sculta on both models.
- **npm package:** Meshora's WebAssembly build takes 2.04 s for the chair and 0.79 s for the gear,
  slower than Sculta's npm package (0.54 s and 0.39 s). Use the native binary (cargo or pip) for speed.
- **Gear:** about a third more triangles than Sculta, and a larger file without `--web`.
- **Closed parts:** chair parts are not all closed, mostly because hidden faces are removed. In both other
  tools every chair part is closed.

Not measured: a native Sculta build, the full Blender application with its window, and models drawn
by hand. The agents' scripts differ in detail, so triangles and file size also reflect what each
agent chose to model. Scripts, tasks and raw numbers: [`bench/compare-0.10`](https://github.com/xudikk/meshora/tree/main/bench/compare-0.10).
`tools/bench.py` runs a smaller fixed set in CI on every push.

![Material presets](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/materials.png)

![Sweep, loft, subdivision](https://raw.githubusercontent.com/xudikk/meshora/main/docs/images/shapes.png)

## Agent token test

The tokens those 12 agents spent. Each one started fresh, got the same task text, and learned the
tool only from its own docs (Blender had none, the agent used what it already knew):

| Average of 2 runs | Meshora 0.10 | Sculta 0.4.7 | Blender 5.3.1 |
|---|---|---|---|
| Chair: tokens | **6,700** | 15,480 | 8,180 |
| Chair: code written | **640** | 880 | 1,630 |
| Chair: tries | 2, 2 | **1, 1** | 1, 2 |
| Gear: tokens | 7,920 | 11,650 | **7,360** |
| Gear: code written | **150** | **150** | 920 |
| Gear: tries | 1, 2 | 1, 2 | 1, 2 |

Meshora needed the fewest tokens on the chair. On the gear Blender needed about 7% fewer, because its
agent reads no docs; Meshora's script there is about six times shorter, and written tokens usually
cost several times more than read ones. On the chair Meshora needed two tries both times: once the
self-check found loose legs, once a `beam` size was given as a list.

How it was counted: "tokens" is how much the agent's context grew (docs, code, tool output, images,
reasoning), minus the same agent that only read the task. "Code written" is characters / 4. Two runs
per tool is a small sample, and single runs differed by up to about 2,200 tokens. Meshora's short guide
includes a 7-line chair seat and back as its example, which helps it on the chair. Earlier versions
of this page counted all tokens as characters / 4, so those numbers cannot be compared with these.

## Install

```
cargo install meshora      # Rust: native binary
pip install meshora        # Python: library + `meshora` command
npx meshora --help         # Node.js: WebAssembly build, nothing else to install
```

Version 0.10.0 is on crates.io, PyPI and npm. The newest code from `main`:
`cargo install --git https://github.com/xudikk/meshora`. Prebuilt binaries are attached to the
[GitHub Releases](https://github.com/xudikk/meshora/releases) (0.10.0: Linux and Windows).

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

62 ready scripts come with Meshora, without brands, free to use and change like the engine:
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

# Changelog

## Unreleased

- **Moving parts:** `.hinge(left, to: -110)` for doors and lids, `.slide(0, 0, 0.35)` for drawers,
  `.spin(x)` for wheels and fans. The hinge travels with later moves and mirrors; a moving part
  inside another one is its child. The .glb gets a node at each pivot (with its limits in `extras`)
  and named glTF animations (`open`, `spin` or `clip: name`).
- `--web`, `--phone`, `--merge` and `--lod` keep moving parts as meshes of their own, clips included.
  Faces hidden only by a closed door or drawer are no longer removed, and a closed door leaves no
  baked shadow behind it.
- Self-check plays every clip and says when a part ends up inside another one, with what is free.
- `--pose open:0.5` (build, check, render; `pose` in MCP, Python and npm) draws a pose in the preview.
- New examples: `cabinet` (fridge with doors), `drawer_desk`, `pickup_truck` (62 ready models).
- Rust API: new fields `BuildOpts.pose`, `Scene.joints` and `Mesh.joints`; code that lists every field
  of these structs has to add them (`..Default::default()` keeps working).
- Scripts without moving parts give the same files as 0.10.0, byte for byte.
- Tests: `llms_files_are_current` passes on Windows checkouts with CRLF line ends.

## 0.10.0 (2026-12-22)

- **Phone profile:** `--phone` writes near, mid and far copies from one build. Parts are joined,
  materials without a pattern share one small palette picture, and the far copy is one draw call
  without textures. Example gaming chair: 103 draw calls -> 10 / 7 / 1.
- **KTX2 textures:** `--ktx2` keeps pictures compressed in graphics memory (own Basis Universal
  ETC1S encoder, no extra tools). three.js reads them with `KTX2Loader`.
- **Detail per part:** `.detail(low | medium | high | full | number)` sets how closely one shape
  keeps its curves; before, `set compact` was for the whole model only.
- **Smooth joins for every closed shape:** `blend()` and its `cut:` now melt lofts, sweeps, cuts, bent
  and subdivided shapes too (before: added unmelted, or left out when grouped with a basic shape).
  New example `controller.meshora`.
- **Ready models:** 34 new brand-free scripts (cars, buildings, plane tree, bench, street lamp, desk,
  sofa, gaming PC, monitors, keyboard, shelves, cooler, doors, lights), 59 in all. `meshora library`
  lists them and prints or saves one; also in Python and npm (`library()`) and as the MCP tool
  `meshora_library`.
- Python and npm: `profile`, `ktx2` and `lods` options, lighter copies in the result.
- Fixed: `--merge` left each part as its own mesh; now it really is one mesh, one draw call per material.
- Same script, same file: `.subdivide` gave slightly different numbers on every run.
- `examples/gaming_chair.meshora` rebuilt from scratch: a sculpted bucket seat and backrest with
  padded panels, quilting, piping, stitches, pillows on elastic bands, hinges, 4D armrests and a
  new base. More detail costs size: 7,274 -> 16,108 triangles, 417 -> 854 KB (web 200 -> 476 KB).
- `loft([ring, ring, ...])` with rings of 3D points: joined point to point, so sections can be
  hollow, tilted or curved. Texture follows the surface without patches.
- Lists: `list[i]`, `list[-1]`, `len(list)`, `a + b`; `spline` smooths tables (rows of 4 or more numbers).

## 0.9.0 (2026-12-21)

### Faster
- Soft shapes (`blend`): the gaming chair builds in about 0.23 s instead of 1.15 s (Sculta's
  box-and-cylinder chair: 0.24 s on the same machine), with 44 MB instead of 63 MB. Simplifying
  runs on all cores (8 regions, shared corners held in place, then one pass over the whole),
  cushion distances need half the work, long outlines use their edge index, the grid is a little
  coarser (85 cells across, half the thinnest part), and dirt is baked on the final corners.
- npm (WebAssembly): photo texture sets are decoded the first time a material uses them instead
  of all 48 images at start-up; procedural textures are made on worker threads; textures and
  their image files go to the same disk cache as the native program. Textured gear: 3.9 s ->
  about 1.2 s for the first build, about 0.5 s when the cache has it.
- Noise uses a table of directions instead of sin/cos, colour conversion a table instead of powf.

### Smaller
- About 30% fewer triangles with the same look in a full view: small parts may now move up to
  0.03% of the whole model (0.45 mm on a 1.5 m chair; was 0.012%). Chair 5,317 -> 3,785,
  example gaming chair 10,358 -> 7,274. Mechanical parts keep their finer limit. `set compact = low`
  keeps more.

### CAD
- STEP: rounded boxes (`round:` or `.fillet(r)`), rounded cylinders and capsules are written as
  true planes, quarter cylinders, sphere corners and torus rims (before: flat facets). Checked
  with OpenCascade: right volumes, every edge used once each way.

### Fixed
- Thin, flat cushions in a `blend` could get holes at coarse grids (the cushion distance can read
  up to twice too far; the block test now allows for it).

### Release
- Intel macOS binaries are cross-built on Apple silicon runners (macos-13 runners are retired).

## 0.8.0 (2026-12-21)

### Faster
- Picked fillets and chamfers on boxes, cylinders, cones, tubes, extrusions and gears, joined with
  `+` / `union()` and cut with `-`, are now built straight as exact geometry: a face rim becomes a
  band of offset outlines, a hole rim a flared cut. The test gear (24 teeth, hub, bore, keyway,
  set screw, 0.5 mm chamfers) builds in about 0.3 s instead of 17.7 s, with half the triangles
  (4,018 instead of 8,042). Shapes this cannot do exactly still use the field mesher.
- Textures and their JPEG/PNG files are cached on disk (`~/.cache/meshora`, or `MESHORA_CACHE`;
  `MESHORA_NO_CACHE=1` turns it off), so the second build of a model skips them.
- Soft shapes (`blend`) simplify faster; dirt baking uses a shorter reach on small parts.
- Peak memory: gear 405 MB -> 34 MB, chair 147 MB -> 76 MB. Start-up stays about 2-5 ms and 10 MB.
- Smaller files to download: native binary 2.9 MB (stripped), npm WebAssembly 1.6 MB.

### CAD accuracy
- Cuts (`a - b`, `.cut`), `union()` and `&` use robust mesh booleans (boolmesh) when both sides are
  closed: the result is always one closed solid (before, cuts of grouped shapes left open edges).
  Shapes added with `+` and then cut become one part.
- `union()` keeps its basic shapes, so `.chamfer` / `.fillet` now work on union results.
- Machined round parts use at most 0.1 mm chord error.

### Added
- `--stl file.stl` (binary, millimeters, Z up) and `--3mf file.3mf` (one object per part, colours)
  for 3D printing; `--png` is the same as `--preview`. MCP `meshora_build` takes `stl` and `3mf`;
  npm `build(script, {stl: true, '3mf': true})`; WebAssembly `print_file(script, kind)`.
- `--json` reports `phases_ms` (script, bake, compact, check, export).
- `tools/bench.py` and a CI job: start-up, build time, peak memory, file size, triangles and
  closed parts on a fixed set (chair, gear, bolt + nut), with Sculta (npm) alongside; numbers that
  get clearly worse than `bench/baseline.json` show as warnings.
- `MESHORA_DEBUG=1` prints where build time goes (exact edges, booleans, blends).

## 0.7.0 (2026-12-21)

### Added
- Picked edges: `.fillet(r, edges: ...)` rounds only the chosen edges and `.chamfer(c, edges: ...)`
  cuts them flat at 45 degrees (`.bevel` is the same); every other edge stays sharp. `edges:` takes
  `top bottom left right front back` (the edges of the face pointing that way, in world directions,
  including the rims of holes cut into it), `x y z` (straight edges along that axis), `all`, or a
  list such as `[top, y]`. Works on boxes, cylinders, cones, tubes, extrusions, gears and their cuts,
  and calls can be chained (`.chamfer(1.5mm, edges: top).fillet(6mm, edges: y)`); a treatment of a
  face's whole edge loop follows corners rounded before, and three rounded box edges meet in a ball.
  Results are closed solids and export to STEP as exact faceted solids. `.chamfer(c)` without
  `edges:` cuts every edge.
- Sharp-edge meshing (dual contouring) for these parts: flat faces and unrounded edges come out
  exact, and the cells only have to be fine enough for the rounds.
- Example `edges.meshora`: sharp, all round, top only, chamfered, a plate with chamfered hole rims
  and rounded corners, and a gear with chamfered teeth.

### Fixed
- A cut or blend given a material with `.mat()` now keeps it when it is filleted or blended again
  (its pieces had no material of their own and came out plain grey).

## 0.6.0 (2026-12-21)

### Added
- Mechanical parts, each a closed solid (watertight, ready for a slicer) with ISO sizes, axis Y:
  `gear(teeth, m, thick, hole:, angle: 20, helix:, clear:)` involute spur and helical gears;
  `thread(d, h, pitch:)` threaded rod with the ISO metric profile; `bolt(d, length, head: hex|socket,
  thread:, pitch:)`; `nut(d, clear:, h:)` with an inner thread; `washer(d)`. Coarse pitch by default.
  The compact pass keeps them within 0.02 mm.
- `.fillet(r)`: rounds every outside edge and inside corner of basic shapes, their cuts and gears
  (hole rims, slot corners), made like `blend` as one smooth closed surface.
- Self-check after every build (about 20-40 ms): parts that float, with the move that makes them
  touch the nearest part; parts in exactly the same place (`.mirror(x)` of a part centered at x = 0);
  parts hidden inside another part (glass ignored); a model below or above the floor; inside-out
  parts; parts that are not closed solids (for 3D printing); sizes that look like the wrong unit.
  Shown in the report and as `check` in `--json`.
- `meshora check` writes `<script>.check.png` with front, side, top and iso views (`--preview`
  sets the path, `--no-image` skips it). MCP: new `meshora_check` tool returns the problems and the
  4-view image; the `meshora` tool report includes the check.
- `%` (remainder, always positive: `-1 % 4` is 3), e.g. every other plank `(i % 2) * 2cm`.
- STEP: a part that is exactly a cylinder, frustum, sphere or torus is written with true
  CYLINDRICAL, CONICAL, SPHERICAL or TOROIDAL surfaces instead of facets (read back by OpenCascade
  with the right volume and area).
- Example `gear_train.meshora`: two meshing gears on M8 socket bolts with washers and nuts on a
  filleted bracket.

### Changed
- Errors for built-in shapes end with how to call them (`Use: box(w, h, d, round: r)`); too many
  values is an error; option suggestions prefer the longer word (`rnd` -> `round`); a bolt or gear
  given in plain numbers explains `8mm`.
- A cut (`a - b`, `.cut()`) of basic shapes remembers its pieces, so `blend()` now melts it with
  the other parts instead of adding it unchanged.
- Examples: the desk posts now reach the feet and the beam reaches the posts; the gaming chair legs
  sit on the casters, the gas lift on the hub and the armrests on their bars (all found by the
  self-check).

## 0.5.0 (2026-12-21)

### Added
- Line continuation: a line that starts with `.`, `+`, `-`, `&`, `*` or `/` continues the line
  above, also across blank lines and `//` comment lines; a line ending with `:` continues too.
  (Lines ending with an operator, `,` or `=`, and open brackets, already continued.)
- `for` loops: `for i in 12: ...`, `for i in 2..8: ...` (end not included), `for a in [0, 45, 90]: ...`,
  `for t in range(0, 1, 0.25): ...`; the loop name works in any expression of the body; loops
  nest. Shapes become one group with each round as its own part (`row_1`, `row_2`, ...) and exact
  copies are stored once; other values become a list (points for a profile, for example).
- Your own shapes: `bag(x, z, a: 0) = cushion(...).rotate(0, a, 0).move(x, 0, z)`, called with
  values in order or by name. Clear errors for missing, extra or unknown values, built-in names
  and endless recursion; an error inside a definition names the line that used it.
- `range(n)` / `range(from, to, step)`.
- Example `sandbags.meshora`: a 12-bag wall from one definition and one loop. The same wall written
  bag by bag: 17 lines, 890 characters, 611 KB; with the loop: 9 lines, 418 characters, 283 KB.

## 0.4.0 (2026-12-21)

### Added
- Separate, named parts: every named shape is its own mesh (child node) in the .glb.
  `arm = box(...) + box(...)` is one part `arm`; `arms = arm.mirror(x)` gives `arm_l` and `arm_r`
  under a group node `arms`; array and radial copies are numbered (`caster_1` ...). Shapes with
  no name of their own take their export name. `set parts = off` keeps one mesh per export.
- Shared copies: exact moved or rotated copies (array, radial) are stored once and placed by
  their node's matrix, in both profiles. The report shows drawn and stored triangles.
- `--svg drawing.svg`: an A3 drawing in millimeters with front, top and right views
  (third-angle projection, hidden lines removed, standard scale), an isometric view, overall
  sizes and a title block.
- `--step model.step`: STEP AP214 assembly with one named product per part, each a closed
  solid (or a surface model when open), coplanar triangles merged into flat faces, part colours.
  Checked with OpenCascade.
- MCP tool: `svg` and `step` options (with `save`). npm: `build(script, {svg, step})`, `--svg`,
  `--step`; WebAssembly: `cad(script, "svg" | "step")`.

### Changed
- Compact geometry: before export each part is simplified on its own within a small error
  (`set compact = off | low | medium | high`, default medium). Corners keep their normals,
  texture coordinates and dirt, so vertices stay shared and textures do not smear; `.wrinkle`
  detail keeps a finer limit. Gaming chair example 33,630 -> 10,319 triangles,
  1,178 -> 448 KB (web 213 KB); token-test chair 15,667 -> 2,733 stored triangles,
  9,119 -> 1,967 vertices, 507 -> 190 KB (web 96 KB, Sculta 105 KB).
- Simplification is deterministic: the same script always gives the same file.

## 0.3.0 (2026-12-21)

### Added
- `blend(a, b, ..., r: 2cm, cut: c)` and `.blend(r)`: melt basic shapes into one smooth,
  moulded surface with soft fillets where parts touch. Each area keeps the material of its part,
  with a clean border cut along the surface (no zigzag of whole triangles). `cut:` carves grooves
  and slots with soft edges. Works on box, sphere, cylinder, cone, tube, torus, capsule, cushion,
  extrude, lathe, beam, rod and earlier blends, after any move, rotate, scale or mirror.
- `llms-full.txt`: the full reference. A test keeps it and `llms.txt` in step with the program.
- The npm package ships `llms.txt` and `llms-full.txt`.

### Changed
- `llms.txt` is now the short guide (2.9 KB instead of 16 KB), with rules against the
  "blocks stacked on blocks" look and a blended example. In the same gaming-chair test an agent
  spent about 1,800 tokens instead of about 4,540 (one try, no errors).
- The MCP tool description and `meshora docs --short` use the new short guide.
- The gaming chair example has a moulded seat and backrest.

### Faster
- Texture sets of all materials are generated at the same time, and photo textures use every
  core: a whole build is about twice as fast (table 0.33 s -> 0.16 s, the 0.2 gaming chair
  1.31 s -> 0.67 s).
- Mesh simplification (LODs and blends) only re-queues the edges of the merged vertex:
  about 6 times faster on large meshes.

## 0.2.0 (2026-12-20)

First public version: language, PBR and photo materials, baked dirt and wear, text and stitches,
sweep, loft, subdivide, web profile with meshopt, LODs, merge, Godot plugin, MCP server,
Python and npm packages.

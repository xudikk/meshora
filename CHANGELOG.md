# Changelog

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

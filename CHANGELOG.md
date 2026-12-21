# Changelog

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

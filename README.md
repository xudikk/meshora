# Meshora

**A 3D modeling engine for AI agents.** Write a short script, get a textured `.glb` model
(glTF 2.0, PBR materials) that drops straight into Godot, three.js, Blender or any game engine,
plus a PNG preview to check the result. One small Rust binary, no GPU, no Blender.

![Gaming chair built with Meshora](docs/images/gaming_chair.png)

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

- **Shapes:** box (with rounded edges), sphere, cylinder / frustum, cone, tube, torus, capsule,
  plane, wedge, prism, `extrude` of any 2D profile (with soft rounded edges), `lathe` (revolve).
- **Placement:** move, rotate, scale, mirror, flip, linear `array`, `radial` copies, ground, center.
- **Booleans:** `a - b` cut, `a & b` intersect, `union(a, b)`, built on a BSP solid modeler.
- **Materials (the strong part):** 14 presets: wood (rings, pores, planks), leather, fabric weave,
  brushed metal, chrome, concrete, marble, brick, tiles, plastic, rubber, glass, neon.
  Each textured preset generates **tileable base color, ORM (occlusion / roughness / metallic) and
  normal maps** at real-world scale, with automatic box-projected UVs and tangents. Godot imports
  them as ready StandardMaterial3D, nothing to set up.
- **Preview renderer:** software PBR renderer with soft shadows, studio lighting and mipmapped
  textures (iso / front / side / back / top views or a 4-view grid).
- **For agents:** `meshora mcp` is an MCP server (`build_model`, `preview_model`, `check_script`,
  `get_reference`, `list_materials`); `llms.txt` holds the full language reference.
- Output passes the Khronos glTF validator with 0 errors and 0 warnings.

![Material presets](docs/images/materials.png)

## Install

```
cargo install --git https://github.com/xudikk/meshora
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

### Use from Claude / other MCP clients

```json
{ "mcpServers": { "meshora": { "command": "meshora", "args": ["mcp"] } } }
```

## Examples

`examples/` has a table, a gaming chair, a sofa, a desk with cut cable holes and a material sheet.

| | |
|---|---|
| ![sofa](docs/images/sofa.png) | ![desk](docs/images/desk.png) |

## Status

Version 0.1, early. Known limits: UVs are box-projected (visible texture seams on spheres and
curved parts), no general edge bevel yet (use `round:` on boxes and extrusions), booleans can add
extra triangles around cuts. Planned: sweep along a path, loft, subdivision, cylindrical / spherical
UV mapping, smaller textures (JPEG / KTX2), a WASM build.

## License

Free for any use, including commercial: dual-licensed under either of
[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Models you create with Meshora are entirely yours.

---

**O'zbekcha qisqacha:** Meshora AI agentlar uchun 3D modellash dvigateli. Qisqa skript yozasiz,
Godot'ga to'g'ridan-to'g'ri tushadigan teksturali GLB model va PNG ko'rinish olasiz.
Hamma uchun ochiq, tijoratda ham bepul ishlatish mumkin (MIT yoki Apache-2.0). Muallif: Xudoyberdi Egamberdiyev.

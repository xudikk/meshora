
## Material options

All presets accept: `color`, `color2`, `rough` (0..1), `metal` (0..1), `size` (meters per
texture repeat), `bump` (normal-map strength), `opacity` (0..1), `glow` (emission strength),
`detail` (pattern density: rings, pebbles, threads, rows), `planks` (wood boards per repeat), `seed`.

Textured materials export three tileable maps per material (base color, occlusion-roughness-
metallic, normal map; JPEG by default, identical maps stored once) following glTF PBR, so Godot imports them as a StandardMaterial3D with
no manual setup. `neon` uses emission (with `KHR_materials_emissive_strength` above 1).

## Output

- `meshora build model.meshora -o model.glb --preview model.png` writes the model and a preview.
- `meshora check model.meshora` prints size, triangle count, warnings, or the first error.
- Use `-` as the file to read the script from stdin, and `--json` for one machine-readable line.
- `meshora mcp` runs an MCP server with two tools: `meshora` (script in, report + preview out,
  `save` writes the .glb) and `meshora_docs` (this reference). The short guide is inside the tool
  description, so most agents never need to call `meshora_docs`.

## Examples

Ready scripts to copy and change: furniture (gaming chair, sofa, desk, table, bookshelf, bed,
floor lamp), weapons (sword, axe, shield), buildings (house, watchtower, street lantern), props
(barrel and crate) and a material sheet: https://github.com/xudikk/meshora/tree/main/examples
Gallery with 3D previews: https://xudikk.github.io/meshora/

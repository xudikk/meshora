
## Material options

All presets accept: `color`, `color2`, `rough` (0..1), `metal` (0..1), `size` (meters per
texture repeat), `bump` (normal-map strength), `opacity` (0..1), `glow` (emission strength),
`detail` (pattern density: rings, pebbles, threads, rows), `planks` (wood boards per repeat), `seed`.

Textured materials export three tileable PNG maps per material (base color, occlusion-roughness-
metallic, normal map) following glTF PBR, so Godot imports them as a StandardMaterial3D with
no manual setup. `neon` uses emission (with `KHR_materials_emissive_strength` above 1).

## Output

- `meshora build model.meshora -o model.glb --preview model.png` writes the model and a preview.
- `meshora check model.meshora` prints size, triangle count, warnings, or the first error.
- `meshora mcp` runs an MCP server with tools `build_model`, `preview_model`, `check_script`,
  `get_reference`, `list_materials`.

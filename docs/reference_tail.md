
## Material options

All presets accept: `color`, `color2`, `rough` (0..1), `metal` (0..1), `size` (meters per
texture repeat), `bump` (normal-map strength), `opacity` (0..1), `glow` (emission strength),
`detail` (pattern density: rings, pebbles, threads, rows), `planks` (wood boards per repeat), `seed`,
`photo` (a photo set name, or 0 for the procedural pattern).

## Photo textures and dirt

When a texture library is present, `leather`, `fabric`, `wood`, brushed `metal`, `concrete`,
`marble`, `brick`, `tiles` and `rubber` use real CC0 photo scans (ambientCG) instead of the
procedural pattern. A colour you give tints the scan and keeps its grain; `rough` re-centres its
roughness; `bump` scales its normal map; `size` overrides the metres one tile covers. Pick a set
with `photo: "planks"` (sets: leather, fabric, wood, planks, metal, painted, concrete, marble,
brick, tiles, plastic, rubber) or turn it off with `photo: 0`. The library is the `textures/`
folder of the repository (`python tools/fetch_textures.py` downloads it); Meshora looks in
`$MESHORA_TEXTURES`, `./textures`, next to the program and in `~/.meshora/textures`.
`meshora textures` shows what it found. Without a library the procedural patterns are used.

Every model also gets baked dirt: creases, joints and the area near the floor darken a little,
the way real objects do. It is stored as vertex colour (glTF `COLOR_0`), so Godot, three.js and
Blender show it. `set dirt = 0` turns it off, `set dirt = 1` doubles it (default 0.6).
`.wrinkle(depth, size)` adds soft folds and dents to cushions and cloth. Textured parts also get
lighter, rubbed edges where the shape curves tightly (rounded corners of leather, wood, paint).
`stitches(path)` lays a row of thread stitches along a seam; give it the same path as a piping
or an outline drawn just above the surface.

In the npm package (WebAssembly) the library loads from the same folders through Node;
`npx meshora textures download` fetches it to `~/.meshora/textures`, and so does
`meshora textures download` from the Python package.

## Text

`text("SALE $99", size: 0.1, depth: 0.01)` builds letters from a built-in bold font (Inter,
SIL Open Font License): Latin with Uzbek o' g' and accented letters, Cyrillic with Ўў Ққ Ғғ Ҳҳ,
digits and signs such as $ € £ ₽ № ° © ®. `size` is the height of capital letters, the text is
centred on the origin facing +Z, `\n` starts a new line, `align: left|center|right`.
`depth: 0` gives a flat decal: lay it 1 mm in front of a surface for printed labels.

## File size

Models keep positions, normals, texture coordinates and dirt colours; tangents are left out
because Godot, three.js and Blender compute them (`set tangents = on` writes them, about 25%
bigger). `set quality = low` uses 256 px textures.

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
floor lamp), shop fittings (PC case, drinks fridge, display table, glass rack), weapons (sword, axe, shield), buildings (house, watchtower, street lantern), props
(barrel and crate) and a material sheet: https://github.com/xudikk/meshora/tree/main/examples
Gallery with 3D previews: https://xudikk.github.io/meshora/

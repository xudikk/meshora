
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

## Parts and editing

Every named shape is its own mesh (a child node) in the .glb, so Godot and Blender list it and
you can select, move or change it alone. Names come from the variables: `arm = box(...) + box(...)`
is one part called `arm`; `arms = arm.mirror(x)` gives `arm_l` and `arm_r` (left and right as seen
from the front) under a group node `arms`; `.array(...)` and `.radial(...)` copies are numbered
`caster_1`, `caster_2`, ... Shapes without a name of their own take the name they are exported
under. A cut (`a - b`) or a `blend(...)` is one part. Copies that are exact moved or rotated
duplicates (array, radial) are stored once and placed by their node's transform, so five casters
cost the file one caster. `set parts = off` writes one mesh per exported name, as before.

## Compact geometry

Before export every part is simplified on its own: flat areas keep a few large triangles and
curved areas keep the triangles their curve needs. The surface moves at most about 0.8 mm on a
30 cm part and at most 0.03% of the whole model on small parts (0.45 mm on a 1.5 m chair), corners keep their normals, texture coordinates and dirt, so
the model looks the same with 2-4 times fewer triangles. Surface detail made by `.wrinkle` keeps its own, finer limit. `set compact = low` keeps more detail,
`high` removes more, `off` keeps every triangle.

One shape can ask for more or less than the rest: `.detail(high)` allows half the change (piping,
buttons, letters seen up close), `.detail(low)` twice as much (big plain or hidden parts),
`.detail(full)` keeps every triangle, and a number says how many times finer (`.detail(3)`,
`.detail(0.25)`). Like `.mat` on a group, what a shape inside already says stays:
`(cord.detail(high) + pad).detail(low)` keeps the cord fine. Lighter copies (`--lod`, `--phone`)
also hold on to finer shapes longest. A `blend(...)` is one surface: put `.detail` after it.

## Drawings and CAD (SVG, STEP)

`meshora build chair.meshora --svg chair.svg --step chair.step` (MCP: `svg: true`, `step: true`
with `save`) also writes:

- **SVG drawing**: an A3 sheet in millimeters with front, top and right views (third-angle
  projection, hidden lines removed, a standard scale such as 1:10), an isometric view, overall
  width, height and depth, and a title block. Outlines and creases are thick lines; borders
  between materials are thin.
- **STEP (AP214)**: an assembly with one named part per mesh part, each a closed solid
  (or a surface model if the part is open), flat faces merged into polygons, millimeters, and the
  colour of each part's main material. Opens in FreeCAD, Fusion 360, SolidWorks, Onshape and
  other CAD programs. A part that is exactly one cylinder, cone, sphere, torus, capsule,
  rounded box (`round:` or `.fillet(r)`) or rounded cylinder gets true curved CAD surfaces
  (planes, cylinders, spheres, tori); other parts are made of the model's flat facets.

## 3D printing (STL, 3MF)

`--stl part.stl` writes a binary STL and `--3mf part.3mf` a 3MF file (one named object per
part, base colours), both in millimeters with Z up, ready for a slicer (MCP: `stl: true`,
`3mf: true` with `save`). Cuts and `union()` are robust booleans, so a part made with `-` is one
closed solid.

## File size

Models keep positions, normals, texture coordinates and dirt colours; tangents are left out
because Godot, three.js and Blender compute them (`set tangents = on` writes them, about 25%
bigger). `set quality = low` uses 256 px textures. Faces buried inside another closed, opaque
part (the underside of a top resting on a body, the back of a badge set into a panel) are
removed before export (`set cull = off` keeps them). Colours of one photo texture share a single
grey image tinted by the material colour.

Textured materials export three tileable maps per material (base color, occlusion-roughness-
metallic, normal map; JPEG by default, identical maps stored once) following glTF PBR, so Godot imports them as a StandardMaterial3D with
no manual setup. `neon` uses emission (with `KHR_materials_emissive_strength` above 1).
`glass` adds `KHR_materials_transmission` and `KHR_materials_ior`, so viewers that support them
draw real see-through glass; Godot uses the alpha.

## Ready models

`meshora library` lists the scripts that come with Meshora (street, furniture, electronics, shop,
props); `meshora library car_sedan` prints one and `-o car.meshora` saves it. Python and npm have
`library(name)`, MCP has the tool `meshora_library`. Start from one that is close: change sizes and
colours at the top, build again. They hold no brands and have the same free license as the engine.

## Phones: near, mid and far in one go

`meshora build chair.meshora -o chair.glb --phone` (or `set profile = phone`; MCP `profile: "phone"`)
writes three files:

| File | For | What changes |
|---|---|---|
| `chair.glb` | near | same shape; all parts joined into one mesh; materials without a visible pattern (chrome, paint, neon) share one tiny palette picture, so a model is about one draw call per textured material |
| `chair.mid.glb` | from 3 model sizes away | about a third of the triangles, 256 px textures, no pieces under 0.6% of the model |
| `chair.far.glb` | from 9 model sizes away | about a tenth of the triangles, no textures: one draw call (glass is one more) |

The report prints each file's triangles, KB, draw calls and the distance to switch at. Up to there
the shape changes by less than about one pixel on a 1080-pixel-high screen. Lean models keep at
least 2,000 (mid) and 600 (far) triangles when they have them. Without `--web` the files are plain
glTF for Godot, Blender and any viewer; `--phone --web` makes them smaller for three.js. Parts are
joined, so names inside the model are gone, except for parts made to move with `.hinge`, `.slide`
or `.spin`: those stay separate, with their clips, in all three files.

```js
const lod = new THREE.LOD(), names = ['chair.glb', 'chair.mid.glb', 'chair.far.glb'], from = [0, 5.1, 15.3];
for (const i of [2, 1, 0]) lod.addLevel((await loader.loadAsync(names[i])).scene, from[i], 0.1);
scene.add(lod);
```

In Godot put the three scenes under one Node3D and set `visibility_range_begin` / `_end` on their
meshes to the same distances.

`--ktx2` (or `set textures = ktx2`) stores pictures as KTX2 / Basis Universal: files are the same
size or a little smaller, and the pictures stay compressed in graphics memory (4 to 8 bits per
pixel instead of 32). three.js needs its `KTX2Loader`; leave it off for Godot and Blender:

```js
const ktx2 = new KTX2Loader().setTranscoderPath('/basis/').detectSupport(renderer);
const loader = new GLTFLoader().setKTX2Loader(ktx2).setMeshoptDecoder(MeshoptDecoder);
```

## Web profile, LODs and many copies

`set profile = web` (or `meshora build --web`) writes a file about half the size for three.js and
Babylon.js: 16-bit positions, normals and texture coordinates (`KHR_mesh_quantization`),
meshopt-compressed buffers (`EXT_meshopt_compression`), JPEG quality 80, textures at most
512 px, and glass as opaque + transmission so three.js shows it see-through. Godot 4 cannot read
these extensions: keep the default `full` profile for Godot. `set meshopt = off` keeps the
16-bit data without compression (no decoder needed).

```js
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { MeshoptDecoder } from 'three/addons/libs/meshopt_decoder.module.js';
const loader = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder);
```

`set lod = 2` (or `--lod 2`) also writes `model.lod1.glb` (half the triangles, half-size
textures) and `model.lod2.glb` (a quarter, quarter-size textures) next to the model. Use them
with `THREE.LOD`, or load lod2 first to show something at once.

`set merge = on` (or `--merge`) joins all parts (moving ones stay apart) into one mesh, so a copy costs one draw call per
material instead of one per part and material. For many copies of a model, load it once and
reuse it: `gltf.scene.clone()` shares geometry, materials and textures; an `InstancedMesh` per
mesh draws all copies at once:

```js
const src = (await loader.loadAsync('pc_case.glb')).scene;
src.updateMatrixWorld(true);
src.traverse(o => {
  if (!o.isMesh) return;
  const im = new THREE.InstancedMesh(o.geometry, o.material, spots.length);
  spots.forEach((p, i) => im.setMatrixAt(i, new THREE.Matrix4().makeTranslation(p.x, p.y, p.z).multiply(o.matrixWorld)));
  scene.add(im);
});
```

25 PC cases (web, merged): 25 separate loads = 325 draw calls and 6.5 MB of geometry in memory;
`InstancedMesh` = 13 draw calls and 267 KB. In Godot use `MultiMeshInstance3D` the same way.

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

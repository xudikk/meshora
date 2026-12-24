# Meshora language reference

Meshora turns a short text script into a textured 3D model (`.glb`, glTF 2.0) that opens
directly in Godot, three.js, Blender and game engines. It is designed to be written by AI agents:
one statement per line, plain function calls, clear errors with line numbers.

## Basics

- Units are **meters** (`5cm`, `12mm` and `deg` suffixes also work). **Y is up**, the model's
  **front faces +Z**, X is to the right. Shapes are created **centered on the origin**.
- `name = expression` stores a value. `export a, b, c` chooses the parts written to the file
  (each becomes a separate node in Godot). `export seat: a + b` names an exported expression.
- Methods chain and always return a new shape: `box(1, 0.1, 0.5).move(0, 0.7, 0).mat(oak)`.
  Long lines can be split: a line that starts with `.`, `+`, `-`, `&`, `*` or `/` continues the
  line above, and so does the next line when a line ends with `+ - & * / , = :` or inside
  `( )` and `[ ]`. Blank lines and `//` comment lines in between are skipped.
- `a + b` combines shapes (fast, no cutting). `a - b` cuts b out of a (boolean difference),
  `a & b` keeps the overlap (intersection), `union(a, b)` is a true boolean union.
- Numbers support `+ - * /` and parentheses: `h = 0.72` then `.move(0, h / 2, 0)`.
- Lists: `[1, 2]`, points: `[[0, 0], [1, 0], [0, 1]]`. Colors: `#c4161c` or names
  (`white`, `black`, `oak`, `walnut`, ...). Comments start with `//`.
- `set name = "chair"` names the model. `set quality = low | medium | high | lossless` picks texture size and
  compression (default medium: 512 px JPEG); `set texsize = 1024` overrides the size.
- Circle resolution (`seg`) and edge rounding segments are chosen automatically from the size; pass `seg:` to override.

## Minimal example

```
oak   = wood(color: #b98a58)
steel = metal(color: #2a2a2c, rough: 0.4)
top   = box(1.2, 0.04, 0.7, round: 6mm).move(0, 0.74, 0).mat(oak)
leg   = box(0.04, 0.72, 0.04, round: 3mm).move(0.55, 0.36, 0.3).mat(steel)
legs  = leg.mirror(x).mirror(z)
export top, legs
```

## Loops and your own shapes

`for name in <count | a..b | list>: body` repeats the body and collects the results. A count
`12` gives 0 to 11, `2..8` gives 2 to 7 (end not included, same as `range(2, 8)`), a list gives its
items: `[0, 45, 90]`, `range(0, 1, 0.25)`. The loop name can be used in any expression of the body.
When every round gives a shape, the loop is one group in which each round is its own part
(`row = for ...` exports `row_1`, `row_2`, ...); otherwise it is a list, handy for points:
`ring = for a in range(0, 360, 30): [cos(a) * 0.3, sin(a) * 0.3]`. Loops nest
(`for i in 4: for j in 3: ...`); put one in parentheses to chain a method or combine it:
`(for i in 6: post.move(i * 0.4, 0, 0)).rotate(0, 30, 0)`. The body may start on the next line.

`name(a, b, c: default) = expression` defines your own shape (or value). Call it like any
function, with values in order or by name: `bag(0.5, 0)`, `bag(x: 0.5, z: 0, a: 20)`.
Parameters with a default go last; built-in names cannot be redefined. The body can use names
defined anywhere above the line where the shape is used.

```
sand = fabric(#c8b27a)
bag(x, y, z, a: 0) = cushion(0.5, 0.14, 0.28, soft: 0.6).rotate(0, a, 0).move(x, y + 0.07, z).mat(sand)
bottom = for i in 7: bag(i * 0.52 - 1.56, 0, 0)
top = for i in 6: bag(i * 0.52 - 1.3, 0.14, 0, a: 3)
export bottom, top
```

Lists: `rows[0]` is the first item, `rows[-1]` the last, `len(rows)` the count, `a + b` joins two
lists. `spline` also curves whole tables: rows of 4 or more numbers are smoothed column by column.

## Sculpted surfaces from cross-sections: loft() with 3D rings

`loft([ring, ring, ...])` skins closed rings of 3D points, point i to point i, exactly where you
put them. Every ring needs the same number of points; a ring may be hollow, tilted or bent, so
one loft can be a bucket seat, a car body or a padded upholstery panel. Write one function for
the cross-section and one table of sizes, then loop over the length:

```
sizes = spline([[0.20, 0.02, 0.03, 0.06], [0.26, 0.07, 0.04, 0.07], [0.24, 0.05, 0.03, 0.06], [0.14, 0.01, 0.03, 0.05]], 6)
half(w, side, z, back) = [[0.02, z], [w * 0.5, z], [w - 0.03, z + side], [w, z + side - 0.03], [w - 0.02, -back]]
both(l) = l + (for i in range(len(l) - 1, -1, -1): [-l[i][0], l[i][1]])
slice(s, y) = for p in spline(both(half(s[0], s[1], s[2], s[3])), 3, closed: 1): [p[0], y, p[1]]
shell = loft(for i in len(sizes): slice(sizes[i], i * 0.04)).mat(leather(#17171a))
export shell
```

Panels, piping (`sweep`) and `stitches` that reuse the same table follow the same surface;
`examples/gaming_chair.meshora` is built this way. A loft can be cut with `-` and melted into other shapes with `blend()`.

## Smooth, moulded shapes: blend()

`blend(a, b, c, r: 2cm)` melts shapes into one smooth surface: where parts touch or come
within `r` of each other they flow together with a soft fillet, the way upholstery, moulded
plastic, cast metal and living things look. Each area keeps the material of the part it came from,
with a clean border, so a red stripe or a pillow inside the blend is part of the same surface.

- Works on every closed shape: box, sphere, cylinder, cone, tube, torus, capsule, cushion, extrude,
  lathe, beam, rod, earlier blends, and also lofts, sweeps, cuts, bent, tapered, wrinkled or
  subdivided shapes (see `examples/controller.meshora`: lofted grips growing out of a body).
  Only an open surface (a single sheet, a shape with a hole in its skin) is added unchanged, with a
  warning. Creases sharper than the grid get a little softer: keep crisp panels outside the blend.
- `cut: groove` (or `cut: [a, b]`) carves shapes out with soft edges (`cut_r:` sets their
  rounding, default r / 2): seams, slots, finger grips.
- `.blend(r)` melts the parts of one shape, e.g. `(seat + bolsters).blend(3cm)`.
- `detail: 4mm` sets the grid size (default: fine enough for the thinnest part). Flat areas are
  simplified afterwards, so the file stays small.

## Mechanical parts and 3D printing

Gears, threads and fasteners are real, closed solids (watertight, ready to slice) with ISO sizes.
Write sizes with units: `bolt(8mm, 30mm)` is an M8 x 30 bolt. Their axis is Y, like `cylinder`.

```
brass = metal(#c9a227, rough: 0.3)
g1 = gear(20, 2mm, 8mm, hole: 8mm).mat(brass)
g2 = gear(12, 2mm, 8mm, hole: 6mm).rotate(0, 15, 0).move(32mm, 0, 0)   // 2mm * (20 + 12) / 2
b  = bolt(8mm, 30mm, head: socket).move(-30mm, 0, 0)
n  = nut(8mm, clear: 0.2mm).move(-30mm, -12mm, 0)
plate = (box(60mm, 6mm, 40mm) - cylinder(4.5mm, 10mm).move(20mm, 0, 0)).fillet(1.5mm)
```

- `gear(teeth, m, thick)`: m is the module (tooth size). Two gears mesh at center distance
  `m * (z1 + z2) / 2`; turn the second gear by `180 / z2` degrees when z2 is even (`%` helps:
  `180 / z2 * ((z2 + 1) % 2)`). `helix: 20` makes helical teeth. `clear: 0.1mm` gives printed gears play.
- `.fillet(r)` rounds every edge of a shape made of basic shapes and cuts, including the rim of a
  drilled hole and the inside corners of a slot.
- Only some edges: `.fillet(3mm, edges: top)` rounds the edges of the top face (and the rims of
  holes in it); `.chamfer(1mm, edges: [top, y])` cuts the top edges and the vertical edges flat
  at 45 degrees. Choices: `top bottom left right front back` (edges of the face that points that
  way, in world directions when you call it), `x y z` (straight edges running along that axis),
  `all`. Edges you do not pick stay sharp. Three rounded box edges meet in a ball corner.
  Works on boxes, cylinders, tubes, extrusions, gears and their cuts; outline corners of an
  extrusion are rounded with `rect(w, h, round: r)` instead. Calls can be chained:
  `box(...).chamfer(2mm, edges: top).fillet(4mm, edges: y)`.
  Boxes, cylinders, tubes, extrusions and gears joined with `+` or `union()` and cut with `-`
  get exact rounds and chamfers (fast, few triangles); other shapes are meshed from a field.
- The self-check notes parts that are not closed solids ("for 3D printing: ...").
- `--step part.step` writes cylinders, cones, spheres and tori as true curved CAD surfaces when
  the part is exactly that shape; other parts are exact flat-faceted solids.

## Moving parts: .hinge(), .slide(), .spin()

Doors, lids, drawers and wheels move in the finished model. Build the part closed, in its place,
and add one method at the end of the chain:

```
oak   = wood(#b98a58)
body  = (box(0.8, 1.0, 0.4) - box(0.76, 0.96, 0.4).move(0, 0, 0.02)).ground().mat(oak)
knob  = sphere(0.015).move(-0.03, 0.5, 0.235).mat(chrome())
door  = (box(0.396, 1.0, 0.02).move(-0.2, 0.5, 0.21).mat(oak) + knob).hinge([left, front], to: -110)
doors = door.mirror(x)
export body, doors
```

- `.hinge(place, to: degrees)`: turns around a line. The place is a side of the shape (`left`,
  `right`, `top`, `bottom`, `front`, `back`: the middle of that side), two sides that meet
  (`[left, front]`, `[back, top]`: that edge) or a point `[x, y, z]`. Knobs, handles and other small
  pieces do not shift the sides. The line runs along `axis: y`
  (doors) unless you say `x` or `z` (lids, flaps). Plus degrees turn counter-clockwise seen from
  the + end of the axis: a front door hinged `left` opens with `to: -110`, hinged `right` with
  `to: 110`; a lid hinged at the back with `axis: x, to: -100`; a tailgate hinged `[bottom, front]`
  falls open with `axis: x, to: 90`. `from: -30, to: 30` swings both ways (0 = as built).
- `.slide(x, y, z)`: moves that far: `drawer.slide(0, 0, 0.35)`.
- `.spin(axis)`: keeps turning around its center (or `at: [x, y, z]`): `wheel.spin(x)`.
  `turns: -1` turns the other way, `time: 4` is slower.
- **Parent and child:** what is inside the shape moves with it, moving parts too. In
  `drawer = (tray + flap.hinge(back, axis: x, to: -90)).slide(0, 0, 0.3)` the flap rides on the drawer.
- **Later moves** carry the hinge along: `door.mirror(x)` gives a second door that opens its own
  way, `wheel.move(...)`, `.array(...)` and `for` loops give wheels that each spin in place. Use
  `.mirror(x)` for the other side of a car: `.rotate(0, 180, 0)` also turns the spin around.
- **Shape first, move last:** cuts, `blend`, `union`, `.fillet`, `.bend` and the like make one new
  surface, so they are an error on a shape that already moves. Cut, then hinge.
- **Clips:** everything with the same clip name moves together: `open` for hinges and slides,
  `spin` for spins, or your own: `.slide(0, 0, 0.3, clip: top_drawer)`. `time: 2` is its length in
  seconds (default 1). A clip runs from built (closed) to the end; play it backwards to close.
- **Look at it:** `--preview open.png --pose open` draws the end of the clip, `--pose open:0.5` the
  middle, `--pose open,spin:0.1` two clips (also for `meshora check`; MCP, Python and npm: `pose`).
- **Self-check:** says when a moving part ends up inside another part, at the end or on the way,
  and what would be free (`the other way is free: to: 110`, `it is free up to 62 degrees`). Overlaps
  that are there as built (a hinge pin, a runner) are fine.
- **In the .glb:** each moving part is a node at its pivot, named like the variable, with its
  meshes as children and `extras` (`joint`, `axis`, `from`, `to` or `travel`, `clip`); each clip is a
  glTF animation. In a game play the clip, or turn the node yourself to open it part of the way:
  Godot `$AnimationPlayer.play("open")` or `door.rotation.y`; three.js
  `mixer.clipAction(THREE.AnimationClip.findByName(gltf.animations, 'open'))`. Godot plays a clip
  once; name it `clip: "spin-loop"` to make its importer loop it. Its importer also adds the other
  moving nodes to every clip, at rest, so playing one clip closes what another opened: to leave
  one drawer open while another moves, set the nodes yourself (`extras` has the limits).
- `--web`, `--phone`, `--merge` and `--lod` keep every moving part as its own mesh and all clips;
  only the still parts are joined. Each moving part costs at least one draw call.
- Bodies that bend (people, animals, cloth: skeletons and skinning) are not supported.

Examples: `meshora library cabinet` (doors), `drawer_desk` (drawers, a flap), `pickup_truck` (wheels,
doors, tailgate).

## Self-check

Every build prints a check after the report: parts that float (with the move that makes them touch
the nearest part), parts in exactly the same place (usually `.mirror(x)` of a part centered at
x = 0), parts hidden inside another part, a model below or above the floor, inside-out faces, and
parts that are not closed solids. Moving parts are also tried in motion. `meshora check chair.meshora` also writes `chair.check.png` with
front, side, top and iso views (MCP: the `meshora_check` tool returns that image), so you can look
at the model from all sides and fix it without another try.

## Tips for good models

- Avoid the "blocks stacked on blocks" look: soft and moulded objects are a `blend()` of a few
  basic shapes, and big parts get a real outline with `extrude(spline([...]), depth, round: r)`
  instead of a box. Keep hard parts (metal legs, wheels, frames) as separate shapes.

- Build each part at the origin, then `.rotate(...)` and `.move(...)` it into place.
  Order matters: rotate first, then move.
- Use `round:` on boxes and `extrude(..., round: r)` for soft furniture, cushions and plastic parts.
  Real objects almost never have perfectly sharp edges.
- Use `.mirror(x)` for symmetric parts, `.array(...)` for rows, `.radial(...)` for chair bases and spokes.
- Cut holes with `-`: `top - cylinder(0.03, 0.1).move(0.6, 0.74, -0.26)`. A cutter without a
  material takes the material of the shape being cut.
- Give every part a material with `.mat(...)`; textured presets are tileable and use real-world
  scale (`size` = meters per texture repeat). Use `.grain(y)` on vertical wooden parts.
- Iterate: preview, look, fix. Check proportions against real dimensions (a seat is ~0.45 m high,
  a desk ~0.75 m, a door ~2.0 m).

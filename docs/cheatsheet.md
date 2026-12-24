Meshora script -> textured .glb (Godot, three.js, Blender). Meters (5cm, 12mm ok), Y up, front = +Z, every shape starts centered on the origin. One statement per line; a line starting with . + - & continues the one above. // comments.
name = expr | export a, b (each a node) | set name = "chair" | set quality = low|medium|high
Shapes: box(w,h,d, round:r) sphere(r) cylinder(r,h, top:r2, round:r) cone(r,h) tube(r,h,thick) torus(r,thick) capsule(r,h) cushion(w,h,d, soft:0.35) plane(w,d) wedge(w,h,d) prism(sides,r,h) extrude(points,depth, round:r) lathe([[r,y],...]) beam(from,to,size) rod(from,to,r) sweep(profile,path) loft([sections],[heights]) or loft([rings of 3D points]) (point to point: seats, padded panels) text("SALE", size:0.1, depth:0.01) stitches(path)
Points (2D, XY plane): rect(w,h, round:r) circle(r) ngon(n,r) arc(r,from,to) spline([[x,y],...]) or [[x,y],...]
Methods: .move(x,y,z) .rotate(x,y,z) (degrees; rotate first, then move) .scale(s) .mirror(x) (adds mirrored copy) .array(n,dx,dy,dz) .radial(n) .mat(m) .grain(y) .bend(deg) .taper(s) .ground() .detail(high|low) (finer or lighter than the rest: high for piping and buttons)
Mechanical (axis Y, closed solids for 3D printing): gear(teeth, m: 2mm, thick, hole: 8mm, helix: 20) thread(d, h) bolt(8mm, 30mm, head: hex|socket) nut(8mm, clear: 0.2mm) washer(8mm). Gears mesh at distance m*(z1+z2)/2.
Moving parts (end of the chain; the .glb gets a pivot node and a named clip): door = (panel + knob).hinge(left, to: -110) turns on that side of the shape ([back, top] = that edge, or a point; axis: y by default; other way = other sign), drawer.slide(0, 0, 0.35), wheel.spin(x) around its center. Later .move / .mirror carry the hinge along; a moving part inside a moved group is its child. clip: name (default open, spin), time: seconds. --preview x.png --pose open:0.5 shows it; the self-check says what it hits.
Combine: a + b (group) | a - b (cut, one closed solid) | a & b (overlap) | union(a, b) (one solid) | .fillet(2mm) rounds all edges of shapes, cuts and gears; .fillet(2mm, edges: top) or .chamfer(1mm, edges: [top, y]) only those (top/bottom/left/right/front/back = edges of that face, x/y/z = edges along it), the rest stay sharp. Math: + - * / % (remainder)
blend(a, b, ..., r: 2cm, cut: c) melts closed shapes (lofts and sweeps too) into ONE smooth surface with soft fillets of radius r where they touch; each area keeps its part's material with a clean border. cut: shapes carved out softly (grooves, slots). .blend(r) melts the parts of one shape.
Loops: row = for i in 12: bag(i * 0.5, 0) (also for i in 2..8 = 2 to 7, for a in [0, 45, 90], range(0, 1, 0.25); list[0], list[-1], len(list), listA + listB; each round is its own part; the body may go on the next line).
Own shapes: bag(x, z, a: 0) = cushion(0.5, 0.14, 0.3).rotate(0, a, 0).move(x, 0.07, z), then bag(1, 0, a: 15).
Materials: m = leather(#c4161c, rough: 0.6). Presets: wood leather fabric metal chrome plastic rubber concrete marble brick tiles glass neon plain. Options: rough metal size glow opacity.

Rules for good-looking models (avoid the "blocks stacked on blocks" look):
1. Anything soft or moulded (seats, cushions, car bodies, handles, creatures, bottles) = blend() of a few basic shapes, r 1-4 cm. Pillows, bolsters and stripes go inside the blend so they melt into the body.
2. Give big parts a real silhouette: extrude(spline([...]), depth, round: 3cm) for backrests, panels, shields; lathe for round things.
3. Hard parts (metal legs, wheels, frames) stay separate shapes with small round: values.
4. Build each part at the origin, then rotate, then move. Use mirror(x) for left/right pairs.

Example (gaming chair seat + back, 7 lines):
blk = leather(#151515)
red = leather(#c4161c)
seat = blend(cushion(0.5, 0.1, 0.5).move(0, 0.48, 0).mat(blk), capsule(0.05, 0.5).rotate(90, 0, 0).move(0.23, 0.5, 0).mat(red).mirror(x), r: 3cm)
outline = spline([[-0.25, -0.4], [-0.21, 0], [-0.27, 0.3], [-0.17, 0.42], [0.17, 0.42], [0.27, 0.3], [0.21, 0], [0.25, -0.4]])
back = blend(extrude(outline, 0.1, round: 3cm).mat(blk), box(0.05, 0.7, 0.03, round: 1cm).move(0.15, 0, 0.05).mat(red).mirror(x), r: 1.5cm)
back = back.rotate(-10, 0, 0).move(0, 0.92, -0.24)
export seat, back

Each named shape (and each mirror/array/radial copy) is its own mesh in the .glb: name pieces you want to edit on their own.
Ready models to use or change (cars, trees, buildings, street, furniture, electronics, shop): meshora library, then meshora library car_sedan.
Check a build: meshora build chair.meshora -o chair.glb --preview chair.png (prints size, triangles, warnings and a self-check: floating, overlapping or hidden parts, each with the move that fixes it; --svg/--step/--stl/--3mf add a drawing, a CAD file and 3D-print files; --phone also writes light .mid.glb and .far.glb copies for games, add --web for three.js). meshora check chair.meshora also writes front/side/top/iso views. Errors name the line and the fix.

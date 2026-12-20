Meshora script -> textured .glb (Godot, three.js, Blender). Meters, Y up, front = +Z, shapes start centered on the origin. One statement per line.
name = expr | export a, b | set quality = low|medium|high | comments: //
set profile = web (half-size file for three.js, not Godot) | set lod = 2 (extra low-detail files) | set merge = on (one mesh)
Shapes: box(w,h,d, round:r) sphere(r) cylinder(r,h, top:r2) cone(r,h) tube(r,h,thick) torus(r,thick) capsule(r,h) cushion(w,h,d, soft:0.35) plane(w,d) wedge(w,h,d) prism(sides,r,h) extrude(points,depth, round:r) lathe([[r,y],...]) beam(from,to,size) rod(from,to,r) sweep(profile, path, twist:deg) loft([sections],[heights])
Points: rect(w,h, round:r) circle(r) ngon(n,r) arc(r,from,to) spline(pts) bezier(p0,p1,p2,p3) or [[x,y(,z)],...]
Methods: .move(x,y,z) .rotate(x,y,z) degrees .scale(s) .mirror(x) adds a mirrored copy .flip(x) .array(n,dx,dy,dz) .radial(n) .mat(m) .grain(y) .bend(deg, along:y, toward:z) .taper(s) .wrinkle(3mm) .subdivide(1) .ground() .center()
Text: text("SALE $5", size: 0.1, depth: 0.01) letters facing +Z, depth 0 = decal | stitches(path, every: 7mm) thread along a seam
Combine: a + b | cut: a - b | overlap: a & b | true union: union(a,b)
Materials: wood leather fabric metal chrome plastic rubber concrete marble brick tiles glass neon plain; first argument is the color, options rough metal size detail glow opacity photo. Real photo scans are used when available. Units: 5cm, 12mm.
Example:
oak = wood(#b98a58)
top = box(1.2, 0.04, 0.7, round: 6mm).move(0, 0.74, 0).mat(oak)
legs = box(0.04, 0.72, 0.04).move(0.55, 0.36, 0.3).mat(oak).grain(y).mirror(x).mirror(z)
export top, legs

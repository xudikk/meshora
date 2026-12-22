import sys
import bpy, bmesh, math
from mathutils import Vector
OUT=sys.argv[1]
bpy.ops.wm.read_factory_settings(use_empty=True)
MM=0.001; Z=24; M=2.0; PA=math.radians(20)
rp=Z*M/2; ra=rp+M; rf=rp-1.25*M; rb=rp*math.cos(PA); W=12; HUB=10; C=.5
inv=lambda a: math.tan(a)-a
half=lambda r: math.pi/(2*Z)+inv(PA)-(inv(math.acos(rb/r)) if r>rb else 0)
P=lambda r,a: Vector((r*math.cos(a),r*math.sin(a)))

def tooth_profile():
    # one flank as (radius, half angle), root -> tip, with a root fillet
    pitch=2*math.pi/Z; f=.6; hb=half(rb)
    fl=[(rf+f*(1-math.cos(t)), hb+(f*(1-math.sin(t)))/rf) for t in (0,math.pi/6,math.pi/3,math.pi/2)]
    fl+=[(rb+(ra-rb)*(i/7)**1.3, None) for i in range(8)]
    fl=[(r,half(r) if h is None else h) for r,h in fl]
    pts=[]
    for i in range(Z):
        a=i*pitch
        pts+=[P(r,a-h) for r,h in fl]+[P(ra,a)]+[P(r,a+h) for r,h in reversed(fl)]
        pts.append(P(rf,a+pitch/2))
    return pts

def inset(pts,d):  # CCW polygon, mitred inward offset
    o=[]; n=len(pts)
    for i,p in enumerate(pts):
        a=(p-pts[i-1]).normalized(); b=(pts[(i+1)%n]-p).normalized()
        na=Vector((-a.y,a.x)); nb=Vector((-b.y,b.x))
        o.append(p+(na+nb)*d/(1+na.dot(nb)))
    return o

def loft(name,rings):  # rings: [(z, pts2d)] bottom -> top
    bm=bmesh.new(); vs=[[bm.verts.new((p.x*MM,p.y*MM,z*MM)) for p in r] for z,r in rings]
    n=len(vs[0])
    for a,b in zip(vs,vs[1:]):
        for i in range(n): bm.faces.new((a[i],a[(i+1)%n],b[(i+1)%n],b[i]))
    bm.faces.new(vs[0][::-1]); bm.faces.new(vs[-1])
    me=bpy.data.meshes.new(name); bm.to_mesh(me); bm.free()
    ob=bpy.data.objects.new(name,me); bpy.context.collection.objects.link(ob); return ob
circ=lambda r,n: [P(r,2*math.pi*(i+.5)/n) for i in range(n)]
def rect(e): return [Vector(v) for v in ((0,-1.5-e),(6.5+e,-1.5-e),(6.5+e,1.5+e),(0,1.5+e))]

pro=tooth_profile(); ins=inset(pro,C)
gear=loft('Gear',[(0,ins),(C,pro),(W-C,pro),(W,ins)])
T=W+HUB
hub=loft('Hub',[(W/2,circ(12,96)),(T-C,circ(12,96)),(T,circ(12-C,96))])
zs=[(-1,1+C),(C,0),(T-C,0),(T+1,1+C)]
bore=loft('Bore',[(z,circ(5+e,64)) for z,e in zs])
key=loft('Key',[(z,rect(e)) for z,e in zs])
key.rotation_euler=(0,0,math.radians(130))  # turn keyway to the far side so it is visible
screw=loft('Screw',[(0,circ(2,32)),(20,circ(2,32))])
screw.rotation_euler=(math.pi/2,0,0); screw.location=(0,0,(W+HUB/2)*MM)  # along -Y

bpy.context.view_layer.objects.active=gear
for o,op in ((hub,'UNION'),(bore,'DIFFERENCE'),(key,'DIFFERENCE'),(screw,'DIFFERENCE')):
    m=gear.modifiers.new(o.name,'BOOLEAN'); m.object=o; m.operation=op; m.solver='EXACT'
    bpy.ops.object.modifier_apply(modifier=m.name)
    bpy.data.objects.remove(o)

bm=bmesh.new(); bm.from_mesh(gear.data)
bmesh.ops.remove_doubles(bm,verts=bm.verts,dist=1e-6)
bmesh.ops.triangulate(bm,faces=[f for f in bm.faces if len(f.verts)>4])
bad=sum(not e.is_manifold for e in bm.edges)
seen=set(); parts=0
for v in bm.verts:
    if v in seen: continue
    parts+=1; st=[v]; seen.add(v)
    while st:
        for e in st.pop().link_edges:
            for w in e.verts:
                if w not in seen: seen.add(w); st.append(w)
print('nonmanifold',bad,'parts',parts,'vol_mm3',bm.calc_volume()*1e9)
bm.to_mesh(gear.data); bm.free()
gear.data.polygons.foreach_set('use_smooth',[True]*len(gear.data.polygons))
gear.data.set_sharp_from_angle(angle=math.radians(28))

mat=bpy.data.materials.new('Steel'); mat.use_nodes=True
b=next(n for n in mat.node_tree.nodes if n.type=='BSDF_PRINCIPLED')
b.inputs['Base Color'].default_value=(.62,.63,.65,1)
b.inputs['Metallic'].default_value=1; b.inputs['Roughness'].default_value=.35
gear.data.materials.clear(); gear.data.materials.append(mat)
bpy.ops.export_scene.gltf(filepath=OUT,export_format='GLB')

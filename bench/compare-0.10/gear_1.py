import sys
import bpy, bmesh, os
from math import *
OUT=sys.argv[1]
bpy.ops.wm.read_factory_settings(use_empty=True)
# modelled in mm, scaled to metres at the end
Z,M,W,HUB=24,2.0,12.0,10.0
rp,ra,rr=Z*M/2,Z*M/2+M,Z*M/2-1.25*M
rb=rp*cos(radians(20)); C=.5
inv=lambda r:(lambda a:tan(a)-a)(acos(min(1,rb/r)))
half=lambda r:pi/(2*Z)+inv(rp)-inv(r)      # half tooth angle at radius r

def mesh(name,rings,N):
    """closed skin over stacked rings with N points each"""
    me=bpy.data.meshes.new(name); v=[p for r in rings for p in r]
    f=[(k*N+i,k*N+(i+1)%N,(k+1)*N+(i+1)%N,(k+1)*N+i) for k in range(len(rings)-1) for i in range(N)]
    f+=[tuple(reversed(range(N))),tuple(range((len(rings)-1)*N,len(rings)*N))]
    me.from_pydata(v,[],f); me.validate()
    o=bpy.data.objects.new(name,me); bpy.context.collection.objects.link(o); return o
def lathe(name,prof,N=96):
    return mesh(name,[[(r*cos(2*pi*i/N),r*sin(2*pi*i/N),z) for i in range(N)] for r,z in prof],N)

# tooth outline, CCW
flank=[(rb+(ra-rb)*(i/9)**1.5) for i in range(10)]
side=[(rr,half(rb)+.022),(rr+.22,half(rb)+.006)]+[(r,half(r)) for r in flank]
pts=[]
for t in range(Z):
    c=2*pi*t/Z
    for r,a in side: pts.append((r,c-a))
    pts.append((ra,c))
    for r,a in reversed(side): pts.append((r,c+a))
    pts.append((rr,c+pi/Z))
P=[(r*cos(a),r*sin(a)) for r,a in pts]; N=len(P)
def inset(d):
    q=[]
    for i in range(N):
        (x0,y0),(x,y),(x1,y1)=P[i-1],P[i],P[(i+1)%N]
        l0,l1=hypot(x-x0,y-y0),hypot(x1-x,y1-y)
        n0=(-(y-y0)/l0,(x-x0)/l0); n1=(-(y1-y)/l1,(x1-x)/l1)
        k=d/(1+n0[0]*n1[0]+n0[1]*n1[1])
        q.append((x+k*(n0[0]+n1[0]),y+k*(n0[1]+n1[1])))
    return q
I=inset(C); lv=lambda q,z:[(x,y,z) for x,y in q]
gear=mesh("Gear",[lv(I,0),lv(P,C),lv(P,W-C),lv(I,W)],N)
T=W+HUB
hub=lathe("hub",[(12,W/2),(12,T-C),(12-C,T)])
bore=lathe("bore",[(6.5,-1),(5,C),(5,T-C),(6.5,T+1)])
key=mesh("key",[[(-1.5,0,z),(1.5,0,z),(1.5,6.5,z),(-1.5,6.5,z)] for z in(-2,T+2)],4)
screw=lathe("screw",[(2,0),(2,15)],48)
screw.rotation_euler=(0,pi/2,0); screw.location=(0,0,W+HUB/2)
for o,op in((hub,'UNION'),(bore,'DIFFERENCE'),(key,'DIFFERENCE'),(screw,'DIFFERENCE')):
    m=gear.modifiers.new(o.name,'BOOLEAN'); m.object=o; m.operation=op; m.solver='EXACT'
bpy.context.view_layer.update()
me=bpy.data.meshes.new_from_object(gear.evaluated_get(bpy.context.evaluated_depsgraph_get()))
gear.modifiers.clear(); gear.data=me
for o in(hub,bore,key,screw): bpy.data.objects.remove(o)
bm=bmesh.new(); bm.from_mesh(me)
bmesh.ops.remove_doubles(bm,verts=bm.verts,dist=1e-4)
bmesh.ops.triangulate(bm,faces=[f for f in bm.faces if len(f.verts)>4])
for v in bm.verts: v.co*=.001
bad=sum(not e.is_manifold for e in bm.edges)
seen=set(); parts=0
for v in bm.verts:
    if v in seen: continue
    parts+=1; st=[v]; seen.add(v)
    while st:
        for e in st.pop().link_edges:
            for w in e.verts:
                if w not in seen: seen.add(w); st.append(w)
print("nonmanifold",bad,"parts",parts,"volume_cm3",bm.calc_volume(signed=True)*1e6)
bm.to_mesh(me); bm.free()
me.shade_smooth(); me.set_sharp_from_angle(angle=radians(30))
mat=bpy.data.materials.new("Steel"); mat.use_nodes=True
b=next(n for n in mat.node_tree.nodes if n.type=='BSDF_PRINCIPLED')
b.inputs["Base Color"].default_value=(.62,.64,.66,1); b.inputs["Metallic"].default_value=1; b.inputs["Roughness"].default_value=.35
me.materials.clear(); me.materials.append(mat)
for p in me.polygons: p.material_index=0
bpy.ops.export_scene.gltf(filepath=OUT,export_format='GLB',export_apply=True)

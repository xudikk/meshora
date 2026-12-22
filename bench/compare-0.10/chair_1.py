import sys
import bpy, bmesh, os
from math import *
from mathutils import Matrix, Vector
bpy.ops.wm.read_factory_settings(use_empty=True)
def mat(n,c,r,m=0):
    M=bpy.data.materials.new(n); M.use_nodes=True
    b=next(x for x in M.node_tree.nodes if x.type=='BSDF_PRINCIPLED')
    b.inputs['Base Color'].default_value=(*c,1); b.inputs['Roughness'].default_value=r; b.inputs['Metallic'].default_value=m
    return M
BLK=mat('BlackLeather',(.018,.018,.02),.6); RED=mat('RedLeather',(.6,.012,.02),.55)
CHR=mat('Chrome',(.8,.81,.83),.15,1); PLA=mat('BlackPlastic',(.03,.03,.033),.45)
BACK=Matrix.Translation((0,.2,.47))@Matrix.Rotation(radians(-10),4,'X')
I=Matrix()
def add(n,bm,mats,M=I,bevel=0,seg=3):
    bmesh.ops.recalc_face_normals(bm,faces=bm.faces)
    me=bpy.data.meshes.new(n); bm.to_mesh(me); bm.free(); me.transform(M)
    for m in mats: me.materials.append(m)
    o=bpy.data.objects.new(n,me); bpy.context.collection.objects.link(o)
    for p in me.polygons: p.use_smooth=True
    if bevel:
        b=o.modifiers.new('b','BEVEL'); b.width=bevel; b.segments=seg; b.limit_method='ANGLE'; b.angle_limit=radians(35)
        o.modifiers.new('w','WEIGHTED_NORMAL')
    return o
def box(n,s,c,m,bevel,M=I,seg=3):
    bm=bmesh.new(); bmesh.ops.create_cube(bm,size=1,matrix=Matrix.Translation(c)@Matrix.Diagonal((*s,1)))
    return add(n,bm,[m],M,bevel,seg)
def cyl(n,r1,r2,h,M,m,bevel=.003,v=32):
    bm=bmesh.new(); bmesh.ops.create_cone(bm,cap_ends=True,segments=v,radius1=r1,radius2=r2,depth=h)
    return add(n,bm,[m],M,bevel,2)
def se(t,e): return copysign(abs(cos(t))**e,cos(t)),copysign(abs(sin(t))**e,sin(t))
def interp(K,t):
    # catmull-rom through equally spaced keys
    x=t*(len(K)-1); i=min(int(x),len(K)-2); f=x-i
    g=lambda j:Vector(K[max(0,min(len(K)-1,j))])
    a,b,c,d=g(i-1),g(i),g(i+1),g(i+2)
    return .5*(2*b+(c-a)*f+(2*a-5*b+4*c-d)*f*f+(3*b-a-3*c+d)*f**3)
def loft(n,keys,axis,M=I,N=28,R=28,e=.7,red=None,cap=.07):
    """keys: (s,c1,c2,h1,h2) position along axis, centre and half sizes; ends are rounded"""
    bm=bmesh.new(); rows=[]
    for k in range(N+1):
        t=(1-cos(pi*k/N))/2; s,c1,c2,h1,h2=interp(keys,t)
        d=min(t,1-t)/cap; q=1 if d>=1 else max(.02,(1-(1-d)**2.5)**(1/2.5))
        row=[]
        for j in range(R):
            u,v=se(2*pi*j/R,e); p=(c1+u*h1*q,c2+v*h2*q)
            row.append(bm.verts.new((p[0],p[1],s) if axis=='Z' else (p[0],s,p[1])))
        rows.append(row)
    for a,b in zip(rows,rows[1:]):
        for j in range(R):
            f=bm.faces.new((a[j],a[(j+1)%R],b[(j+1)%R],b[j]))
            if red and red[0]<=(j+.5)*360/R<=red[1]: f.material_index=1
    bm.faces.new(rows[0]); bm.faces.new(rows[-1])
    return add(n,bm,[BLK,RED],M)
def pillow(n,s,c,M,m,e=.55):
    bm=bmesh.new(); U,V=40,20; rows=[]
    for i in range(V+1):
        cv,sv=se(-pi/2+pi*i/V,.9)
        if i in(0,V): cv=0
        rows.append([bm.verts.new((c[0]+s[0]/2*cv*se(2*pi*j/U,e)[0],c[1]+s[1]/2*sv,c[2]+s[2]/2*cv*se(2*pi*j/U,e)[1])) for j in range(U)])
    for a,b in zip(rows,rows[1:]):
        for j in range(U): bm.faces.new((a[j],a[(j+1)%U],b[(j+1)%U],b[j]))
    bmesh.ops.remove_doubles(bm,verts=bm.verts,dist=1e-5)
    return add(n,bm,[m],M)

# ---- base
cyl('Hub',.05,.042,.075,Matrix.Translation((0,0,.115)),CHR,.006)
for i in range(5):
    A=Matrix.Rotation(2*pi*i/5-pi/2,4,'Z')
    bm=bmesh.new(); vs=[]
    for x,w,z0,z1 in((.02,.034,.085,.145),(.17,.028,.082,.128),(.315,.019,.078,.102)):
        vs.append([bm.verts.new(p) for p in((x,-w,z0),(x,w,z0),(x,w*.7,z1),(x,-w*.7,z1))])
    for a,b in zip(vs,vs[1:]):
        for j in range(4): bm.faces.new((a[j],a[(j+1)%4],b[(j+1)%4],b[j]))
    bm.faces.new(vs[0]); bm.faces.new(vs[-1])
    add('Spoke%d'%i,bm,[CHR],A,.007)
    C=A@Matrix.Translation((.297,0,0))@Matrix.Rotation(radians(35+50*i),4,'Z')
    cyl('Stem%d'%i,.008,.008,.04,C@Matrix.Translation((0,0,.068)),CHR,0,12)
    C=C@Matrix.Translation((.012,0,0))
    for s in(-1,1): cyl('Wheel%d%d'%(i,s),.03,.03,.02,C@Matrix.Translation((0,s*.015,.03))@Matrix.Rotation(pi/2,4,'X'),PLA,.005,24)
    for s in(-1,1): cyl('Cap%d%d'%(i,s),.014,.014,.003,C@Matrix.Translation((0,s*.0258,.03))@Matrix.Rotation(pi/2,4,'X'),RED,0,20)
    box('Hood%d'%i,(.036,.012,.034),(-.004,0,.046),PLA,.004,C)
cyl('LiftOuter',.028,.028,.13,Matrix.Translation((0,0,.21)),PLA)
cyl('LiftInner',.016,.016,.16,Matrix.Translation((0,0,.31)),CHR)
box('Mechanism',(.2,.26,.04),(0,0,.375),PLA,.01)
cyl('Lever',.006,.006,.2,Matrix.Translation((.17,-.05,.375))@Matrix.Rotation(pi/2,4,'Y'),CHR,.002,12)
box('LeverKnob',(.05,.028,.012),(.28,-.05,.375),PLA,.005)
# ---- seat
box('SeatBase',(.46,.48,.07),(0,-.02,.425),BLK,.025,seg=4)
loft('SeatCushion',[(-.285,0,.435,.17,.045),(-.2,0,.447,.17,.053),(-.03,0,.445,.17,.053),(.2,0,.445,.17,.05)],'Y',e=.4)
for s in(-1,1):
    loft('SeatBolster%d'%s,[(-.28,s*.205,.445,.05,.05),(-.15,s*.21,.462,.055,.07),(.05,s*.212,.468,.055,.077),(.22,s*.205,.46,.05,.065)],'Y',red=(95,160) if s>0 else (20,85))
    box('SeatStripe%d'%s,(.022,.36,.01),(s*.085,-.045,.4975),RED,.004)
# ---- back
loft('BackCore',[(0,0,.0,.19,.04),(.2,0,.0,.2,.042),(.42,0,0,.225,.042),(.62,0,0,.185,.04),(.83,0,0,.15,.034)],'Z',BACK,e=.4,cap=.05)
for s in(-1,1):
    loft('BackWing%d'%s,[(.03,s*.2,-.03,.04,.06),(.22,s*.212,-.04,.045,.075),(.43,s*.238,-.04,.05,.078),(.6,s*.192,-.025,.043,.058),(.79,s*.14,-.01,.03,.042)],'Z',BACK,red=(200,265) if s>0 else (275,340))
    loft('BackStripe%d'%s,[(.1,s*.085,-.04,.011,.007),(.4,s*.095,-.041,.011,.007),(.6,s*.085,-.04,.011,.007)],'Z',BACK,red=(0,360),R=12)
    cyl('Hinge%d'%s,.045,.045,.025,Matrix.Translation((s*.262,.2,.46))@Matrix.Rotation(pi/2,4,'Y'),PLA,.006)
box('BackPanel',(.2,.012,.42),(0,.041,.4),RED,.005,BACK)
pillow('Headrest',(.25,.1,.15),(0,-.075,.7),BACK,BLK)
pillow('Lumbar',(.29,.11,.19),(0,-.075,.17),BACK,BLK)
box('HeadStripe',(.05,.008,.085),(0,-.123,.7),RED,.003,BACK)
box('LumbarStripe',(.05,.008,.11),(0,-.128,.17),RED,.003,BACK)
# ---- arms
for s in(-1,1):
    box('ArmBracket%d'%s,(.23,.07,.018),(s*.205,.0,.386),PLA,.005)
    box('ArmPost%d'%s,(.028,.07,.2),(s*.306,0,.477),PLA,.008)
    box('ArmSlide%d'%s,(.018,.05,.12),(s*.306,0,.62),CHR,.005)
    box('ArmPad%d'%s,(.085,.26,.032),(s*.306,-.02,.69),BLK,.013,seg=4)
bpy.ops.export_scene.gltf(filepath=sys.argv[1],export_format='GLB',export_apply=True)

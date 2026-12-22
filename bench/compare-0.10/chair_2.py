import sys
import bpy, bmesh, math
from mathutils import Vector as V, Matrix as M
bpy.ops.wm.read_factory_settings(use_empty=True)
def mat(n,c,r,m):
    k=bpy.data.materials.new(n); k.use_nodes=True
    b=next(x for x in k.node_tree.nodes if x.type=='BSDF_PRINCIPLED')
    b.inputs['Base Color'].default_value=(*c,1); b.inputs['Roughness'].default_value=r; b.inputs['Metallic'].default_value=m
    return k
BLK=mat('BlackLeather',(.018,.018,.02),.6,0); RED=mat('RedLeather',(.6,.012,.015),.55,0)
CHR=mat('Chrome',(.8,.81,.83),.16,1); PLA=mat('BlackPlastic',(.03,.03,.032),.45,0)
def finish(bm,name,mats,xf=M()):
    bmesh.ops.recalc_face_normals(bm,faces=bm.faces)
    me=bpy.data.meshes.new(name); bm.to_mesh(me); bm.free(); me.transform(xf)
    for m in mats: me.materials.append(m)
    me.shade_smooth()
    o=bpy.data.objects.new(name,me); bpy.context.collection.objects.link(o)
    return o
def lerp(tab,s):
    for (a,p),(b,q) in zip(tab,tab[1:]):
        if s<=b:
            t=max(0,(s-a)/(b-a)); t=t*t*(3-2*t); return p+(q-p)*t
    return tab[-1][1]
def ss(a,b,x):
    t=min(1,max(0,(x-a)/(b-a))); return t*t*(3-2*t)
def loft(name,L,wf,tf,bf,colf,pos,mats,rows=34,e=.035,nf=30,crown=0,off=lambda s:0):
    """cushion: rounded section swept along s; pos(x,d,s)->world, d = padded side"""
    S=[e*(1-math.cos(math.pi/2*i/5)) for i in range(5)]
    S+= [e+(L-2*e)*i/rows for i in range(rows+1)]+[L-x for x in reversed(S)]
    bm=bmesh.new(); rings=[]
    for s in S:
        q=min(s,L-s,e)/e; k=math.sqrt(max(0,1-(1-q)**2)); k=max(k,.06)
        w=wf(s)-e*.8*(1-k); t=tf(s)*k; r=t/2; h=w-r; P=[]
        for i in range(nf+1): P.append((-h+2*h*i/nf,r))
        for i in range(1,8): a=math.pi/2-math.pi*i/8; P.append((h+r*math.cos(a),r*math.sin(a)))
        for i in range(15): P.append((h-2*h*i/14,-r))
        for i in range(1,8): a=-math.pi/2-math.pi*i/8; P.append((-h+r*math.cos(a),r*math.sin(a)))
        ring=[]
        for x,d in P:
            u=abs(x)/w; b=bf(s)*ss(.5,.82,u)*(1 if d>0 else .5)
            c=crown*(1-u*u)*k if d>0 else 0
            ring.append(bm.verts.new(pos(x,d+b+c+off(s),s)))
        rings.append(ring)
    n=len(rings[0])
    for j in range(len(S)-1):
        for i in range(n):
            f=bm.faces.new((rings[j][i],rings[j][(i+1)%n],rings[j+1][(i+1)%n],rings[j+1][i]))
            f.material_index=colf(abs((i+.5)/nf*2-1) if i<nf else (2 if i<nf+8 or i>=n-8 else 3),(S[j]+S[j+1])/2)
    bm.faces.new(rings[0]); bm.faces.new(rings[-1])
    return finish(bm,name,mats)
def box(name,size,loc,m,bev=.008,rot=M(),taper=1):
    bm=bmesh.new(); bmesh.ops.create_cube(bm,size=1)
    for v in bm.verts:
        k=taper if v.co.x>0 else 1
        v.co=V((v.co.x*size[0],v.co.y*size[1]*k,v.co.z*size[2]*k))
    bmesh.ops.bevel(bm,geom=bm.edges[:],offset=bev,segments=3,affect='EDGES',profile=.5)
    return finish(bm,name,[m],M.Translation(loc)@rot)
def lathe(name,prof,m,xf=M(),seg=32):
    """profile (r,z) with hard corners duplicated"""
    bm=bmesh.new(); R=[[bm.verts.new((r*math.cos(2*math.pi*i/seg),r*math.sin(2*math.pi*i/seg),z)) for i in range(seg)] for r,z in prof]
    for a,b in zip(R,R[1:]):
        for i in range(seg): bm.faces.new((a[i],a[(i+1)%seg],b[(i+1)%seg],b[i]))
    bm.faces.new(R[0]); bm.faces.new(R[-1])
    return finish(bm,name,[m],xf)
def cyl(name,r,z0,z1,m,xf=M(),b=.003,seg=32):
    return lathe(name,[(r-b,z0),(r-b*.3,z0+b*.3),(r,z0+b),(r,z1-b),(r-b*.3,z1-b*.3),(r-b,z1)],m,xf,seg)
# --- seat (s from rear to front)
loft('Seat',.54,lambda s:lerp([(0,.235),(.25,.262),(.54,.255)],s),lambda s:.105,
     lambda s:lerp([(0,.03),(.2,.05),(.42,.035),(.54,.005)],s),
     lambda u,s:1 if .5<u<.6 or (.6<u<1.1 and .1<s<.36) else 0,
     lambda x,d,s:V((x,.27-s,.44+d)),[BLK,RED],crown=.008,off=lambda s:-.03*ss(.40,.54,s))
# --- backrest, local frame hinged at seat rear, reclined
H=M.Translation((0,.245,.455))@M.Rotation(math.radians(-11),4,'X')
bk=lambda d0,s0:(lambda x,d,s:H@V((x,-(d+d0),s+s0)))
W=[(0,.185),(.12,.20),(.36,.225),(.54,.272),(.64,.262),(.76,.175),(.86,.15)]
loft('Backrest',.86,lambda s:lerp(W,s),lambda s:.095-.02*s/.86,
     lambda s:lerp([(0,.035),(.15,.06),(.55,.065),(.72,.02),(.86,0)],s),
     lambda u,s:1 if (.5<u<.6 and s<.8) or (.6<u<2.5 and .40<s<.62) else 0,
     bk(0,0),[BLK,RED],rows=44,crown=.01)
def pillow(n,L,w,t,d0,s0):
    loft(n,L,lambda s:w,lambda s:t*(.55+.45*math.sin(math.pi*s/L)),lambda s:0,
      lambda u,s:1 if u<.2 else 0,bk(d0,s0),[RED,BLK],rows=14,e=.03,nf=30,crown=.022)
pillow('HeadrestPillow',.15,.125,.06,.065,.655)
pillow('LumbarPillow',.19,.155,.06,.07,.10)

RY=M.Rotation(math.pi/2,4,'Y')
for x in(-1,1):
    cyl('Hinge',.05,-.014,.014,PLA,M.Translation((x*.203,.25,.46))@RY)
    cyl('HingeCap',.026,-.018,.018,CHR,M.Translation((x*.205,.25,.46))@RY)
    box('HingeArm',(.016,.20,.05),(x*.203,.17,.425),PLA,.005,M.Rotation(math.radians(20),4,'X'))
    box('ArmBracket',(.20,.07,.016),(x*.225,.03,.385),PLA,.005)
    box('ArmPost',(.026,.065,.17),(x*.312,.03,.462),PLA,.007)
    box('ArmPostInner',(.018,.045,.16),(x*.312,.03,.60),CHR,.005)
    box('ArmPadBase',(.06,.16,.016),(x*.312,.01,.678),PLA,.005)
    box('ArmPad',(.085,.27,.032),(x*.312,-.005,.70),BLK,.013)
# --- mechanism, gas lift, base
box('SeatPlate',(.30,.30,.018),(0,.02,.385),PLA,.005)
box('TiltMechanism',(.15,.22,.05),(0,.02,.355),PLA,.012)
cyl('Lever',.006,.05,.25,CHR,M.Translation((0,-.03,.355))@RY); cyl('LeverKnob',.012,.23,.29,PLA,M.Translation((0,-.03,.355))@RY)
cyl('GasPiston',.015,.2,.34,CHR); cyl('GasLift',.027,.09,.25,PLA); cyl('GasCollar',.034,.145,.165,CHR)
cyl('Hub',.05,.085,.15,CHR,b=.01)
for i in range(5):
    A=M.Rotation(math.radians(-90+72*i),4,'Z')
    box('Spoke',(.29,.07,.05),A@V((.175,0,.103)),CHR,.009,A@M.Rotation(math.radians(5),4,'Y'),.62)
    T=A@M.Translation((.302,0,0))
    cyl('CasterStem',.011,.045,.105,CHR,T)
    T=T@M.Rotation(math.radians(35+50*i),4,'Z')@M.Translation((.012,0,.03))@M.Rotation(math.pi/2,4,'X')
    for s in(-1,1):
        U=T@M.Translation((0,0,s*.0165))
        cyl('CasterWheel',.03,-.010,.010,PLA,U,.004,28); cyl('WheelCap',.017,-.0115,.0115,RED,U,.002,20)
    cyl('CasterHood',.022,-.007,.007,PLA,T)
bpy.ops.export_scene.gltf(filepath=sys.argv[1],export_format='GLB')

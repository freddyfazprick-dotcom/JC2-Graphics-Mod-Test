# runs whole patched pixel shaders in the SM4 interpreter and compares every new part with a direct reference
import sys,re,math,numpy as np
import os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from jc2bundle import read
import sm4patch as P, sm4interp as I
src,dst=sys.argv[1:3]
A={s['name']:s['data'] for s in read(src)['fs']}; B={s['name']:s['data'] for s in read(dst)['fs']}
rng=np.random.default_rng(1); nz=lambda v:v/np.linalg.norm(v)
def scene(wp_reg,nrm_reg,tan_reg,cam_dist=6.0,lights=True,power=30.0,hgt=None,sun=None,view=None):
    N=np.array([0,1.0,0]); T=np.array([1.0,0,0]); wp=np.array([10.0,2.0,20.0])
    vd=nz(view if view is not None else np.array([0.5,0.8,0.3])); cam=wp+vd*cam_dist; L=nz(sun if sun is not None else np.array([-0.4,0.7,0.2]))
    cb={f'cb0[{i}]':np.zeros(4) for i in range(160)}
    for c,n in (('cb1',16),('cb2',8),('cb4',8)):
        for i in range(n): cb[f'{c}[{i}]']=np.zeros(4)
    cb['cb0[0]']=np.array([0,0,1,0]); cb['cb0[1]']=np.array([1,.95,.9,0]); cb['cb0[3]']=np.array([1,.95,.9,0]); cb['cb0[4]']=np.append(-L,0); cb['cb0[5]']=np.append(cam,0)
    cb['cb0[10]']=np.array([.3,.35,.4,0]); cb['cb0[11]']=np.array([.2,.2,.18,0]); cb['cb0[8]']=np.array([0.01,0.5,0,0]); cb['cb1[0]']=np.array([0,0,0,1.0]); cb['cb1[1]']=np.array([0,0,0,100.0]); cb['cb1[1]']=np.array([0,0,0,100.0])
    cb['cb2[0]']=np.array([power,0,0,0.9]); cb['cb2[1]']=np.array([0,0,0,power]); 
    li=[(wp+np.array([1.5,2,0.5]),1/36,[2,1.6,1]),(wp+np.array([-2,1.0,1]),1/49,[.4,.5,1]),(wp+np.array([0,3,-1]),1/64,[.3,.3,.3]),(wp+np.array([3,1,3]),1/64,[.2,.6,.2])]
    for k,(p,w,c) in enumerate(li): cb[f'cb0[{k+16}]']=np.append(p,w); cb[f'cb0[{k+81}]']=np.append(c,0)
    v={f'v{i}':np.zeros(4) for i in range(13)}
    v['v1']=np.array([.37,.61,.2,.3]); v['v3']=np.array([.5,.5,.5,0.0]); v['v9']=np.ones(4); v['v2']=np.array([.1,.2,0,-1])
    if wp_reg=='v7': v['v2']=np.append(N,0); v['v8']=np.append(T,.4); v['v9']=np.array([0,0,1.0,.4]); v['v10']=np.ones(4); v['v3']=np.array([.2,.3,0,-1])
    v[wp_reg]=np.append(wp,0.0)
    if wp_reg=='v8': v[nrm_reg]=np.append(N,0); v[tan_reg]=np.append(T,1)
    for r in('v10','v11'):
        if not(wp_reg=='v7' and r=='v10'): v[r]=np.full(4,np.float32(np.frombuffer(b'\xff\xff\xff\xff',np.float32)[0]))
    def height(u): return hgt(u) if hgt else 1.0
    def tex(name,uv,lod=None):
        if name=='t0': return np.array([.5,.45,.4,1])
        if name=='t1': return np.array([.62,.45,.93,height(uv)])
        if name=='t2': return np.array([.35,.6,0,1])
        if name=='t6': return np.array([1,2,3,4],np.uint32) if lights else np.zeros(4,np.uint32)
        if name=='t4': return np.array([.5,.6,.7,1])
        if name=='t10': return np.array([1,1,1,1.0])
        return np.ones(4)
    UVS=0.25     # texture repeats every 4 m, u along x, v along z
    px=0.004
    def deriv(ax,op):
        a=np.array([px,0,0]) if ax=='x' else np.array([0,0,px*1.4])
        if op.startswith(wp_reg): d=np.append(a,0)
        else: d=np.array([a[0]*UVS,a[2]*UVS,0,0])
        s=op.split('.')[1]; return np.array([d['xyzw'.index(c)] for c in s])
    return cb,v,tex,deriv,dict(N=N,L=L,V=vd,wp=wp,lights=li,UVS=UVS)
class M(I.Machine):
    pass
def run(blob,sc):
    cb,v,tex,deriv,_=sc; t=P.Program(blob).text(); m=M(cb,v,tex,deriv)
    lines=[]
    for l in t:
        if l.startswith('resinfo'): l=re.sub(r'resinfo (r\d+)\.xy,.*',r'mov \1.xy, l(1024, 1024, 0, 0)',l)
        lines.append(l)
    o,r=m.run(lines); return o,r,m
def ggx_ref(N,V,L,p,mask):
    a2=min(max(2/(p+2)*(1.35-.7*mask)**2 if mask is not None else 2/(p+2),.002),1); a=math.sqrt(a2); H=nz(V+L)
    nl=max(N@L,0);nv=max(abs(N@V),1e-3);nh=max(N@H,0);lh=max(L@H,0)
    D=a2/((nh*nh*(a2-1)+1)**2); vis=nl/max(2*nl*nv*(1-a)+(nl+nv)*a,1e-4)
    return min(D*vis*(1+8*(1-lh)**5)/6,8)
if __name__=='__main__':
    names=[('general','v8','v6','v7'),('generalreflection','v8','v6','v7'),('facade','v7','v2','v8'),('facadewithsnow','v7','v2','v8')]
    for n,wpr,nr,tr in names:
        nt=np.array([.62,.45,.93])*2-1; nt/=np.linalg.norm(nt)
        for power in (8.,30.,200.):
            sc=scene(wpr,nr,tr,power=power,lights=False); o0,_,_=run(A[n],sc); o1,_,_=run(B[n],sc)
            sl=scene(wpr,nr,tr,power=power,lights=True); o2,_,_=run(A[n],sl); o3,_,_=run(B[n],sl)
            print(f'{n:18s} p={power:5.0f}  old {o0["o0"][:3].round(4)} new {o1["o0"][:3].round(4)} | lamps old {o2["o0"][:3].round(4)} new {o3["o0"][:3].round(4)} finite {all(np.isfinite(o3["o0"]))}')
    # 1. the highlight itself: random directions, sun only; difference (full - mask 0) must equal the reference formula
    print('--- GGX against the reference')
    worst=0
    for _ in range(40):
        view=nz(rng.normal(size=3)*[1,0,1]+[0,rng.uniform(.15,1.5),0]); sun=nz(rng.normal(size=3)*[1,0,1]+[0,rng.uniform(.1,1.5),0]); p=float(rng.choice([4,16,40,150,600]))
        sc=scene('v8','v6','v7',lights=False,power=p,view=view,sun=sun); o,_,m=run(B['general'],sc)
        base=sc[2]
        def nospec(name,uv,lod=None,base=base):
            r=np.array(base(name,uv,lod)); 
            if name=='t2': r=np.array([r[0],0,0,1]) if False else r
            return r
        cb=dict(sc[0]); cb['cb0[1]']=np.zeros(4); o2,_,_=run(B['general'],(cb,)+sc[1:])
        N=np.array([.62,.45,.93])*2-1; N/=np.linalg.norm(N); T_=np.array([1,0,0.]); B_=np.cross(np.array([0,1,0.]),T_); Nw=nz(T_*N[0]+B_*N[1]+np.array([0,1,0.])*N[2]); 
        ref=ggx_ref(Nw,sc[4]['V'],sc[4]['L'],p,.6)*.6; got=(o['o0'][0]-o2['o0'][0]); worst=max(worst,abs(got-ref)/max(ref,1e-3))
    print('worst relative error',f'{worst:.2e}')
    # 2. relief: shifted UV against a fine ray march; shader with height maps vs none
    print('--- parallax against a 4000-step ray march')
    hgt=lambda uv: .5+.5*math.tanh(4*math.sin(uv[0]*2*math.pi*9)*math.cos(uv[1]*2*math.pi*8))
    for n,wpr,nr,tr in names:
        rng=np.random.default_rng(7); errs=[];shift=[];fl=0;shd=[]
        for _ in range(30):
            view=nz(np.array([rng.normal(),rng.uniform(.5,2),rng.normal()])); sun=nz(np.array([rng.normal(),rng.uniform(.3,1.2),rng.normal()])); d=rng.uniform(1,20)
            sc=scene(wpr,nr,tr,cam_dist=d,view=view,sun=sun,hgt=hgt); sc[1]['v1'][:2]=rng.uniform(0,1,2); o,r,m=run(B[n],sc); uv0=sc[1]['v1'][:2]
            T=P.Program(A[{'general':'generalplspec','facade':'facadeplspec','facadewithsnow':'facadeplspecwithsnow'}.get(n,n)]).temps(); 
            t=P.Program(B[n]).text(); reg=re.search(r'(r\d+)\.xyxx, t0',next(l for l in t if ', t0.xyzw, s0' in l)).group(1)
            got=r[reg]; V=sc[4]['V']; UV=sc[4]['UVS']; fade=min(1,max(0,1-d/45))*min(1,max(0,(4-max(.004,.0056)*UV*1024)/3))
            off=-np.array([V[0],V[2]])/max(V[1],.25)*UV*.05*fade; off=np.clip(off,-.08,.08)
            s=np.linspace(0,1,4001); h=np.array([hgt(uv0+off*x) for x in s]); k=np.argmax(h>=1-s); ref=uv0+off*s[k]
            errs.append(np.abs(got[:2]-ref).max()); shift.append(np.abs(ref-uv0).max()); shd.append(got[2])
        print(f'{n:18s} UV error mean {np.mean(errs)*1024:.2f} max {np.max(errs)*1024:.2f} texels at 1024, shift mean {np.mean(shift)*1024:.1f} max {np.max(shift)*1024:.1f}; self-shadow {min(shd):.2f}..{max(shd):.2f}')
    sc=scene('v8','v6','v7'); o,r,m=run(B['general'],sc); reg=re.search(r'(r\d+)\.xyxx, t0',next(l for l in P.Program(B['general']).text() if ', t0.xyzw, s0' in l)).group(1); print('no height -> uv unchanged:', np.allclose(r[reg][:2],sc[1]['v1'][:2]), 'shadow', r[reg][2])

import sys, numpy as np
sys.path.insert(0,'/home/user/JC2-Clean-Remaster/Tools'); sys.path.insert(0,'/tmp/claude-0/s/369473292985/scratchpad')
import jc2_lambert_pbr as L
from sm4interp import Machine, u32
T=20
# ---------------- test 2: specular vs Python GGX reference
def ggx_ref(N,V,Ldir,sun,shadow,ao,B,alb,c10,c11):
    N=N/np.linalg.norm(N); V=V/np.linalg.norm(V)
    metal=1.0 if B<0.5 else 0.0
    rough=max(np.clip((B-(0 if metal else 0.5))*2,0,1),0.08); a=rough*rough
    F0=0.04+metal*(alb-0.04)
    H=(V+Ldir); H/=np.linalg.norm(H)
    NL=np.clip(N@Ldir,0,1); NV=max(N@V,1e-3); NH=np.clip(N@H,0,1); VH=np.clip(V@H,0,1)
    a2=a*a; D=a2/(np.pi*(NH*NH*(a2-1)+1)**2)
    k=(rough+1)**2/8; Vis=1/(4*(NL*(1-k)+k)*(NV*(1-k)+k))
    F=F0+(1-F0)*(1-VH)**5
    sunspec=D*Vis*F*NL*shadow*sun
    R=2*NV*N-V; t=np.clip(R[1]*0.5+0.5,0,1); sky=c11+t*(c10-c11)
    r=rough*np.array([-1,-0.0275,-0.572,0.022])+np.array([1,0.0425,1.04,-0.04])
    a004=min(r[0]*r[0],2**(-9.28*NV))*r[0]+r[1]; AB=np.array([-1.04,1.04])*a004+r[2:]
    env=sky*(F0*AB[0]+AB[1])*ao
    return sunspec+env, alb*(1-metal)
worst=0
for trial in range(400):
    rng=np.random.default_rng(trial)
    N=rng.normal(size=3); N[1]=abs(N[1]); Ldir=rng.normal(size=3); Ldir/=np.linalg.norm(Ldir)
    P=rng.normal(size=3)*20; cam=rng.normal(size=3)*20
    sun=rng.random(3)*3; c10=rng.random(3); c11=rng.random(3); alb=rng.random(3)
    shadow, ao, B = rng.random(), rng.random(), rng.random()
    cb={'cb0[4]':np.array([*-Ldir,0],np.float32),'cb0[3]':np.array([*sun,0],np.float32),'cb0[5]':np.array([*cam,0],np.float32),
        'cb0[10]':np.array([*c10,0],np.float32),'cb0[11]':np.array([*c11,0],np.float32)}
    m=Machine(cb,{'v4':np.array([*P,0],np.float32)},None,None)
    m.reg(f'r{T}')[:]=u32(np.array([*N,0],np.float32)); m.reg(f'r{T+1}')[:]=u32(np.array([shadow,ao,B,0],np.float32))
    m.reg('r0')[:]=u32(np.array([*alb,0],np.float32))
    _,regs=m.run(L.spec_code(T,'r0'))
    exp_spec,exp_alb=ggx_ref(N,cam-P,Ldir,sun,shadow,ao,B,alb,c10,c11)
    got_spec=regs[f'r{T+2}'][:3]; got_alb=regs['r0'][:3]
    err=np.max(np.abs(got_spec-exp_spec)/(np.abs(exp_spec)+1e-3)); worst=max(worst,err)
    assert np.allclose(got_alb,exp_alb,rtol=1e-5,atol=1e-6)
print(f'test 2  specular: 400 random surfaces/lights/views, worst relative error vs Python GGX reference = {worst:.2e}')
# ---------------- test 3: parallax vs brute-force ray / height-field intersection
L.HEIGHT_M=0.025; L.FADE_M=30.0; L.N_STEPS=6
def height(uv): return 0.5+0.5*np.sin(uv[0]*2*np.pi*3)*np.cos(uv[1]*2*np.pi*2)     # 1 = top
errs=[]; base_errs=[]
for trial in range(300):
    rng=np.random.default_rng(5000+trial)
    # a tilted plane: world = O + u*Tu + v*Tv (texel scale 1 uv per 0.5 m)
    Tu=rng.normal(size=3); Tu/=np.linalg.norm(Tu); Tv=np.cross(rng.normal(size=3),Tu); Tv/=np.linalg.norm(Tv)
    Nw=np.cross(Tu,Tv); scale=0.5
    uv0=rng.random(2); O=rng.normal(size=3)*3; Pw=O+scale*(uv0[0]*Tu+uv0[1]*Tv)
    view=Nw*rng.uniform(0.5,1.0)+rng.normal(size=3)*0.4; view/=np.linalg.norm(view)
    if view@Nw<0.35: continue
    cam=Pw+view*rng.uniform(1.5,8)
    # screen derivatives: one-pixel steps along two independent in-plane directions
    a1=rng.normal(size=2)*0.002; a2=rng.normal(size=2)*0.002
    d1w=scale*(a1[0]*Tu+a1[1]*Tv); d2w=scale*(a2[0]*Tu+a2[1]*Tv)
    dv={('x','v4.xyzx'):np.array([*d1w,0]),('y','v4.xyzx'):np.array([*d2w,0]),('x','v1.xyxx'):np.array([*a1,0,0]),
        ('y','v1.xxxy'):np.array([0,0,*a2])}
    cb={'cb0[5]':np.array([*cam,0],np.float32)}
    v={'v1':np.array([*uv0,0,0],np.float32),'v2':np.array([*Nw,0],np.float32),'v4':np.array([*Pw,0],np.float32),
       'v10':np.array([1,0,0,0],np.uint32).view(np.float32)}
    m=Machine(cb,v,lambda name,uv:np.array([0,0,0,height(uv)],np.float32),lambda ax,op:dv[(ax,op)])
    _,regs=m.run(L.pom_code(T)); pu=regs[f'r{T+2}'][:2]
    # reference: march the ray from the top plane into the surface in 2000 steps and find the first crossing
    Vn=(cam-Pw)/np.linalg.norm(cam-Pw); NV=max(Vn@Nw,0.25); fade=np.clip(1-np.linalg.norm(cam-Pw)/30,0,1)
    gu=np.array([Tu@Vn,Tv@Vn])/scale; full=-L.HEIGHT_M/NV*gu*fade; full=np.clip(full,-0.05,0.05)
    ref=uv0+full
    for k in range(1,2001):
        s=k/2000; uv=uv0+full*s
        if (1-height(uv))-s<=0: ref=uv; break
    errs.append(np.linalg.norm(pu-ref)); base_errs.append(np.linalg.norm(uv0-ref))
errs=np.array(errs); base=np.array(base_errs)
print(f'test 3  parallax: {len(errs)} random views of a tilted surface; UV error vs brute-force intersection: median {np.median(errs):.2e}, 95th pct {np.percentile(errs,95):.2e}; '
      f'without parallax the error would be median {np.median(base):.2e} -> parallax removes {100*(1-np.median(errs)/np.median(base)):.0f}% of it')

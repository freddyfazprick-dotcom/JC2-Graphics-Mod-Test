import sys, re, collections; sys.path.insert(0,'/home/user/JC2-Clean-Remaster/Tools')
from jc2bundle import read
import sm4patch as P
fs={s['name']:s['data'] for s in read('/home/user/JC2-Clean-Remaster/Engine Remaster v9/DX10_Shaders_F.shader_bundle')['fs']}
lam=sorted(n for n in fs if n.startswith('lambert'))
PAT={
 'nrm_sample': r'sample (r\d+)\.xyzw, v1\.xyxx, t1\.xyzw, s1',
 'nrm_decode': r'mad (r\d+)\.xyz, \1\.xyzx, l\(2, 2, 2, 0\), l\(-1, -1, -1, 0\)',
 'diff_sample': r'sample (r\d+)\.xyzw, v1\.xyxx, t0\.xyzw, s0',
 'sun_dot': r'dp3_sat (r\d+)\.([xyzw]), (r\d+)\.xyzx, -cb0\[4\]\.xyzx',
 'sun_col': r'mul (r\d+)\.xyz, (r\d+)\.([xyzw])\2?\2?\2?, cb0\[3\]\.xyzx|mul (r\d+)\.xyz, (r\d+)\.([xyzw]){4}, cb0\[3\]\.xyzx',
 'shadow_mul': r'mul (r\d+)\.(\w+), (r\d+)\.([xyzw])\4\4\4, (r\d+)\.\w+',
 'amb_ao': r'mad (r\d+)\.(\w+), (r\d+)\.(\w+), (r\d+)\.([xyzw])\6\6\6, \1\.\w+',
 'fog_prep': r'mad (r\d+)\.xyz, \1\.xyzx, (r\d+)\.(\w+), -(cb0\[13\]|r\d+)\.xyzx',
 'out': r'mad o0\.xyz, .*',
}
rows=collections.Counter(); ex={}
for n in lam:
    t=P.Program(fs[n]).text()
    found={k:[i for i,l in enumerate(t) if re.fullmatch(p,l)] for k,p in PAT.items()}
    key=tuple((k,len(v)) for k,v in found.items())
    rows[key]+=1; ex.setdefault(key,(n,found,t))
for key,c in rows.items():
    n,found,t=ex[key]
    print(f'--- {c} variants like {n}:', dict(key))
    for k in ('sun_dot','sun_col','fog_prep','out'):
        for i in found[k][:2]: print(f'   {k:10s} {i:3d} {t[i]}')

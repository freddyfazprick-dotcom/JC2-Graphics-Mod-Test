import sys, numpy as np
sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools'); sys.path.insert(0, '/tmp/claude-0/s/369473292985/scratchpad')
from jc2bundle import read
import sm4patch as P
import jc2_lambert_pbr as L
from sm4interp import Machine
v9 = {s['name']: s['data'] for s in read('/home/user/JC2-Clean-Remaster/Engine Remaster v9/DX10_Shaders_F.shader_bundle')['fs']}
L.HEIGHT_M = 0.0
names = sorted(n for n in v9 if n.startswith('carpaint') and L.patch_general(P.Program(v9[n])))
ok = 0; bad = []
for n in names:
    pr = P.Program(v9[n]); assert L.patch_general(pr)
    t1 = P.Program(pr.build()).text(); t0 = P.Program(v9[n]).text()
    for trial in range(12):
        rng = np.random.default_rng(2000 + trial)
        cb = {f'cb{b}[{i}]': (rng.random(4) * 2 - 0.5).astype(np.float32) for b in range(5) for i in range(256)}
        sd = rng.normal(size=3); sd /= np.linalg.norm(sd); cb['cb0[4]'] = np.array([*sd, 0], np.float32)
        for k in (0, 3): cb[f'cb4[{k}]'] = np.array(rng.integers(0, 2, size=4), np.uint32).view(np.float32)
        cb['cb4[4]'] = np.array([-1, 0, 0, 0], np.float32)                     # alpha-test threshold below any alpha
        v = {f'v{k}': rng.random(4).astype(np.float32) for k in range(12)}
        nrm = rng.normal(size=3); nrm[2] = abs(nrm[2]) + 0.2; nrm /= np.linalg.norm(nrm)
        tex = {'t1': np.array([*(nrm * 0.5 + 0.5), rng.random()], np.float32), 't7': rng.integers(0, 4, size=4).astype(np.uint32)}
        def texf(name, uv, tex=tex, rng_seed=trial):
            if name not in tex: tex[name] = np.random.default_rng(hash(name) % 1000 + 31 * rng_seed).random(4).astype(np.float32)
            return tex[name]
        dv = {(ax, k): rng.normal(size=4).astype(np.float32) for ax in 'xy' for k in ('v3.xyzx', 'v1.xyxx', 'v1.xxxy')}
        shadow = rng.random()
        mk = lambda: Machine(cb, v, texf, lambda ax, op: dv[(ax, op)], lambda name, uv, ref: np.float32(shadow))
        o0, _ = mk().run(t0); o1, _ = mk().run(t1)
        if not np.allclose(o0['o0'][:3], o1['o0'][:3], rtol=2e-5, atol=2e-5, equal_nan=True):
            bad.append((n, trial, o0['o0'], o1['o0'])); break
    else: ok += 1
print(f'neutral equivalence: {ok}/{len(names)} general (carpaint) shaders with parallax reproduce v9 exactly (12 random pixels each)')
for b in bad[:5]: print('MISMATCH', b)

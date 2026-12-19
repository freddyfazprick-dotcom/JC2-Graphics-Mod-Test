import sys, json, numpy as np
sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools'); sys.path.insert(0, '/tmp/claude-0/s/369473292985/scratchpad')
from jc2bundle import read
import sm4patch as P
import jc2_lambert_pbr as L
from sm4interp import Machine
v9 = {s['name']: s['data'] for s in read('/home/user/JC2-Clean-Remaster/Engine Remaster v9/DX10_Shaders_F.shader_bundle')['fs']}
rep = json.load(open('/tmp/claude-0/s/369473292985/scratchpad/engine_v10.json'))['patched']
L.HEIGHT_M = 0.0; L.SPEC = 0.0; L.BUMP_M = 0.0
def build(n):
    pr = P.Program(v9[n]); fn = L.patch_lambert if n.startswith('lambert') else L.patch_general
    info = fn(pr)
    if not (info and info.get('pom')):
        t = pr.text()
        wp = 'v4' if n.startswith('lambert') else ('v3' if any('v3.xyzx, cb0[5]' in l for l in t) else None)
        assert wp and L.flat_bump(pr, wp), n
    return P.Program(pr.build()).text()
ok = 0; bad = []
for n in sorted(rep):
    t1 = build(n); t0 = P.Program(v9[n]).text()
    for trial in range(8):
        rng = np.random.default_rng(3000 + trial)
        cb = {f'cb{b}[{i}]': (rng.random(4) * 2 - 0.5).astype(np.float32) for b in range(5) for i in range(256)}
        sd = rng.normal(size=3); sd /= np.linalg.norm(sd); cb['cb0[4]'] = np.array([*sd, 0], np.float32)
        for k in (0, 3): cb[f'cb4[{k}]'] = np.array(rng.integers(0, 2, size=4), np.uint32).view(np.float32)
        cb['cb4[4]'] = np.array([-1, 0, 0, 0], np.float32)
        v = {f'v{k}': rng.random(4).astype(np.float32) for k in range(12)}
        nrm = rng.normal(size=3); nrm[2] = abs(nrm[2]) + 0.2; nrm /= np.linalg.norm(nrm)
        tex = {'t1': np.array([*(nrm * 0.5 + 0.5), rng.random()], np.float32), 't6': rng.integers(0, 4, size=4).astype(np.uint32),
               't7': rng.integers(0, 4, size=4).astype(np.uint32)}
        if n.startswith('carpaint'): tex['t6'] = rng.random(4).astype(np.float32)
        def texf(name, uv, tex=tex, seed=trial):
            if name not in tex: tex[name] = np.random.default_rng(int(name[1:]) + 31 * seed).random(4).astype(np.float32)
            return tex[name]
        dvals = {}
        def deriv(ax, op):
            if op.startswith('r'): return np.zeros(4, np.float32)      # in-shader height: constant 0 when BUMP_M = 0 -> derivative 0
            if (ax, op) not in dvals: dvals[(ax, op)] = np.random.default_rng(len(dvals) + 97 * trial).normal(size=4).astype(np.float32)
            return dvals[(ax, op)]
        shadow = rng.random()
        mk = lambda: Machine(cb, v, texf, deriv, lambda name, uv, ref: np.float32(shadow))
        o0, _ = mk().run(t0); o1, _ = mk().run(t1)
        if not np.allclose(o0['o0'][:3], o1['o0'][:3], rtol=5e-5, atol=5e-5, equal_nan=True):
            bad.append((n, trial, o0['o0'], o1['o0'])); break
    else: ok += 1
print(f'neutral equivalence: {ok}/{len(rep)} patched shaders reproduce v9 (8 random pixels each)')
for b in bad[:6]: print('MISMATCH', b)

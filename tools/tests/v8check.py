import sys, re, json, numpy as np
sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools')
from jc2bundle import read
import sm4patch as P
import jc2_engine_v8 as V8
S = '/tmp/claude-0/s/369473292985/scratchpad'
van = {s['name']: s['data'] for s in read(S + '/bundles/261fdbbb-DX10_Shaders_F.shader_bundle')['fs']}
rep = json.load(open(S + '/engine_v8.json'))
names = sorted(set(rep['atmosphere']) | set(rep['skylight']))
C = 'xyzw'
def run(lines, state):
    R, Vv, CB, O = state
    def src(tok):
        tok = tok.strip(); neg = tok.startswith('-'); tok = tok.lstrip('-'); ab = tok.startswith('|')
        tok = tok.strip('|')
        m = re.fullmatch(r'l\(([^)]*)\)', tok)
        if m:
            v = [float(x) for x in m.group(1).split(',')]; v = np.array((v * 4)[:4] if len(v) == 1 else v, dtype=np.float64)
        else:
            m = re.fullmatch(r'(cb\d\[\d+\]|[rvo]\d+)\.([xyzw]+)', tok)
            if not m: raise ValueError('operand ' + tok)
            b = m.group(1)
            base = CB.setdefault(b, np.random.rand(4)) if b.startswith('cb') else {'r': R, 'v': Vv, 'o': O}[b[0]].setdefault(b, np.random.rand(4) + 0.1)
            v = np.array([base[C.index(c)] for c in (m.group(2) * 4)[:4]])
        if ab: v = np.abs(v)
        return -v if neg else v
    def dst(tok, val, sat):
        m = re.fullmatch(r'([ro]\d+)\.([xyzw]+)', tok.strip()); reg = {'r': R, 'o': O}[m.group(1)[0]].setdefault(m.group(1), np.zeros(4))
        if sat: val = np.clip(val, 0, 1)
        for c in m.group(2): reg[C.index(c)] = val[C.index(c)]
    for l in lines:
        op, _, rest = l.partition(' '); sat = op.endswith('_sat'); op = op.replace('_sat', '')
        a = [x for x in re.split(r',\s*(?![^()]*\))', rest)] if rest else []
        if op in ('ret', 'discard_nz', 'endif'): continue
        s = [src(x) for x in a[1:]]
        f = {'mov': lambda: s[0], 'add': lambda: s[0] + s[1], 'mul': lambda: s[0] * s[1], 'mad': lambda: s[0] * s[1] + s[2],
             'min': lambda: np.minimum(s[0], s[1]), 'max': lambda: np.maximum(s[0], s[1]), 'div': lambda: s[0] / s[1],
             'exp': lambda: np.exp2(s[0]), 'log': lambda: np.log2(np.maximum(s[0], 1e-30)), 'rsq': lambda: 1 / np.sqrt(np.abs(s[0]) + 1e-30),
             'sqrt': lambda: np.sqrt(np.abs(s[0])), 'frc': lambda: s[0] - np.floor(s[0]),
             'dp2': lambda: np.full(4, s[0][:2] @ s[1][:2]), 'dp3': lambda: np.full(4, s[0][:3] @ s[1][:3]), 'dp4': lambda: np.full(4, s[0] @ s[1]),
             'lt': lambda: (s[0] < s[1]).astype(float), 'ge': lambda: (s[0] >= s[1]).astype(float), 'eq': lambda: (s[0] == s[1]).astype(float),
             'ne': lambda: (s[0] != s[1]).astype(float), 'movc': lambda: np.where(s[0] != 0, s[1], s[2]),
             'and': lambda: s[0] * (s[1] != 0), 'ine': lambda: (s[0] != s[1]).astype(float)}.get(op)
        if f is None: raise ValueError('op ' + op)
        dst(a[0], f(), sat)
    return O
# neutral build
V8.RAYLEIGH = (1.0, 1.0, 1.0); V8.GLOW_WIDE = V8.GLOW_TIGHT = 0.0; V8.SKY_AMOUNT = 0.0
ok = bad = skipped = 0
for n in names:
    pr = P.Program(van[n]); t0 = pr.text()
    for fn in (V8.wave_atmosphere_general, V8.wave_skylight_general):
        pr2 = P.Program(pr.build()); fn(pr2, pr2.text()); pr = pr2
    t1 = [l for l in pr.text() if not l.startswith(('dcl_', 'ps_'))]
    t0 = [l for l in t0 if not l.startswith(('dcl_', 'ps_'))]
    i = next(k for k in range(min(len(t0), len(t1))) if t0[k] != t1[k])
    tail0, tail1 = t0[i:], t1[i:]
    try:
        for trial in range(20):
            np.random.seed(trial)
            R = {f'r{k}': np.random.rand(4) * 2 - 0.5 for k in range(16)}
            Vv = {}; CB = {}
            sd = np.random.randn(3); sd /= np.linalg.norm(sd); CB['cb0[4]'] = np.array([*sd, 0.0])
            st0 = ({k: v.copy() for k, v in R.items()}, Vv, CB, {})
            o0 = run(tail0, st0)
            st1 = ({k: v.copy() for k, v in R.items()}, Vv, CB, {})
            o1 = run(tail1, st1)
            for reg in set(o0) | set(o1):
                if not np.allclose(o0.get(reg, 0)[:3], o1.get(reg, 0)[:3], rtol=1e-6, atol=1e-6):
                    raise AssertionError(f'{reg}: {o0.get(reg)} vs {o1.get(reg)}')
        ok += 1
    except ValueError as e:
        skipped += 1; print('skip', n, e)
    except AssertionError as e:
        bad += 1; print('MISMATCH', n, e)
print(f'neutralised v8 == vanilla: {ok} shaders identical, {bad} different, {skipped} not interpretable')

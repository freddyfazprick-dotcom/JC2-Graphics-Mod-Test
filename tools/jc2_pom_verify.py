import sys, re, math, numpy as np
sys.path.insert(0, '/home/user/JC2-PathTracing/Tools'); from jc2bundle import read; import sm4patch as P
lib = read(sys.argv[1]); fs = {s['name']: s for s in lib['fs']}; HM = float(sys.argv[2])
def comp(c): return 'xyzw'.index(c)
def tex_height(uvx, uvz):
    lu, lv = (uvx * 8) % 1.0, (uvz * 4) % 1.0
    return 0.5 + 0.5 * math.sin(lu * 2 * math.pi * 3) * math.cos(lv * 2 * math.pi * 2)
def check(name, sun_dir, wp, cam):
    t = P.Program(fs[name]['data']).text()
    start = next(i for i, l in enumerate(t) if i > 0 and re.fullmatch(r'add (r\d+)\.xyzw, (r\d+)\.xyzw, (r\d+)\.xyzw', t[i - 1]) and l.startswith('add r') and '-r' in l and l.endswith('.xyzw'))
    end = next(i for i in range(start, len(t)) if 'sample_l' in t[i] and 't8.xyzw' in t[i])
    m_add = re.fullmatch(r'add (r\d+)\.xyzw, (r\d+)\.xyzw, (r\d+)\.xyzw', t[start - 1])
    UV = m_add.group(1)
    pad_line = next(t[k] for k in range(start - 2, start - 16, -1) if re.fullmatch(r'mad (r\d+)\.xyzw, \1\.(zzww|xyzw), (r\d+)\.\w{4}, (r\d+)\.xxyy', t[k]))
    mp = re.fullmatch(r'mad (r\d+)\.xyzw, \1\.(zzww|xyzw), (r\d+)\.\w{4}, (r\d+)\.xxyy', pad_line); LOC, POFF = mp.group(1), mp.group(4)
    ORG = m_add.group(3) if LOC == m_add.group(2) else m_add.group(2)
    lodreg = re.search(r'(r\d+)\.([xyzw])$', t[end])
    R, CB, V = {}, {}, {}
    def src(tok):
        tok = tok.strip(); neg = tok.startswith('-'); tok = tok.lstrip('-')
        m = re.fullmatch(r'l\(([^)]*)\)', tok)
        if m:
            v = [float(x) for x in m.group(1).split(',')]; v = np.array((v * 4)[:4] if len(v) == 1 else v)
        else:
            m = re.fullmatch(r'(cb0\[\d+\]|[rv]\d+)\.([xyzw]+)', tok)
            base = CB[m.group(1)] if m.group(1).startswith('cb') else (R if m.group(1)[0] == 'r' else V).setdefault(m.group(1), np.zeros(4))
            v = np.array([base[comp(c)] for c in (m.group(2) * 4)[:4]])
        return -v if neg else v
    def dst(tok, val, sat):
        m = re.fullmatch(r'(r\d+)\.([xyzw]+)', tok.strip()); reg = R.setdefault(m.group(1), np.zeros(4))
        if sat: val = np.clip(val, 0, 1)
        for c in m.group(2): reg[comp(c)] = val[comp(c)]
    lod = 1.0; pad = 1 - 2 ** lod * 0.00520833349
    V['v2'] = np.append(wp, 1); CB['cb0[5]'] = np.append(cam, 0); CB['cb0[4]'] = np.append(-sun_dir, 0)
    local = ((wp[[0, 0, 2, 2]] * 0.328125) % 1.0) * np.array([0.125, 0.125, 0.25, 0.25])
    R[POFF] = np.array([2 ** lod * 0.000325520843, 2 ** lod * 0.000651041686, 0, 0])
    loc = local * pad + R[POFF][[0, 0, 1, 1]]; org = np.array([3 / 8, 5 / 8, 0 / 4, 1 / 4])
    R[LOC] = loc.copy(); R[ORG] = org.copy(); R.setdefault(lodreg.group(1), np.zeros(4))[comp(lodreg.group(2))] = lod
    R[UV] = org + loc                                                   # the game's add (may overwrite ORG)
    if ORG == UV: R[ORG] = R[UV]
    for l in t[start:end]:
        op, rest = l.split(None, 1); args = re.split(r',\s*(?![^()]*\))', rest); sat = op.endswith('_sat'); op = op.replace('_sat', '')
        if op == 'sample_l':
            uv = src(args[1]); r = np.full(4, tex_height(uv[0], uv[1]))
        else:
            a = [src(x) for x in args[1:]]
            r = {'mov': lambda: a[0], 'add': lambda: a[0] + a[1], 'mul': lambda: a[0] * a[1], 'mad': lambda: a[0] * a[1] + a[2], 'div': lambda: a[0] / a[1],
                 'max': lambda: np.maximum(a[0], a[1]), 'exp': lambda: np.exp2(a[0]), 'sqrt': lambda: np.sqrt(a[0]), 'frc': lambda: a[0] - np.floor(a[0]),
                 'dp3': lambda: np.full(4, (a[0][:3] * a[1][:3]).sum())}[op]()
        dst(args[0], r, sat)
    vdir = cam - wp; dist = np.linalg.norm(vdir); vdir /= dist; fade = max(0, min(1, 1 - dist / 60))
    k = vdir[[0, 2]] / max(vdir[1], 0.3) * fade * HM * 0.328125
    locA = np.array([local[0] / 0.125, local[2] / 0.25]); off = np.zeros(2)
    uvof = lambda p: p * np.array([0.125 * pad, 0.25 * pad]) + R[POFF][:2] + np.array([3 / 8, 0])
    for _ in range(4): off = k * (tex_height(*uvof((locA + off) % 1.0)) - 0.5)
    h0 = tex_height(*uvof((locA + off) % 1.0)) - 0.5
    ref = uvof((locA + off) % 1.0)
    # reference self-shadow
    dsun = sun_dir[[0, 2]] / max(sun_dir[1], 0.15) * (0.5 / 3) * HM * 0.328125; occ = 0
    for j in (1, 2, 3):
        hk = tex_height(*uvof((((locA + off) % 1.0) + dsun * j) % 1.0)) - 0.5
        occ = max(occ, min(1, max(0, (hk - h0 - j * 0.5 / 3) * 6)))
    ref_sh = 1 - occ * fade * 0.75
    shreg = next(re.search(r'(r\d+)\.w$', l).group(1) for l in t if re.fullmatch(r'mul r\d+\.[xyzw], r\d+\.[xyzw], r\d+\.w', l) and t[t.index(l) - 1].startswith('dp3_sat') and '-cb0[4]' in t[t.index(l) - 1])
    got = R[UV][[0, 2]]
    if '--dbg' in sys.argv: print('   UV', R[UV].round(5), 'org', org.round(5), 'loc', loc.round(5))
    print(f'{name:18s} add {m_add.group(1)}={m_add.group(2)}+{m_add.group(3)}  uv err {np.abs(got - ref).max():.1e}  shift {np.abs(got - (org + loc)[[0, 2]]).max() * 2048:6.2f} texels'
          f'  matB uv ok {np.allclose(R[UV][[1, 3]] - org[[1, 3]], R[UV][[0, 2]] - org[[0, 2]], atol=1e-6)}  shadow {R[shreg][3]:.3f} (ref {ref_sh:.3f})')
for name in (('fastter_lod0sh0',) if '--dbg' in sys.argv else ('fastter_lod0sh0', 'fastter_lod01sh0', 'fastterrainshader')):
    check(name, np.array([0.6, 0.5, 0.3]) / np.linalg.norm([0.6, 0.5, 0.3]), np.array([3.37, 0.0, 7.81]), np.array([0.0, 2.0, -2.0]))
    check(name, np.array([0.95, 0.18, 0.1]) / np.linalg.norm([0.95, 0.18, 0.1]), np.array([1.21, 0.0, 4.44]), np.array([0.0, 1.8, -1.0]))
    for x in np.linspace(0.3, 2.9, 6): check(name, np.array([-0.97, 0.16, 0.0]) / np.linalg.norm([-0.97, 0.16, 0.0]), np.array([x, 0.0, 4.0]), np.array([x, 1.8, 1.0]))

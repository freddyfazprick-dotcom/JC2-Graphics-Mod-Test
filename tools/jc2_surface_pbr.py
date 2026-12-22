#!/usr/bin/env python3
"""
jc2_surface_pbr (engine v14) - PBR and relief for the shaders that draw most of the screen: general (props, walls,
street furniture, most buildings: ~40 % of a street view), facades, roads and windows. Until v13 only the car-paint
and lambert shaders had them.

  python jc2_surface_pbr.py <bundle> <out bundle> [--report out.json]

general, facade   get the game's own "point-light specular" variant as their code (same inputs, same textures), so lamps
                  make highlights too, not only the sun
every highlight   GGX distribution, Smith joint visibility, Schlick Fresnel in place of Blinn-Phong/Phong. The strength is
                  matched to the old one head-on, so materials keep their brightness and gain the right shape: a tight
                  core, a long tail, and stronger, longer glints at grazing angles
reflections       Schlick Fresnel with F0 taken from the material's reflection mask (the game mirrored almost fully from any angle,
                  which reads as plastic); rough materials read a blurrier cube mip
relief            parallax occlusion mapping from the normal map's alpha (DXT5 = height, DXT1 reads 1 = none) with
                  self-shadowing toward the sun. All of it in a branch: pixels past the fade distance, without height or
                  minified skip every step.
"""
import os, re, sys, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
import dxbc
from jc2bundle import read
from jc2_shaderpatch import write_patched
from jc2_engine_remaster import set_temps

HEIGHT_M, FADE_M, STEPS, SUN_STEPS, MAX_UV = 0.05, 45.0, 10, 3, 0.08
TEXELS = 1024.0
SELF_SHADOW = 0.8
def f(x): return f'{x:.9g}'

# ------------------------------------------------------------------------------------------------ specular
def ggx(T, N, V, L, power, mask=None):
    """r{T+3}.x = pi * D * Vis * (N.L) * (1 + 8 (1-L.H)^5) / 3, equal to the old (p + 8) / 24 peak head-on"""
    A, B, C, D = (f'r{T + k}' for k in range(4))
    r = [f'dp3 {A}.w, {N}, {N}', f'rsq {A}.w, {A}.w', f'mul {A}.xyz, {N}, {A}.wwww',
         f'add {B}.xyz, {V}, {L}', f'dp3 {B}.w, {B}.xyzx, {B}.xyzx', f'max {B}.w, {B}.w, l(1e-08)', f'rsq {B}.w, {B}.w', f'mul {B}.xyz, {B}.xyzx, {B}.wwww',
         f'dp3_sat {C}.x, {A}.xyzx, {L}', f'dp3 {C}.y, {A}.xyzx, {V}', f'max {C}.y, |{C}.y|, l(0.001)',
         f'dp3_sat {C}.z, {A}.xyzx, {B}.xyzx', f'dp3_sat {C}.w, {L}, {B}.xyzx',
         f'add {A}.w, {power}, l(2)', f'div {A}.w, l(2), {A}.w']                                         # a^2 from the Phong power
    if mask: r += [f'mad {B}.w, -{mask}, l(0.7), l(1.35)', f'mul {B}.w, {B}.w, {B}.w', f'mul {A}.w, {A}.w, {B}.w']   # dark in the spec map = rougher
    r += [f'max {A}.w, {A}.w, l(0.002)', f'min {A}.w, {A}.w, l(1)',
          f'mul {D}.x, {C}.z, {C}.z', f'add {D}.y, {A}.w, l(-1)', f'mad {D}.x, {D}.x, {D}.y, l(1)', f'mul {D}.x, {D}.x, {D}.x', f'div {D}.x, {A}.w, {D}.x',
          f'sqrt {D}.y, {A}.w', f'mul {D}.z, {C}.x, {C}.y', f'add {D}.z, {D}.z, {D}.z', f'add {D}.w, {C}.x, {C}.y', f'add {D}.w, {D}.w, -{D}.z',
          f'mad {D}.z, {D}.w, {D}.y, {D}.z', f'max {D}.z, {D}.z, l(0.0001)', f'mul {D}.x, {D}.x, {C}.x', f'div {D}.x, {D}.x, {D}.z',
          f'add {D}.w, -{C}.w, l(1)', f'mul {D}.y, {D}.w, {D}.w', f'mul {D}.y, {D}.y, {D}.y', f'mul {D}.y, {D}.y, {D}.w', f'mad {D}.y, {D}.y, l(8), l(1)',
          f'mul {D}.x, {D}.x, {D}.y', f'mul {D}.x, {D}.x, l({f(1 / 6)})', f'min {D}.x, {D}.x, l(8)']
    return r

def xyz(tok):
    """'r1.xzwx' -> 'r1.xzwx' (already a dp3 swizzle); drops a sign"""
    return tok.lstrip('-')

def patch_specular(pr, wp, mask):
    """every normalised Phong/Blinn highlight (engine wave 2's signature: add X, P, l(8) ... min X, X, l(4), mul S, S, X)"""
    t = pr.text(); done = []
    T = pr.temps(); Vr = f'r{T + 4}'
    for i in range(len(t)):
        m = re.fullmatch(r'min (r\d+)\.([xyzw]), \1\.\2, l\(4\)', t[i])
        if not m: continue
        X = f'{m.group(1)}.{m.group(2)}'
        a = next((k for k in range(i, i - 5, -1) if re.fullmatch(rf'add {re.escape(X)}, (\S+), l\(8\)', t[k])), None)
        e = next((k for k in range(i + 1, i + 5) if re.fullmatch(rf'mul (r\d+\.[xyzw]), \1, {re.escape(X)}', t[k])), None)
        if a is None or e is None: continue
        power = re.fullmatch(r'add \S+ (\S+), l\(8\)', t[a]).group(1); S = re.match(r'mul (r\d+\.[xyzw]),', t[e]).group(1)
        d = next((k for k in range(a, a - 9, -1) if re.fullmatch(r'dp3(_sat)? r\d+\.[xyzw], -?r\d+\.\w{4}, r\d+\.\w{4}', t[k])), None)
        if d is None: continue
        m = re.fullmatch(r'dp3(?:_sat)? \S+ (-?)(r\d+\.\w{4}), (r\d+\.\w{4})', t[d])
        if m.group(1):                                             # -(mirrored view) . L  : a lamp
            R, L = m.group(2), m.group(3)
            q = next(k for k in range(d, -1, -1) if re.fullmatch(rf'mad {R.split(".")[0]}\.xyz, (r\d+\.\w{{4}}), -(r\d+)\.(\w)\3\3\3, (r\d+\.\w{{4}})', t[k]))
            n = re.fullmatch(r'mad \S+ (\S+), \S+, (\S+)', t[q]); N, V = n.group(1), n.group(2)
        else:                                                      # N . H : the sun; H is the one normalised last
            A, B = m.group(2), m.group(3)
            half = lambda tok: any(re.match(rf"mad {tok.split('.')[0]}\.\w+, .*, -cb0\[4\]\.\w+$", t[k]) for k in range(d - 1, max(d - 40, -1), -1)) \
                or any(re.match(rf"mad {tok.split('.')[0]}\.\w+, .*, -cb0\[4\]\.\w+$", x) for x in t[:d])
            if half(A) == half(B): return []                       # cannot tell which one is the half vector: leave this shader alone
            N, L, V = (B if half(A) else A), '-cb0[4].xyzx', f'{Vr}.xyzx'
        done.append((d, e, S, N, V, L, power))
    for d, e, S, N, V, L, power in reversed(done):
        code = ggx(T, N, V, L, power, mask)
        if V.startswith(Vr): code = [f'add {Vr}.xyz, cb0[5].xyzx, -{wp}.xyzx', f'dp3 {Vr}.w, {Vr}.xyzx, {Vr}.xyzx', f'rsq {Vr}.w, {Vr}.w', f'mul {Vr}.xyz, {Vr}.xyzx, {Vr}.wwww'] + code
        code.append(f'mov {Vr}.w, r{T + 3}.x')
        # the old power function goes away; the result is put where the shader expects it
        pr.ins[e:e + 1] = [P.asm(f'mov {S}, {Vr}.w')]
        dead = [k for k in range(d, e) if re.match(r'(dp3|max|min|log|exp|mul|add)', t[k])]
        body = [pr.ins[k] for k in range(d, e) if not is_part(t[k], S, t, d, e)]
        pr.ins[d:e] = [P.asm(x) for x in code] + body
    set_temps(pr, T + 5)
    return [dict(at=d, N=N, V=V, L=L, power=p) for d, e, S, N, V, L, p in done]

def is_part(line, S, t, d, e):
    """is this line one of the highlight's own (writes only S or the normalisation register)?"""
    X = re.search(r', (r\d+\.[xyzw])$', t[e]).group(1)
    return bool(re.match(rf'\w+ ({re.escape(S)}|{re.escape(X)}),', line))

FRES = re.compile(r'mad (r\d+)\.([xyzw]), -\1\.\2, \1\.\2, l\(1\)')
def patch_reflection(pr, power):
    """mask * (1 - NV^8)  ->  F0 + (max(gloss, F0) - F0) (1 - NV)^5 with F0 = mask * (0.25 + 0.75 mask): metals keep their
    mirror, paint and plastic reflect little head-on and a lot at grazing angles"""
    t = pr.text()
    for i, l in enumerate(t):
        m = FRES.fullmatch(l)
        if not m: continue
        S = f'{m.group(1)}.{m.group(2)}'; u = re.fullmatch(rf'mul_sat (r\d+\.[xyzw]), \1, {re.escape(S)}', t[i + 1])
        sq = [k for k in range(i - 1, i - 3, -1) if t[k] == f'mul {S}, {S}, {S}']
        cube = [k for k in range(i, i - 120, -1) if k >= 0 and re.fullmatch(r'sample r\d+\.xyzw, r\d+\.\w{4}, t4\.xyzw, s4', t[k])]
        if not u or len(sq) != 2: continue
        if t[i - 3] != f'max {S}, {S}, l(0)' and not re.match(rf'dp3_sat {re.escape(S)},', t[i - 3]): continue
        M = u.group(1); T = pr.temps(); A = f'r{T}'
        code = [f'add_sat {A}.x, -{S}, l(1)', f'mul {A}.y, {A}.x, {A}.x', f'mul {A}.y, {A}.y, {A}.y', f'mul {A}.x, {A}.x, {A}.y',      # (1-NV)^5
                f'add {A}.z, {power}, l(2)', f'div {A}.z, l(2), {A}.z', f'sqrt {A}.z, {A}.z', f'add {A}.z, -{A}.z, l(1)',          # gloss = 1 - alpha
                f'mul_sat {A}.y, {M}, l(3)', f'mul {A}.z, {A}.z, {A}.y',      # weak mask = weak grazing mirror too
                f'mad {A}.y, {M}, l(0.75), l(0.25)', f'mul {M}, {M}, {A}.y',
                f'max {A}.z, {A}.z, {M}', f'add {A}.z, {A}.z, -{M}', f'mad_sat {M}, {A}.z, {A}.x, {M}']                                              # no mask = no reflection
        pr.ins[i - 2:i + 2] = [P.asm(x) for x in code]
        if cube:                                                    # rough surfaces mirror a blurred environment
            k = cube[0]; line = t[k].replace('sample ', 'sample_b ')
            pr.ins[k:k + 1] = [P.asm(x) for x in (f'add {A}.w, {power}, l(2)', f'div {A}.w, l(2), {A}.w', f'sqrt {A}.w, {A}.w', f'mul {A}.w, {A}.w, l(4)', f'{line}, {A}.w')]
        set_temps(pr, T + 1)
        return True
    return False

# ------------------------------------------------------------------------------------------------ relief
def pom(T, wp, nrm, face, uv='v1', sun=True):
    """r{T+2}.xy = the shifted texture coordinate, r{T+2}.z = sun self-shadow. Derivatives are taken outside the branch,
    every read inside it names its mip level, so the branch is valid for the whole pixel quad."""
    PU, A, B, C, D, E, G, H = (f'r{T + k}' for k in (2, 3, 4, 5, 6, 7, 8, 9))
    r = [f'mov {PU}.xy, {uv}.xyxx', f'mov {PU}.z, l(1)']
    r += [f'movc {A}.w, {face}.x, l(1), l(-1)', f'mul {A}.xyz, {A}.wwww, {nrm}.xyzx', f'dp3 {A}.w, {A}.xyzx, {A}.xyzx',
          f'rsq {A}.w, {A}.w', f'mul {A}.xyz, {A}.wwww, {A}.xyzx']                                   # A = geometric normal
    r += [f'add {B}.xyz, cb0[5].xyzx, -{wp}.xyzx', f'dp3 {B}.w, {B}.xyzx, {B}.xyzx', f'rsq {C}.x, {B}.w',
          f'mul {B}.xyz, {B}.xyzx, {C}.xxxx', f'mul {C}.y, {B}.w, {C}.x']                         # B = V, C.y = distance
    r += [f'deriv_rtx {G}.xyz, {wp}.xyzx', f'deriv_rty {H}.xyz, {wp}.xyzx', f'deriv_rtx {D}.xy, {uv}.xyxx', f'deriv_rty {D}.zw, {uv}.xxxy']
    r += [f'dp2 {H}.w, {D}.xyxx, {D}.xyxx', f'dp2 {E}.w, {D}.zwzz, {D}.zwzz', f'max {H}.w, {H}.w, {E}.w', f'sqrt {H}.w, {H}.w',
          f'mad_sat {G}.w, {H}.w, l({f(-TEXELS / 3)}), l({f(4 / 3)})', f'mad_sat {C}.w, {C}.y, l({f(-1 / FADE_M)}), l(1)',
          f'mul {G}.w, {G}.w, {C}.w', f'lt {A}.w, l(0.01), {G}.w']                                 # G.w = fade
    r += [f'if_nz {A}.w']
    r += [f'resinfo {E}.xy, l(0), t1.xyzw', f'mul {C}.zw, {D}.xxxy, {E}.xxxy', f'dp2 {C}.z, {C}.zwzz, {C}.zwzz', f'mul {E}.zw, {D}.zzzw, {E}.xxxy', f'dp2 {C}.w, {E}.zwzz, {E}.zwzz',
          f'max {C}.z, {C}.z, {C}.w', f'max {C}.z, {C}.z, l(1e-12)', f'log {C}.z, {C}.z', f'mul {C}.z, {C}.z, l(0.5)', f'max {B}.w, {C}.z, l(0)']      # B.w = mip level
    r += [f'sample_l {E}.xyzw, {uv}.xyxx, t1.xyzw, s1, {B}.w', f'lt {A}.w, {E}.w, l(0.995)', f'if_nz {A}.w', f'add {PU}.w, -{E}.w, l(1)']            # PU.w = depth here
    r += [f'mul {E}.xyz, {H}.zxyz, {A}.yzxy', f'mad {E}.xyz, {H}.yzxy, {A}.zxyz, -{E}.xyzx',       # E = cross(dp2, N)
          f'mul {H}.xyz, {A}.zxyz, {G}.yzxy', f'mad {H}.xyz, {A}.yzxy, {G}.zxyz, -{H}.xyzx',       # H = cross(N, dp1)
          f'dp3 {C}.z, {G}.xyzx, {E}.xyzx',                                                          # det
          f'mul {G}.xyz, {E}.xyzx, {D}.xxxx', f'mad {G}.xyz, {H}.xyzx, {D}.zzzz, {G}.xyzx',        # grad u * det
          f'mul {E}.xyz, {E}.xyzx, {D}.yyyy', f'mad {E}.xyz, {H}.xyzx, {D}.wwww, {E}.xyzx',        # grad v * det
          f'mul {C}.w, {C}.z, {C}.z', f'add {C}.w, {C}.w, l(1e-20)', f'div {C}.w, {C}.z, {C}.w']
    lim = lambda q, e: [f'max {q}.{e}, {q}.{e}, l({f(-MAX_UV)})', f'min {q}.{e}, {q}.{e}, l({f(MAX_UV)})']
    r += [f'dp3 {D}.x, {G}.xyzx, {B}.xyzx', f'dp3 {D}.y, {E}.xyzx, {B}.xyzx', f'dp3 {C}.z, {A}.xyzx, {B}.xyzx', f'max {C}.z, {C}.z, l(0.25)',
          f'div {C}.x, l({f(-HEIGHT_M)}), {C}.z', f'mul {C}.x, {C}.x, {G}.w', f'mul {C}.x, {C}.x, {C}.w', f'mul {D}.xy, {D}.xyxx, {C}.xxxx'] + lim(D, 'x') + lim(D, 'y')
    # sun direction in texture space: D.zw = shift per full height (toward the sun)
    r += [f'dp3 {D}.z, {G}.xyzx, -cb0[4].xyzx', f'dp3 {D}.w, {E}.xyzx, -cb0[4].xyzx', f'dp3 {C}.y, {A}.xyzx, -cb0[4].xyzx', f'max {C}.z, {C}.y, l(0.2)',
          f'div {C}.x, l({f(HEIGHT_M)}), {C}.z', f'mul {C}.x, {C}.x, {G}.w', f'mul {C}.x, {C}.x, {C}.w', f'mul {D}.zw, {D}.xxzw, {C}.xxxx'] + lim(D, 'z') + lim(D, 'w')
    # march: A.xy previous uv, A.z previous (surface depth - ray depth), A.w found
    r += [f'mov {A}.xy, {uv}.xyxx', f'mov {A}.z, {PU}.w', f'mov {A}.w, l(0)', f'add {PU}.xy, {uv}.xyxx, {D}.xyxx']
    for i in range(1, STEPS + 1):
        s = i / STEPS
        r += [f'mad {E}.xy, {D}.xyxx, l({f(s)}, {f(s)}, 0, 0), {uv}.xyxx', f'sample_l {G}.xyzw, {E}.xyxx, t1.xyzw, s1, {B}.w',
              f'add {E}.z, -{G}.w, l({f(1 - s)})', f'ge {H}.x, l(0), {E}.z', f'movc {H}.x, {A}.w, l(0), {H}.x',
              f'add {H}.y, {A}.z, -{E}.z', f'max {H}.y, {H}.y, l(1e-06)', f'div {H}.y, {A}.z, {H}.y',
              f'add {H}.zw, {E}.xxxy, -{A}.xxxy', f'mad {H}.zw, {H}.zzzw, {H}.yyyy, {A}.xxxy',
              f'movc {PU}.xy, {H}.xxxx, {H}.zwzz, {PU}.xyxx', f'movc {A}.w, {H}.x, l(1), {A}.w', f'mov {A}.xy, {E}.xyxx', f'mov {A}.z, {E}.z']
    if sun:                                                         # rays from the found point toward the sun
        r += [f'sample_l {G}.xyzw, {PU}.xyxx, t1.xyzw, s1, {B}.w', f'mov {A}.x, {G}.w', f'mov {A}.y, l(0)']
        for i in range(1, SUN_STEPS + 1):
            s = 0.6 * i / SUN_STEPS
            r += [f'mad {E}.xy, {D}.zwzz, l({f(s)}, {f(s)}, 0, 0), {PU}.xyxx', f'sample_l {G}.xyzw, {E}.xyxx, t1.xyzw, s1, {B}.w',
                  f'add {E}.z, {G}.w, -{A}.x', f'mad {E}.z, {E}.z, l({f(5)}), l({f(-5 * s)})', f'max {A}.y, {A}.y, {E}.z']
        # fades with the relief itself; none where the sun is behind the surface (already dark)
        r += [f'min {A}.y, {A}.y, l(1)', f'mul {A}.y, {A}.y, l({f(SELF_SHADOW)})',
              f'lt {A}.z, l(0), {C}.y', f'movc {A}.y, {A}.z, {A}.y, l(0)', f'add {PU}.z, -{A}.y, l(1)']
    r += ['endif', 'endif']
    return r

UVS = re.compile(r'sample (r\d+)\.(\w+), v1\.xyxx, t([012])\.(\w+), (s[012])')
FACE = re.compile(r'movc (r\d+)\.([xyzw]), (v\d+)\.x, l\(1\), l\(-1\)')
def patch_pom(pr, wp, nrm, face, shadow=None):
    t = pr.text(); T = pr.temps(); PU = f'r{T + 2}'
    first = next(k for k, l in enumerate(t) if not l.startswith('dcl_')); n = 0
    if shadow is not None: k, reg = shadow; pr.ins[k:k] = [P.asm(f'mul {reg}, {reg}, {PU}.z')]; t = pr.text()
    for k, l in enumerate(t):
        if UVS.fullmatch(l): pr.ins[k] = P.asm(l.replace('v1.xyxx', f'{PU}.xyxx')); n += 1
    pr.ins[first:first] = [P.asm(x) for x in pom(T, wp, nrm, face)]
    set_temps(pr, T + 10)
    return n

def world_pos(t):
    w = {m.group(1) for l in t for m in [re.fullmatch(r'add r\d+\.(?:xyz|xzw|yzw), -(v\d+)\.\w{4}, cb0\[5\]\.\w{4}', l)] if m}
    return w.pop() if len(w) == 1 else None

def sun_shadow(t):
    """(index, register) where the sun's shadow value is first used for light: mul X.xyz, N.L, cb0[3] / mul X.xyz, S.ssss, X"""
    for i, l in enumerate(t):
        m = re.fullmatch(r'dp3_sat (r\d+)\.([xyzw]), r\d+\.\w{4}, -cb0\[4\]\.xyzx', l)
        if not m: continue
        N = re.escape(f'{m.group(1)}.{m.group(2)}'); NN = re.escape(f'{m.group(1)}.{m.group(2) * 4}')
        if (a := re.fullmatch(rf'mul (r\d+)\.xyz, {NN}, cb0\[3\]\.xyzx', t[i + 1])) and (b := re.fullmatch(rf'mul {a.group(1)}\.xyz, (r\d+)\.([xyzw])\2\2\2, {a.group(1)}\.xyzx', t[i + 2])): return i, f'{b.group(1)}.{b.group(2)}'
        if (b := re.fullmatch(rf'mul {N}, (r\d+\.[xyzw]), {N}', t[i + 1])): return i, b.group(1)
    return None

# ------------------------------------------------------------------------------------------------ driver
SWAP = {'general': 'generalplspec', 'facade': 'facadeplspec', 'facadewithsnow': 'facadeplspecwithsnow'}
def family(n):
    if n in ('general', 'generalplspec', 'generalreflection') or n.startswith('facade'): return 'surface'
    if n in ('splineroad', 'window', 'deformablewindow'): return 'specular'
    return None

def patch(data, fam):
    pr = P.Program(data); t = pr.text(); wp = world_pos(t); info = {}
    if not wp: return None
    mask = next((f'{m.group(1)}.y' for l in t for m in [re.fullmatch(r'sample (r\d+)\.xyzw, v1\.xyxx, t2\.xyzw, s2', l)] if m), None) if fam == 'surface' else None
    sp = patch_specular(pr, wp, mask)
    if not sp: return None
    info['highlights'] = len(sp)
    if fam == 'surface':
        info['fresnel'] = patch_reflection(pr, sp[-1]['power'])
        t = pr.text(); fc = [FACE.fullmatch(l) for l in t if FACE.fullmatch(l)]
        nrm = {'v8': 'v6', 'v7': 'v2'}.get(wp)                       # general: v6 normal, v8 position; facade: v2 normal, v7 position
        if len(fc) == 1 and nrm: info['pom_samples'] = patch_pom(pr, wp, nrm, fc[0].group(3), sun_shadow(t)); info['sun_shadow'] = bool(sun_shadow(t))
    new = pr.build(); assert P.Program(new).build() == new
    d = bytearray(new); d[4:20] = dxbc.checksum(bytes(d))
    return bytes(d), info, sp

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--report')
    a = ap.parse_args(); lib = read(a.src); fs = {s['name']: s['data'] for s in lib['fs']}; reps, rep = {}, {'patched': {}, 'skipped': []}
    for n in fs:
        fam = family(n)
        if not fam: continue
        src = SWAP.get(n, n)
        assert dict(dxbc.chunks(fs[src]))['ISGN'] == dict(dxbc.chunks(fs[n]))['ISGN'], n
        r = patch(fs[src], fam)
        if not r: rep['skipped'].append(n); continue
        reps['fs/' + n] = r[0]; rep['patched'][n] = dict(r[1], family=fam, code_from=src, instructions=len(P.Program(r[0]).ins))
    write_patched(a.src, a.dst, reps)
    for n, i in rep['patched'].items(): print(n, i)
    print('skipped', rep['skipped'])
    if a.report: json.dump(rep, open(a.report, 'w'), indent=1)
if __name__ == '__main__': main()

#!/usr/bin/env python3
"""
jc2_lambert_pbr - parallax occlusion mapping + physically based specular for JC2's lambert shaders
(buildings, roofs, walls, props: 48 pixel-shader variants).

  python jc2_lambert_pbr.py <bundle> <out bundle> [--report out.json]

Normal map layout used (written by jc2_lambert_textures.py; vanilla maps still work):
  R, G  normal x, y   (z is rebuilt: sqrt(1 - x^2 - y^2))
  B     material: 0..0.5 metal, roughness = 2B;  0.5..1 non-metal, roughness = 2(B - 0.5)
        (a vanilla map stores normal z ~ 0.9-1 here -> rough non-metal, the safe default)
  A     height (1 = top surface; DXT1 maps read 1 -> no parallax offset)

Parallax: the ray into the surface is marched in N_STEPS steps with linear interpolation between the last two
(parallax occlusion mapping). The UV direction comes from screen-space derivatives, exact and independent of the mesh's
tangent convention: for a ray depth d,   delta_uv = -d / (N.V) * (grad_u . V, grad_v . V)
with grad_u, grad_v the world-space gradients of the texture coordinates (cotangent frame from ddx/ddy).
Specular: GGX distribution, Schlick-GGX visibility (k = (r+1)^2/8), Schlick Fresnel; sun specular x shadow;
sky reflection = hemisphere sky colour along the reflection vector x analytic environment BRDF (Karis) x occlusion.
Metals have no diffuse and take their specular colour from the albedo.
"""
import os, re, sys, json, struct, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
import dxbc
from jc2bundle import read
from jc2_shaderpatch import write_patched
from jc2_engine_remaster import set_temps

HEIGHT_M = 0.05        # full relief depth (m): v13 5 cm so relief reads at normal viewing distance (rough stone and brick reach 2-5 cm)
FADE_M = 50.0          # parallax fades out by this distance
N_STEPS = 6
MAX_UV = 0.08          # offset clamp (UV units)
TEXELS = 1024.0        # nominal texels per UV unit (the pack's textures are ~1024): relief fades out as the texture minifies
MINIFY = (f"{-TEXELS / 3.0:.9g}", f"{4.0 / 3.0:.9g}")   # fade = saturate((4 - texels per pixel) / 3): full up to 1, gone by 4
SPEC = 1.0             # 0 = no specular (test switch)

def enable_world_pos(pr):
    """v4.w -> v4.xyzw in the input declaration (the input signature already has mask/read-mask 0xF)"""
    t = pr.text()
    if any(l.startswith('dcl_input_ps') and l.endswith(' v4.xyzw') for l in t): return True
    for i, l in enumerate(t):
        if l.startswith('dcl_input_ps') and l.endswith(' v4.w'):
            op = pr.ins[i][1]; assert (op >> 2) & 3 == 0
            pr.ins[i][1] = (op & ~0xF0) | 0xF0
            return True
    return False

SUNDOT = re.compile(r'dp3_sat (r\d+)\.([xyzw]), (r\d+)\.(xyzx|xzwx), -cb0\[4\]\.xyzx')
SUNCOL = re.compile(r'mul (r\d+)\.(\w+), (r\d+)\.([xyzw])\4\4\4, cb0\[3\]\.(\w+)')
SHADOW = re.compile(r'mul (r\d+)\.(\w+), (r\d+)\.([xyzw])\4\4\4, (r\d+)\.(\w+)')
AOMB = re.compile(r'mad (r\d+)\.x, (r\d+)\.x, l\(0\.483759999\), l\(-1\.27634001\)')
FOGPREP = re.compile(r'mad (r\d+)\.xyz, \1\.xyzx, (r\d+)\.(\w+), -(cb0\[13\]|r\d+)\.xyzx')
NSAMPLE = re.compile(r'sample (r\d+)\.xyzw, v1\.xyxx, t1\.xyzw, s1')
NDECODE = re.compile(r'mad (r\d+)\.xyz, \1\.xyzx, l\(2, 2, 2, 0\), l\(-1, -1, -1, 0\)')
UVSAMPLE = re.compile(r'sample (r\d+)\.(\w+), v1\.xyxx, (t[01])\.(\w+), (s[01])')

def f(x): return f'{x:.9g}'

def pom_code(T, wp='v4', nrm='v2', face='v10'):
    NS, SH, PU, A, B, C, D, E, G, H = (f'r{T + k}' for k in range(10))
    r = []
    r += [f'movc {A}.w, {face}.x, l(1), l(-1)', f'mul {A}.xyz, {A}.wwww, {nrm}.xyzx', f'dp3 {A}.w, {A}.xyzx, {A}.xyzx',
          f'rsq {A}.w, {A}.w', f'mul {A}.xyz, {A}.wwww, {A}.xyzx']                                   # A = geometric normal
    r += [f'add {B}.xyz, cb0[5].xyzx, -{wp}.xyzx', f'dp3 {B}.w, {B}.xyzx, {B}.xyzx', f'rsq {C}.x, {B}.w',
          f'mul {B}.xyz, {B}.xyzx, {C}.xxxx', f'mul {C}.y, {B}.w, {C}.x']                         # B = V, C.y = distance
    r += [f'deriv_rtx {G}.xyz, {wp}.xyzx', f'deriv_rty {H}.xyz, {wp}.xyzx',
          f'deriv_rtx {D}.xy, v1.xyxx', f'deriv_rty {D}.zw, v1.xxxy']                               # dp1, dp2, duv1, duv2
    r += [f'dp2 {H}.w, {D}.xyxx, {D}.xyxx', f'dp2 {E}.w, {D}.zwzz, {D}.zwzz', f'max {H}.w, {H}.w, {E}.w',
          f'sqrt {H}.w, {H}.w', f'mad_sat {H}.w, {H}.w, l({MINIFY[0]}), l({MINIFY[1]})']           # H.w = minification fade (anti-sparkle)
    r += [f'mul {E}.xyz, {H}.zxyz, {A}.yzxy', f'mad {E}.xyz, {H}.yzxy, {A}.zxyz, -{E}.xyzx']       # E = cross(dp2, N)
    r += [f'mul {H}.xyz, {A}.zxyz, {G}.yzxy', f'mad {H}.xyz, {A}.yzxy, {G}.zxyz, -{H}.xyzx']       # H = cross(N, dp1)
    r += [f'dp3 {C}.z, {G}.xyzx, {E}.xyzx']                                                          # det
    r += [f'mul {G}.xyz, {E}.xyzx, {D}.xxxx', f'mad {G}.xyz, {H}.xyzx, {D}.zzzz, {G}.xyzx',        # grad u * det
          f'mul {E}.xyz, {E}.xyzx, {D}.yyyy', f'mad {E}.xyz, {H}.xyzx, {D}.wwww, {E}.xyzx']        # grad v * det
    r += [f'dp3 {D}.x, {G}.xyzx, {B}.xyzx', f'dp3 {D}.y, {E}.xyzx, {B}.xyzx',
          f'mul {C}.w, {C}.z, {C}.z', f'add {C}.w, {C}.w, l(1e-20)', f'div {C}.w, {C}.z, {C}.w',
          f'mul {D}.xy, {D}.xyxx, {C}.wwww']                                                         # (grad_u.V, grad_v.V)
    r += [f'dp3 {C}.z, {A}.xyzx, {B}.xyzx', f'max {C}.z, {C}.z, l(0.25)',
          f'mad_sat {C}.y, {C}.y, l({f(-1.0 / FADE_M)}), l(1)',
          f'div {C}.x, l({f(-HEIGHT_M)}), {C}.z', f'mul {C}.x, {C}.x, {C}.y', f'mul {C}.x, {C}.x, {H}.w',
          f'mul {D}.xy, {D}.xyxx, {C}.xxxx',
          f'max {D}.xy, {D}.xyxx, l({f(-MAX_UV)}, {f(-MAX_UV)}, 0, 0)', f'min {D}.xy, {D}.xyxx, l({f(MAX_UV)}, {f(MAX_UV)}, 0, 0)']
    # march: A.xy prev uv, A.z prev diff, A.w found, PU result
    r += [f'sample {G}.xyzw, v1.xyxx, t1.xyzw, s1', f'add {A}.z, -{G}.w, l(1)', f'mov {A}.xy, v1.xyxx',
          f'mov {A}.w, l(0)', f'add {PU}.xy, v1.xyxx, {D}.xyxx',
          f'ge {H}.x, l(0), {A}.z', f'movc {PU}.xy, {H}.xxxx, v1.xyxx, {PU}.xyxx', f'movc {A}.w, {H}.x, l(1), {A}.w']
    for i in range(1, N_STEPS + 1):
        s = i / N_STEPS
        r += [f'mad {B}.xy, {D}.xyxx, l({f(s)}, {f(s)}, 0, 0), v1.xyxx',
              f'sample {G}.xyzw, {B}.xyxx, t1.xyzw, s1',
              f'add {B}.z, -{G}.w, l({f(1 - s)})',
              f'ge {H}.x, l(0), {B}.z', f'movc {H}.x, {A}.w, l(0), {H}.x',
              f'add {H}.y, {A}.z, -{B}.z', f'max {H}.y, {H}.y, l(1e-06)', f'div {H}.y, {A}.z, {H}.y',
              f'add {H}.zw, {B}.xxxy, -{A}.xxxy', f'mad {H}.zw, {H}.zzzw, {H}.yyyy, {A}.xxxy',
              f'movc {PU}.xy, {H}.xxxx, {H}.zwzz, {PU}.xyxx', f'movc {A}.w, {H}.x, l(1), {A}.w',
              f'mov {A}.xy, {B}.xyxx', f'mov {A}.z, {B}.z']
    return r

def spec_code(T, R):
    NS, SH, SP, A, B, C, D, E, F, H = (f'r{T + k}' for k in range(10))
    r = []
    r += [f'add {B}.xyz, cb0[5].xyzx, -v4.xyzx', f'dp3 {B}.w, {B}.xyzx, {B}.xyzx', f'rsq {B}.w, {B}.w', f'mul {B}.xyz, {B}.xyzx, {B}.wwww']
    r += [f'dp3 {A}.w, {NS}.xyzx, {NS}.xyzx', f'rsq {A}.w, {A}.w', f'mul {A}.xyz, {NS}.xyzx, {A}.wwww']
    r += [f'lt {C}.x, {SH}.z, l(0.5)', f'movc {C}.z, {C}.x, l(0), l(0.5)', f'add {C}.w, {SH}.z, -{C}.z',
          f'mul_sat {C}.w, {C}.w, l(2)', f'max {C}.w, {C}.w, l(0.08)', f'movc {C}.x, {C}.x, l(1), l(0)', f'mul {C}.y, {C}.w, {C}.w']
    r += [f'add {D}.xyz, {R}.xyzx, l(-0.04, -0.04, -0.04, 0)', f'mad {D}.xyz, {C}.xxxx, {D}.xyzx, l(0.04, 0.04, 0.04, 0)']   # F0
    r += [f'add {E}.xyz, {B}.xyzx, -cb0[4].xyzx', f'dp3 {E}.w, {E}.xyzx, {E}.xyzx', f'rsq {E}.w, {E}.w', f'mul {E}.xyz, {E}.xyzx, {E}.wwww']
    r += [f'dp3_sat {SP}.x, {A}.xyzx, -cb0[4].xyzx', f'dp3 {SP}.y, {A}.xyzx, {B}.xyzx', f'max {SP}.y, {SP}.y, l(0.001)',
          f'dp3_sat {SP}.z, {A}.xyzx, {E}.xyzx', f'dp3_sat {SP}.w, {B}.xyzx, {E}.xyzx']
    r += [f'mul {E}.x, {C}.y, {C}.y', f'add {E}.y, {E}.x, l(-1)', f'mul {E}.z, {SP}.z, {SP}.z', f'mad {E}.y, {E}.z, {E}.y, l(1)',
          f'mul {E}.y, {E}.y, {E}.y', f'mul {E}.y, {E}.y, l(3.14159274)', f'div {E}.x, {E}.x, {E}.y']               # D
    r += [f'add {E}.y, {C}.w, l(1)', f'mul {E}.y, {E}.y, {E}.y', f'mul {E}.y, {E}.y, l(0.125)', f'add {E}.z, -{E}.y, l(1)',
          f'mad {E}.w, {SP}.x, {E}.z, {E}.y', f'mad {E}.z, {SP}.y, {E}.z, {E}.y', f'mul {E}.z, {E}.z, {E}.w',
          f'mul {E}.z, {E}.z, l(4)', f'div {E}.x, {E}.x, {E}.z']                                                   # D * Vis
    r += [f'add {E}.y, -{SP}.w, l(1)', f'mul {E}.z, {E}.y, {E}.y', f'mul {E}.z, {E}.z, {E}.z', f'mul {E}.y, {E}.y, {E}.z',
          f'add {E}.z, -{E}.y, l(1)', f'mad {F}.xyz, {D}.xyzx, {E}.zzzz, {E}.yyyy']                                # F
    r += [f'mul {E}.x, {E}.x, {SP}.x', f'mul {E}.x, {E}.x, {SH}.x', f'mul {F}.xyz, {F}.xyzx, {E}.xxxx',
          f'mul {F}.xyz, {F}.xyzx, cb0[3].xyzx']                                                                    # sun specular
    r += [f'mul {E}.x, {SP}.y, l(2)', f'mul {E}.yzw, {A}.xxyz, {E}.xxxx', f'add {E}.yzw, {E}.yyzw, -{B}.xxyz',     # reflection
          f'mad_sat {E}.x, {E}.z, l(0.5), l(0.5)', f'add {B}.xyz, cb0[10].xyzx, -cb0[11].xyzx',
          f'mad {B}.xyz, {E}.xxxx, {B}.xyzx, cb0[11].xyzx']                                                         # sky along R
    r += [f'mad {E}.xyzw, {C}.wwww, l(-1, -0.0275, -0.572, 0.022), l(1, 0.0425, 1.04, -0.04)',
          f'mul {SP}.z, {E}.x, {E}.x', f'mul {SP}.w, {SP}.y, l(-9.28)', f'exp {SP}.w, {SP}.w', f'min {SP}.z, {SP}.z, {SP}.w',
          f'mad {SP}.z, {SP}.z, {E}.x, {E}.y', f'mad {E}.xy, {SP}.zzzz, l(-1.04, 1.04, 0, 0), {E}.zwzz']           # env BRDF
    r += [f'mad {D}.xyz, {D}.xyzx, {E}.xxxx, {E}.yyyy', f'mul {D}.xyz, {D}.xyzx, {B}.xyzx', f'mul {D}.xyz, {D}.xyzx, {SH}.yyyy']
    r += [f'add {SP}.xyz, {F}.xyzx, {D}.xyzx', f'mul {SP}.xyz, {SP}.xyzx, l({f(SPEC)}, {f(SPEC)}, {f(SPEC)}, 0)']
    r += [f'mul {C}.x, {C}.x, l({f(SPEC)})', f'add {C}.x, -{C}.x, l(1)', f'mul {R}.xyz, {R}.xyzx, {C}.xxxx']        # metals: no diffuse
    return r

def patch_lambert(pr):
    t = pr.text()
    if not enable_world_pos(pr): return None
    t = pr.text()
    fog = [i for i, l in enumerate(t) if FOGPREP.fullmatch(l)]
    sun = [i for i, l in enumerate(t) if SUNDOT.fullmatch(l) and i + 2 < len(t) and SUNCOL.fullmatch(t[i + 1]) and SHADOW.fullmatch(t[i + 2])]
    ao = [i for i, l in enumerate(t) if AOMB.fullmatch(l)]
    if len(fog) != 1 or len(sun) != 1 or len(ao) != 1: return None
    has_nrm = any(NSAMPLE.fullmatch(l) for l in t)
    dec = [i for i, l in enumerate(t) if NDECODE.fullmatch(l)] if has_nrm else []
    if has_nrm and len(dec) != 1: return None
    T = pr.temps(); NS, SH, PU = f'r{T}', f'r{T + 1}', f'r{T + 2}'
    edits = []                                                     # (index, mode, lines): mode before/after/replace
    i = sun[0]; m = SUNDOT.fullmatch(t[i]); sw = m.group(4)
    edits.append((i, 'before', [f'mov {NS}.xyz, {m.group(3)}.{sw}']))
    s = SHADOW.fullmatch(t[i + 2]); edits.append((i + 2, 'after', [f'mov {SH}.x, {s.group(3)}.{s.group(4)}']))
    a = AOMB.fullmatch(t[ao[0]]); edits.append((ao[0], 'before', [f'mov {SH}.y, {a.group(2)}.x']))
    F = FOGPREP.fullmatch(t[fog[0]]); R = F.group(1)
    edits.append((fog[0], 'before', spec_code(T, R)))
    edits.append((fog[0], 'after', [f'add {R}.xyz, {R}.xyzx, r{T + 2}.xyzx']))
    first = next(k for k, l in enumerate(t) if not l.startswith('dcl_'))
    if has_nrm:
        d = dec[0]; N = NDECODE.fullmatch(t[d]).group(1)
        edits.append((d, 'replace', [f'mov {SH}.z, {N}.z', f'mad {N}.xy, {N}.xyxx, l(2, 2, 0, 0), l(-1, -1, 0, 0)',
                                     f'dp2 {N}.z, {N}.xyxx, {N}.xyxx', f'add {N}.z, -{N}.z, l(1)', f'max {N}.z, {N}.z, l(0)',
                                     f'sqrt {N}.z, {N}.z']))
        edits.append((first, 'before', pom_code(T)))
        for k, l in enumerate(t):
            mm = UVSAMPLE.fullmatch(l)
            if mm: edits.append((k, 'replace', [l.replace('v1.xyxx', f'{PU}.xyxx')]))
    else:
        edits.append((first, 'before', [f'mov {SH}.z, l(1)']))
    # apply from the end so indices stay valid
    order = {'after': 2, 'replace': 1, 'before': 0}
    for k, mode, lines in sorted(edits, key=lambda e: (e[0], order[e[1]]), reverse=True):
        enc = [P.asm(x) for x in lines]
        if mode == 'before': pr.ins[k:k] = enc
        elif mode == 'after': pr.ins[k + 1:k + 1] = enc
        else: pr.ins[k:k + 1] = enc
    set_temps(pr, T + 10)
    return {'pom': has_nrm, 'shadow': f'{s.group(3)}.{s.group(4)}', 'normal': f'{m.group(3)}.{sw}'}

GSAMPLE = re.compile(r'sample (r\d+)\.(\w+), v1\.xyxx, (t[012])\.(\w+), (s[012])')
FACE = re.compile(r'movc (r\d+)\.([xyzw]), (v\d+)\.x, l\(1\), l\(-1\)')

def patch_general(pr):
    """parallax for the general shader (JC2 'carpaint' pixel shaders: General and CarPaint render blocks)"""
    t = pr.text()
    if not any(NSAMPLE.fullmatch(l) for l in t): return None                       # no normal map -> no height
    wp = {m.group(1) for l in t for m in [re.fullmatch(r'add r\d+\.xyz, -(v\d+)\.xyzx, cb0\[5\]\.xyzx', l)] if m}
    faces = [(i, FACE.fullmatch(l)) for i, l in enumerate(t) if FACE.fullmatch(l)]
    if len(wp) != 1 or len(faces) != 1: return None
    i, fm = faces[0]; sign = f'{fm.group(1)}.{fm.group(2)}'
    nv = [m.group(1) for l in t[i + 1:i + 3] for m in [re.fullmatch(r'mul r\d+\.xyz, ' + re.escape(fm.group(1)) + r'\.' + fm.group(2) * 4 + r', (v\d+)\.xyzx', l)] if m]
    if len(nv) != 1: return None
    T = pr.temps(); PU = f'r{T + 2}'
    first = next(k for k, l in enumerate(t) if not l.startswith('dcl_'))
    for k in reversed(range(len(t))):
        if GSAMPLE.fullmatch(t[k]): pr.ins[k:k + 1] = [P.asm(t[k].replace('v1.xyxx', f'{PU}.xyxx'))]
    pr.ins[first:first] = [P.asm(x) for x in pom_code(T, wp=wp.pop(), nrm=nv[0], face=fm.group(3))]
    set_temps(pr, T + 10)
    return {'pom': True, 'face': fm.group(3), 'normal': nv[0]}

# ---------------------------------------------------------------- surfaces without a normal map
BUMP_M = 0.0015        # relief (m) for the full brightness range of the colour texture
NORM5 = re.compile(r'mul (r\d+)\.(xyz|xzw|yzw|xyw), (r\d+)\.([xyzw])\4\4\4, (r\d+)\.[xyzw]{4}')

def flat_bump(pr, wp):
    """surface-gradient bump mapping (Mikkelsen 2010) from the colour texture's own detail, for materials with no normal map:
    h = luminance * BUMP_M;  R1 = cross(dP/dy, N), R2 = cross(N, dP/dx), det = dP/dx . R1
    N' = normalize(|det| N - sign(det) (dh/dx R1 + dh/dy R2))   (faded out by FADE_M)"""
    t = pr.text()
    col = [(k, m.group(1), m.group(2)) for k, l in enumerate(t) for m in [re.fullmatch(r'sample (r\d+)\.xyzw, (v1|r\d+)\.xyxx, t0\.xyzw, s0', l)] if m]
    face = [k for k, l in enumerate(t) if FACE.fullmatch(l)]
    if len(col) != 1 or len(face) != 1: return None
    k0, C, UV = col[0]; i0 = face[0]
    # the normalisation right after the face sign: dp3 len2, N, N / rsq / mul OUT.mask, rsq, N  (within the next 8 instructions)
    j = next((q for q in range(i0 + 1, min(i0 + 9, len(t) - 2))
              if t[q].startswith('dp3') and t[q + 1].startswith('rsq') and NORM5.fullmatch(t[q + 2])), None)
    if j is None: return None
    i = j - 2                                    # so that i + 4 is the normalising mul, as below
    m = NORM5.fullmatch(t[i + 4])
    OUT, mask = m.group(1), m.group(2)
    if k0 > i: return None                       # the colour must be sampled before the normal is built
    T = pr.temps(); A, B, E, G, H, K, M = (f'r{T + q}' for q in range(7))
    n0 = f'{OUT}.{mask}{mask[0]}'
    back = ''.join({c: 'xyz'[mask.index(c)] for c in mask}.get(c, 'x') for c in 'xyzw')
    lum = [f'dp3 {A}.x, {C}.xyzx, l(0.212599993, 0.715200007, 0.0722000003, 0)', f'mul {A}.x, {A}.x, l({f(BUMP_M)})',   # at the sample
           f'deriv_rtx {M}.xy, {UV}.xyxx', f'deriv_rty {M}.zw, {UV}.xxxy', f'dp2 {M}.x, {M}.xyxx, {M}.xyxx', f'dp2 {M}.y, {M}.zwzz, {M}.zwzz',
           f'max {M}.x, {M}.x, {M}.y', f'sqrt {M}.x, {M}.x', f'mad_sat {M}.x, {M}.x, l({MINIFY[0]}), l({MINIFY[1]})']   # minification fade
    code = [f'deriv_rtx {A}.y, {A}.x', f'deriv_rty {A}.z, {A}.x',
            f'deriv_rtx {B}.xyz, {wp}.xyzx', f'deriv_rty {E}.xyz, {wp}.xyzx', f'mov {G}.xyz, {n0}',
            f'mul {H}.xyz, {E}.zxyz, {G}.yzxy', f'mad {H}.xyz, {E}.yzxy, {G}.zxyz, -{H}.xyzx',          # R1
            f'mul {K}.xyz, {G}.zxyz, {B}.yzxy', f'mad {K}.xyz, {G}.yzxy, {B}.zxyz, -{K}.xyzx',          # R2
            f'dp3 {A}.w, {B}.xyzx, {H}.xyzx',                                                              # det
            f'mul {H}.xyz, {H}.xyzx, {A}.yyyy', f'mad {H}.xyz, {K}.xyzx, {A}.zzzz, {H}.xyzx',
            f'lt {K}.x, {A}.w, l(0)', f'movc {K}.x, {K}.x, l(-1), l(1)', f'mul {H}.xyz, {H}.xyzx, {K}.xxxx',
            f'add {B}.xyz, cb0[5].xyzx, -{wp}.xyzx', f'dp3 {B}.x, {B}.xyzx, {B}.xyzx', f'sqrt {B}.x, {B}.x',
            f'mad_sat {B}.x, {B}.x, l({f(-1.0 / FADE_M)}), l(1)', f'mul {B}.x, {B}.x, {M}.x', f'mul {H}.xyz, {H}.xyzx, {B}.xxxx',
            f'max {K}.y, {A}.w, -{A}.w', f'mul {G}.xyz, {G}.xyzx, {K}.yyyy', f'add {G}.xyz, {G}.xyzx, -{H}.xyzx',
            f'dp3 {G}.w, {G}.xyzx, {G}.xyzx', f'max {G}.w, {G}.w, l(1e-30)', f'rsq {G}.w, {G}.w', f'mul {G}.xyz, {G}.xyzx, {G}.wwww',
            f'mov {OUT}.{mask}, {G}.{back}']
    pr.ins[i + 5:i + 5] = [P.asm(x) for x in code]
    pr.ins[k0 + 1:k0 + 1] = [P.asm(x) for x in lum]           # height from the colour exactly as sampled (fresh register)
    set_temps(pr, T + 7)
    return True

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--report')
    a = ap.parse_args()
    lib = read(a.src); reps = {}; report = {'patched': {}, 'skipped': []}
    for s in lib['fs']:
        if s['name'].startswith('lambert'): fn = patch_lambert
        elif s['name'].startswith('carpaint'): fn = patch_general
        else: continue
        pr = P.Program(s['data']); info = fn(pr)
        if not (info and info.get('pom')):                       # no normal map: generate the normal from the colour texture
            t = pr.text()
            wp = 'v4' if s['name'].startswith('lambert') else ('v3' if any('v3.xyzx, cb0[5]' in l or '-v3.xyzx, cb0[5]' in l for l in t) else None)
            if wp and flat_bump(pr, wp): info = dict(info or {}, pom=False, bump=True)
        if not info: report['skipped'].append(s['name']); continue
        new = pr.build(); assert P.Program(new).build() == new
        d = bytearray(new); d[4:20] = dxbc.checksum(bytes(d)); reps['fs/' + s['name']] = bytes(d)
        report['patched'][s['name']] = info
    write_patched(a.src, a.dst, reps)
    lam = [n for n in report['patched'] if n.startswith('lambert')]; gen = [n for n in report['patched'] if n.startswith('carpaint')]
    nb = sum(1 for v in report['patched'].values() if v.get('bump'))
    print(f"generated normals for {nb} flat variants")
    print(f"lambert: {len(lam)} patched ({sum(report['patched'][n]['pom'] for n in lam)} with parallax) | general: {sum(report['patched'][n]['pom'] for n in gen)} with parallax | "
          f"not patched: {len(report['skipped'])} ({sum(n.startswith('lambert') for n in report['skipped'])} lambert)")
    if a.report: json.dump(report, open(a.report, 'w'), indent=1)

if __name__ == '__main__':
    main()

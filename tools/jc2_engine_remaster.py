#!/usr/bin/env python3
"""
jc2_engine_remaster - rewrites Just Cause 2's own DX10 shaders (no injector, no ReShade).

  python jc2_engine_remaster.py <original DX10_Shaders_F.shader_bundle> <output bundle> [--report out.json]

Waves applied (each is pattern-matched and verified per shader; anything that does not match exactly is skipped):
  1. Final image   - highlight shoulder tone curve (shadows/mid-tones identical to JC2, highlights roll off instead of
                     clipping), warm white balance, richer saturation. JC2's vignette, film grain and DOF still apply.
  2. Ambient light - multi-bounce occlusion (Jimenez et al. 2016) on JC2's hemisphere sky/ground ambient:
                     occluded areas keep bounce light instead of turning flat grey.
  3. HBAO          - more sampling directions and steps.
  4. Soft shadows  - wider contact-hardening (PCSS) penumbra, like the sun's real angular size.
"""
import os, re, sys, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
from jc2bundle import read
from jc2_shaderpatch import patch_hbao, patch_pcss, write_patched

POST = ('scene', 'depthoffield', 'heathazedof', 'underwater')

# ---------------------------------------------------------------- wave 1: final image
def wave_final_image(pr, t, shoulder=0.6, warm=(1.03, 1.0, 0.955), sat=1.06):
    """Insert after JC2's exposure*tint step: y = min(x,t) + (1-t)*(1-exp(-(max(x-t,0))/(1-t)))"""
    idx = [i for i, l in enumerate(t) if re.fullmatch(r'mul (r\d+)\.xyz, \1\.xyzx, cb1\[1\]\.xyzx', l)]
    if len(idx) == 1:
        i = idx[0]; R = re.match(r'mul (r\d+)\.', t[i]).group(1)
    else:   # e.g. underwater variants: grade right before the final gamma (sqrt) write
        g = [k for k, l in enumerate(t) if re.fullmatch(r'sqrt o0\.xyz, (r\d+)\.xyzx', l)]
        if len(g) != 1: return 0
        i = g[0] - 1; R = re.fullmatch(r'sqrt o0\.xyz, (r\d+)\.xyzx', t[g[0]]).group(1)
    T = pr.temps(); A, B = f'r{T}', f'r{T + 1}'
    s = shoulder; k = -1.4426950 / (1 - s); w = 1 - s
    code = [
        f'add {A}.xyz, {R}.xyzx, l({-s}, {-s}, {-s}, 0)',
        f'max {A}.xyz, {A}.xyzx, l(0, 0, 0, 0)',
        f'mul {A}.xyz, {A}.xyzx, l({k}, {k}, {k}, 0)',
        f'exp {A}.xyz, {A}.xyzx',
        f'mad {A}.xyz, -{A}.xyzx, l({w}, {w}, {w}, 0), l({w}, {w}, {w}, 0)',
        f'min {R}.xyz, {R}.xyzx, l({s}, {s}, {s}, 0)',
        f'add {R}.xyz, {R}.xyzx, {A}.xyzx',
        f'mul {R}.xyz, {R}.xyzx, l({warm[0]}, {warm[1]}, {warm[2]}, 0)',
        f'dp3 {B}.x, {R}.xyzx, l(0.2126, 0.7152, 0.0722, 0)',
        f'add {A}.xyz, {R}.xyzx, -{B}.xxxx',
        f'mad {R}.xyz, {A}.xyzx, l({sat}, {sat}, {sat}, 0), {B}.xxxx',
        f'max {R}.xyz, {R}.xyzx, l(0, 0, 0, 0)',
    ]
    pr.ins[i + 1:i + 1] = [P.asm(c) for c in code]
    set_temps(pr, T + 2)
    return 1

# ---------------------------------------------------------------- wave 2: multi-bounce ambient occlusion
HEMI = re.compile(r'mad (r\d+)\.(\w+), (r\d+)\.(\w+), (r\d+)\.(\w+), cb0\[11\]\.(\w+)')
COMBINE = re.compile(r"mad (r\d+\.\w+), (r\d+)\.(\w+), (r\d+)\.([xyzw])\5\5\5, (r\d+\.\w+)")

def wave_multibounce(pr, t, albedo=0.4):
    a = 2.0404 * albedo - 0.3324; b = -4.7951 * albedo + 0.6417; c = 2.7552 * albedo + 0.6903
    n = 0; T = None
    hemis = [i for i, l in enumerate(t) if 'cb0[11]' in l and HEMI.fullmatch(l)]
    for h in reversed(hemis):
        amb = HEMI.fullmatch(t[h]).group(1)
        for j in range(h + 1, min(h + 8, len(t))):
            m = COMBINE.fullmatch(t[j])
            if m and m.group(2) == amb:
                ao = f'{m.group(4)}.{m.group(5)}'
                if T is None: T = pr.temps()
                X = f'r{T}.x'
                new = t[j].replace(f'{m.group(4)}.{m.group(5) * 4}', f'r{T}.xxxx')
                if P.asm(t[j]) != pr.ins[j]: break          # only touch instructions we re-encode bit-exact
                code = [f'mad {X}, {ao}, l({a}), l({b})',
                        f'mad {X}, {X}, {ao}, l({c})',
                        f'mul {X}, {X}, {ao}',
                        f'max {X}, {X}, {ao}']
                pr.ins[j:j + 1] = [P.asm(x) for x in code] + [P.asm(new)]
                n += 1
                break
    if T is not None: set_temps(pr, T + 1)
    return n

# ---------------------------------------------------------------- wave 2b: energy-conserving specular
POWLOG = re.compile(r'log (r\d+)\.([xyzw]), \1\.\2')
POWMUL = re.compile(r'mul (r\d+)\.([xyzw]), \1\.\2, (\S+)')
POWEXP = re.compile(r'exp (r\d+)\.([xyzw]), \1\.\2')

def wave_specular(pr, t, ref_power=16.0, lo=0.4, hi=4.0):
    """Blinn-Phong normalisation (n+8)/8pi, expressed relative to JC2's typical gloss so overall balance is kept:
    glossy materials get tighter, brighter highlights; rough materials dimmer, broader ones."""
    sites = []
    for i in range(len(t) - 2):
        a, m, e = POWLOG.fullmatch(t[i]), POWMUL.fullmatch(t[i + 1]), POWEXP.fullmatch(t[i + 2])
        prev = ' '.join(t[max(0, i - 3):i])
        if a and m and e and m.group(1) == a.group(1) == e.group(1) and m.group(2) == a.group(2) == e.group(2) \
           and 'max' in prev and 'dp3' in prev:
            sites.append((i, f'{a.group(1)}.{a.group(2)}', m.group(3)))
    if not sites: return 0
    T = pr.temps(); S = f'r{T}.x'
    for i, reg, power in reversed(sites):
        code = [f'add {S}, {power}, l(8)',
                f'mul {S}, {S}, l({1.0 / (ref_power + 8.0)})',
                f'max {S}, {S}, l({lo})',
                f'min {S}, {S}, l({hi})',
                f'mul {reg}, {reg}, {S}']
        pr.ins[i + 3:i + 3] = [P.asm(c) for c in code]
    set_temps(pr, T + 1)
    return len(sites)

# ---------------------------------------------------------------- wave 2c: physically based aerial perspective
FOG0 = re.compile(r'(?:add|mad) (r\d+)\.xyz, .*-cb0\[13\]\.xyzx')
FOG1 = re.compile(r'exp (r\d+)\.x, -(v\d+)\.w')
FOG2 = re.compile(r'min (r\d+)\.x, \1\.x, l\(1\)')
FOG3 = re.compile(r'mad (r\d+)\.xyz, \1\.xyzx, (r\d+)\.xxxx, cb0\[13\]\.xyzx')
WPOS = [re.compile(r'add r\d+\.xyz, (v\d+)\.xyzx, -cb0\[(?:5|7)\]\.xyzx'),
        re.compile(r'add r\d+\.xyz, -(v\d+)\.xyzx, cb0\[5\]\.xyzx')]

def world_pos_varying(t):
    vs = {m.group(1) for l in t for rx in WPOS for m in [rx.fullmatch(l)] if m}
    return vs.pop() if len(vs) == 1 else None

def wave_atmosphere(pr, t, rayleigh=(0.80, 1.0, 1.25), glow_wide=0.12, glow_tight=0.3):
    sites = []
    for i in range(len(t) - 3):
        f0, f1, f2, f3 = FOG0.fullmatch(t[i]), FOG1.fullmatch(t[i + 1]), FOG2.fullmatch(t[i + 2]), FOG3.fullmatch(t[i + 3])
        if f0 and f1 and f2 and f3 and f0.group(1) == f3.group(1) and f1.group(1) == f2.group(1) == f3.group(2):
            if all(P.asm(t[k]) == pr.ins[k] for k in (i, i + 3)):
                sites.append((i, f1.group(2)))
    if not sites: return 0
    W = world_pos_varying(t)
    T = pr.temps(); G, E = f'r{T}', f'r{T + 1}'
    for i, fogv in reversed(sites):
        r = rayleigh
        code = []
        if W:   # Mie forward scattering: haze brightens and warms toward the sun
            code += [f'add {G}.xyz, {W}.xyzx, -cb0[5].xyzx',
                     f'dp3 {G}.w, {G}.xyzx, {G}.xyzx',
                     f'rsq {G}.w, {G}.w',
                     f'mul {G}.xyz, {G}.xyzx, {G}.wwww',
                     f'dp3_sat {G}.w, {G}.xyzx, -cb0[4].xyzx',
                     f'mul {G}.w, {G}.w, {G}.w',
                     f'mul {G}.w, {G}.w, {G}.w',
                     f'mul {G}.x, {G}.w, {G}.w',
                     f'mul {G}.y, {G}.x, {G}.x',
                     f'mul {G}.y, {G}.y, {G}.y',
                     f'mul {G}.w, {G}.y, l({glow_tight})',
                     f'mad {G}.w, {G}.x, l({glow_wide}), {G}.w',
                     f'mad {G}.xyz, cb0[3].xyzx, {G}.wwww, cb0[13].xyzx']
            fogcol = f'{G}.xyzx'
        else:
            fogcol = 'cb0[13].xyzx'
        new0 = t[i].replace('-cb0[13].xyzx', '-' + fogcol)
        f3 = FOG3.fullmatch(t[i + 3]); R = f3.group(1)
        new_tail = [f'mul {E}.xyz, -{fogv}.wwww, l({r[0]}, {r[1]}, {r[2]}, 0)',      # Rayleigh: blue extinguishes first
                    f'exp {E}.xyz, {E}.xyzx',
                    f'min {E}.xyz, {E}.xyzx, l(1, 1, 1, 0)',
                    f'mad {R}.xyz, {R}.xyzx, {E}.xyzx, {fogcol}']
        pr.ins[i:i + 4] = [P.asm(c) for c in code] + [P.asm(new0)] + [P.asm(c) for c in new_tail]
    set_temps(pr, T + 2)
    return len(sites)

# ---------------------------------------------------------------- wave 2d: sun-side skylight
SUNDOT = re.compile(r'dp3_sat r\d+\.[xyzw], (r\d+)\.xyzx, -cb0\[4\]\.xyzx')

# ---------------------------------------------------------------- wave 3: characters (skin, hair, clothing)
AOMUL = re.compile(r'mul (r\d+)\.xyz, (r\d+)\.([xyzw])\3\3\3, (r\d+)\.xyzx')

def wave_character(pr, t, name='', albedo=0.45, ref_power=16.0, lo=0.4, hi=4.0):
    """Character shaders: multi-bounce occlusion on hemisphere ambient, energy-conserving skin/hair highlights."""
    a = 2.0404 * albedo - 0.3324; b = -4.7951 * albedo + 0.6417; c = 2.7552 * albedo + 0.6903
    n_mb = n_sp = 0; T = None
    is_char = name.startswith(('skinned', 'creature'))
    # (1) ambient(hemi) * occlusion, as a plain mul shortly after the hemisphere mad (characters only: verified semantics)
    for h in ([i for i, l in enumerate(t) if HEMI.fullmatch(l)][::-1] if is_char else []):
        hemi = HEMI.fullmatch(t[h]).group(1)
        for j in range(h + 1, min(h + 16, len(t))):
            m = AOMUL.fullmatch(t[j])
            if m and m.group(4) == hemi and P.asm(t[j]) == pr.ins[j]:
                if T is None: T = pr.temps()
                ao = f'{m.group(2)}.{m.group(3)}'; X = f'r{T}.x'
                code = [f'mad {X}, {ao}, l({a}), l({b})', f'mad {X}, {X}, {ao}, l({c})', f'mul {X}, {X}, {ao}', f'max {X}, {X}, {ao}',
                        t[j].replace(f'{m.group(2)}.{m.group(3) * 4}', f'r{T}.xxxx')]
                pr.ins[j:j + 1] = [P.asm(x) for x in code]; n_mb += 1
                break
    t = pr.text()
    # (2) skin/hair specular written as dp3_sat -> log -> mul -> exp
    sites = []
    for i in range(1, len(t) - 2):
        d = re.fullmatch(r'dp3_sat (r\d+)\.([xyzw]), .*', t[i - 1])
        lg, ml, ex = POWLOG.fullmatch(t[i]), POWMUL.fullmatch(t[i + 1]), POWEXP.fullmatch(t[i + 2])
        if d and lg and ml and ex and d.group(1) == lg.group(1) == ml.group(1) == ex.group(1) \
           and d.group(2) == lg.group(2) == ml.group(2) == ex.group(2):
            sites.append((i, f'{lg.group(1)}.{lg.group(2)}', ml.group(3)))
    # (2b) skin form: dp3_sat A -> log A -> mul B, <power>, A (or A, <power>) -> exp B   (power may live in B itself)
    sites2 = []
    for i in range(1, len(t) - 2):
        d = re.fullmatch(r'dp3_sat (r\d+)\.([xyzw]), .*', t[i - 1]); lg = POWLOG.fullmatch(t[i])
        ml = re.fullmatch(r'mul (r\d+)\.([xyzw]), (\S+), (\S+)', t[i + 1]); ex = POWEXP.fullmatch(t[i + 2])
        if not (d and lg and ml and ex) or (d.group(1), d.group(2)) != (lg.group(1), lg.group(2)): continue
        A = f'{lg.group(1)}.{lg.group(2)}'; B = f'{ml.group(1)}.{ml.group(2)}'
        if (ex.group(1), ex.group(2)) != (ml.group(1), ml.group(2)) or B == A: continue
        ops = [ml.group(3), ml.group(4)]
        if A not in ops: continue
        power = ops[1 - ops.index(A)]
        sites2.append((i, B, power))
    if sites or sites2:
        if T is None: T = pr.temps()
        S = f'r{T}.y'
        norm = lambda power: [f'add {S}, {power}, l(8)', f'mul {S}, {S}, l({1.0 / (ref_power + 8.0)})',
                              f'max {S}, {S}, l({lo})', f'min {S}, {S}, l({hi})']
        work = [(i, 'same', reg, pw) for i, reg, pw in sites] + [(i, 'skin', B, pw) for i, B, pw in sites2]
        for i, kind, reg, power in sorted(work, reverse=True):          # bottom-up: earlier indices stay valid
            if kind == 'same':
                pr.ins[i + 3:i + 3] = [P.asm(x) for x in norm(power) + [f'mul {reg}, {reg}, {S}']]
            else:
                pr.ins[i + 3:i + 3] = [P.asm(f'mul {reg}, {reg}, {S}')]   # after exp
                pr.ins[i + 1:i + 1] = [P.asm(x) for x in norm(power)]     # before the mul that may overwrite the power
            n_sp += 1
    if T is not None: set_temps(pr, T + 1)
    return n_mb + n_sp

def wave_skylight(pr, t, amount=0.06):
    sites = []
    for h, l in enumerate(t):
        m = HEMI.fullmatch(l)
        if not m: continue
        normals = {SUNDOT.fullmatch(t[k]).group(1) for k in range(max(0, h - 8), min(len(t), h + 8)) if SUNDOT.fullmatch(t[k])}
        if len(normals) != 1 or P.asm(l) != pr.ins[h]: continue
        sites.append((h, m.group(1), m.group(2), normals.pop()))
    if not sites: return 0
    T = pr.temps(); X = f'r{T}.x'
    for h, reg, mask, N in reversed(sites):
        sun_sw = ''.join('xyz'[k] for k in range(len(mask)))           # align sun colour xyz with the destination mask
        sw4 = {c: s for c, s in zip(mask, sun_sw)}
        src = ''.join(sw4.get(c, 'x') for c in 'xyzw')
        code = [f'dp3 {X}, {N}.xyzx, -cb0[4].xyzx',
                f'mad_sat {X}, {X}, l(0.5), l(0.5)',
                f'mul {X}, {X}, {X}',
                f'mul {X}, {X}, l({amount})',
                f'mad {reg}.{mask}, cb0[3].{src}, {X}{"x" * 3}, {reg}.{"".join(c for c in "xyzw" if c in mask)}{"" if len(mask) == 4 else ""}']
        # build the final mad carefully: dest mask m, sources swizzled to match
        dst_sw = ''.join(c for c in 'xyzw' if c in mask)
        code[-1] = f'mad {reg}.{mask}, cb0[3].{src}, {X}xxx, {reg}.xyzw'
        pr.ins[h + 1:h + 1] = [P.asm(c) for c in code]
    set_temps(pr, T + 1)
    return len(sites)

# ---------------------------------------------------------------- wave 4: physically based water reflectance
WATER = ('watershader', 'nvwatershader')

def wave_water(pr, t, name='', f0=0.02):
    """JC2 blends refraction -> reflection with (1 - N.V)^2. Water's real reflectance is Schlick's Fresnel with
    F0 = ((n1 - n2) / (n1 + n2))^2 = 0.02 for n = 1.333: clear when looking down, mirror-like at grazing angles."""
    if not name.startswith(WATER): return 0
    sites = []
    for i in range(len(t) - 2):
        a = re.fullmatch(r'dp3_sat (r\d+)\.([xyzw]), .*', t[i])
        b = re.fullmatch(r'add (r\d+)\.([xyzw]), -\1\.\2, l\(1\)', t[i + 1])
        c = re.fullmatch(r'mul (r\d+)\.([xyzw]), \1\.\2, \1\.\2', t[i + 2])
        if a and b and c and a.group(1) == b.group(1) == c.group(1) and a.group(2) == b.group(2) == c.group(2):
            sites.append((i + 2, f'{c.group(1)}.{c.group(2)}'))
    # form 2 (watershader_*): x = sat(1 - cos); x^2; x^4; x^6 -> add the physical F0 floor: F0 + (1 - F0) x^6
    FRES2 = []
    for i in range(len(t) - 3):
        a = re.fullmatch(r'add_sat (r\d+)\.([xyzw]), -v\d+\.[xyzw], l\(1\)', t[i])
        if a and re.fullmatch(rf'mul {a.group(1)}\.{a.group(2)}, {a.group(1)}\.{a.group(2)}, {a.group(1)}\.{a.group(2)}', t[i + 1]) \
           and t[i + 2].startswith(f'mul {a.group(1)}.') and t[i + 3].startswith(f'mul {a.group(1)}.{a.group(2)}, '):
            FRES2.append((i + 3, f'{a.group(1)}.{a.group(2)}'))
    for i, R in reversed(FRES2):
        pr.ins[i + 1:i + 1] = [P.asm(f'mad {R}, {R}, l({1 - f0}), l({f0})')]
    if not sites: return len(FRES2)
    T = pr.temps(); X = f'r{T}.x'
    for i, R in reversed(sites):
        code = [f'mul {X}, {R}, {R}', f'mul {X}, {X}, {X}', f'mul {X}, {X}, {R}', f'mad {R}, {X}, l({1 - f0}), l({f0})']
        pr.ins[i:i + 1] = [P.asm(c) for c in code]
    set_temps(pr, T + 1)
    return len(sites) + len(FRES2)

# ---------------------------------------------------------------- experimental: terrain parallax occlusion mapping
def wave_pom(pr, t, name='', height_m=0.10, fade_m=60.0, steps=4, shadow=0.75):
    """Iterative parallax mapping with self-shadowing for JC2's terrain. Height lives in the terrain normal atlases'
    alpha (unused by JC2). Injected right after the shader builds both materials' final atlas coordinates; the parallax
    offset is wrapped inside each atlas tile (JC2 samples these atlases with explicit mip levels, so no mip seams).
    Self-shadowing traces the height field toward JC2's own sun (cb0[4]) and darkens the sun term (dp3_sat .., -cb0[4])."""
    if not (name.startswith('fastter_lod0') or name == 'fastterrainshader'): return 0
    for i in range(len(t) - 2):
        m_add = re.fullmatch(r'add (r\d+)\.xyzw, (r\d+)\.xyzw, (r\d+)\.xyzw', t[i])
        m_s = re.fullmatch(r'sample_l (r\d+)\.xyzw, (r\d+)\.xzxx, t8\.xyzw, s8, (r\d+)\.([xyzw])', t[i + 1])
        if not (m_add and m_s and m_add.group(1) == m_s.group(2)): continue
        UV, LOD = m_add.group(1), f'{m_s.group(3)}.{m_s.group(4)}'
        # the padded tile-local coordinate is whichever add operand was just written by "mad R, R.(zzww|xyzw), pad, POFF.xxyy";
        # the other operand is the tile origin (lod0 shaders and lod01/global shaders order them differently)
        LOC = ORG = POFF = None
        for k in range(i - 1, max(0, i - 14), -1):
            m_pad = re.fullmatch(r'mad (r\d+)\.xyzw, \1\.(zzww|xyzw), (r\d+)\.\w\w\w\w, (r\d+)\.xxyy', t[k])
            if m_pad and m_pad.group(1) in (m_add.group(2), m_add.group(3)):
                LOC = m_pad.group(1); POFF = m_pad.group(4)
                ORG = m_add.group(3) if LOC == m_add.group(2) else m_add.group(2)
                break
        if not LOC: return 0
        sun = [k for k in range(i, len(t)) if re.fullmatch(r'dp3_sat (r\d+)\.([xyzw]), r\d+\.xyzx, -cb0\[4\]\.xyzx', t[k])]
        T = pr.temps(); A, B, C, D, E = f'r{T}', f'r{T + 1}', f'r{T + 2}', f'r{T + 3}', f'r{T + 4}'
        # the tile origin, rebuilt exactly as coordinate - local (the add may have overwritten its origin operand)
        code = [f'add {E}.xyzw, {UV}.xyzw, -{LOC}.xyzw']
        ORG = E
        code += [
            f'exp {C}.w, {LOD}',
            f'mad {C}.w, -{C}.w, l(0.00520833349), l(1)',
            f'mul {C}.xy, {C}.wwww, l(0.125, 0.25, 0, 0)',       # padded tile size in atlas units (u, v)
            f'add {A}.x, {LOC}.x, -{POFF}.x',
            f'add {A}.y, {LOC}.z, -{POFF}.y',
            f'div {A}.xy, {A}.xyxx, {C}.xyxx',                   # tile-local position [0,1)
            f'add {B}.xyz, cb0[5].xyzx, -v2.xyzx',               # toward the eye (world, y up)
            f'dp3 {B}.w, {B}.xyzx, {B}.xyzx',
            f'sqrt {B}.w, {B}.w',
            f'div {B}.xyz, {B}.xyzx, {B}.wwww',
            f'mad_sat {B}.w, {B}.w, l({-1.0 / fade_m}), l(1)',     # distance fade
            f'mul {D}.w, {B}.w, l(1)',                           # keep the fade for the shadow
            f'max {C}.z, {B}.y, l(0.3)',
            f'div {B}.xz, {B}.xxzx, {C}.zzzz',
            f'mul {B}.xz, {B}.xxzx, {B}.wwww',
            f'mul {B}.xz, {B}.xxzx, l({height_m * 0.328125}, 0, {height_m * 0.328125}, 0)',
            f'mov {C}.z, l(0)',
            f'mov {A}.zw, l(0, 0, 0, 0)',
        ]
        for k in range(steps):
            code += [
                f'add {C}.z, {A}.x, {A}.z', f'frc {C}.z, {C}.z', f'mad {UV}.x, {C}.z, {C}.x, {POFF}.x',
                f'add {C}.z, {A}.y, {A}.w', f'frc {C}.z, {C}.z', f'mad {UV}.z, {C}.z, {C}.y, {POFF}.y',
                f'add {UV}.x, {UV}.x, {ORG}.x', f'add {UV}.z, {UV}.z, {ORG}.z',
                f'sample_l {C}.z, {UV}.xzxx, t9.wwww, s9, {LOD}',
                f'add {C}.z, {C}.z, l(-0.5)',
                f'mul {A}.zw, {B}.xxxz, {C}.zzzz',
            ]
        code += [f'add {A}.xy, {A}.xyxx, {A}.zwzz', f'frc {A}.xy, {A}.xyxx']
        if sun and shadow > 0:
            code += [   # height at the final parallax position: the start of the shadow ray
                f'mad {UV}.x, {A}.x, {C}.x, {POFF}.x', f'mad {UV}.z, {A}.y, {C}.y, {POFF}.y',
                f'add {UV}.x, {UV}.x, {ORG}.x', f'add {UV}.z, {UV}.z, {ORG}.z',
                f'sample_l {C}.z, {UV}.xzxx, t9.wwww, s9, {LOD}', f'add {C}.z, {C}.z, l(-0.5)',
            ]
            rise = 0.5 / 3.0
            code += [
                f'mov {D}.xyz, -cb0[4].xyzx',                    # toward the sun
                f'max {B}.y, {D}.y, l(0.15)',
                f'div {D}.xz, {D}.xxzx, {B}.yyyy',
                f'mul {D}.xz, {D}.xxzx, l({rise * height_m * 0.328125}, 0, {rise * height_m * 0.328125}, 0)',
                f'mov {C}.w, l(0)',
            ]
            for k in (1, 2, 3):
                code += [
                    f'mad {B}.y, {D}.x, l({float(k)}), {A}.x', f'mad {B}.w, {D}.z, l({float(k)}), {A}.y',
                    f'frc {B}.y, {B}.y', f'frc {B}.w, {B}.w',
                    f'mad {UV}.x, {B}.y, {C}.x, {POFF}.x', f'mad {UV}.z, {B}.w, {C}.y, {POFF}.y',
                    f'add {UV}.x, {UV}.x, {ORG}.x', f'add {UV}.z, {UV}.z, {ORG}.z',
                    f'sample_l {B}.y, {UV}.xzxx, t9.wwww, s9, {LOD}',
                    f'add {B}.y, {B}.y, l(-0.5)',
                    f'add {B}.y, {B}.y, -{C}.z',
                    f'add {B}.y, {B}.y, l({-k * rise})',
                    f'mul_sat {B}.y, {B}.y, l(6)',
                    f'max {C}.w, {C}.w, {B}.y',
                ]
            code += [f'mul {C}.w, {C}.w, {D}.w', f'mad {C}.w, -{C}.w, l({shadow}), l(1)']
        code += [
            f'mad {A}.x, {A}.x, {C}.x, {POFF}.x', f'mad {A}.y, {A}.y, {C}.y, {POFF}.y',
            f'add {UV}.xy, {A}.xxxx, {ORG}.xyxx', f'add {UV}.zw, {A}.yyyy, {ORG}.xxzw',
        ]
        pr.ins[i + 1:i + 1] = [P.asm(c) for c in code]
        if sun and shadow > 0:                                    # darken only the direct sun term
            k = sun[0] + len(code)
            m = re.fullmatch(r'dp3_sat (r\d+)\.([xyzw]), .*', pr.text()[k]) if False else None
            d = re.fullmatch(r'dp3_sat (r\d+)\.([xyzw]), r\d+\.xyzx, -cb0\[4\]\.xyzx', t[sun[0]])
            pr.ins[k + 1:k + 1] = [P.asm(f'mul {d.group(1)}.{d.group(2)}, {d.group(1)}.{d.group(2)}, {C}.w')]
        set_temps(pr, T + 5)
        return 1
    return 0

def set_temps(pr, count):
    for k, ins in enumerate(pr.ins):
        if ins[0] & 0x7ff == P.OPC['dcl_temps']:
            pr.ins[k] = [ins[0], max(ins[1], count)]
            return

# ---------------------------------------------------------------- driver
def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--report')
    ap.add_argument('--hbao-dirs', type=float, default=1.5); ap.add_argument('--hbao-steps', type=float, default=1.25)
    ap.add_argument('--pcss', type=float, default=1.4)
    ap.add_argument('--pom', action='store_true', help='terrain parallax occlusion mapping')
    ap.add_argument('--pom-height', type=float, default=0.10)
    a = ap.parse_args()
    lib = read(a.src)
    reps, report = {}, {'final_image': [], 'multibounce': {}, 'hbao': [], 'pcss': 0}
    for s in lib['fs']:
        data = s['data']; name = s['name']
        pr = P.Program(data); t = pr.text(); changed = False
        if name.startswith(POST) and wave_final_image(pr, t):
            report['final_image'].append(name); changed = True
        if changed: data = pr.build(); pr = P.Program(data); t = pr.text(); changed = False
        n = wave_multibounce(pr, t)
        if n: report['multibounce'][name] = n; data = pr.build()
        for key, fn in (('specular', wave_specular), ('atmosphere', wave_atmosphere), ('skylight', wave_skylight), ('character', wave_character), ('water', wave_water)) + ((('pom', wave_pom),) if a.pom else ()):
            pr = P.Program(data); t = pr.text()
            n = (fn(pr, t, name, height_m=a.pom_height) if fn is wave_pom else fn(pr, t, name)) if fn in (wave_character, wave_water, wave_pom) else fn(pr, t)
            if n: report.setdefault(key, {})[name] = n; data = pr.build()
        if name == 'hbao_main':
            data, _ = patch_hbao(data, a.hbao_dirs, a.hbao_steps); report['hbao'].append(name)
        new, k = patch_pcss(data, a.pcss)
        if k: data = new; report['pcss'] += 1
        if data != s['data']: reps['fs/' + name] = data
    write_patched(a.src, a.dst, reps)
    print(f"final image: {len(report['final_image'])} | multi-bounce AO: {len(report['multibounce'])} | specular: {len(report.get('specular',{}))} | atmosphere: {len(report.get('atmosphere',{}))} | skylight: {len(report.get('skylight',{}))} | character: {len(report.get('character',{}))} | water: {len(report.get('water',{}))} | "
          f"HBAO: {len(report['hbao'])} | PCSS: {report['pcss']} | total changed: {len(reps)}")
    if a.report: json.dump(report, open(a.report, 'w'), indent=1)

if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""
jc2_engine_v9 - sky, particles and post effects for the engine remaster.

  python jc2_engine_v9.py <v8 bundle> <out bundle> [--report out.json]

1. Clouds, cirrus clouds and all particles (smoke, dust, fire, sparks): they blend toward the fog colour with one
   factor f per pixel. In real air, transmittance falls off per wavelength (Rayleigh: blue first). With T = 1 - f the
   per-channel transmittance is T^k, k = (0.80, 1.00, 1.25), exactly the extinction used for the world in v8, so clouds
   and smoke fade into haze consistently with the terrain behind them.
2. Light halos (glow around lamps in haze): their exp(-d) fog becomes per-channel the same way.
3. Eye adaptation: JC2 adapts with one time constant (~0.8 s) both ways. Human vision adapts quickly to more light and
   slowly to less (cone light adaptation within a fraction of a second, dark adaptation over seconds and longer;
   e.g. Pattanaik et al. 2000, "Time-dependent visual adaptation"). New: 0.4 s toward brighter, 2.5 s toward darker.
"""
import os, re, sys, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
import dxbc
from jc2bundle import read
from jc2_shaderpatch import write_patched
from jc2_engine_remaster import set_temps

K = (0.80, 1.0, 1.25)
TAU_BRIGHTER, TAU_DARKER = 0.4, 2.5
LN2 = 0.6931471805599453

FOGLERP = re.compile(r'mad ((?:r|o)\d+)\.xyz, (r\d+)\.xyzx, (v\d+)\.([xyzw])\4\4\4, (r\d+)\.xyzx')

def wave_fog_lerp(pr, t):
    """C + (fog - C) * f  ->  C + (fog - C) * (1 - (1 - f)^k)"""
    sites = []
    for i, l in enumerate(t):
        m = FOGLERP.fullmatch(l)
        if not m or P.asm(l) != pr.ins[i]: continue
        diff = m.group(2)
        if not any(re.fullmatch(rf'(?:add|mad) {diff}\.xyz, .*cb0\[13\]\.xyzx', t[k]) for k in range(max(0, i - 4), i)): continue
        sites.append((i, m))
    if not sites: return 0
    T = pr.temps(); E = f'r{T}'
    for i, m in reversed(sites):
        dst, diff, v, c, col = m.group(1), m.group(2), m.group(3), m.group(4), m.group(5)
        code = [f'add {E}.x, -{v}.{c}, l(1)',
                f'max {E}.x, {E}.x, l(0.000001)',
                f'log {E}.x, {E}.x',
                f'mul {E}.xyz, {E}.xxxx, l({K[0]}, {K[1]}, {K[2]}, 0)',
                f'exp {E}.xyz, {E}.xyzx',
                f'add {E}.xyz, -{E}.xyzx, l(1, 1, 1, 0)',
                f'mad {dst}.xyz, {diff}.xyzx, {E}.xyzx, {col}.xyzx']
        pr.ins[i:i + 1] = [P.asm(x) for x in code]
    set_temps(pr, T + 1)
    return len(sites)

def wave_halo(pr, t):
    """halo: exp(-d) fog transmittance -> per channel exp(-k d)"""
    try:
        i = t.index('exp r0.x, -v1.z')
    except ValueError:
        return 0
    if t[i + 1:i + 4] != ['min r0.x, r0.x, l(1)', 'add r0.yzw, -cb0[13].xxyz, l(0, 1, 1, 1)', 'mad r0.xyz, r0.yzwy, r0.xxxx, cb0[13].xyzx']:
        return 0
    T = pr.temps(); E = f'r{T}'
    code = [f'mul {E}.xyz, -v1.zzzz, l({K[0]}, {K[1]}, {K[2]}, 0)',
            f'exp {E}.xyz, {E}.xyzx',
            f'min {E}.xyz, {E}.xyzx, l(1, 1, 1, 0)',
            'add r0.yzw, -cb0[13].xxyz, l(0, 1, 1, 1)',
            f'mad r0.xyz, r0.yzwy, {E}.xyzx, cb0[13].xyzx']
    pr.ins[i:i + 4] = [P.asm(x) for x in code]
    set_temps(pr, T + 1)
    return 1

ADAPT = ['mul r0.x, l(-1.74878073), cb1[0].x', 'exp r0.x, r0.x', 'add r0.x, -r0.x, l(1)',
         'sample r1.xyzw, l(0.5, 0.5, 0, 0), t0.xyzw, s0', 'sample r2.xyzw, l(0.5, 0.5, 0, 0), t1.xyzw, s1',
         'add r0.y, -r1.x, r2.x']

def wave_adaptation(pr, t):
    """r1 = adapted luminance so far, r2 = scene luminance; rate depends on direction"""
    for i in range(len(t) - len(ADAPT) + 1):
        if t[i:i + len(ADAPT)] == ADAPT: break
    else:
        return 0
    up, down = 1.0 / (TAU_BRIGHTER * LN2), 1.0 / (TAU_DARKER * LN2)     # exp2 rate constants
    code = ['sample r1.xyzw, l(0.5, 0.5, 0, 0), t0.xyzw, s0',
            'sample r2.xyzw, l(0.5, 0.5, 0, 0), t1.xyzw, s1',
            'lt r0.z, r1.x, r2.x',
            f'movc r0.z, r0.z, l({-up}), l({-down})',
            'mul r0.x, r0.z, cb1[0].x',
            'exp r0.x, r0.x',
            'add r0.x, -r0.x, l(1)',
            'add r0.y, -r1.x, r2.x']
    pr.ins[i:i + len(ADAPT)] = [P.asm(x) for x in code]
    return 1

WAVES = (('fog_rayleigh', wave_fog_lerp, ('clouds', 'cirrusclouds', 'particle', 'particlesoft', 'particleadditive', 'particleadditivesoft')),
         ('halo_rayleigh', wave_halo, ('halo',)),
         ('eye_adaptation', wave_adaptation, ('calculateadaptedlum',)))

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--report')
    a = ap.parse_args()
    lib = read(a.src); reps = {}; report = {k: {} for k, _, _ in WAVES}
    for s in lib['fs']:
        name, data = s['name'], s['data']
        for key, fn, targets in WAVES:
            if name not in targets: continue
            pr = P.Program(data); n = fn(pr, pr.text())
            if n:
                new = pr.build(); assert P.Program(new).build() == new, name
                report[key][name] = n; data = new
        if data != s['data']:
            d = bytearray(data); d[4:20] = dxbc.checksum(bytes(d)); reps['fs/' + name] = bytes(d)
    write_patched(a.src, a.dst, reps)
    print(' | '.join(f'{k}: {sorted(v)}' for k, v in report.items()), '| total changed:', len(reps))
    if a.report: json.dump(report, open(a.report, 'w'), indent=1)

if __name__ == '__main__':
    main()

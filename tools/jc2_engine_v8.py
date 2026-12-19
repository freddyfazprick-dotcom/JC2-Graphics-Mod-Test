#!/usr/bin/env python3
"""
jc2_engine_v8 - extends the engine remaster to the lit shaders the v6 patterns never matched
(distant terrain LODs, tree bark, simple foliage, impostor trees, roads, windows, decals, forest floor...).

  python jc2_engine_v8.py <v7 bundle> <vanilla bundle> <out bundle> [--report out.json]

These shaders light surfaces the same way as the ones v6 upgraded, in a different instruction order:
    dp3_sat  NdotL, N, -cb0[4]              sun angle
    mad      light, cb0[3], NdotL, ambient   sun colour * shadowed angle + sky ambient
    ...      c - fogColour / exp f, -dist / min f, 1
    mad      out, c, f, fogColour            aerial perspective (often straight into the output register)
Two upgrades, the same physics as v6 so near and far surfaces match:
  * aerial perspective: Rayleigh extinction per channel (blue fades first) + Mie forward-scattering glow toward the sun
  * sun-side skylight: the sky is brighter around the sun, so surfaces facing it get extra soft light
Only shaders still identical to vanilla are touched (nothing is applied twice). Every replaced instruction must
re-encode bit-exact; each patched shader is re-parsed and re-built before it is written.
"""
import os, re, sys, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
import dxbc
from jc2bundle import read
from jc2_shaderpatch import write_patched
from jc2_engine_remaster import set_temps, world_pos_varying

RAYLEIGH = (0.80, 1.0, 1.25)
GLOW_WIDE, GLOW_TIGHT = 0.12, 0.3
SKY_AMOUNT = 0.06

FOGA = re.compile(r'(?:add|mad) (r\d+)\.xyz, .*-cb0\[13\]\.xyzx')
FOGB = re.compile(r'exp (r\d+)\.([xyzw]), -(v\d+)\.([xyzw])')
FOGC = re.compile(r'min (r\d+)\.([xyzw]), \1\.\2, l\(1\)')
FOGD = re.compile(r'mad ((?:r|o)\d+)\.xyz, (r\d+)\.xyzx, (r\d+)\.([xyzw])\4\4\4, cb0\[13\]\.xyzx')

SUNDOT = re.compile(r'dp3_sat (r\d+)\.[xyzw], ((?:r|v)\d+)\.xyzx, -cb0\[4\]\.xyzx')
SUNCOMB = re.compile(r'mad (r\d+)\.xyz, (?:cb0\[3\]\.xyzx, (r\d+)\.xxxx|(r\d+)\.xxxx, cb0\[3\]\.xyzx), ((r\d+)\.[xyzw]{4})')
WRITES = re.compile(r'^\w+(?:_sat)? (r\d+)\.')

def wave_atmosphere_general(pr, t):
    sites = []
    for i in range(len(t) - 3):
        a, b, c, d = FOGA.fullmatch(t[i]), FOGB.fullmatch(t[i + 1]), FOGC.fullmatch(t[i + 2]), FOGD.fullmatch(t[i + 3])
        if not (a and b and c and d): continue
        if not (a.group(1) == d.group(2) and b.group(1) == c.group(1) == d.group(3) and b.group(2) == c.group(2) == d.group(4)): continue
        if all(P.asm(t[k]) == pr.ins[k] for k in (i, i + 3)):
            sites.append((i, f'{b.group(3)}.{b.group(4)}', d.group(1), a.group(1)))
    if not sites: return 0
    W = world_pos_varying(t)
    T = pr.temps(); G, E = f'r{T}', f'r{T + 1}'
    for i, dist, dst, src in reversed(sites):
        code = []
        if W:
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
                     f'mul {G}.w, {G}.y, l({GLOW_TIGHT})',
                     f'mad {G}.w, {G}.x, l({GLOW_WIDE}), {G}.w',
                     f'mad {G}.xyz, cb0[3].xyzx, {G}.wwww, cb0[13].xyzx']
            fogcol = f'{G}.xyzx'
        else:
            fogcol = 'cb0[13].xyzx'
        new_a = t[i].replace('-cb0[13].xyzx', '-' + fogcol)
        tail = [f'mul {E}.xyz, -{dist[:-2]}.{dist[-1] * 4}, l({RAYLEIGH[0]}, {RAYLEIGH[1]}, {RAYLEIGH[2]}, 0)',
                f'exp {E}.xyz, {E}.xyzx',
                f'min {E}.xyz, {E}.xyzx, l(1, 1, 1, 0)',
                f'mad {dst}.xyz, {src}.xyzx, {E}.xyzx, {fogcol}']
        pr.ins[i:i + 4] = [P.asm(x) for x in code] + [P.asm(new_a)] + [P.asm(x) for x in tail]
    set_temps(pr, T + 2)
    return len(sites)

def wave_skylight_general(pr, t):
    sites = []
    for j, l in enumerate(t):
        m = SUNCOMB.fullmatch(l)
        if not m or P.asm(l) != pr.ins[j]: continue
        dots = [(k, SUNDOT.fullmatch(t[k])) for k in range(max(0, j - 10), j) if SUNDOT.fullmatch(t[k])]
        if len(dots) != 1: continue
        k, d = dots[0]; N = d.group(2)
        if N.startswith('r') and any((w := WRITES.match(t[q])) and w.group(1) == N for q in range(k + 1, j)):
            continue                                   # the normal was overwritten before the combine: skip
        sites.append((j, N, m.group(4)))
    if not sites: return 0
    T = pr.temps(); X = f'r{T}'
    for j, N, amb in reversed(sites):
        code = [f'dp3 {X}.x, {N}.xyzx, -cb0[4].xyzx',
                f'mad_sat {X}.x, {X}.x, l(0.5), l(0.5)',
                f'mul {X}.x, {X}.x, {X}.x',
                f'mul {X}.x, {X}.x, l({SKY_AMOUNT})',
                f'mad {X}.xyz, cb0[3].xyzx, {X}.xxxx, {amb}']
        new = t[j][:t[j].rindex(amb)] + f'{X}.xyzx'
        pr.ins[j:j + 1] = [P.asm(c) for c in code] + [P.asm(new)]
    set_temps(pr, T + 1)
    return len(sites)

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('vanilla'); ap.add_argument('dst'); ap.add_argument('--report')
    a = ap.parse_args()
    lib = read(a.src); van = {s['name']: s['data'] for s in read(a.vanilla)['fs']}
    reps, report = {}, {'atmosphere': {}, 'skylight': {}}
    for s in lib['fs']:
        name, data = s['name'], s['data']
        if van.get(name) != data: continue                   # already upgraded by v6/v7
        for key, fn in (('atmosphere', wave_atmosphere_general), ('skylight', wave_skylight_general)):
            pr = P.Program(data); t = pr.text(); n = fn(pr, t)
            if n:
                new = pr.build(); chk = P.Program(new)
                assert chk.build() == new, name
                report[key][name] = n; data = new
        if data != s['data']:
            d = bytearray(data); d[4:20] = dxbc.checksum(bytes(d)); reps['fs/' + name] = bytes(d)
    write_patched(a.src, a.dst, reps)
    print(f"atmosphere: {len(report['atmosphere'])} shaders | skylight: {len(report['skylight'])} shaders | total changed: {len(reps)}")
    if a.report: json.dump(report, open(a.report, 'w'), indent=1)

if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""
jc2_engine_v11 - eye adaptation fix for the engine remaster (applied after jc2_lambert_pbr.py).

  python jc2_engine_v11.py <bundle in> <bundle out>

calculateadaptedlum stores an EXPOSURE (samplelumfinal outputs 1 + s*(key/lum - 1)): a brighter scene lowers it.
v9 assumed luminance, so its time constants were swapped (the image brightened in 0.4 s when looking away from the sky).

New model, two time scales (human vision adapts partly locally, so a glance does not re-expose the whole view):
  slow   = exposure followed over 20 s (stored in .y; the consumers read only .x)
  target = sqrt(slow * measured)                 half the glance-to-glance swing, in log terms
  adapted -> target with tau 0.5 s when the scene got brighter (exposure falls, light adaptation)
                         tau 3.0 s when it got darker  (exposure rises, dark adaptation)
If the target texture keeps only one channel, .y reads 0 and slow falls back to the adapted value (still converges).
"""
import os, sys, math
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
import dxbc
from jc2bundle import read
from jc2_shaderpatch import write_patched

TAU_LIGHT, TAU_DARK, TAU_SLOW = 0.5, 3.0, 20.0
LN2 = math.log(2.0)
def f(x): return f'{x:.9g}'

CODE = ['sample r1.xyzw, l(0.5, 0.5, 0, 0), t0.xyzw, s0',
        'sample r2.xyzw, l(0.5, 0.5, 0, 0), t1.xyzw, s1',
        'lt r0.w, l(0), r1.y', 'movc r0.w, r0.w, r1.y, r1.x',                       # slow state (fallback: adapted)
        f'mul r0.z, cb1[0].x, l({f(-1 / (TAU_SLOW * LN2))})', 'exp r0.z, r0.z', 'add r0.z, -r0.z, l(1)',
        'add r0.y, r2.x, -r0.w', 'mad r0.w, r0.y, r0.z, r0.w', 'max r0.w, r0.w, l(0.001)',
        'mul r0.y, r0.w, r2.x', 'max r0.y, r0.y, l(0)', 'sqrt r0.y, r0.y',            # compressed target
        'lt r0.z, r1.x, r0.y',                                                          # exposure rising = scene darker
        f'movc r0.z, r0.z, l({f(-1 / (TAU_DARK * LN2))}), l({f(-1 / (TAU_LIGHT * LN2))})',
        'mul r0.x, r0.z, cb1[0].x', 'exp r0.x, r0.x', 'add r0.x, -r0.x, l(1)',
        'add r0.z, r0.y, -r1.x', 'mad r0.x, r0.z, r0.x, r1.x',
        'ne r0.z, r0.x, r0.x', 'movc r0.x, r0.z, r2.x, r0.x',
        'ne r0.z, r0.x, r0.x', 'movc r0.x, r0.z, l(0.5), r0.x',
        'ne r0.z, r0.w, r0.w', 'movc r0.w, r0.z, r0.x, r0.w',
        'max r0.x, r0.x, l(0)',
        'min o0.x, r0.x, l(4)', 'min o0.y, r0.w, l(4)', 'min o0.z, r0.x, l(4)', 'mov o0.w, l(1)']

def patch(data):
    pr = P.Program(data); t = pr.text()
    i = next(k for k, l in enumerate(t) if l.startswith('sample r1.xyzw, l(0.5, 0.5, 0, 0), t0'))
    j = next(k for k, l in enumerate(t) if l == 'ret')
    pr.ins[i:j] = [P.asm(x) for x in CODE]
    new = pr.build(); assert P.Program(new).build() == new
    d = bytearray(new); d[4:20] = dxbc.checksum(bytes(d)); return bytes(d)

if __name__ == '__main__':
    src, dst = sys.argv[1:3]
    lib = read(src)
    s = next(s for s in lib['fs'] if s['name'] == 'calculateadaptedlum')
    write_patched(src, dst, {'fs/calculateadaptedlum': patch(s['data'])})
    print('calculateadaptedlum: two-time-scale exposure adaptation (light %.1f s, dark %.1f s, slow %.0f s)' % (TAU_LIGHT, TAU_DARK, TAU_SLOW))

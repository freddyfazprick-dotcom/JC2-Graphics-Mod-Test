#!/usr/bin/env python3
"""
jc2_engine_v12 - turn off the engine-side Mie glow added to aerial perspective in v6/v8 (applied after v11).

  python jc2_engine_v12.py <v11 bundle> <out bundle>

v6 and v8 brightened the fog colour toward the light: fog += light colour * (0.12 cos^8 + 0.3 cos^32). At night JC2's
light is the moon with a bright lavender colour, and not every shader family got the term (foliage did not), so
fogged buildings showed up as flat bright lavender shapes in front of darker trees. The two glow weights are set to 0
in every shader that has them; the per-channel Rayleigh extinction stays. JC2FX adds the forward-scattering glow
uniformly to every surface in post-processing (Henyey-Greenstein, needs depth).
"""
import os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
import dxbc
from jc2bundle import read
from jc2_shaderpatch import write_patched

TIGHT = re.compile(r'mul (r\d+)\.w, (r\d+)\.y, l\(0\.3(?:0*1\d*)?\)')
WIDE = re.compile(r'mad (r\d+)\.w, (r\d+)\.x, l\((?:0\.12\d*|0\.11999\d*)\), \1\.w')

def patch(data):
    pr = P.Program(data); t = pr.text(); n = 0
    for i in range(len(t) - 1):
        a, b = TIGHT.fullmatch(t[i]), WIDE.fullmatch(t[i + 1])
        if a and b and a.group(1) == b.group(1):
            pr.ins[i] = P.asm(f'mul {a.group(1)}.w, {a.group(2)}.y, l(0)')
            pr.ins[i + 1] = P.asm(f'mad {b.group(1)}.w, {b.group(2)}.x, l(0), {b.group(1)}.w')
            n += 1
    if not n: return None, 0
    new = pr.build(); assert P.Program(new).build() == new
    d = bytearray(new); d[4:20] = dxbc.checksum(bytes(d)); return bytes(d), n

if __name__ == '__main__':
    src, dst = sys.argv[1:3]
    reps = {}; sites = 0
    for s in read(src)['fs']:
        d, n = patch(s['data'])
        if d: reps['fs/' + s['name']] = d; sites += n
    write_patched(src, dst, reps)
    print(f'glow off in {len(reps)} shaders ({sites} sites)')

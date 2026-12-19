#!/usr/bin/env python3
"""
jc2_lights - real lamp colours for JC2's 32,012 distant night lights (global/all_lights.light_info).

  python jc2_lights.py <in all_lights.light_info> <out> [--report out.json]

Format (decoded): u32 version (1), u32 count, then count x { f32 x, y, z;  u8 R, G, B, size/intensity }.
Each artist tint is mapped to the real lamp type it imitates, using the lamp's correlated colour temperature through a
Planck spectrum and the CIE 1931 colour-matching functions (jc2_blackbody):
  strongly saturated warm yellow/orange -> high-pressure sodium street lighting, ~2100 K
  pale warm yellow                      -> incandescent / halogen, ~2700 K
  greenish or neutral white             -> mercury vapour / fluorescent, ~4100 K
  bluish white                          -> metal halide / daylight LED, ~5000 K
  saturated signal colours (aviation red, coloured signs) are kept: they are defined colours, not lamp spectra.
Brightness (the brightest channel) and the size byte are kept; positions are untouched.
"""
import os, sys, json, struct, argparse, collections
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from jc2_blackbody import blackbody_rgb

LAMPS = {'sodium (HPS)': 2100, 'incandescent': 2700, 'mercury/fluorescent': 4100, 'metal halide/LED': 5000}
DT = np.dtype([('x', '<f4'), ('y', '<f4'), ('z', '<f4'), ('r', 'u1'), ('g', 'u1'), ('b', 'u1'), ('s', 'u1')])

def classify(r, g, b):
    mx, mn = max(r, g, b), min(r, g, b)
    if mx == 0: return None
    sat = (mx - mn) / mx
    if sat > 0.75: return None                                   # signal colour: keep
    if r >= g >= b: return 'sodium (HPS)' if sat >= 0.35 else 'incandescent'
    if g >= r and g >= b: return 'mercury/fluorescent'
    if b > r and b >= g: return 'metal halide/LED'
    return 'incandescent' if r >= b else 'mercury/fluorescent'

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--report')
    a = ap.parse_args()
    d = open(a.src, 'rb').read()
    ver, n = struct.unpack_from('<II', d, 0)
    assert ver == 1 and 8 + 16 * n == len(d), 'unexpected light_info layout'
    L = np.frombuffer(d, DT, count=n, offset=8).copy()
    rgb = {k: np.asarray(blackbody_rgb(T), np.float64) for k, T in LAMPS.items()}
    for k in rgb:
        lin = np.clip(rgb[k] / rgb[k].max(), 0, 1)                    # linear, brightest channel = 1
        rgb[k] = np.where(lin <= 0.0031308, 12.92 * lin, 1.055 * lin ** (1 / 2.4) - 0.055)   # the file stores sRGB colours
    stats = collections.Counter(); examples = {}
    for i in range(n):
        r, g, b = int(L['r'][i]), int(L['g'][i]), int(L['b'][i])
        k = classify(r, g, b)
        stats[k or 'kept (signal colour)'] += 1
        if not k: continue
        c = np.clip(np.round(rgb[k] * max(r, g, b)), 0, 255).astype(np.uint8)
        examples.setdefault(k, (f'{r},{g},{b}', f'{c[0]},{c[1]},{c[2]}'))
        L['r'][i], L['g'][i], L['b'][i] = c
    out = struct.pack('<II', ver, n) + L.tobytes()
    assert len(out) == len(d)
    chk = np.frombuffer(out, DT, count=n, offset=8)
    assert np.array_equal(chk['x'], np.frombuffer(d, DT, count=n, offset=8)['x']) and np.array_equal(chk['s'], np.frombuffer(d, DT, count=n, offset=8)['s'])
    open(a.dst, 'wb').write(out)
    for k, v in stats.most_common(): print(f'{v:6d} lights  {k}' + (f'   e.g. {examples[k][0]} -> {examples[k][1]}' if k in examples else ''))
    if a.report: json.dump({'counts': dict(stats), 'examples': examples, 'cct_k': LAMPS}, open(a.report, 'w'), indent=1)

if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""Turn a JC2FX F11 capture (JC2FX_capture_NNN_*.raw + .txt) into PNGs: scene, final, and depth as linear distance."""
import sys, numpy as np
from PIL import Image
base = sys.argv[1]                                   # e.g. JC2FX_capture_000
meta = dict(l.split(' ', 1) for l in open(base + '.txt').read().split('\n') if ' ' in l and not l[0].isdigit())
w, h = int(meta['width']), int(meta['height'])
cb = [float(x) for l in open(base + '.txt').read().split('constants')[1].split() for x in [l]]
for name in ('scene', 'final'):
    try: Image.fromarray(np.fromfile(f'{base}_{name}_rgba8.raw', np.uint8).reshape(h, w, 4)[..., :3]).save(f'{base}_{name}.png')
    except FileNotFoundError: pass
try:
    d = np.fromfile(f'{base}_depth_r32f.raw', np.float32).reshape(h, w)
    near = cb[10]                                    # g_cam.z
    z = np.where(d > near / 25000.0, near / np.maximum(d, 1e-12), 25000.0)
    v = np.log2(1 + z) / np.log2(1 + 25000.0)
    Image.fromarray((np.clip(1 - v, 0, 1) * 255).astype(np.uint8)).save(f'{base}_depth.png')
    print(f'depth: {np.mean(d > near / 25000.0) * 100:.0f}% geometry, nearest {z.min():.2f} m')
except FileNotFoundError: print('no depth in this capture')

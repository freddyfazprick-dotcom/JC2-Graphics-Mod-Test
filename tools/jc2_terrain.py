#!/usr/bin/env python3
"""Decode Just Cause 2's vanilla terrain tiles (terrain/terrain_win32_XX_YY.dat) into one island heightmap.

Format (worked out from the files; version 12):
  each tile:  uint32 version (12), uint32 count, then a 132 x 132 grid of uint16 heights, row-major, followed by
              further layers (not needed here). The inner 128 x 128 samples (index 2..129) are the tile; the 2-sample
              border repeats the neighbours exactly (seam mismatch 0.0 across all tiles).
  layout:     64 x 64 tiles, file XX = column (world +x), YY = row (world +z); the world spans -16384 .. +16384 m
              on both axes, so a tile is 512 m and a sample 4 m.
  heights:    metres ~= raw / 32 + ~25 (calibrated against camera positions from JC2FX captures; residual scatter
              +-15 m from the rough sampling - JC2FX can refine the offset in game against the depth buffer).

Output: a raw little-endian uint16 heightmap (default 2048 x 2048, 16 m per sample) plus a small header, for JC2FX's
terrain shadow pass, and a PNG preview. The output is derived from the game's own data: keep it with your own copy
of the game, don't publish it.

  python3 jc2_terrain.py <game folder or extracted root with archives_win32> <names dir> <out.bin> [--size 2048] [--png preview.png]
"""
import argparse, glob, os, re, struct, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc

TILE = re.compile(r'terrain/terrain_win32_(\d+)_(\d+)\.dat$')
GRID, STRIDE, INNER = 64, 132, 128
SCALE, OFFSET = 1.0 / 32.0, 25.0


def load_island(root, names_dir):
    names = jc2arc.load_names(names_dir)
    full = np.zeros((GRID * INNER, GRID * INNER), np.uint16); n = 0
    for tab in sorted(glob.glob(os.path.join(root, '**', '*.tab'), recursive=True)):
        with open(tab[:-4] + '.arc', 'rb') as arc:
            for hh, o, sz in jc2arc.read_tab(tab)[1]:
                m = TILE.match(names.get(hh) or '')
                if not m: continue
                arc.seek(o); d = arc.read(sz)
                ver, = struct.unpack_from('<I', d, 0)
                if ver != 12: raise SystemExit(f'unexpected terrain tile version {ver} in {names[hh]}')
                h = np.frombuffer(d[8:8 + STRIDE * STRIDE * 2], dtype='<u2').reshape(STRIDE, STRIDE)
                a, b = int(m.group(1)), int(m.group(2))
                full[b * INNER:(b + 1) * INNER, a * INNER:(a + 1) * INNER] = h[2:2 + INNER, 2:2 + INNER]; n += 1
    if n != GRID * GRID: raise SystemExit(f'found {n} terrain tiles, expected {GRID * GRID}')
    return full


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('root'); ap.add_argument('names'); ap.add_argument('out')
    ap.add_argument('--size', type=int, default=2048); ap.add_argument('--png')
    a = ap.parse_args()
    full = load_island(a.root, a.names)
    f = full.shape[0] // a.size
    # max-downsample: for shadows a ridge must never get lower than it really is (it would stop casting)
    small = full.reshape(a.size, f, a.size, f).max(axis=(1, 3)).astype('<u2')
    with open(a.out, 'wb') as o:
        # header: magic, version, width, height, world min x/z, world size (m), height scale, height offset (m)
        o.write(struct.pack('<4sIIIfffff', b'JTRN', 1, a.size, a.size, -16384.0, -16384.0, 32768.0, SCALE, OFFSET))
        o.write(small.tobytes())
    print(f'{a.out}: {a.size} x {a.size}, {32768.0 / a.size:.0f} m per sample, heights {small.min() * SCALE + OFFSET:.0f}'
          f' .. {small.max() * SCALE + OFFSET:.0f} m')
    if a.png:
        from PIL import Image
        v = (small.astype(np.float32) - small.min()) / max(1, small.max() - small.min())
        Image.fromarray((v ** 0.6 * 255).astype(np.uint8)).save(a.png)


if __name__ == '__main__':
    main()

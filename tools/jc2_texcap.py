#!/usr/bin/env python3
"""Cap every DXT texture in a JC2 SARC container at a maximum size by dropping its top mip levels (exact: the lower
levels are already the downsampled image). Non-texture entries are kept byte-identical.
usage: jc2_texcap.py in.blz out.blz --max 1024"""
import argparse, struct, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc

BLOCK = {b'DXT1': 8, b'DXT3': 16, b'DXT5': 16, b'ATI1': 8, b'ATI2': 16, b'BC4U': 8, b'BC5U': 16}

def level_size(w, h, bs): return max(1, (w + 3) // 4) * max(1, (h + 3) // 4) * bs

def cap(d, mx):
    if d[:4] != b'DDS ' or len(d) < 128: return d, False
    h, w = struct.unpack_from('<II', d, 12); mips = struct.unpack_from('<I', d, 28)[0]
    flags = struct.unpack_from('<I', d, 80)[0]; four = d[84:88]
    caps2 = struct.unpack_from('<I', d, 112)[0]
    if not flags & 4 or four not in BLOCK or caps2 & 0x200 or mips <= 1: return d, False
    bs = BLOCK[four]; o = 128; drop = 0
    while max(w, h) > mx and drop < mips - 1:
        o += level_size(w, h, bs); w, h = max(1, w // 2), max(1, h // 2); drop += 1
    if not drop: return d, False
    hdr = bytearray(d[:128])
    struct.pack_into('<II', hdr, 12, h, w); struct.pack_into('<I', hdr, 28, mips - drop)
    struct.pack_into('<I', hdr, 20, level_size(w, h, bs))          # pitch/linear size of the new top level
    return bytes(hdr) + d[o:], True

def main():
    ap = argparse.ArgumentParser(); ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--max', type=int, default=1024)
    a = ap.parse_args()
    items, comp, ver = jc2arc.sarc_files(open(a.src, 'rb').read())
    out, n = [], 0
    for name, d in items:
        nd, ch = cap(d, a.max) if name.lower().endswith('.dds') else (d, False)
        n += ch; out.append((name, nd))
    blob = jc2arc.sarc_write(out, comp, ver)
    back, _, _ = jc2arc.sarc_files(blob)
    assert [x[0] for x in back] == [x[0] for x in out] and all(x[1] == y[1] for x, y in zip(back, out))
    open(a.dst, 'wb').write(blob)
    print(f'{os.path.basename(a.src)}: {n} textures capped at {a.max}, {os.path.getsize(a.src)/1e6:.1f} -> {len(blob)/1e6:.1f} MB')

if __name__ == '__main__': main()

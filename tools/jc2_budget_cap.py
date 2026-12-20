#!/usr/bin/env python3
"""Fit baked JC2 containers into a size budget by shrinking their largest textures.

Why: the game streams location containers (.nlz) into memory sized for its own data - the largest vanilla location
container is 9.4 MB. HD-baked ones reached 20 MB, and with them in the dropzone the game crashed at the first
character spawn (a character's rule system never loaded). This tool keeps every container at or under --limit by
repeatedly halving the biggest texture inside it (dropping its top mip level; never below --min px), so the HD
textures stay everywhere they fit and only the oversized containers give up the top level of their largest maps.

  python3 jc2_budget_cap.py <in dir or files...> --out <dir> [--limit-mb 9.0] [--min 256] [--only names.txt]
Containers already within the budget are not written (copy only the ones it outputs over your dropzone copies).
"""
import argparse, os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc

BPB = {b'DXT1': 8, b'DXT3': 16, b'DXT5': 16}
CHUNK = 0x300000


def drop_top(x, minpx):
    """Remove the top mip level of a DXT .dds (halving it). None if it can't be halved any further."""
    if x[:4] != b'DDS ' or len(x) < 128: return None
    h, w = struct.unpack_from('<II', x, 12); m = struct.unpack_from('<I', x, 28)[0]; b = BPB.get(x[84:88])
    if not b or m <= 1 or min(w, h) // 2 < minpx or (struct.unpack_from('<I', x, 112)[0] & 0x200): return None  # skip cubemaps
    top = max(1, (w + 3) // 4) * max(1, (h + 3) // 4) * b
    nd = bytearray(x[:128]); struct.pack_into('<II', nd, 12, h // 2, w // 2); struct.pack_into('<I', nd, 28, m - 1)
    struct.pack_into('<I', nd, 20, max(1, (w // 2 + 3) // 4) * max(1, (h // 2 + 3) // 4) * b)
    return bytes(nd) + x[128 + top:]


def fit(blob, limit, minpx):
    raw, ents, comp, ver = jc2arc.sarc_read(blob)
    files = [(e, raw[p:p + q]) for e, p, q in ents]
    hdr = struct.unpack_from('<I', raw, 12)[0]
    out = blob; steps = 0
    while len(out) > limit:
        order = sorted(range(len(files)), key=lambda i: -len(files[i][1]))
        for i in order:
            r = drop_top(files[i][1], minpx)
            if r is not None: files[i] = (files[i][0], r); steps += 1; break
        else:
            return None, steps                                   # nothing left to shrink
        out = jc2arc.sarc_write(files, comp, ver, hdr)
    if steps:
        r2, e2, c2, v2 = jc2arc.sarc_read(out)                   # verify: same entries, no file straddles a 3 MiB block
        assert [(e, r2[p:p + q]) for e, p, q in e2] == files
        assert all(q > CHUNK or p // CHUNK == (p + q - 1) // CHUNK for e, p, q in e2)
    return out, steps


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('inputs', nargs='+'); ap.add_argument('--out', required=True)
    ap.add_argument('--limit-mb', type=float, default=9.0); ap.add_argument('--min', type=int, default=256)
    ap.add_argument('--only')
    a = ap.parse_args()
    only = {l.strip().lower() for l in open(a.only) if l.strip()} if a.only else None
    paths = []
    for p in a.inputs:
        if os.path.isdir(p):
            for root, _, fs in os.walk(p): paths += [os.path.join(root, f) for f in fs]
        else: paths.append(p)
    os.makedirs(a.out, exist_ok=True); limit = int(a.limit_mb * 1024 * 1024); done = 0
    for p in sorted(paths):
        n = os.path.basename(p).lower()
        if only is not None and n not in only: continue
        blob = open(p, 'rb').read()
        if len(blob) <= limit: continue
        new, steps = fit(blob, limit, a.min)
        if new is None: print(f'  {n}: cannot fit {len(blob) / 2**20:.1f} MB into the budget - left out (keep the vanilla copy)'); continue
        open(os.path.join(a.out, os.path.basename(p)), 'wb').write(new); done += 1
        print(f'  {n}: {len(blob) / 2**20:.1f} -> {len(new) / 2**20:.1f} MB ({steps} texture halvings)')
    print(f'{done} containers fitted into {a.limit_mb} MB')


if __name__ == '__main__':
    main()

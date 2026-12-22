#!/usr/bin/env python3
"""
jc2_hdpack - HD texture packs for JC2FX (JC2HD_*.pack next to dxgi.dll).

  python jc2_hdpack.py scan  <index.json> <file or folder or .tab> ...      every texture version (name -> keys), any source
  python jc2_hdpack.py build <index.json> <out prefix> <best folder/files> ... [--max-mb 700]

JC2FX looks at each compressed texture while the game creates it, computes the key below from its pixels and creates the
HD version from the pack instead. So the game's containers can stay small (it only accepts limited container sizes), and
a texture is replaced wherever it comes from: archives, dropzone, any earlier update.

key: format (1/3/5 = DXT1/3/5), width, height and block data of the first mip level that fits in 128x128 (or the last level)
     h = ((fmt*P + w)*P + h), then per little-endian 32-bit word  h = h*P + word + 1 (mod 2^64), h ^= h >> 32
file: 'JC2HDPK1' u32 nkeys u32 ntex | nkeys * {u64 key, u32 tex, u32 0} sorted by key |
      ntex * {u16 w, u16 h, u16 mips, u16 fmt, u32 size, u32 name hash, u64 offset} | mip chains
"""
import os, sys, json, struct, hashlib, argparse, collections
from concurrent.futures import ProcessPoolExecutor
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc

P = 0x9E3779B185EBCA87; M = (1 << 64) - 1
FMT = {b'DXT1': (1, 8), b'DXT3': (3, 16), b'DXT5': (5, 16)}
_pw = np.empty(4097, np.uint64); _x = 1
for _i in range(4097): _pw[_i] = _x; _x = _x * P & M

def levels(d):
    """[(w, h, offset, size)] of a DDS with block compression, or None"""
    if d[:4] != b'DDS ' or bytes(d[84:88]) not in FMT or len(d) < 128: return None
    if struct.unpack_from('<I', d, 112)[0] & 0x200: return None              # cube maps stay
    h, w = struct.unpack_from('<II', d, 12); m = max(1, struct.unpack_from('<I', d, 28)[0]); bs = FMT[bytes(d[84:88])][1]
    o, r = 128, []
    for _ in range(m):
        s = ((w + 3) // 4) * ((h + 3) // 4) * bs
        if o + s > len(d): break
        r.append((w, h, o, s)); o += s
        if w == h == 1: break
        w, h = max(1, w >> 1), max(1, h >> 1)
    return r or None

def key(d, lv=None):
    lv = lv or levels(d); w, h, o, s = next((l for l in lv if max(l[0], l[1]) <= 128), lv[-1])
    if s > 16384: s = 16384                                                  # no mip chain: the first 16 KB identify it
    x = np.frombuffer(d, '<u4', s // 4, o).astype(np.uint64) + np.uint64(1); n = len(x)
    with np.errstate(over='ignore'): t = int((x * _pw[n - 1::-1][:n]).sum(dtype=np.uint64))
    k = ((FMT[bytes(d[84:88])][0] * P + w) * P + h) & M
    k = (k * int(_pw[n]) + t) & M
    return k ^ (k >> 32)

def textures(raw, name):
    raw = jc2arc.maybe_inflate(raw)[0]
    if raw[:4] == b'DDS ': yield os.path.basename(name).lower(), raw; return
    if raw[4:8] != b'SARC': return
    files = jc2arc.sarc_files(raw)[0]
    for n, d in files:
        d = bytes(d)
        if d[:4] == b'DDS ': yield os.path.basename(n.replace('\\', '/')).lower(), d
        elif d[4:8] == b'SARC' or d[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01'): yield from textures(d, n)

def sources(paths):
    for p in paths:
        if p.startswith('@'): yield from sources(open(p[1:]).read().split('\n'))
        elif p.endswith('.tab'):
            _, tab = jc2arc.read_tab(p); arc = p[:-4] + '.arc'
            for h, o, n in tab: yield (arc, o, n, h)
        elif os.path.isdir(p):
            for r, _, fs in os.walk(p):
                for f in fs: yield (os.path.join(r, f), 0, None, 0)
        else: yield (p, 0, None, 0)

NAMES = {}                                                                    # archive name hash -> name, for loose .dds files
def scan_one(src):
    p, o, n, hs = src
    with open(p, 'rb') as f: f.seek(o); raw = f.read() if n is None else f.read(n)
    raw = jc2arc.maybe_inflate(raw)[0]; out = []
    for name, d in textures(raw, p if n is None else NAMES.get(hs, f'{hs:08x}.dds')):
        lv = levels(d)
        if lv: out.append((name, f'{key(d, lv):016x}', lv[0][0], lv[0][1], FMT[bytes(d[84:88])][0], hashlib.md5(d[lv[0][2]:lv[0][2] + lv[0][3]]).hexdigest()[:12]))
    return out

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('cmd', choices=['scan', 'build']); ap.add_argument('index'); ap.add_argument('rest', nargs='+'); ap.add_argument('--max-mb', type=int, default=700)
    ap.add_argument('--first', nargs='*', default=[]); ap.add_argument('--names', help='text file of loose texture names')
    a = ap.parse_args()
    if a.cmd == 'scan':
        ix = collections.defaultdict(set); S = list(sources(a.rest))
        for l in (open(a.names).read().split('\n') if a.names else []): NAMES[jc2arc.hashlittle(l.encode())] = l
        with ProcessPoolExecutor() as ex:
            for r in ex.map(scan_one, S, chunksize=16):
                for n, *k in r: ix[n].add(tuple(k))
        json.dump({n: sorted(v) for n, v in ix.items()}, open(a.index, 'w')); print(len(S), 'files,', len(ix), 'textures,', sum(map(len, ix.values())), 'versions'); return
    ix = json.load(open(a.index)); best = {}
    for p in sources(a.rest[1:]):                                            # the largest version of each name; height maps win ties
        for n, d in textures(open(p[0], 'rb').read(), p[0]):
            lv = levels(d)
            if not lv or len(lv) < 2: continue
            q = (lv[0][0] * lv[0][1], bytes(d[84:88]) == b'DXT5', p[0] in a.first)
            if n not in best or q > best[n][0]: best[n] = (q, d, lv)
    best = {n: v for n, v in best.items() if n in ix and v[0][0] >= 256 * 256
            and any(w * h < v[0][0] or (f == 1 and v[0][1]) for _, w, h, f, _ in ix[n])}
    # one key = one picture: a key shared by names with different HD pictures is only kept if the originals are identical too
    owner = {}; bad = set()
    for n in sorted(best, key=lambda n: -best[n][0][0]):
        for k, w, h, f, top in ix[n]:
            if k in owner and owner[k][1] != top and owner[k][0] != n and hashlib.md5(best[n][1]).digest() != hashlib.md5(best[owner[k][0]][1]).digest(): bad.add(k)
            owner.setdefault(k, (n, top))
    for k in bad: owner.pop(k)
    use = sorted({v[0] for v in owner.values()}, key=lambda n: (-best[n][0][0], n))
    packs = [[]]; size = 0
    for n in use:
        s = sum(l[3] for l in best[n][2])
        if size + s > a.max_mb << 20: packs.append([]); size = 0
        packs[-1].append(n); size += s
    for i, names in enumerate(packs):
        T = {n: j for j, n in enumerate(names)}; ks = sorted((int(k, 16), T[v[0]]) for k, v in owner.items() if v[0] in T)
        off = 16 + 16 * len(ks) + 24 * len(names); off = (off + 4095) & ~4095; rec, o = [], off
        for n in names:
            _, d, lv = best[n]; s = sum(l[3] for l in lv)
            rec.append(struct.pack('<4HIIQ', lv[0][0], lv[0][1], len(lv), FMT[bytes(d[84:88])][0], s, int(hashlib.md5(n.encode()).hexdigest()[:8], 16), o)); o += s
        with open(f'{a.rest[0]}{i + 1}.pack', 'wb') as f:
            f.write(b'JC2HDPK1' + struct.pack('<II', len(ks), len(names)) + b''.join(struct.pack('<QII', k, t, 0) for k, t in ks) + b''.join(rec)); f.write(b'\0' * (off - f.tell()))
            for n in names: d, lv = best[n][1:]; f.write(d[lv[0][2]:lv[-1][2] + lv[-1][3]])
        print(f'{a.rest[0]}{i + 1}.pack: {len(names)} textures, {len(ks)} keys, {o >> 20} MB')
    json.dump({n: [best[n][0][0], best[n][0][1]] for n in use}, open(a.rest[0] + 'names.json', 'w')); print('ambiguous keys left out:', len(bad))
if __name__ == '__main__': main()

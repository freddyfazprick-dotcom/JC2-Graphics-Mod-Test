#!/usr/bin/env python3
"""Fit a rebuilt JC2 container into the sizes the game is known to load, in one pass.

The game sizes memory per kind of container. A container bigger than that makes texture creation read garbage
("Fatal DirectX error! Code: 17 ... E_INVALIDARG", DXVK: "Cannot create texture" with absurd sizes). The proven
limit for a container is the larger of its vanilla and its reference (a version known to load) sizes, both on
disk (zlib) and unpacked.

  python3 jc2_budget_fit.py <new.blz> <out.blz> --vanilla <vanilla.blz> [--ref <known-good.blz>]

Textures give up their top mip level biggest first: phase 1 only where they stay at least as large as in the
reference, phase 2 anything (never below 128 px). The unpacked target tightens until the zlib size fits too.
Every non-texture entry stays byte-identical; the container is read back and compared.
"""
import argparse, heapq, os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc
from jc2_budget_cap import drop_top

def px(d): w, h = struct.unpack_from('<II', d, 12); return w * h

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('new'); ap.add_argument('out'); ap.add_argument('--vanilla', required=True); ap.add_argument('--ref')
    a = ap.parse_args()
    raw = open(a.new, 'rb').read(); base, comp, ver = jc2arc.sarc_files(raw)
    refs = [open(a.vanilla, 'rb').read()] + ([open(a.ref, 'rb').read()] if a.ref else [])
    lim_file = max(len(r) for r in refs)
    lim_unp = max(sum(len(d) for _, d in jc2arc.sarc_files(r)[0]) for r in refs)
    refdim = {}
    for r in refs:
        for n, d in jc2arc.sarc_files(r)[0]:
            if d[:4] == b'DDS ': refdim[n.lower()] = max(refdim.get(n.lower(), 0), px(d))
    if len(raw) <= lim_file and sum(len(d) for _, d in base) <= lim_unp:
        open(a.out, 'wb').write(raw); print(f'{os.path.basename(a.new)}: fits as is'); return
    k = 0.97
    while True:
        items = [list(x) for x in base]; total = sum(len(d) for _, d in items); target = int(lim_unp * k)
        for phase in (1, 2):
            heap = [(-len(d), i) for i, (n, d) in enumerate(items) if d[:4] == b'DDS ']; heapq.heapify(heap)
            while total > target and heap:
                _, i = heapq.heappop(heap); n, d = items[i]
                if phase == 1 and px(d) // 4 < refdim.get(n.lower(), 0): continue
                nd = drop_top(d, 128)
                if nd is None: continue
                total -= len(d) - len(nd); items[i][1] = nd; heapq.heappush(heap, (-len(nd), i))
        blob = jc2arc.sarc_write([tuple(x) for x in items], comp, ver)
        if len(blob) <= lim_file or k < 0.5: break
        k -= 0.04
    back, _, _ = jc2arc.sarc_files(blob)
    assert [x[0] for x in back] == [x[0] for x in items] and all(x[1] == y[1] for x, y in zip(back, items))
    open(a.out, 'wb').write(blob)
    print(f'{os.path.basename(a.new)}: {len(blob)/1048576:.1f} MiB on disk (limit {lim_file/1048576:.1f}), '
          f'{total/1048576:.1f} MiB unpacked (limit {lim_unp/1048576:.1f}){"" if len(blob) <= lim_file else "  STILL OVER"}')

if __name__ == '__main__': main()

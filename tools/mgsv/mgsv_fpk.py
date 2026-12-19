#!/usr/bin/env python3
"""mgsv_fpk - list / extract MGSV .fpk / .fpkd packs (layout as documented by GzsTool, MIT, Atvaark).

  python mgsv_fpk.py list <pack.fpk>
  python mgsv_fpk.py extract <pack.fpk> <out dir> [--grep substring]
"""
import sys, os, struct, argparse

def entries(b):
    assert b[:6] == b'foxfpk', 'not an fpk'
    count, refs = struct.unpack_from('<II', b, 36)
    out = []; p = 48
    for _ in range(count):
        off, _, size, _, soff, _, slen, _ = struct.unpack_from('<8I', b, p)
        name = b[soff:soff + slen].decode('latin1')
        out.append((name, b[off:off + size])); p += 48
    return out

if __name__ == '__main__':
    ap = argparse.ArgumentParser(); ap.add_argument('cmd', choices=('list', 'extract')); ap.add_argument('pack'); ap.add_argument('out', nargs='?'); ap.add_argument('--grep')
    a = ap.parse_args(); b = open(a.pack, 'rb').read()
    for n, d in entries(b):
        if a.grep and a.grep.lower() not in n.lower(): continue
        if a.cmd == 'list': print(f'{len(d):>10} {n}')
        else:
            dst = os.path.join(a.out, n.lstrip('/')); os.makedirs(os.path.dirname(dst), exist_ok=True); open(dst, 'wb').write(d)

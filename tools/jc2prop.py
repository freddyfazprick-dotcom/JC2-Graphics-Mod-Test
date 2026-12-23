#!/usr/bin/env python3
"""
jc2prop - read and patch Just Cause 2 property files (settings/*.bin "raw property" format).

  python jc2prop.py dump  <file.bin> [--names <dir with .namelist files>]
  python jc2prop.py patch <in.bin> <out.bin> <path>=<value> ...     (path as printed by dump; values patched in place)

Values are patched byte-for-byte at their original offsets, so the file structure never changes.
Format reference: Gibbed.Avalanche RawPropertyFile (zlib licence).
"""
import os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lookup3 import hashlittle

VT = {1: ('int', '<i', 1), 2: ('float', '<f', 1), 4: ('vec2', '<2f', 2), 5: ('vec3', '<3f', 3), 6: ('vec4', '<4f', 4),
      7: ('mat3x3', '<9f', 9), 8: ('mat4x3', '<12f', 12)}

class Reader:
    def __init__(self, data, names=None):
        self.d = data; self.o = 0; self.names = names or {}; self.values = []   # (path, type, offset, value)
    def u8(self): v = self.d[self.o]; self.o += 1; return v
    def u16(self): v = struct.unpack_from('<H', self.d, self.o)[0]; self.o += 2; return v
    def u32(self): v = struct.unpack_from('<I', self.d, self.o)[0]; self.o += 4; return v
    def string(self, n): s = self.d[self.o:self.o + n].decode('ascii', 'replace'); self.o += n; return s.rstrip('\0')

    def variant(self, path):
        t = self.u8()
        if t in VT:
            name, fmt, n = VT[t]; off = self.o
            val = struct.unpack_from(fmt, self.d, off); self.o += struct.calcsize(fmt)
            self.values.append((path, name, off, val if n > 1 else val[0]))
        elif t == 3:
            ln = self.u16(); self.values.append((path, 'string', self.o, self.string(ln)))
        elif t in (9, 10):
            cnt = struct.unpack_from('<i', self.d, self.o)[0]; self.o += 4; off = self.o
            fmt = '<%d%s' % (cnt, 'i' if t == 9 else 'f')
            self.values.append((path, 'ints' if t == 9 else 'floats', off, struct.unpack_from(fmt, self.d, off)))
            self.o += 4 * cnt
        else:
            raise ValueError(f'unknown variant type {t} at {self.o - 1}')

    def node(self, path):
        for _ in range(self.u8()):
            st, cnt = self.u16(), self.u16()
            if st in (1, 2):
                for _ in range(cnt):
                    name = self.string(self.u32())
                    (self.node if st == 1 else self.variant)(f'{path}/{name}')
            elif st == 3:
                self.string(cnt)
            elif st in (4, 5):
                for _ in range(cnt):
                    h = self.u32(); name = self.names.get(h, f'#{h:08x}')
                    (self.node if st == 4 else self.variant)(f'{path}/{name}')
            else:
                raise ValueError(f'unknown section {st}')

def load_names(d):
    names = {}
    if d:
        for root, _, files in os.walk(d):
            for f in files:
                if f.endswith('.namelist'):
                    for line in open(os.path.join(root, f), encoding='utf-8', errors='ignore'):
                        line = line.strip()
                        if line and not line.startswith(';'): names[hashlittle(line.encode())] = line
    return names

def parse(data, names=None):
    r = Reader(data, names); i = 0
    while r.o < len(data):
        r.node(f'/{i}'); i += 1
    return r.values

def read_tree(data):
    """The whole file as nested lists, for edits that add or remove entries. A file is a list of nodes; a node is a list
    of [section type, entries]; an entry is [key, child node] or [key, value type, value] (key: bytes or hash), and the
    entries of a type 3 section are its raw bytes. write_tree(read_tree(x)) == x."""
    o = 0
    def take(fmt):
        nonlocal o
        v = struct.unpack_from(fmt, data, o); o += struct.calcsize(fmt)
        return v[0] if len(v) == 1 else v
    def raw(n):
        nonlocal o
        s = data[o:o + n]; o += n
        return s
    def value():
        t = take('<B')
        if t in VT: return [t, take(VT[t][1])]
        if t == 3: return [t, raw(take('<H'))]
        if t in (9, 10):
            n = take('<i'); s = '<%d%s' % (n, 'i' if t == 9 else 'f'); v = take(s)
            return [t, (v,) if n == 1 else v]
        raise ValueError(f'unknown variant type {t} at {o - 1}')
    def node():
        out = []
        for _ in range(take('<B')):
            st, cnt = take('<H'), take('<H')
            if st == 3: out.append([st, raw(cnt)]); continue
            if st not in (1, 2, 4, 5): raise ValueError(f'unknown section {st}')
            out.append([st, [[raw(take('<I')) if st < 3 else take('<I')] + ([node()] if st in (1, 4) else value())
                             for _ in range(cnt)]])
        return out
    nodes = []
    while o < len(data): nodes.append(node())
    return nodes

def write_tree(nodes):
    out = bytearray()
    def node(n):
        out.append(len(n))
        for st, body in n:
            out.extend(struct.pack('<HH', st, len(body)))
            if st == 3: out.extend(body); continue
            for e in body:
                if st < 3: out.extend(struct.pack('<I', len(e[0])) + e[0])
                else: out.extend(struct.pack('<I', e[0]))
                if st in (1, 4): node(e[1]); continue
                t, v = e[1], e[2]; out.append(t)
                if t in VT: out.extend(struct.pack(VT[t][1], *(v if VT[t][2] > 1 else (v,))))
                elif t == 3: out.extend(struct.pack('<H', len(v)) + v)
                else: out.extend(struct.pack('<i%d%s' % (len(v), 'i' if t == 9 else 'f'), len(v), *v))
    for n in nodes: node(n)
    return bytes(out)

def patch(data, values, changes):
    """changes: {path: new value (scalar or tuple)}; only numeric values, same type and size."""
    out = bytearray(data); byp = {v[0]: v for v in values}
    for path, new in changes.items():
        _, typ, off, old = byp[path]
        fmt = {'int': '<i', 'float': '<f', 'vec2': '<2f', 'vec3': '<3f', 'vec4': '<4f'}[typ]
        struct.pack_into(fmt, out, off, *(new if isinstance(new, (tuple, list)) else (new,)))
    return bytes(out)

if __name__ == '__main__':
    import argparse
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('cmd'); ap.add_argument('file'); ap.add_argument('rest', nargs='*'); ap.add_argument('--names')
    a = ap.parse_args()
    data = open(a.file, 'rb').read(); vals = parse(data, load_names(a.names))
    if a.cmd == 'dump':
        for p, t, o, v in vals: print(f'{p}  [{t}]  {v}')
    else:
        out = a.rest[0]; ch = {}
        for kv in a.rest[1:]:
            k, v = kv.split('=', 1); ch[k] = tuple(float(x) for x in v.split(',')) if ',' in v else float(v)
        open(out, 'wb').write(patch(data, vals, ch))

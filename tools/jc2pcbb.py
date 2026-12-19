#!/usr/bin/env python3
"""
jc2pcbb - reader / writer for Just Cause 2's "PCBB" binary property files (.aiteam AI teams, .epe entity files).

Layout (reverse-engineered, verified byte-exact on every PCBB file in the game):
  file   = "PCBB" u32 body_size, body
  body   = records, allocated depth-first in order; offsets are relative to the body start
  record = u32 name_hash, u32 kind, u32 value_ptr (= record + 16), u32 next (sibling offset or 0xFFFFFFFF),
           value slot: u32 type, u32 value, 8 bytes padding (0xDD)
           kind 1: object  -> value slot = u32 offset of the first child record (0xFFFFFFFF: empty), u32 pad
           kind 2: leaf    -> type 1 int, 2 float, 3 string (value = offset of NUL-terminated text that follows),
                              other types: value = offset of a data blob that follows the record
  padding between allocations is 0xDD up to 16-byte alignment.

  python jc2pcbb.py dump  <file> [--names DIR]
  python jc2pcbb.py check <files...>             (round-trip every file byte-exact)
"""
import struct, sys, os

U32 = struct.Struct('<I')
END = 0xFFFFFFFF

class Node:
    __slots__ = ('hash', 'kind', 'type', 'value', 'children', 'raw', 'unk')
    def __init__(self, h, kind, typ=0, value=None, children=None, raw=b'', unk=0):
        self.hash, self.kind, self.type, self.value, self.children, self.raw, self.unk = h, kind, typ, value, children, raw, unk

def _align(n): return (n + 15) & ~15

# typed data blocks (types 1-3 are inline int / float / string)
VEC = {4: 2, 5: 3, 6: 4, 8: 16}   # vec2, vec3, vec4, mat4x4 (placement): number of floats
def decode_blob(t, raw):
    raw = raw.rstrip(b'\xdd') if t not in VEC else raw
    if t in VEC:
        n = VEC[t]
        if len(raw) >= 4 * n and raw[4 * n:].strip(b'\xdd') == b'':
            return tuple(struct.unpack_from(f'<{n}f', raw))
    if t == 10 and len(raw) >= 4:                          # float array: u32 size in bytes, then the floats
        nb = U32.unpack_from(raw)[0]
        if nb % 4 == 0 and len(raw) >= 4 + nb and raw[4 + nb:].strip(b'\xdd') == b'':
            return list(struct.unpack_from(f'<{nb // 4}f', raw, 4))
    return bytes(raw)                                      # unknown: keep the bytes exactly
def encode_blob(t, v):
    if isinstance(v, (bytes, bytearray)): return bytes(v)
    if t in VEC: return struct.pack(f'<{len(v)}f', *v)
    if t == 10: return U32.pack(4 * len(v)) + struct.pack(f'<{len(v)}f', *v)
    raise ValueError(f'cannot encode type {t}')

def parse(data):
    if data[:4] != b'PCBB': raise ValueError('not PCBB')
    size = U32.unpack_from(data, 4)[0]
    body = data[8:8 + size]
    # every allocation start, to know where each blob ends (allocations are contiguous, depth first)
    # allocation starts (records + their data blocks), to know where each data block ends
    starts = set()
    def scan(off):
        while off != END:
            starts.add(off)
            h, kind, vp, nxt = struct.unpack_from('<4I', body, off)
            t, v = struct.unpack_from('<2I', body, vp)
            if kind == 1 and t != END: scan(t)
            elif kind == 2 and t not in (1, 2) and v < len(body): starts.add(v)
            off = nxt
    scan(0)
    bounds = sorted(starts) + [len(body)]
    import bisect
    def blob_end(v): return bounds[bisect.bisect_right(bounds, v)]
    def read_list(off):
        out = []
        while off != END:
            h, kind, vp, nxt = struct.unpack_from('<4I', body, off)
            t, v = struct.unpack_from('<2I', body, vp)
            if kind == 1:
                n = Node(h, 1, 0, None, read_list(t) if t != END else [], unk=v)      # value slot: first child, pad
            elif kind == 2:
                if t == 1: n = Node(h, 2, 1, struct.unpack_from('<i', body, vp + 4)[0])
                elif t == 2: n = Node(h, 2, 2, struct.unpack_from('<f', body, vp + 4)[0])
                elif t == 3:
                    e = body.index(b'\0', v); n = Node(h, 2, 3, body[v:e].decode('latin1'))
                else:
                    n = Node(h, 2, t, decode_blob(t, body[v:blob_end(v)]))
            else:
                raise ValueError(f'unknown kind {kind} at {off:#x}')
            n.raw = (off, vp, nxt)
            out.append(n)
            off = nxt
        return out
    root = read_list(0)
    return root, body

def pad_of(data):
    """the padding byte this file's exporter used (0xDD, or 0xCD in a few files)"""
    return data[8 + 24:8 + 25] or b'\xdd'

def build(root, pad=b'\xdd'):
    """re-serialise a tree produced by parse() (same layout rules as the game's exporter)"""
    buf = bytearray()
    def alloc(n):
        o = len(buf); buf.extend(b'\xdd' * (_align(n) - 0) if False else pad * _align(n)); return o
    def write_list(nodes):
        first = END; prev = None
        for n in nodes:
            o = alloc(32)
            if prev is not None: U32.pack_into(buf, prev + 12, o)
            if first == END: first = o
            struct.pack_into('<4I', buf, o, n.hash, n.kind, o + 16, END)
            if n.kind == 1:
                c = write_list(n.children) if n.children else END
                struct.pack_into('<II', buf, o + 16, c, n.unk)
            elif n.type == 1: struct.pack_into('<Ii', buf, o + 16, 1, n.value)
            elif n.type == 2: struct.pack_into('<If', buf, o + 16, 2, n.value)
            elif n.type == 3:
                raw = n.value.encode('latin1') + b'\0'
                s = len(buf); buf.extend(raw); buf.extend(pad * (_align(len(raw)) - len(raw)))
                struct.pack_into('<II', buf, o + 16, 3, s)
            else:
                raw = encode_blob(n.type, n.value)
                s = len(buf); buf.extend(raw); buf.extend(pad * (_align(len(raw)) - len(raw)))
                struct.pack_into('<II', buf, o + 16, n.type, s)
            prev = o
        return first
    write_list(root)
    return b'PCBB' + U32.pack(len(buf)) + bytes(buf)

def walk(nodes, path=''):
    for n in nodes:
        yield path, n
        if n.kind == 1: yield from walk(n.children, f'{path}/{n.hash:08x}')

def dump(nodes, names, ind=0, out=None):
    out = out if out is not None else []
    for n in nodes:
        nm = names.get(n.hash, f'#{n.hash:08x}')
        if n.kind == 1:
            out.append('  ' * ind + f'{nm} {{'); dump(n.children, names, ind + 1, out); out.append('  ' * ind + '}')
        else:
            v = n.value
            if n.type == 2: v = f'{v:.6g}'
            elif n.type == 3: v = repr(v)
            elif n.type not in (1,): v = f'<type {n.type}: {v:#x}>'
            out.append('  ' * ind + f'{nm} = {v}')
    return out

if __name__ == '__main__':
    import argparse, glob
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('cmd'); ap.add_argument('files', nargs='+'); ap.add_argument('--names')
    a = ap.parse_args()
    names = {}
    if a.names:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import jc2prop
        names = jc2prop.load_names(a.names)
    if a.cmd == 'dump':
        root, _ = parse(open(a.files[0], 'rb').read()); print('\n'.join(dump(root, names)))
    elif a.cmd == 'check':
        ok = bad = 0
        for f in a.files:
            d = open(f, 'rb').read()
            try:
                root, _ = parse(d); b = build(root, pad_of(d))
                if b == d[:len(b)] and len(b) == 8 + U32.unpack_from(d, 4)[0]: ok += 1
                else: bad += 1; print('MISMATCH', f)
            except ValueError as e:
                if d[:4] != b'PCBB': continue          # some .epe files are ordinary property files (jc2prop)
                bad += 1; print('FAIL', f, e)
            except Exception as e: bad += 1; print('FAIL', f, e)
        print(f'round-trip: {ok} identical, {bad} different')

#!/usr/bin/env python3
"""Read/write Just Cause 2 DX10 *.shader_bundle files (ADF v1 'ShaderLibrary').

Layout (all little endian, pointers relative to instance data start):
  header : 'ADF ' u32 ver=1, u32 instCount, u32 instOffset, u32 typedefCount, u32 typedefOffset
  instance data @0x18:
      u32 namePtr, u32 buildTimePtr,
      u32 vsPtr, u32 vsCount, u32 fsPtr, u32 fsCount
  shader entry (20 bytes): u32 nameHash, u32 namePtr, u32 dataHash, u32 dataPtr, u32 dataSize
  instance table @instOffset: u32 nameHash, u32 typeHash, u32 dataOffset, u32 dataSize, char name[..]
"""
import struct, sys, os, json

def cstr(b, o):
    return b[o:b.index(b'\0', o)].decode('latin1')

def read(path):
    b = open(path, 'rb').read()
    magic, ver, icount, ioff, tcount, toff = struct.unpack_from('<4s5I', b, 0)
    assert magic == b' FDA' and ver == 1 and icount == 1, (magic, ver, icount)
    nh, th, doff, dsize = struct.unpack_from('<4I', b, ioff)
    iname = cstr(b, ioff + 16)
    base = doff
    nptr, tptr, vsp, vsc, fsp, fsc = struct.unpack_from('<6I', b, base)
    lib = dict(name=cstr(b, base + nptr), build=cstr(b, base + tptr),
               inst=dict(nameHash=nh, typeHash=th, name=iname, tail=b[ioff+16:]),
               vs=[], fs=[])
    for key, p, c in (('vs', vsp, vsc), ('fs', fsp, fsc)):
        for i in range(c):
            h, np_, dh, dp, ds = struct.unpack_from('<5I', b, base + p + 20 * i)
            lib[key].append(dict(name=cstr(b, base + np_), nameHash=h, dataHash=dh,
                                 data=b[base + dp: base + dp + ds]))
    return lib

def align(n, a=4):
    return (n + a - 1) & ~(a - 1)

def write(lib, path):
    """Re-serialise. Layout mirrors the original: strings and blobs follow the tables."""
    out = bytearray()
    data = bytearray()
    def put_str(s):
        off = len(data)
        data.extend(s.encode('latin1') + b'\0'); 
        while len(data) % 4: data.append(0)
        return off
    def put_blob(blob):
        off = len(data); data.extend(blob)
        while len(data) % 4: data.append(0)
        return off
    nvs, nfs = len(lib['vs']), len(lib['fs'])
    head = 24
    tables = 20 * (nvs + nfs)
    # we lay out: head | name | build | vs table | fs table | (name, blob)* 
    fixups = []
    name_off = put_str(lib['name']); build_off = put_str(lib['build'])
    vs_tab = len(data); data.extend(b'\0' * 20 * nvs)
    fs_tab = len(data); data.extend(b'\0' * 20 * nfs)
    blobcache = {}
    for tab, lst in ((vs_tab, lib['vs']), (fs_tab, lib['fs'])):
        for i, s in enumerate(lst):
            n = put_str(s['name'])
            key = bytes(s['data'])
            if key in blobcache: d = blobcache[key]
            else:
                d = put_blob(key); blobcache[key] = d
            struct.pack_into('<5I', data, tab + 20 * i, s['nameHash'], n + head, s['dataHash'], d + head, len(key))
    inst = bytearray(struct.pack('<6I', name_off + head, build_off + head,
                                 (vs_tab + head) if nvs else 0, nvs,
                                 (fs_tab + head) if nfs else 0, nfs)) + data
    inst_off = 0x18
    tab_off = align(inst_off + len(inst))
    out = bytearray(struct.pack('<4s5I', b' FDA', 1, 1, tab_off, 0, 0)) + inst
    while len(out) < tab_off: out.append(0)
    I = lib['inst']
    out += struct.pack('<4I', I['nameHash'], I['typeHash'], inst_off, len(inst)) + I['tail']
    open(path, 'wb').write(out)

if __name__ == '__main__':
    cmd = sys.argv[1]
    if cmd == 'list':
        lib = read(sys.argv[2])
        print(lib['name'], lib['build'], 'VS', len(lib['vs']), 'FS', len(lib['fs']))
        for k in ('vs', 'fs'):
            for s in lib[k]:
                print(k, s['name'], len(s['data']), hex(s['dataHash']))
    elif cmd == 'extract':
        lib = read(sys.argv[2]); od = sys.argv[3]
        for k in ('vs', 'fs'):
            os.makedirs(os.path.join(od, k), exist_ok=True)
            for s in lib[k]:
                open(os.path.join(od, k, s['name'] + '.dxbc'), 'wb').write(s['data'])
    elif cmd == 'roundtrip':
        lib = read(sys.argv[2]); write(lib, sys.argv[3])
        lib2 = read(sys.argv[3])
        assert [ (s['name'], s['data']) for s in lib['vs']+lib['fs']] == [(s['name'], s['data']) for s in lib2['vs']+lib2['fs']]
        print('roundtrip OK')

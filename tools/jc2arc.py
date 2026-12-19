#!/usr/bin/env python3
"""
jc2arc - Just Cause 2 archive tools (.tab/.arc and SARC small archives: .ee .eez .blz .nlz .flz ...)

  python jc2arc.py list    <pcN.tab> [--names <filelist dir>]
  python jc2arc.py extract <pcN.tab> <out dir> [--names <filelist dir>] [--ext .dds .ee ...]
  python jc2arc.py sarc-list <file>                 # inner files of a small archive (zlib-compressed ones too)
  python jc2arc.py sarc-extract <file> <out dir>
  python jc2arc.py sarc-replace <file> <out file> <inner name>=<path> ...   # rebuild a bundle with new inner files

.tab: u32 alignment, then {u32 hash, u32 offset, u32 size} per file (hash = lookup3 of the lower-case file name).
Names come from Gibbed's JC2 file lists (github.com/gibbed/Gibbed.Avalanche, bin/projects/Just Cause 2/files).
"""
import os, struct, sys, zlib, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lookup3 import hashlittle

def load_names(d):
    names = {}
    if not d: return names
    for root, _, files in os.walk(d):
        for f in files:
            if not f.endswith(('.filelist', '.namelist')): continue
            for line in open(os.path.join(root, f), encoding='utf-8', errors='ignore'):
                line = line.strip()
                if not line or line.startswith(';'): continue
                full = line.replace('\\', '/')
                base = full.split('/')[-1]
                for cand in (full, base):
                    names.setdefault(hashlittle(cand.lower().encode()), full)
    return names

def read_tab(tab):
    b = open(tab, 'rb').read()
    align = struct.unpack_from('<I', b, 0)[0]
    n = (len(b) - 4) // 12
    return align, [struct.unpack_from('<3I', b, 4 + 12 * i) for i in range(n)]

# ---------------------------------------------------------------- SARC
def maybe_inflate(data):
    if data[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01', b'\x78\x5e'):
        try: return zlib.decompress(data), True
        except zlib.error: pass
    return data, False

def sarc_read(data):
    data, compressed = maybe_inflate(data)
    hs, magic, ver, isz = struct.unpack_from('<I4sII', data, 0)
    if hs != 4 or magic != b'SARC': raise ValueError('not a SARC')
    entries, o, end = [], 16, 16 + isz
    while end - o > 15:
        ln = struct.unpack_from('<I', data, o)[0]; o += 4
        name = data[o:o + ln].decode('ascii', 'replace'); o += ln
        off, size = struct.unpack_from('<II', data, o); o += 8
        entries.append((name, off, size))
    return data, entries, compressed, ver

def sarc_files(data):
    data, entries, compressed, ver = sarc_read(data)
    return [(n, data[o:o + s]) for n, o, s in entries], compressed, ver

CHUNK = 0x300000   # the game reads containers in 3 MiB blocks: no file may cross a block boundary

def sarc_write(files, compressed=False, ver=2, isz=None):
    """files: list of (name, bytes). Same layout rules as the game's own packer (byte-identical rebuild of unchanged
    containers): 16-aligned index, data 4-byte aligned, and a file that would straddle a 3 MiB block boundary starts
    on the boundary instead. Compressed containers use zlib level 1 like the originals."""
    need = sum(4 + len(n) + 8 for n, _ in files)
    if isz is None or isz < need: isz = (need + 15) & ~15
    off0 = 16 + isz; table = b''; body = bytearray()
    for n, d in files:
        pos = off0 + len(body)
        pos = (pos + 3) & ~3
        if len(d) <= CHUNK and pos // CHUNK != (pos + len(d) - 1) // CHUNK: pos = (pos // CHUNK + 1) * CHUNK
        body += b'\0' * (pos - off0 - len(body))
        table += struct.pack('<I', len(n)) + n.encode() + struct.pack('<II', pos, len(d))
        body += d
    table += b'\0' * (isz - len(table))
    out = struct.pack('<I4sII', 4, b'SARC', ver, isz) + table + bytes(body)
    return zlib.compress(out, 1) if compressed else out

# ---------------------------------------------------------------- CLI
def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest='cmd', required=True)
    for c in ('list', 'extract'):
        p = sp.add_parser(c); p.add_argument('tab')
        if c == 'extract': p.add_argument('out')
        p.add_argument('--names'); p.add_argument('--ext', nargs='*')
    p = sp.add_parser('sarc-list'); p.add_argument('file')
    p = sp.add_parser('sarc-extract'); p.add_argument('file'); p.add_argument('out')
    p = sp.add_parser('sarc-replace'); p.add_argument('file'); p.add_argument('outfile'); p.add_argument('pairs', nargs='+')
    a = ap.parse_args()
    if a.cmd in ('list', 'extract'):
        names = load_names(a.names); _, ents = read_tab(a.tab)
        arc = a.tab[:-4] + '.arc'; f = open(arc, 'rb') if a.cmd == 'extract' else None
        known = 0
        for h, o, s in ents:
            name = names.get(h)
            if name: known += 1
            rel = name or f'_unknown/{h:08x}.bin'
            if a.ext and not rel.lower().endswith(tuple(a.ext)): continue
            if a.cmd == 'list': print(f'{s:10d}  {rel}'); continue
            f.seek(o); d = f.read(s)
            dst = os.path.join(a.out, rel)
            os.makedirs(os.path.dirname(dst), exist_ok=True); open(dst, 'wb').write(d)
        print(f'# {len(ents)} files, {known} named', file=sys.stderr)
    elif a.cmd == 'sarc-list':
        files, comp, ver = sarc_files(open(a.file, 'rb').read())
        for n, d in files: print(f'{len(d):10d}  {n}')
        print(f'# {len(files)} files, compressed={comp}, version={ver}', file=sys.stderr)
    elif a.cmd == 'sarc-extract':
        files, comp, ver = sarc_files(open(a.file, 'rb').read())
        for n, d in files:
            dst = os.path.join(a.out, n.replace('\\', '/'))
            os.makedirs(os.path.dirname(dst) or '.', exist_ok=True); open(dst, 'wb').write(d)
    else:
        files, comp, ver = sarc_files(open(a.file, 'rb').read())
        rep = dict(p.split('=', 1) for p in a.pairs)
        files = [(n, open(rep[n], 'rb').read() if n in rep else d) for n, d in files]
        open(a.outfile, 'wb').write(sarc_write(files, comp, ver))

if __name__ == '__main__':
    main()

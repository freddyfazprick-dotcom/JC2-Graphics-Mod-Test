#!/usr/bin/env python3
"""
mgsv_qar - read MGSV: The Phantom Pain .dat (SQAR) archives (a Python port of the format logic in GzsTool, MIT, Atvaark).

  python mgsv_qar.py list <archive.dat> [--names names.txt]
  python mgsv_qar.py extract <archive.dat> <out dir> [--names names.txt] [--ext lua,fox2,...] [--grep substring]

Entries are named by a 64-bit hash: bits 51+ = extension id, low 50 bits = CityHash64 of the path. Names come from any
list of candidate paths (--names, one per line; e.g. strings pulled from the game's own exe). Unnamed entries are written
as <hash>.<ext>.
"""
import sys, os, struct, zlib, argparse, hashlib
import cityhash

X1, X2, X3, X4 = 0x41441043, 0x11C22050, 0xD05608C3, 0x532C7319
XT = (X1, X2, X3, X4)
DEC1 = (0xBB8ADEDB, 0x65229958, 0x08453206, 0x88121302, 0x4C344955, 0x2C02F10C, 0x4887F823, 0xF3818583)
MAGIC1, MAGIC2 = 0xA0F8EFE6, 0xE3F8EFE6
META = 0x4000000000000
M32 = 0xFFFFFFFF
EXTS = ("1.ftexs 1.nav2 2.ftexs 3.ftexs 4.ftexs 5.ftexs 6.ftexs ag.evf aia aib aibc aig aigc aim aip ait atsh bnd bnk cc.evf "
        "clo csnav dat des dnav dnav2 eng.lng ese evb evf fag fage fago fagp fagx fclo fcnp fcnpx fdes fdmg ffnt fmdl fmdlb fmtt "
        "fnt fova fox fox2 fpk fpkd fpkl frdv fre.lng frig frt fsd fsm fsml fsop fstb ftex fv2 fx.evf fxp gani geom ger.lng gpfp "
        "grxla grxoc gskl htre info ita.lng jpn.lng json lad ladb lani las lba lng lpsh lua mas mbl mog mtar mtl nav2 nta obr "
        "obrb param parts path pftxs ph phep phsd por.lng qar rbs rdb rdf rnav rus.lng sad sand sani sbp sd.evf sdf sim simep "
        "snav spa.lng spch sub subp tgt tre2 txt uia uif uig uigb uil uilb utxl veh vfx vfxbin vfxdb vnav vo.evf vpc wem xml").split()

def hash_name(text, remove_ext=True):
    if remove_ext and '.' in text: text = text[:text.index('.')]
    meta = False
    if text.startswith('/Assets/'):
        text = text[len('/Assets/'):]; meta = text.startswith('tpptest')
    else: meta = True
    text = text.lstrip('/')
    s1 = bytes(ord(c) & 0xFF for c in text[::-1][:8]).ljust(8, b'\0')
    h = cityhash.CityHash64WithSeeds(text.encode('latin1'), 0x9ae16a3b2f90404f, struct.unpack('<Q', s1)[0]) & 0x3FFFFFFFFFFFF
    return h | META if meta else h

# CityHash v1.0.3 (the version Fox Engine uses) for strings up to 16 bytes, enough for the extension ids
K2, K3, M64 = 0x9ae16a3b2f90404f, 0xc949d7c7509e6557, (1 << 64) - 1
def _len16(u, v):
    km = 0x9ddfea08eb382d69
    a = ((u ^ v) * km) & M64; a ^= a >> 47
    b = ((v ^ a) * km) & M64; b ^= b >> 47
    return (b * km) & M64
def _city64_short(s):
    n = len(s)
    if n > 8:
        a = struct.unpack_from('<Q', s, 0)[0]; b = struct.unpack_from('<Q', s, n - 8)[0]
        r = n & 63; bb = (b + n) & M64
        rot = ((bb >> r) | (bb << (64 - r))) & M64
        return _len16(a, rot) ^ b
    if n >= 4:
        a = struct.unpack_from('<I', s, 0)[0]
        return _len16((n + (a << 3)) & M64, struct.unpack_from('<I', s, n - 4)[0])
    if n > 0:
        a, b, c = s[0], s[n >> 1], s[n - 1]
        y = a + (b << 8); z = n + (c << 2)
        v = ((y * K2) ^ (z * K3)) & M64
        return ((v ^ (v >> 47)) * K2) & M64
    return K2
def _ext_id(e):
    b = e.encode()
    s1 = struct.unpack('<Q', b[::-1][:8].ljust(8, b'\0'))[0]
    return _len16((_city64_short(b) - K2) & M64, s1) & 0x1FFF
EXT_BY_ID = {_ext_id(e): e for e in EXTS}

def decrypt1(data, version, hash_low, md5, pos=0):
    """first layer: xor with a table chosen per 8-byte block (version 1 = MGSV)"""
    import numpy as np
    n = len(data) // 8
    out = bytearray(data)
    if n:
        a = np.frombuffer(bytes(data[:n * 8]), dtype='<u4').reshape(n, 2).copy()
        off = np.arange(n, dtype=np.int64) * 8 + pos
        if version != 2:
            idx = (2 * ((hash_low + off // 11) % 4)).astype(np.int64)
            t = np.array(DEC1, dtype=np.uint32)
            a[:, 0] ^= t[idx]; a[:, 1] ^= t[idx + 1]
        else:
            seed = struct.unpack_from('<Q', md5, (hash_low % 2) * 8)[0]
            idx = (2 * ((hash_low + seed + off // 11) % 4)).astype(np.int64)
            t = np.array(DEC1, dtype=np.uint32)
            a[:, 0] ^= t[idx] ^ np.uint32(seed & M32); a[:, 1] ^= t[idx + 1] ^ np.uint32(seed >> 32)
        out[:n * 8] = a.tobytes()
    for i in range(n * 8, len(data)):
        blk = (i + pos) - ((i + pos) % 8)
        if version != 2:
            idx = 2 * ((hash_low + blk // 11) % 4); k = i % 8
            m = DEC1[idx] if k < 4 else DEC1[idx + 1]
            out[i] ^= (m >> (8 * k)) & 0xFF
        else:
            seed = struct.unpack_from('<Q', md5, (hash_low % 2) * 8)[0]
            idx = 2 * ((hash_low + seed + blk // 11) % 4); k = i % 8
            m = DEC1[idx] if k < 4 else DEC1[idx + 1]; sm = (seed & M32) if k < 4 else (seed >> 32)
            out[i] ^= ((m >> (8 * (k % 4))) ^ (sm >> (8 * (k % 4)))) & 0xFF
    return bytes(out)

def decrypt2(data, key):
    """second layer (some entries): a linear congruential keystream over 32-bit words; the last 0-3 bytes are plain"""
    k = (278 * key) & M32; bk = (key | ((key ^ 25974) << 16)) & M32
    n = len(data) // 4; w = list(struct.unpack_from('<%dI' % n, data))
    for i in range(n):
        w[i] ^= bk; bk = (k + 48828125 * bk) & M32
    return struct.pack('<%dI' % n, *w) + data[n * 4:]

class Qar:
    def __init__(self, path):
        self.f = open(path, 'rb'); h = self.f.read(32)
        magic, flags, count, unk, end, first, ver, _ = struct.unpack('<8I', h)
        assert magic == 0x52415153, 'not an SQAR archive'
        self.flags, self.count, self.unk, self.ver = flags ^ X1, count ^ X2, unk ^ X3, ver ^ X1
        shift = 12 if self.flags & 0x800 else 10
        sec = self.f.read(8 * self.count)
        self.entries = []
        xor = 0xA2C18EC3
        for i in range(self.count):
            o1, o2 = i * 8, i * 8 + 4
            s1, s2 = struct.unpack_from('<II', sec, o1)
            if self.ver != 2:
                i1 = s1 ^ XT[(i + o1 // 5) % 4]; i2 = s2 ^ XT[(i + o2 // 5) % 4]
            else:
                i1 = s1 ^ XT[(xor + o1 // 5) % 4]; i2 = s2 ^ XT[(xor + o2 // 5) % 4]
                rot = (i2 // 256) % 19; xor ^= ((i1 >> rot) | (i1 << (32 - rot))) & M32
            v = (i2 << 32) | i1
            self.entries.append((v >> 40) << shift)
        self.entries = [self._entry(o) for o in self.entries]

    def _entry(self, off):
        self.f.seek(off); b = self.f.read(32)
        hl, hh, s1, s2, m1, m2, m3, m4 = struct.unpack('<8I', b)
        hl ^= X1; hh ^= X1; s1 ^= X2; s2 ^= X3
        md5 = struct.pack('<4I', m1 ^ X4, m2 ^ X1, m3 ^ X1, m4 ^ X2)
        h = (hh << 32) | hl
        usize, csize = (s1, s2) if self.ver != 2 else (s2, s1)
        return dict(hash=h, usize=usize, csize=csize, md5=md5, data=off + 32)

    def name(self, e, names):
        p = names.get(e['hash'] & 0x3FFFFFFFFFFFF)
        ext = EXT_BY_ID.get(e['hash'] >> 51, '_unknown')
        return (p if p else '%x' % (e['hash'] & 0x3FFFFFFFFFFFF)) + '.' + ext, bool(p)

    def read(self, e):
        self.f.seek(e['data']); raw = self.f.read(e['csize'])
        d = decrypt1(raw, self.ver, e['hash'] & M32, e['md5'])
        enc = struct.unpack_from('<I', d, 0)[0] if len(d) >= 8 else 0
        if enc in (MAGIC1, MAGIC2):
            key = struct.unpack_from('<I', d, 4)[0]; hs = 8 if enc == MAGIC1 else 16
            d = decrypt2(d[hs:], key)
        if e['usize'] != e['csize']: d = zlib.decompress(d)
        return d

def load_names(paths):
    names = {}
    for p in paths or []:
        for line in open(p, encoding='latin1'):
            line = line.strip()
            parts = line.split(' ', 1)
            if len(parts) == 2 and all(c in '0123456789abcdef' for c in parts[0]):     # "hash path" lookup tables
                names.setdefault(int(parts[0], 16) & 0x3FFFFFFFFFFFF, parts[1]); continue
            if not line or ' ' in line: continue
            base = line.split('.')[0] if '.' in line.rsplit('/', 1)[-1] else line
            names.setdefault(hash_name(base) & 0x3FFFFFFFFFFFF, base)
    return names

if __name__ == '__main__':
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('cmd', choices=('list', 'extract')); ap.add_argument('archive'); ap.add_argument('out', nargs='?')
    ap.add_argument('--names', action='append'); ap.add_argument('--ext'); ap.add_argument('--grep')
    a = ap.parse_args()
    q = Qar(a.archive); names = load_names(a.names)
    exts = set(a.ext.split(',')) if a.ext else None
    named = 0
    for e in q.entries:
        n, ok = q.name(e, names); named += ok
        if exts and n.rsplit('.', 1)[-1] not in exts: continue
        if a.grep and a.grep.lower() not in n.lower(): continue
        if a.cmd == 'list': print(f"{e['usize']:>10} {n}")
        else:
            d = q.read(e); dst = os.path.join(a.out, n.lstrip('/'))
            os.makedirs(os.path.dirname(dst) or '.', exist_ok=True); open(dst, 'wb').write(d)
    print(f'# {len(q.entries)} entries, {named} named, version {q.ver}', file=sys.stderr)

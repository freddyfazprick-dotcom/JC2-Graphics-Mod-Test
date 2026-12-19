#!/usr/bin/env python3
"""jc2_hd_bake_all - put the pack's HD textures and height-carrying normal maps INSIDE every game container.

  python jc2_hd_bake_all.py <archives root> <textures dir> <out dir> --names <Gibbed files dir>
                            [--base <dropzone>...] [--skip cutscenes,.flz]

For each container that holds one of the textures, the source is the copy in a --base dropzone if there is one
(so gameplay edits such as vehicle handling are kept), else the game's own. A texture is replaced only if the new one
keeps the aspect ratio, is not smaller, keeps the mip chain and format - except a DXT1 normal map may become the DXT5
one carrying a height map for parallax. Containers are written with the game's own packer layout (jc2arc.sarc_write)
and re-read to check every entry. Output goes to <out>/<category>/<file name>.
"""
import sys, os, glob, struct, argparse, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc

ZLIB = (b'\x78\x01', b'\x78\x5e', b'\x78\x9c', b'\x78\xda')
CHUNK = 0x300000

def compatible(orig, new):
    if new[:4] != b'DDS ' or orig[:4] != b'DDS ': return False
    h0, w0 = struct.unpack_from('<II', orig, 12); h1, w1 = struct.unpack_from('<II', new, 12)
    if h1 * w0 != w1 * h0 or h1 < h0: return False
    m0, m1 = struct.unpack_from('<I', orig, 28)[0], struct.unpack_from('<I', new, 28)[0]
    if (m0 > 1) != (m1 > 1): return False
    return orig[84:88] == new[84:88]

def category(n):
    p = n.split('/')
    if n.endswith('.nlz'): return 'locations'
    if p[0] == 'global' and len(p) > 1 and p[1] in ('areasets', 'landmarks'): return 'world'
    if p[0] == 'climate' or n.startswith('global/'): return 'world'
    if len(p) > 1 and p[0] == 'exported': return {'cdoll': 'characters', 'vehicles': 'vehicles'}.get(p[1], 'objects')
    return 'other'

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('root'); ap.add_argument('textures'); ap.add_argument('out')
    ap.add_argument('--names', required=True); ap.add_argument('--base', action='append', default=[])
    ap.add_argument('--skip', default='cutscenes,.flz'); ap.add_argument('--report')
    a = ap.parse_args()
    pack = {f.lower(): os.path.join(a.textures, f) for f in os.listdir(a.textures) if f.lower().endswith('.dds')}
    base = {}
    for b in a.base:
        for f in os.listdir(b): base[f.lower()] = os.path.join(b, f)
    skip = [s for s in a.skip.split(',') if s]
    names = jc2arc.load_names(a.names); done = set(); report = {}
    for tab in sorted(glob.glob(os.path.join(a.root, '**', '*.tab'), recursive=True)):
        arc = open(tab[:-4] + '.arc', 'rb')
        for hh, o, sz in jc2arc.read_tab(tab)[1]:
            n = names.get(hh)
            if not n or n in done or any(s in n for s in skip): continue
            fname = n.split('/')[-1]
            arc.seek(o); d = arc.read(sz)
            if not (d[4:8] == b'SARC' or d[:2] in ZLIB): continue
            if fname.lower() in base: d = open(base[fname.lower()], 'rb').read()
            try: raw, ents, comp, ver = jc2arc.sarc_read(d)
            except Exception: continue
            files = []; hd = heights = 0
            for e, x0, x1 in ents:
                x = raw[x0:x0 + x1]; b = e.split('/')[-1].lower()
                if x[:4] == b'DDS ' and b in pack:
                    r = open(pack[b], 'rb').read()
                    if r != x:
                        if b.endswith('_nrm.dds') and r[84:88] == b'DXT5' and x[84:88] == b'DXT1' and compatible(x[:84] + b'DXT5' + x[88:], r): x = r; heights += 1
                        elif compatible(x, r): x = r; hd += 1
                files.append((e, x))
            if not hd and not heights: continue
            done.add(n)
            blob = jc2arc.sarc_write(files, comp, ver, struct.unpack_from('<I', raw, 12)[0])
            r2, e2, c2, v2 = jc2arc.sarc_read(blob)
            assert [(e, r2[p:p + q]) for e, p, q in e2] == files, n
            assert all(q > CHUNK or p // CHUNK == (p + q - 1) // CHUNK for e, p, q in e2), n
            cat = category(n); os.makedirs(os.path.join(a.out, cat), exist_ok=True)
            open(os.path.join(a.out, cat, fname), 'wb').write(blob)
            report[n] = dict(cat=cat, hd=hd, heights=heights, from_base=fname.lower() in base, bytes=len(blob), orig_raw=len(raw), new_raw=len(r2))
    if a.report: json.dump(report, open(a.report, 'w'), indent=0)
    for c in sorted({v['cat'] for v in report.values()}):
        v = [x for x in report.values() if x['cat'] == c]
        print(f"{c:11} {len(v):5} containers  HD {sum(x['hd'] for x in v):5}  heights {sum(x['heights'] for x in v):4}  "
              f"unpacked {sum(x['orig_raw'] for x in v)/1e6:7.0f} -> {sum(x['new_raw'] for x in v)/1e6:7.0f} MB  written {sum(x['bytes'] for x in v)/1e6:7.0f} MB")

if __name__ == '__main__':
    main()

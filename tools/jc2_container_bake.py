#!/usr/bin/env python3
"""
jc2_container_bake - put replacement textures INSIDE the game's model/area containers.

  python jc2_container_bake.py <JC2 game folder or extracted archives_win32 parent> <textures dir> <out dropzone>
                               [--names <Gibbed filelists dir>] [--report out.json]

JC2's dropzone replaces whole files by name, but textures stored inside containers (global/areasets/*.blz, location
.nlz/.flz, exported .ee/.eez ...) are read from the container, so loose .dds files never reach them (JC2FX's shader
log showed 100% of the normal maps on parallax draws were still the game's own). This rebuilds every container that
holds one of the given textures, with the replacement inside, and writes it under its own file name.
Containers are zlib (78 01 / 78 9c / 78 da) or plain SARC; compression and entry order are preserved and every
rebuilt container is re-read and compared.
"""
import os, sys, glob, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc

ZLIB = (b'\x78\x01', b'\x78\x5e', b'\x78\x9c', b'\x78\xda')

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('game'); ap.add_argument('textures'); ap.add_argument('out')
    ap.add_argument('--names', required=True); ap.add_argument('--report')
    a = ap.parse_args()
    repl = {f.lower(): os.path.join(a.textures, f) for f in os.listdir(a.textures) if f.lower().endswith('.dds')}
    names = jc2arc.load_names(a.names)
    tabs = sorted(glob.glob(os.path.join(a.game, '**', '*.tab'), recursive=True))
    os.makedirs(a.out, exist_ok=True); report = {}; written = set()
    for tab in tabs:
        arc = open(tab[:-4] + '.arc', 'rb')
        for h, off, size in jc2arc.read_tab(tab)[1]:
            arc.seek(off); d = arc.read(size)
            if not (d[4:8] == b'SARC' or d[:2] in ZLIB): continue
            try: files, comp, ver = jc2arc.sarc_files(d)
            except Exception: continue
            new = []; swapped = []
            for n, x in files:
                b = os.path.basename(n).lower()
                if b in repl and x[:4] == b'DDS ':
                    r = open(repl[b], 'rb').read()
                    if r != x: new.append((n, r)); swapped.append(b); continue
                new.append((n, x))
            if not swapped: continue
            name = names.get(h, '%08x' % h); base = os.path.basename(name)
            if base in written: continue                        # same container in another archive (DLC duplicate)
            blob = jc2arc.sarc_write(new, comp, ver)
            back, _, _ = jc2arc.sarc_files(blob)
            assert [n for n, _ in back] == [n for n, _ in files] and all(p == q for (_, p), (_, q) in zip(back, new)), name
            open(os.path.join(a.out, base), 'wb').write(blob); written.add(base)
            report[name] = dict(archive=os.path.basename(tab), textures=sorted(set(swapped)), bytes=len(blob))
    tex = {t for v in report.values() for t in v['textures']}
    print(f'{len(report)} containers rebuilt, {len(tex)} of {len(repl)} replacement textures placed, '
          f'{sum(v["bytes"] for v in report.values()) / 1e6:.1f} MB')
    if a.report: json.dump(report, open(a.report, 'w'), indent=1)

if __name__ == '__main__':
    main()

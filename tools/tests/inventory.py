import sys, glob, os, collections, json, zlib
sys.path.insert(0, '/home/user/JC2-PathTracing/Tools'); sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools')
import jc2arc, jc2prop
names = jc2arc.load_names('../gibbed/bin/projects/Just Cause 2/files')
stat = collections.defaultdict(lambda: {'n': 0, 'bytes': 0, 'magic': collections.Counter(), 'prop_ok': 0, 'ex': None})
os.makedirs('fmt_samples', exist_ok=True)
def ext_of(n):
    b = os.path.basename(n).lower()
    if '.' not in b: return '(none)'
    return '.' + b.rsplit('.', 1)[1]
def visit(n, d, depth=0):
    e = ext_of(n); s = stat[e]; s['n'] += 1; s['bytes'] += len(d)
    mg = d[:4]; s['magic'][mg.hex() + ' ' + ''.join(chr(c) if 32 <= c < 127 else '.' for c in mg)] += 1
    if s['ex'] is None or (len(d) < 200000 and s['n'] <= 3):
        s['ex'] = n; open('fmt_samples/' + e.strip('.') + '_' + str(s['n']) + '_' + os.path.basename(n).replace('\\', '_')[:60], 'wb').write(d)
    if d[:5] == b'\x01\x04\x00\x01\x00' or e in ('.bin', '.blo', '.mvdoll'):
        try: jc2prop.parse(d, {}); s['prop_ok'] += 1
        except Exception: pass
    if depth < 2:
        try:
            files, _, _ = jc2arc.sarc_files(d)
            for fn, x in files: visit(fn, x, depth + 1)
        except Exception: pass
seen = set()
for tab in sorted(glob.glob('game/archives_win32/*.tab')) + sorted(glob.glob('game/DLC/*.tab')):
    _, ents = jc2arc.read_tab(tab); arc = open(tab[:-4] + '.arc', 'rb')
    for h, o, s in ents:
        if h in seen: continue
        seen.add(h)
        nm = names.get(h, f'_unknown/{h:08x}')
        arc.seek(o); d = arc.read(s)
        if d[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01'):
            try: d = zlib.decompress(d)
            except Exception: pass
        visit(nm, d)
out = {e: {'n': v['n'], 'MB': round(v['bytes'] / 1e6, 1), 'magic': v['magic'].most_common(3), 'prop_ok': v['prop_ok'], 'ex': v['ex']} for e, v in stat.items()}
json.dump(out, open('../inventory.json', 'w'), indent=1)
for e, v in sorted(out.items(), key=lambda x: -x[1]['n']):
    print(f"{e:14s} n={v['n']:7d} {v['MB']:8.1f}MB prop={v['prop_ok']:6d} magic={v['magic'][0][0]:22s} ex={v['ex']}")

# extract every file whose extension is in WANT (from archives and nested containers) into allfmt/<ext>/
import sys, glob, os, zlib, hashlib
sys.path.insert(0, '/home/user/JC2-PathTracing/Tools'); import jc2arc
WANT = set(sys.argv[1].split(','))
names = jc2arc.load_names('../gibbed/bin/projects/Just Cause 2/files')
seen = set(); n = 0
def ext(nm): b = os.path.basename(nm).lower(); return b.rsplit('.', 1)[1] if '.' in b else ''
def save(nm, d):
    global n
    e = ext(nm); h = hashlib.md5(d).hexdigest()[:8]
    if (nm, h) in seen: return
    seen.add((nm, h)); os.makedirs('allfmt/' + e, exist_ok=True)
    open(f"allfmt/{e}/{os.path.basename(nm.replace(chr(92), '/'))}.{h}", 'wb').write(d); n += 1
def visit(nm, d, depth):
    if ext(nm) in WANT: save(nm, d)
    if depth < 2 and (d[:4] == b'\x04\x00\x00\x00' or d[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01')):
        try:
            for fn, x in jc2arc.sarc_files(d)[0]: visit(fn, x, depth + 1)
        except Exception: pass
done = set()
for tab in sorted(glob.glob('game/archives_win32/*.tab')) + sorted(glob.glob('game/DLC/*.tab')):
    _, ents = jc2arc.read_tab(tab); arc = open(tab[:-4] + '.arc', 'rb')
    for h, o, s in ents:
        if h in done: continue
        done.add(h); nm = names.get(h, f'_unknown/{h:08x}')
        arc.seek(o); d = arc.read(s)
        if d[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01'):
            try: d = zlib.decompress(d)
            except Exception: pass
        visit(nm, d, 0)
print('extracted', n)

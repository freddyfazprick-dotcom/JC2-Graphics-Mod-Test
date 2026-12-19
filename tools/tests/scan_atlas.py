import sys, os, hashlib, collections
sys.path.insert(0, sys.argv[1]); import jc2arc as A
from lookup3 import hashlittle
G = sys.argv[2]
targets = {'diffuseatlas_0_dif.dds','diffuseatlas_1_dif.dds','normalatlas_0.dds','normalatlas_1.dds','topatlas_dif.dds','globaldisplaceatlas.dds','base_atlas_dif.dds','base_dirtroad_atlas_dif.dds'}
th = {hashlittle(n.encode()): n for n in targets}
found = collections.defaultdict(list)
for root, _, fs in os.walk(G):
    for f in fs:
        if not f.endswith('.tab'): continue
        tab = os.path.join(root, f); arc = tab[:-4] + '.arc'
        ents = A.read_tab(tab)[1]
        with open(arc, 'rb') as fh:
            for e in ents:
                h, off, size = e[0], e[1], e[2]
                if h in th:
                    fh.seek(off); d = fh.read(size)
                    found[th[h]].append((f, 'loose', hashlib.md5(d).hexdigest()[:8], size))
                    continue
                fh.seek(off); head = fh.read(min(size, 16))
                if len(head) >= 8 and (head[4:8] == b'SARC' or head[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01')):
                    fh.seek(off); d = fh.read(size)
                    try: files = A.sarc_files(d)[0]
                    except Exception: continue
                    items = files
                    for name, data in items:
                        base = os.path.basename(name.replace('\\', '/')).lower()
                        if base in targets:
                            found[base].append((f, '0x%08x' % h, hashlib.md5(data).hexdigest()[:8], len(data)))
for n in sorted(found):
    c = collections.Counter(x[2] for x in found[n])
    print(n, len(found[n]), 'occurrences,', len(c), 'distinct:', dict(c))

import sys, os, glob, io, json, numpy as np
sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools')
from jc2arc import sarc_files
import jc2tex, tempfile
ORIG = '/tmp/claude-0/s/369473292985/scratchpad/base_dl/vehall'
PACK = '/home/user/JC2-Clean-Remaster/Gameplay - Real Life (all-in-one)/dropzone'
def img(d):
    f = tempfile.NamedTemporaryFile(suffix='.dds', delete=False); f.write(d); f.close()
    try:
        m = jc2tex.load(f.name)
        a = m[0][0] if isinstance(m, tuple) else m[0]
        return np.asarray(a, dtype=np.float32)
    finally: os.unlink(f.name)
def small(a, n=32):
    a = a[..., :3].mean(-1) if a.ndim == 3 else a
    h, w = a.shape; ys = (np.arange(n) * h // n); xs = (np.arange(n) * w // n)
    return a[np.ix_(ys, xs)]
res = []
for p in sorted(glob.glob(os.path.join(PACK, 'lave.*'))):
    o = os.path.join(ORIG, os.path.basename(p))
    if not os.path.exists(o): continue
    A = dict(sarc_files(open(o, 'rb').read())[0]); B = dict(sarc_files(open(p, 'rb').read())[0])
    for n, d in B.items():
        if d[:4] != b'DDS ' or A.get(n) == d: continue
        try:
            x, y = small(img(A[n])), small(img(d))
            c = np.corrcoef(x.ravel(), y.ravel())[0, 1]
        except Exception as e: c = float('nan')
        res.append((float(c), os.path.basename(p), n))
res.sort()
for r in res[:40]: print('%.2f %s %s' % r)
print('total baked', len(res), 'corr<0.5:', sum(1 for r in res if not r[0] >= 0.5))
json.dump(res, open('/tmp/claude-0/s/369473292985/scratchpad/vehtex_audit.json', 'w'))

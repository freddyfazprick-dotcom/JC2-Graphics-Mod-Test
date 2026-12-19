import sys, os, glob, numpy as np
sys.path.insert(0, 'Tools'); import jc2tex as T
from multiprocessing import Pool
S = sys.argv[1]
def check(p):
    n = os.path.basename(p); v = S + '/base_dl/tex/' + n
    if not os.path.exists(v): return None
    try:
        a = T.load(v)[..., 3]; b = T.load(p)[..., 3]
    except Exception as e: return (n, 'load error', str(e))
    if b.shape != a.shape:
        from PIL import Image
        b = np.asarray(Image.fromarray(b.astype(np.float32), 'F').resize(a.shape[::-1], Image.BILINEAR))
    va, vb = a.mean(), b.mean()
    cov_a, cov_b = (a > 0.5).mean(), (b > 0.5).mean()
    if abs(cov_a - cov_b) > 0.08 or abs(va - vb) > 0.1:
        return (n, round(float(cov_a), 3), round(float(cov_b), 3), round(float(va), 3), round(float(vb), 3), p.split('/')[0])
    return None
if __name__ == '__main__':
    files = glob.glob('*/dropzone/*.dds')
    with Pool(4) as pool: res = [r for r in pool.map(check, files, chunksize=16) if r]
    for r in sorted(res): print(r)
    print('flagged', len(res), 'of', len(files))

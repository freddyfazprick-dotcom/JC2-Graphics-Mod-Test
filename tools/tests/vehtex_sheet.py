import sys, os, json, tempfile, numpy as np
sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools')
from jc2arc import sarc_files
from PIL import Image
ORIG = 'base_dl/vehall'; PACK = '/home/user/JC2-Clean-Remaster/Gameplay - Real Life (all-in-one)/dropzone'
res = json.load(open('vehtex_audit.json'))
seen = set(); rows = []
def im(d):
    f = tempfile.NamedTemporaryFile(suffix='.dds', delete=False); f.write(d); f.close()
    i = Image.open(f.name).convert('RGB').resize((256, 256)); os.unlink(f.name); return i
for c, v, n in res:
    if n in seen or c > 0.8: continue
    seen.add(n)
    A = dict(sarc_files(open(os.path.join(ORIG, v), 'rb').read())[0]); B = dict(sarc_files(open(os.path.join(PACK, v), 'rb').read())[0])
    rows.append((n, im(A[n]), im(B[n])))
sheet = Image.new('RGB', (512, 256 * len(rows)))
for i, (n, a, b) in enumerate(rows): sheet.paste(a, (0, 256 * i)); sheet.paste(b, (256, 256 * i)); print(i, n)
sheet.save('vehtex_sheet.png')

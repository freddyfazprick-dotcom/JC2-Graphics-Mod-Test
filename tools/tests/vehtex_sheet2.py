import sys, os, glob, tempfile
sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools')
from jc2arc import sarc_files
from PIL import Image
D = '/home/user/JC2-Clean-Remaster/Bundle Textures (after the test)/dropzone'
names = sys.argv[1:]
orig = {}
for p in glob.glob('base_dl/vehall/lave.*.ee'):
    for n, d in sarc_files(open(p, 'rb').read())[0]:
        b = os.path.basename(n).lower()
        if b in names and b not in orig: orig[b] = d
def im(d):
    f = tempfile.NamedTemporaryFile(suffix='.dds', delete=False); f.write(d); f.close()
    i = Image.open(f.name); m = i.mode; i = i.convert('RGBA'); os.unlink(f.name)
    return i.resize((256, 256)), m
sheet = Image.new('RGB', (1024, 256 * len(names)), 'gray')
for k, n in enumerate(names):
    a, ma = im(orig[n]); b, mb = im(open(os.path.join(D, n), 'rb').read())
    sheet.paste(a.convert('RGB'), (0, 256 * k)); sheet.paste(a.getchannel('A').convert('RGB'), (256, 256 * k))
    sheet.paste(b.convert('RGB'), (512, 256 * k)); sheet.paste(b.getchannel('A').convert('RGB'), (768, 256 * k))
    print(k, n, orig[n][84:88], open(os.path.join(D, n), 'rb').read()[84:88])
sheet.save('vehtex_sheet2.png')

# map every texture to the render-block types (shader families) that use it, across all JC2 models
import sys, glob, os, zlib, re, struct, json, collections
sys.path.insert(0, '/home/user/JC2-PathTracing/Tools'); import jc2arc
from lookup3 import hashlittle
os.chdir('/tmp/claude-0/s/369473292985/scratchpad/base_dl')
names = jc2arc.load_names('../gibbed/bin/projects/Just Cause 2/files')
CAND = ['General', 'Lambert', 'CarPaint', 'CarPaint14', 'SkinnedGeneral', 'DeformableWindow', 'BillboardFoliage', 'FoliageBark',
        'VegetationFoliage', 'Halo', 'Window', 'Water', 'Terrain', 'Bark', 'Leaves', 'Grass', 'Billboard', 'Creature', 'Flag',
        'Lights', 'Decal', 'DecalDeformable', 'DecalSkinned', 'DecalSimple', 'BavariumShield', 'GeneralMK3', 'GeneralSimple',
        'Merged', 'Overlay', 'SkidMarks', 'Particle', 'SoftParticle', 'Cloud', 'Weather', 'TrafficLight', 'Road', 'Sky', 'DirtRoad']
H = {hashlittle(n.encode()): n for n in CAND}
FOOT = struct.pack('<I', 0x89ABCDEF)
users = collections.defaultdict(collections.Counter); types = collections.Counter(); nmodels = 0
def scan(d):
    global nmodels
    if d[:9] != b'\x05\x00\x00\x00RBMDL': return
    nmodels += 1
    o = 9 + 12 + 24; nb = struct.unpack_from('<i', d, o)[0]; o += 4
    for _ in range(max(0, min(nb, 64))):
        if o + 4 > len(d): break
        h = struct.unpack_from('<I', d, o)[0]; o += 4
        e = d.find(FOOT, o)
        if e < 0: break
        t = H.get(h, f'#{h:08x}'); types[t] += 1
        for m in re.finditer(rb'([\w\-\\/\. ]{3,120}\.dds)', d[o:e], re.I):
            users[m.group(1).decode('latin1').lower().replace('\\', '/').split('/')[-1]][t] += 1
        o = e + 4
def visit(nm, d, depth):
    if nm.lower().endswith('.rbm'): scan(d)
    elif depth < 2 and (d[:4] == b'\x04\x00\x00\x00' or d[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01')):
        try:
            for fn, x in jc2arc.sarc_files(d)[0]: visit(fn, x, depth + 1)
        except Exception: pass
done = set()
for tab in sorted(glob.glob('game/archives_win32/*.tab')) + sorted(glob.glob('game/DLC/*.tab')):
    _, ents = jc2arc.read_tab(tab); arc = open(tab[:-4] + '.arc', 'rb')
    for h, o, s in ents:
        if h in done: continue
        done.add(h); nm = names.get(h, '')
        arc.seek(o); d = arc.read(s)
        if d[:2] in (b'\x78\x9c', b'\x78\xda', b'\x78\x01'):
            try: d = zlib.decompress(d)
            except Exception: pass
        visit(nm, d, 0)
json.dump({k: dict(v) for k, v in users.items()}, open('../tex_users.json', 'w'))
print('models', nmodels); print('block types', types.most_common(30))
lam_only = [t for t, u in users.items() if set(u) == {'Lambert'}]
print('textures used by Lambert blocks only:', len(lam_only), '| normal maps among them:', sum('_nrm' in t for t in lam_only))

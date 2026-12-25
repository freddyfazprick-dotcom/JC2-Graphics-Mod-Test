#!/usr/bin/env python3
"""
jc2_life - a livelier Panau: more kinds of animals, people who so far only appeared in missions, more traffic, and the
vehicles that lie unused in the game's files, on the road and on the black market.

  python3 jc2_life.py <folder with creatures.bin, worldsim.bin and BlackMarket.bin> <creatures_dif.dds> <output folder> [--check <list of the game's files>]

Writes creatures.bin, creatures_dif.dds, worldsim.bin and BlackMarket.bin for the game's dropzone folder. They contain the game's own data
and are never published.

What the numbers mean (from the game's code): a species appears once per Frequency metres travelled (0x72d940; the
original files call it SpawnFrequency, which the game never reads for birds and insects, so all of them were as common as
each other and the first ones took every free place). MaxAmount is how many exist at once; the drawing buffer is made to
measure (0x7a3bc5). The picture has eight rows of 1/8 height, chosen by Index: birds on the left, insects on the right.
In worldsim.bin a person or vehicle has one number per kind of place and climate, and it is how rare it is there: 1 is
the most common.
"""
import copy, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from PIL import Image
import jc2prop, jc2tex
from jc2_moves import H, child, value, put, setv, section, named
PLACES, CLIMATES, PARKED = H('spawnzones'), 0xa7347ff4, H('parked_spawn_enabled')

# ---- animals: cruising speed, wing beats a second (field measurements, see jc2_realism.py)
BIRDS = {   # name: (copy of, row, body m, wing m, m/s, beats, flock, lowest and highest over the ground, highest over the sea, metres per bird)
    'jm_crow':    (1, 5, .46, .44, 9.5, 3.8, 1, 5, 35, 2500, 5), 'jm_egret': (1, 6, .58, .52, 8.5, 2.6, 1, 2, 22, 350, 6), 'jm_parrot': (1, 7, .36, .27, 11., 6.0, 1, 4, 30, 900, 6),
    'jm_swallow': (3, 3, .19, .17, 12., 8.0, 1, 2, 45, 3000, 4), 'jm_kite':  (4, 4, .60, .62, 11., 2.2, 0, 15, 90, 5000, 25)}
OLD_BIRDS = {0: (11., 2.8, 3), 1: (9., 4., 5), 2: (9., 4., 6), 3: (9., 4., 5), 4: (14., 2., 40)}      # by row: m/s, beats, metres per bird
BUGS = {'jm_lime_butterfly': (0, 4, .045, .045, 2.0, 9.), 'jm_blue_butterfly': (0, 5, .055, .06, 2.4, 7.), 'jm_red_dragonfly': (1, 6, .05, .085, 5., 30.), 'jm_bee': (2, 7, .022, .02, 4., 40.), 'jm_mosquito': (2, 3, .018, .016, 1.2, 60.)}      # the white butterfly (row 4) and the mosquito (row 3) are in the game's picture, unused
OLD_BUGS = {0: (2., 9.), 1: (5., 30.), 2: (2., 9.)}
MOST = dict(Birds=160, Insects=112, Fishes=160, Scorpions=4)

# ---- people from the missions, as passers-by
PEOPLE = {
    'pd_ms_chinabusinessman': ('city:4 tourist:12 default:12', 'city:4 default:10'), 'pd_ms_politician': ('city:18', 'city:18'), 'pd_ms_paparazzi': ('city:9 tourist:4', 'city:9 default:5 sea:5 jungle:5'),
    'pd_ms_hacker': ('city:9', 'city:9'), 'pd_ms_gambler': ('city:8 tourist:5', 'city:8 default:6 sea:6'), 'pd_ms_exclusiveguest': ('city:8 tourist:4', 'city:8 default:5 sea:5'),
    'pd_ms_exclusiveguest_variant1': ('city:8 tourist:4', 'city:8 default:5 sea:5'), 'pd_ms_exclusiveguest_variant2': ('city:8 tourist:4', 'city:8 default:5 sea:5'), 'pd_ms_doorman': ('city:16 tourist:10', 'city:16 default:10'),
    'pd_ms_waiter': ('city:14 tourist:6', 'city:14 default:8 sea:8'), 'pd_ms_mexican_male1': ('tourist:5 city:14', 'city:14 default:6 sea:6 desert:6'), 'pd_ms_airport_male1': ('city:16', 'city:16'),
    'pd_ms_airport_female1': ('city:16', 'city:16'), 'pd_ms_airport_female2': ('city:18', 'city:18'), 'pd_ms_factoryworkers': ('industry:1', 'arctic:10 desert:10 jungle:10 sea:10 city:10 grass:10 default:10'),
    'pd_ms_factoryboss': ('industry:6', 'desert:14 jungle:14 sea:14 city:14 grass:14 default:14'), 'pd_ms_scientist_male': ('industry:5 city:20', 'arctic:12 desert:12 jungle:14 city:20 default:14'),
    'pd_ms_boatcaptain': ('village:8 tourist:9 industry:7', 'sea:4 jungle:12'), 'pd_ms_japaneseveterans': ('village:16', 'jungle:12 sea:14')}
ROOM = dict(people=24, lave=22, seve=8, arve=3); ROADS = {1: 4, 2: 6, 3: 11, 4: 22}     # how many exist at once; cars per stretch of road
AIR = {'arve.v072_cargo_plane.ee': (85.0, 420.0, 150), 'arve.v114_jumbojet.ee': (110.0, 600.0, 200)}      # m/s, metres up, how rare
# vehicles that are complete, with a driver's mind (CAiModule), and that the original traffic never uses
ROAD = {'lave.v014_jeep.ee': ('village:12 industry:10 default:12', 'jungle:12 desert:8 grass:12 arctic:10 default:12'), 'lave.v036_city_jeep.ee': ('city:5 tourist:8 default:10', 'city:5 grass:10 sea:10 default:10'),
        'lave.v047_jeep_small.ee': ('village:8 religious:8 default:8', 'jungle:8 desert:6 grass:8 sea:8 default:8'), 'lave.v022_heavydrop_jeep.ee': ('industry:20 default:25', 'desert:15 jungle:25 arctic:15 default:25'),
        'lave.v023_customcar.ee': ('city:14 tourist:14', 'city:14 sea:18 default:18'), 'lave.v024_sportscar.ee': ('city:14 tourist:12 default:30', 'city:14 sea:16 default:25'), 'lave.v025_sportcar.ee': ('city:12 tourist:12 default:25', 'city:12 sea:16 default:22'),
        'lave.v045_firetruck.ee': ('city:22 industry:20', 'city:22 sea:30 grass:30 default:30'), 'lave.v044truck.ee': ('industry:8 default:14', 'city:18 desert:8 jungle:14 grass:12 arctic:8 default:12'), 'lave.v050_large_super_truck.ee': ('industry:16', 'desert:14 arctic:14 grass:22 default:22'),
        'lave.v052_motorcross.ee': ('village:12 default:14', 'jungle:12 desert:10 grass:12 default:14'), 'lave.v056_atv.ee': ('village:16 tourist:14 default:18', 'jungle:16 desert:12 arctic:12 sea:16 default:18'), 'lave.v108_armored_transport.ee': ('city:35 industry:35', 'city:35 desert:40 default:40')}
SEA = {'seve.v089_raceboat.ee': ('default:25', 'sea:25')}

# ---- the black market: vehicles that are in the game's files, with a name in its text, but were never for sale.
# item: (entity, name in the text, picture of the nearest one there is, price, chaos needed, the four bars: speed, acceleration, handling, armour)
SHOP = {
    'v036': ('LAVE/LAVE.V036_City_Jeep', 'v036_city_jeep', 'bm_jeepUpgrade0', 20000, 5000, (55, 50, 60, 45)), 'v025': ('LAVE/LAVE.V025_Sportcar', 'v025_sportcar', 'bm_sportscarUpgrade0', 35000, 20000, (80, 80, 75, 30)),
    'v030': ('LAVE/LAVE.V030_Super_Sportcar', 'v030_super_sportcar', 'bm_sportscarUpgrade1', 60000, 90000, (95, 95, 80, 30)), 'v014': ('LAVE/LAVE.V014_Jeep', 'v014_jeep', 'bm_jeepUpgrade0', 20000, 0, (50, 45, 55, 50)),
    'v007': ('LAVE/LAVE.V007_Military', 'v007_military', 'bm_motocross', 20000, 30000, (75, 80, 75, 15)), 'v017': ('LAVE/LAVE.V017_Military_Jeep', 'v017_military_jeep', 'bm_jeepUpgrade1', 35000, 60000, (55, 45, 55, 60)),
    'v018': ('LAVE/LAVE.V018_Military_Buggy', 'v018_military_buggy', 'bm_atv', 40000, 80000, (70, 70, 70, 35)), 'v016': ('LAVE/LAVE.V016_Military_APC', 'v016_military_apc', 'bm_tankUpgrade0', 80000, 220000, (45, 25, 35, 90)),
    'v108': ('LAVE/LAVE.V108_Armored_Transport', 'v108_armoured_transport', 'bm_tankUpgrade1', 70000, 180000, (45, 25, 30, 95)), 'v045': ('LAVE/LAVE.V045_Firetruck', 'v045_firetruck', 'bm_tankUpgrade0', 40000, 40000, (40, 25, 30, 70)),
    'v050': ('LAVE/LAVE.V050_Large_Super_Truck', 'v050_large_super_truck', 'bm_tankUpgrade0', 60000, 120000, (30, 20, 20, 95)), 'v104': ('SEVE/SEVE.V104_Attack_Boat', 'v104_attack_boat', 'bm_speedboatUpgrade1', 45000, 110000, (80, 75, 75, 50)),
    'v105': ('SEVE/SEVE.V105_Military_Boat', 'v105_military_boat', 'bm_speedboatUpgrade1', 60000, 160000, (60, 45, 50, 80)), 'v009': ('ARVE/ARVE.V009_Military_Helicopter', 'v009_military_helicopter', 'bm_heliUpgrade1', 60000, 200000, (55, 45, 60, 55)),
    'v060': ('ARVE/ARVE.V060_AttackHeli', 'v060_attackheli', 'bm_attheliUpgrade1', 90000, 330000, (65, 55, 65, 65)), 'v071': ('ARVE/ARVE.V071_Jet_Fighter', 'v071_jet_fighter', 'bm_speedplane', 120000, 400000, (100, 95, 80, 45)),
    'v064': ('ARVE/ARVE.V064_Personal_Jet', 'v064_personal_jet', 'bm_speedplane', 70000, 140000, (80, 80, 50, 40))}

def shop(path):
    nodes = jc2prop.read_tree(open(path, 'rb').read()); cars = child(nodes[0], H('vehicles')); items = [e[1] for e in section(cars, 4)]; like = next(i for i in items if value(i, H('item_id')) == 'v056'); taken = {value(i, H('item_id')).lower() for i in items}
    for k, (item, (entity, name, image, price, chaos, bars)) in enumerate(SHOP.items()):
        assert item not in taken, item; n = copy.deepcopy(like); pics = child(n, H('images'))
        for l in range(6): setv(pics, H(f'level_{l}'), image + '.dds')
        for f, v in dict(id=40 + k, item_id=item, entity=f'Vehicles/{entity}.ee', name=name, description=name, price=price, chaos=chaos).items(): setv(n, H(f), v)
        for b, v in enumerate(bars): setv(n, H(f'parameter_{b}'), (float(v), float(min(100, v + 15 * (v > 0)))))
        put(cars, H('jm_' + item), n)
    return jc2prop.write_tree(nodes)

def animals(path):
    nodes = jc2prop.read_tree(open(path, 'rb').read()); root = nodes[0]
    for group, new, old in (('Birds', BIRDS, OLD_BIRDS), ('Insects', BUGS, OLD_BUGS)):
        g = child(root, H(group)); kinds = {value(e[1], H('Index')): e[1] for e in section(g, 4)}
        for row, s in kinds.items():
            setv(s, H('MaxVelocity'), old[row][0]); setv(s, H('WingBeatFrequency'), old[row][1]); setv(s, H('Frequency'), float(old[row][2] if group == 'Birds' else 2))
        for name, k in new.items():
            s = copy.deepcopy(kinds[k[0]]); v = dict(Index=k[1], BodySize=k[2], WingLength=k[3], MaxVelocity=k[4], WingBeatFrequency=k[5])
            v.update(dict(Flock=k[6], MinRelativeAltitude=float(k[7]), MaxRelativeAltitude=float(k[8]), MaxAbsoluteAltitude=float(k[9]), Frequency=float(k[10])) if group == 'Birds' else dict(Frequency=3.0))
            for n, x in v.items(): setv(s, H(n), x)
            put(g, H(name), s)
    for g, n in MOST.items(): setv(child(root, H(g)), H('MaxAmount'), n)
    return jc2prop.write_tree(nodes)

def picture(path):
    """The three free rows and the unused ones: new birds and insects, coloured from the ones that are there."""
    a = jc2tex.load(path).copy(); h, w = a.shape[:2]; r = h // 8; L, R = slice(0, w // 2), slice(w // 2, w); lum = lambda t: t[..., :3] @ np.array([.3, .59, .11]); row = lambda i, s: a[i * r:(i + 1) * r, s].copy()
    def tint(t, dark, light, gamma=1.0):
        x = lum(t); m = t[..., 3] > .3; lo, hi = np.percentile(x[m], [2, 98]); x = np.clip((x - lo) / max(hi - lo, 1e-3), 0, 1)[..., None] ** gamma; t[..., :3] = np.array(dark) * (1 - x) + np.array(light) * x; return t
    yy = np.linspace(0, 1, r)[:, None]; xx = np.linspace(0, 1, w // 2)[None]; step = lambda a, b, t: np.clip((t - a) / (b - a), 0, 1)         # the wing with half the body is at 0 to 0.5, the side view at 0.5 to 1
    parrot = tint(row(2, L), (.04, .16, .03), (.33, .60, .13)); red = (1 - step(.13, .19, yy)) * np.maximum(step(.40, .43, xx) * (xx < .5), step(.62, .66, xx)); parrot[..., :3] *= 1 - red[..., None] * np.array([-.9, .75, .5])
    blue = tint(row(4, R), (.02, .03, .07), (.16, .45, .95), .8); fly = tint(row(1, R), (.10, .02, .01), (.85, .20, .08)); fly[..., 3] *= np.where(np.arange(w // 2)[None] < w // 4 * .92, .75, 1)
    bee = row(2, R); x = np.sin(yy * 2 * np.pi * 9)[..., None] > 0; body = np.where(xx < .5, step(.42, .45, xx), 1)[..., None]; plain = bee[..., :3].copy(); bee[..., :3] = np.where(x, lum(bee)[..., None] * [1.7, 1.15, .25] + [.12, .07, 0], lum(bee)[..., None] * .35) * body + plain * (1 - body)
    for i, t, s in ((5, tint(row(4, L), (.01, .01, .015), (.16, .16, .20)), L), (6, tint(row(0, L), (.55, .56, .58), (.98, .98, .96), .5), L), (7, parrot, L), (5, blue, R), (6, fly, R), (7, bee, R)): a[i * r:(i + 1) * r, s] = np.clip(t, 0, 1)
    return a

def people_and_traffic(path):
    nodes = jc2prop.read_tree(open(path, 'rb').read()); root = nodes[0]
    folk = child(root, H('character_types')); like = section(folk, 4)[0][1]
    for name, (places, climates) in PEOPLE.items():
        n = copy.deepcopy(like); setv(n, H('type'), name + '.cdoll'); setv(n, PLACES, places); setv(n, CLIMATES, climates); put(folk, H('jm_' + name), n)
    air = child(root, H('arve')); types = child(air, H('vehicle_types')); speeds = child(section(child(air, H('spawners')), 4)[0][1], H('type_settings'))
    for t, (v, high, rare) in AIR.items():
        n = copy.deepcopy(named(types, 'arve.v010_personal_propellerplane.ee', H('type'))); setv(n, H('type'), t); setv(n, PLACES, ' '.join(f'{z}:{rare}' for z in 'city industry tourist village religious default'.split()))
        setv(n, CLIMATES, ' '.join(f'{z}:{rare}' for z in 'arctic desert jungle grass default sea'.split())); put(types, H('jm_' + t), n)
        n = copy.deepcopy(named(speeds, 'arve.v010_personal_propellerplane.ee', H('type'))); setv(n, H('type'), t); setv(n, H('speed'), v); setv(n, H('height'), high); put(speeds, H('jm_' + t), n)
    for group, new, like in (('lave', ROAD, 'lave.v001_sedan.ee'), ('seve', SEA, 'seve.v087_catamaran_speedboat.ee')):
        types = child(child(root, H(group)), H('vehicle_types')); model = named(types, like, H('type')); have = {(value(e[1], H('type')) or '').lower() for e in section(types, 4)}
        for t, (places, climates) in new.items():
            assert t not in have, t; n = copy.deepcopy(model); setv(n, H('type'), t); setv(n, PLACES, places); setv(n, CLIMATES, climates); put(types, H('jm_' + t), n)
    for k, n in ROOM.items(): setv(child(root, 0x7c49be4c if k == 'people' else H(k)), H('max_count'), n)
    def roads(n):
        i = value(n, H('index'))
        if i in ROADS and value(n, H('density')) is not None: setv(n, H('density'), ROADS[i])
        for e in section(n, 4): roads(e[1])
    roads(child(root, 0x810f57ff)); night = child(root, H('night_time')); setv(night, H('start'), '00:00'); setv(night, H('end'), '05:30')
    return jc2prop.write_tree(nodes)

def main(src, dds, out, *check):
    os.makedirs(out, exist_ok=True); find = lambda n: os.path.join(src, next(f for f in os.listdir(src) if f.lower() == n)); new = {'creatures.bin': animals(find('creatures.bin')), 'worldsim.bin': people_and_traffic(find('worldsim.bin')), 'BlackMarket.bin': shop(find('blackmarket.bin'))}
    for f, d in new.items():
        assert jc2prop.write_tree(jc2prop.read_tree(d)) == d, f; open(os.path.join(out, f), 'wb').write(d); print(f, os.path.getsize(find(f.lower())), '->', len(d), 'bytes')
    a = picture(dds); jc2tex.save(os.path.join(out, 'creatures_dif.dds'), jc2tex.mip_chain(a, 'color'), 'DXT5'); print('creatures_dif.dds', a.shape)
    if len(check) == 2:
        have = {l.split(None, 1)[1].strip().lower() for l in open(check[1]) if len(l.split(None, 1)) == 2}
        missing = [p for p in PEOPLE if f'exported/cdoll/{p}.ee' not in have] + [t for t in (*AIR, *ROAD, *SEA) if f'exported/vehicles/{t[:4]}/{t}' not in have] + [v[0] for v in SHOP.values() if f'exported/vehicles/{v[0]}.ee'.lower() not in have]; print('files in the game:', 'all there' if not missing else missing); return not missing
    return True
if __name__ == '__main__': sys.exit(0 if main(*sys.argv[1:]) else 1)

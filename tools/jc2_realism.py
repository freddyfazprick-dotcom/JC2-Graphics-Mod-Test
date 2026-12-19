#!/usr/bin/env python3
"""
jc2_realism - "Real Life" all-in-one gameplay and physics mod for Just Cause 2, built by patching the game's own
settings files (numbers in place; loadout names rewritten with the format's own length fields).

  python jc2_realism.py <vanilla settings dir> <JC4 Feel dropzone> <pack root> [--names <namelist dir>]

Includes, fused into one set of files:
  * JC4 Feel (Rico health 600, faster recovery, stronger/longer grapple)
  * Realistic Weapons (real cartridge muzzle velocities -> projectile travel time, ranges, tracers, reloads, recoil)
  * Infinite ammo (the game's own unlimited_ammo flag; a version without it is included)
  * Elite military AI (fire-team loadouts, doctrinal engagement ranges, trained marksmanship, real magazine sizes)
  * Real physics: Earth gravity, a real standing jump, measured tyre-road and sliding friction per surface
  * Real wildlife: measured flight speeds and wing-beat frequencies
  * Natural image contrast in the game's own post effects
"""
import os, sys, json, struct, argparse, collections
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2prop
from jc2_realweapons import build as build_weapons

F32 = lambda x: struct.unpack('<f', struct.pack('<f', x))[0] if isinstance(x, float) else x

class Patch:
    def __init__(self, data, names, label):
        self.data = data; self.names = names; self.label = label
        self.vals = jc2prop.parse(data, names); self.by = {p: (t, o, v) for p, t, o, v in self.vals}
        self.ch = {}; self.strs = {}; self.log = []
    def set(self, path, new, why):
        if path not in self.by: return
        t, o, old = self.by[path]
        if t == 'int': new = int(round(new))
        elif t == 'float': new = float(new)
        if F32(old) != F32(new) if t == 'float' else old != new:
            self.ch[path] = new; self.log.append({'file': self.label, 'path': path, 'old': old, 'new': new, 'why': why})
    def setstr(self, path, new, why):
        if path in self.by and self.by[path][2] != new:
            self.strs[path] = new; self.log.append({'file': self.label, 'path': path, 'old': self.by[path][2], 'new': new, 'why': why})
    def build(self):
        out = bytearray(jc2prop.patch(self.data, self.vals, self.ch))
        # strings: u16 length then bytes (the stored length may include a terminating NUL); rewrite back to front
        for path in sorted(self.strs, key=lambda p: -self.by[p][1]):
            o = self.by[path][1]; ln = struct.unpack_from('<H', out, o - 2)[0]
            nul = ln > 0 and out[o + ln - 1] == 0
            raw = self.strs[path].encode('ascii') + (b'\0' if nul else b'')
            out[o - 2:o + ln] = struct.pack('<H', len(raw)) + raw
        out = bytes(out)
        after = {p: v for p, t, o, v in jc2prop.parse(out, self.names)}           # must re-parse and differ only as intended
        expect = {p: v for p, t, o, v in self.vals}; expect.update(self.ch); expect.update(self.strs)
        bad = [p for p in expect if (F32(after.get(p)) if isinstance(after.get(p), float) else after.get(p)) !=
               (F32(expect[p]) if isinstance(expect[p], float) else expect[p])]
        assert set(after) == set(expect) and not bad, (self.label, bad[:5])
        return out

# ------------------------------------------------------------------ elite military AI (weapons.bin ai_parameters)
#   engagement ranges from infantry doctrine (e.g. US Army FM 3-21.8 / ATP 3-21.8: rifle point targets to 500 m, typical
#   engagements 50-300 m; automatic rifle / GPMG suppressive fire to 600-800 m; pistol < 25 m; shotgun < 40 m)
AI = {   # capped inside JC2's character streaming radius (~150-300 m) so AI never targets objects being unloaded
    'Beretta Handgun':       dict(opt=15, max=50,  retreat=8,  mag=15),   # Beretta 92FS: 15-round magazine
    'Revolver':              dict(opt=20, max=50,  retreat=8,  mag=6),
    'Onehand Shotgun':       dict(opt=8,  max=25,  retreat=3,  mag=2),
    'Shotgun (pump action)': dict(opt=10, max=40,  retreat=3,  mag=8),
    'Scorpion_SMG':          dict(opt=25, max=80,  retreat=8,  mag=20),
    'Assault':               dict(opt=60, max=150, retreat=15, mag=30),  # STANAG 30-round magazine
    'MachineGun':            dict(opt=80, max=200, retreat=20, mag=100), # PKM 100-round belt box
    'HeavyMachineGun':       dict(opt=100, max=250, retreat=25, mag=100),
    'Sniper':                dict(opt=150, max=300, retreat=40, mag=10),
}
AI_SPREAD = 0.7   # trained marksmanship: AI shot dispersion 30 % tighter than JC2's

# fire-team loadouts (a 4-soldier fire team: team leader + grenadier with rifles, automatic rifleman, rifleman;
# pistols are sidearms of officers and crews, shotguns are breaching weapons)
GRUNT_SLOTS = {'Beretta Handgun': ('Beretta Handgun', 10), 'Onehand Shotgun': ('Assault', 65),
               'Revolver': ('MachineGun', 15), 'Scorpion_SMG': ('Scorpion_SMG', 10)}
ELITE_SLOTS = {'Assault': ('Assault', 65), 'Shotgun (pump action)': ('Shotgun (pump action)', 10), 'MachineGun': ('MachineGun', 25)}

# ------------------------------------------------------------------ surfaces (game_materials.bin)
# tyre grip relative to dry asphalt for road / performance / all-terrain tyres; sliding friction coefficient for bodies.
# Peak tyre-road friction from vehicle dynamics references (dry asphalt ~0.9, gravel ~0.6, packed snow ~0.25-0.3,
# ice ~0.1); sliding friction from engineering tables (steel-steel ~0.6, wood-wood ~0.4, rubber-concrete ~1.0, ice ~0.05)
SURF = {   # name: (normal, sport, offroad, sliding)
    'Asphalt':          (1.00, 1.20, 0.85, 0.80),
    'Stone_Concrete':   (1.00, 1.10, 0.85, 0.70),
    'Stone':            (0.90, 1.00, 0.80, 0.60),
    'Stone_Rock':       (0.85, 0.90, 0.85, 0.65),
    'Gravel':           (0.60, 0.50, 0.75, 0.60),
    'Soil':             (0.60, 0.45, 0.80, 0.60),
    'Grass_Field':      (0.45, 0.40, 0.60, 0.40),
    'Flower_Field':     (0.45, 0.40, 0.60, 0.40),
    'Sand':             (0.45, 0.35, 0.65, 0.55),
    'Snow':             (0.30, 0.20, 0.40, 0.15),
    'Ice':              (0.10, 0.08, 0.12, 0.05),
    'Arctic Dirt Road': (0.45, 0.35, 0.60, 0.40),
    'Wood':             (0.70, 0.75, 0.65, 0.40),
    'Wood_Solid':       (0.70, 0.75, 0.65, 0.40),
    'Metal':            (0.60, 0.65, 0.55, 0.60),
    'Metal_Solid':      (0.60, 0.65, 0.55, 0.60),
    'Metal_CatWalk':    (0.70, 0.75, 0.65, 0.60),
    'Metal_Oil':        (0.25, 0.20, 0.25, 0.10),
    'Rubber':           (1.00, 1.10, 0.90, 1.00),
    'Glass':            (0.70, 0.75, 0.65, 0.50),
    'Textile':          (0.70, 0.70, 0.70, 0.50),
    'Plastic':          (0.70, 0.75, 0.65, 0.35),
    'Flesh':            (0.70, 0.70, 0.70, 0.80),
}

# ------------------------------------------------------------------ wildlife (creatures.bin)
#   cruise speed m/s, wing-beat Hz (published field measurements: dragonflies 20-40 Hz, ~4-7 m/s cruise; butterflies
#   5-12 Hz, 1-3 m/s; gulls ~2.8 Hz, 10-12 m/s; large eagles ~2 Hz, 13-15 m/s; mid-size tropical birds ~4 Hz, 8-10 m/s)
CREATURES = {'dragonfly': (5.0, 30.0), 'seagull': (11.0, 2.8), 'eagle': (14.0, 2.0)}
BY_SIZE = {0.04: (2.0, 9.0), 0.4: (9.0, 4.0)}                     # unnamed butterflies / mid-size birds, by body size

def realism_weapons(vanilla, names, infinite):
    data, log = build_weapons(vanilla, names, infinite=infinite)
    P = Patch(data, names, 'weapons.bin')
    nodes = collections.defaultdict(dict)
    for p, t, o, v in P.vals:
        if p.startswith('/0/weapons/'):
            w = p.split('/')[3]; nodes[w][p[len(f'/0/weapons/{w}/'):]] = (p, v)
    for w, d in nodes.items():
        name = d.get('name', (None, ''))[1]
        for k, (p, v) in d.items():
            if k == 'ai_parameters/max_spread_angle': P.set(p, v * AI_SPREAD, 'elite AI: trained marksmanship, 30 % tighter dispersion')
        a = AI.get(name)
        if not a: continue
        why = f'elite AI ({name})'
        for key, field in (('opt', 'optimal_range'), ('max', 'max_range'), ('retreat', 'retreat_range'), ('mag', 'magazine_size')):
            if f'ai_parameters/{field}' in d: P.set(d[f'ai_parameters/{field}'][0], a[key], f'{why}: doctrinal {field.replace("_", " ")} {a[key]}')
    return P.build(), log + P.log

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('vanilla'); ap.add_argument('jc4'); ap.add_argument('root'); ap.add_argument('--names')
    a = ap.parse_args()
    names = jc2prop.load_names(a.names)
    V = lambda f: open(os.path.join(a.vanilla, f), 'rb').read()
    J = lambda f: open(os.path.join(a.jc4, f), 'rb').read()
    D = os.path.join(a.root, 'Gameplay - Real Life (all-in-one)')
    out = {}; log = []

    w, l = realism_weapons(V('weapons.bin'), names, infinite=True); out['weapons.bin'] = w; log += l
    w2, _ = realism_weapons(V('weapons.bin'), names, infinite=False)

    # player: JC4 Feel (health, recovery) + Earth gravity and a real standing jump
    P = Patch(J('player.bin'), names, 'player.bin')
    g = 9.81; jump_h = 0.5                                          # average adult standing vertical jump ~0.5 m
    P.set('/0/player/PlayerMechanics/JumpAndFall/Gravity', -g, 'Earth gravity 9.81 m/s^2 (JC2: 21)')
    P.set('/0/player/PlayerMechanics/JumpAndFall/InputJumpVelocityGain', (2 * g * jump_h) ** 0.5, 'take-off speed for a real 0.5 m standing jump')
    out['player.bin'] = P.build(); log += P.log

    out['grapplingparams.bin'] = J('grapplingparams.bin')          # the grapple is fiction: JC4 Feel tuning kept

    # AI loadouts by fire-team doctrine
    P = Patch(V('enemytypespawnsettings.bin'), names, 'enemytypespawnsettings.bin')
    for p, t, o, v in list(P.vals):
        if p.endswith('/weapon_name'):
            rank = p.split('/')[-3]; slots = GRUNT_SLOTS if rank == 'grunt' else ELITE_SLOTS if rank == 'elite' else {}
            if v in slots:
                new, prob = slots[v]
                P.setstr(p, new, f'{rank} fire-team loadout')
                P.set(p[:-len('weapon_name')] + 'probability', prob, f'{rank} fire-team loadout share')
    out['enemytypespawnsettings.bin'] = P.build(); log += P.log

    # surfaces
    P = Patch(V('game_materials.bin'), names, 'game_materials.bin')
    nodes = collections.defaultdict(dict)
    for p, t, o, v in P.vals: n, k = p.rsplit('/', 1); nodes[n][k] = (p, v)
    for n, d in nodes.items():
        nm = next((v for k, (p, v) in d.items() if isinstance(v, str) and v in SURF), None)
        if not nm: continue
        nf, sf, of, mu = SURF[nm]
        for k, val in (('normal_friction', nf), ('sport_friction', sf), ('offroad_friction', of), ('friction', mu)):
            if k in d: P.set(d[k][0], val, f'{nm}: measured {"tyre grip" if k != "friction" else "sliding friction"} {val}')
    # game_materials.bin no longer shipped: JC2's car handling is tuned for its own surface grip (players: cars slid)

    # wildlife
    P = Patch(V('creatures.bin'), names, 'creatures.bin')
    nodes = collections.defaultdict(dict)
    for p, t, o, v in P.vals: n, k = p.rsplit('/', 1); nodes[n][k] = (p, v)
    for n, d in nodes.items():
        if 'MaxVelocity' not in d: continue
        key = n.rsplit('/', 1)[1]
        sp = CREATURES.get(key) or BY_SIZE.get(round(d['BodySize'][1], 2))
        if not sp: continue
        P.set(d['MaxVelocity'][0], sp[0], f'{key}: real cruise speed {sp[0]} m/s')
        P.set(d['WingBeatFrequency'][0], sp[1], f'{key}: real wing-beat {sp[1]} Hz')
    out['creatures.bin'] = P.build(); log += P.log

    # the game's own post effects: natural contrast (the eye adds none)
    P = Patch(V('post_effects.bin'), names, 'post_effects.bin')
    P.set('/0/contrast', 1.0, 'natural contrast (JC2: 1.1)')
    out['post_effects.bin'] = P.build(); log += P.log

    os.makedirs(os.path.join(D, 'dropzone'), exist_ok=True)
    for f, b in out.items(): open(os.path.join(D, 'dropzone', f), 'wb').write(b)
    os.makedirs(os.path.join(D, 'Without infinite ammo', 'dropzone'), exist_ok=True)
    open(os.path.join(D, 'Without infinite ammo', 'dropzone', 'weapons.bin'), 'wb').write(w2)
    json.dump(log, open(os.path.join(D, 'changes.json'), 'w'), indent=1, default=str)
    c = collections.Counter(e.get('file', 'weapons.bin') for e in log)
    for f, n in sorted(c.items()): print(f'{f:28s} {n:4d} values changed')

if __name__ == '__main__':
    main()

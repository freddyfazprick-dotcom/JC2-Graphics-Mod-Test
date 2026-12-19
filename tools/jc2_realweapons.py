#!/usr/bin/env python3
"""
jc2_realweapons - real-world ballistics for Just Cause 2's weapons, patched into the game's own weapons.bin.

  python jc2_realweapons.py <vanilla weapons.bin> <pack root> [--names <namelist dir>]

JC2 flies its bullets as projectiles at each weapon's `ammo_velocity` (the game's own values range from 200 m/s for
vehicle guns to 2000 m/s for the sniper; vanilla hand guns all use 750 m/s). This sets every gun to the published
muzzle velocity of the real cartridge it represents. It also sets realistic ranges, real tracer practice (none in
pistol ammunition, 1 in 5 in rifle and belt-fed ammunition), tracers that fly at the bullet's real speed, trained-shooter
reload times, and recoil scaled with the square root of real recoil energy.

Sources: manufacturer and military data sheets for each cartridge (9x19 mm NATO, .44 Magnum, 12 ga 00 buckshot,
5.56x45 mm NATO M855, .32 ACP, 7.62x51 mm NATO M80, 7.62x54R, 12.7x99 mm M33, 20 mm M61, 35 mm Oerlikon,
40x46 mm M79, PG-7 / Hydra 70 rockets, 9K38 Igla).
"""
import os, sys, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2prop

# name (as in weapons.bin) -> real data
#   vel: muzzle velocity m/s   rng: max effective range m   tracer: tracer share   reload: s   recoilJ: free recoil energy J
REAL = {
    'Beretta Handgun':       dict(cart='9x19 mm (Beretta 92)',        vel=381,  rng=150,  tracer=0.0, reload=2.0, recoilJ=4.4),
    'Revolver':              dict(cart='.44 Magnum',                  vel=440,  rng=200,  tracer=0.0, reload=3.5, recoilJ=15.0),
    'Onehand Shotgun':       dict(cart='12 ga 00 buckshot, sawn-off', vel=365,  rng=50,   tracer=0.0, reload=2.5, recoilJ=35.0),
    'Shotgun (pump action)': dict(cart='12 ga 00 buckshot',           vel=400,  rng=60,   tracer=0.0, reload=4.0, recoilJ=25.0),
    'Assault':               dict(cart='5.56x45 mm NATO M855',        vel=910,  rng=600,  tracer=0.2, reload=2.6, recoilJ=6.0),
    'Scorpion_SMG':          dict(cart='.32 ACP (vz. 61 Skorpion)',   vel=320,  rng=150,  tracer=0.0, reload=2.4, recoilJ=1.5),
    'Sniper':                dict(cart='7.62x51 mm NATO M80',         vel=850,  rng=1200, tracer=0.0, reload=3.0, recoilJ=15.0),
    'MachineGun':            dict(cart='7.62x54R (PKM)',              vel=825,  rng=1000, tracer=0.2, reload=6.0, recoilJ=8.0),
    'Minigun':               dict(cart='7.62x51 mm NATO (M134)',      vel=853,  rng=1000, tracer=0.2),
    'MinigunVehicle':        dict(cart='7.62x51 mm NATO (M134)',      vel=853,  rng=1000, tracer=0.2),
    'MinigunARVE':           dict(cart='7.62x51 mm NATO (M134)',      vel=853,  rng=1000, tracer=0.2),
    'MinigunLAVE':           dict(cart='7.62x51 mm NATO (M134)',      vel=853,  rng=1000, tracer=0.2),
    'MinigunTank':           dict(cart='7.62x51 mm NATO (M134)',      vel=853,  rng=1000, tracer=0.2),
    'Sentry_Gun':            dict(cart='7.62x51 mm NATO',             vel=840,  rng=800,  tracer=0.2),
    'HeavyMachineGun':       dict(cart='12.7x99 mm (M2)',             vel=890,  rng=1800, tracer=0.2),
    'MachineGunLAVE':        dict(cart='12.7x99 mm (M2)',             vel=890,  rng=1800, tracer=0.2),
    'MachinegunARVE':        dict(cart='12.7x99 mm (M2)',             vel=890,  rng=1800, tracer=0.2),
    'Vulcan':                dict(cart='20x102 mm (M61 Vulcan)',      vel=1050, rng=1500, tracer=0.2),
    'Flak':                  dict(cart='35x228 mm Oerlikon',          vel=1175, rng=4000, tracer=0.2),
    'BigCannon':             dict(cart='155 mm howitzer',             vel=800,  rng=8000),
    'GrenadeLauncher':       dict(cart='40x46 mm (M79)',              vel=76,   rng=350,  reload=2.0, recoilJ=20.0),
    'RocketLauncher':        dict(cart='PG-7V (RPG-7), mean speed',   vel=200,  rng=500,  reload=4.5, recoilJ=0.0),
    'SAM':                   dict(cart='9K38 Igla, mean speed',       vel=570,  rng=5200),
}
VEHICLE_MG = dict(cart='7.62x51 mm NATO, vehicle mount', vel=840, rng=1000, tracer=0.2)
VEHICLE_HMG = dict(cart='12.7x99 mm, vehicle mount', vel=890, rng=1800, tracer=0.2)
VEHICLE_ROCKET = dict(cart='Hydra 70 rocket, mean speed', vel=600, rng=3000)
# JC2 only keeps the world loaded within ~1.5 km; targeting beyond it reaches objects that are being unloaded
# (crash in CPfxTargetablePhantom). Ranges are therefore capped at the game's own vanilla maximum.
STREAM_CAP = 1500
RECOIL_K = 0.032 / 4.4 ** 0.5          # vanilla pistol kick per sqrt(J): the pistol keeps JC2's feel, everything else scales

def spec_for(name, wtype):
    if name in REAL: return REAL[name]
    if 'VHLMG' in name or name.startswith('V059_MG') or name.startswith('V039-VHLMG'):
        return VEHICLE_HMG if wtype == '128' and 'V024' in name else VEHICLE_MG
    if 'VHLRKT' in name or name in ('RocketARVE', 'RocketLAVE'): return VEHICLE_ROCKET
    if 'VHLGL' in name: return REAL['GrenadeLauncher']
    return None

def build(data, names, slow_test=False, infinite=False):
    vals = jc2prop.parse(data, names); by = {p: (t, v) for p, t, o, v in vals}
    weapons = sorted({p.split('/')[3] for p in by if p.startswith('/0/weapons/')})
    ch = {}; log = []
    def setv(path, new, why):
        import struct
        f32 = lambda x: struct.unpack('<f', struct.pack('<f', x))[0] if isinstance(x, float) else x
        if path in by and f32(by[path][1]) != f32(new):
            ch[path] = new; log.append({'path': path, 'old': by[path][1], 'new': new, 'why': why})
    for w in weapons:
        base = f'/0/weapons/{w}/'
        name = by.get(base + 'name', (None, ''))[1]; wtype = str(by.get(base + 'weapontype', (None, ''))[1])
        if infinite: setv(base + 'unlimited_ammo', 1, 'unlimited ammo')
        sp = spec_for(name, wtype)
        if slow_test:
            if name == 'Beretta Handgun':
                for k in ('ammo_velocity', 'tracer_fire_velocity'): setv(base + k, 15.0, 'TEST: 15 m/s bullet you can watch fly')
                setv(base + 'tracer_freq', 1.0, 'TEST: tracer on every shot')
            continue
        if not sp: continue
        tag = f"{name}: {sp['cart']}"
        setv(base + 'ammo_velocity', float(sp['vel']), tag + f" muzzle velocity {sp['vel']} m/s")
        rng = min(sp['rng'], STREAM_CAP)
        setv(base + 'ammo_max_range', float(rng), tag + f" range {rng} m" + (f" (real {sp['rng']} m, capped to the game's loaded area)" if rng < sp['rng'] else ''))
        if 'tracer' in sp and base + 'tracer_freq' in by:
            setv(base + 'tracer_freq', float(sp['tracer']), tag + (' no tracers in this ammunition' if sp['tracer'] == 0 else ' tracer every 5th round'))
        if base + 'tracer_fire_velocity' in by and by.get(base + 'tracer_freq', (None, 0))[1] != 0:
            setv(base + 'tracer_fire_velocity', float(sp['vel']), tag + ' tracer flies at the real bullet speed')
        if 'reload' in sp: setv(base + 'reloadtime', float(sp['reload']), tag + f" trained-shooter reload {sp['reload']} s")
        if sp.get('recoilJ') and base + 'recoil_camerafactor' in by:
            setv(base + 'recoil_camerafactor', round(RECOIL_K * sp['recoilJ'] ** 0.5, 4), tag + f" recoil from {sp['recoilJ']} J")
    out = jc2prop.patch(data, vals, ch)
    assert len(out) == len(data)
    after = {p: v for p, t, o, v in jc2prop.parse(out, names)}
    assert {p for p in by if by[p][1] != after[p]} == set(ch), 'unexpected change'
    return out, log

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('weapons'); ap.add_argument('root'); ap.add_argument('--names')
    a = ap.parse_args()
    names = jc2prop.load_names(a.names); data = open(a.weapons, 'rb').read()
    D = os.path.join(a.root, 'Gameplay - Realistic Weapons')
    for rel, kw in (('dropzone', {}), ('With infinite ammo/dropzone', dict(infinite=True)),
                    ('TEST - are bullets real projectiles/dropzone', dict(slow_test=True))):
        out, log = build(data, names, **kw)
        os.makedirs(os.path.join(D, rel), exist_ok=True)
        open(os.path.join(D, rel, 'weapons.bin'), 'wb').write(out)
        if not kw: json.dump(log, open(os.path.join(D, 'changes.json'), 'w'), indent=1)
        print(f'{rel:45s} {len(log):4d} values changed')

if __name__ == '__main__':
    main()

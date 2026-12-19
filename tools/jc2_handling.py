#!/usr/bin/env python3
"""
jc2_handling - realistic weapon dispersion for the player's weapons (stage 1 of the tactical-realism conversion).

  python jc2_handling.py <weapons.bin in> <weapons.bin out> --names <namelist dir> [--report out.json]

Vanilla JC2 gives every infantry weapon max_bullet_spread = 0 (each bullet goes exactly where the crosshair points);
only shotguns have a pellet cone. Real fire disperses: the gun's mechanical accuracy plus the shooter's wobble, which
grows in sustained/automatic fire. max_bullet_spread is the cone half-angle in degrees (the vanilla 00-buckshot value
of 1.0 deg matches the real ~1 inch per yard pattern of a cylinder-bore 12 gauge).

Values = typical half-angle of a trained shooter's sustained-fire group, standing, from service accuracy standards
and published dispersion figures (rifle mechanical accuracy 1-4 MOA = 0.3-1.2 mrad; shooter wobble standing 2-4 mrad;
automatic fire 5-10 mrad):
"""
import os, sys, json, struct, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2prop

SPREAD = {   # name -> (half-angle deg, why)
    'Beretta Handgun':       (0.25, 'pistol, rapid aimed fire ~4 mrad'),
    'Revolver':              (0.30, '.44 Magnum, heavy recoil between shots ~5 mrad'),
    'Scorpion_SMG':          (0.60, 'light SMG on full auto ~10 mrad'),
    'Assault':               (0.35, '5.56 mm rifle, controlled automatic fire ~6 mrad'),
    'MachineGun':            (0.55, 'PKM fired standing ~10 mrad'),
    'Minigun':               (0.60, 'hand-held minigun, uncontrollable recoil ~10 mrad'),
    'HeavyMachineGun':       (0.40, '12.7 mm on a mount, sustained fire ~7 mrad'),
    'Sniper':                (0.03, '7.62 mm precision rifle, 2 MOA (0.6 mrad)'),
    'Shotgun (pump action)': (0.80, '00 buckshot, cylinder bore ~1 in/yd pattern'),
    'Onehand Shotgun':       (1.40, 'sawn-off 00 buckshot, wide pattern'),
}

def build(data, names):
    vals = jc2prop.parse(data, names); by = {p: (t, v) for p, t, o, v in vals}
    ws = sorted({p.split('/')[3] for p in by if p.startswith('/0/weapons/')})
    ch = {}; log = []
    f32 = lambda x: struct.unpack('<f', struct.pack('<f', x))[0]
    for w in ws:
        b = f'/0/weapons/{w}/'; name = by.get(b + 'name', (None, ''))[1]
        if name in SPREAD and b + 'max_bullet_spread' in by:
            v, why = SPREAD[name]; old = by[b + 'max_bullet_spread'][1]
            if f32(old) != f32(v): ch[b + 'max_bullet_spread'] = v; log.append(dict(weapon=name, old=old, new=v, why=why))
    out = jc2prop.patch(data, vals, ch); assert len(out) == len(data)
    after = {p: v for p, t, o, v in jc2prop.parse(out, names)}
    assert {p for p in by if by[p][1] != after[p]} == set(ch)
    return out, log

if __name__ == '__main__':
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--names', required=True); ap.add_argument('--report')
    a = ap.parse_args(); names = jc2prop.load_names(a.names)
    out, log = build(open(a.src, 'rb').read(), names); open(a.dst, 'wb').write(out)
    for l in log: print(f"{l['weapon']:24s} {l['old']} -> {l['new']}  ({l['why']})")
    if a.report: json.dump(log, open(a.report, 'w'), indent=1)

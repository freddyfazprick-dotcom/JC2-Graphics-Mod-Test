#!/usr/bin/env python3
"""
jc2_gameplay - "JC4 Feel" gameplay tuning for Just Cause 2, built by patching the game's own settings files in place.

  python jc2_gameplay.py <dir with extracted settings/*.bin> <out dropzone dir> [--names <namelist dir>]

Only values whose names are known (or, for the grapple range, unambiguous) are touched. File structure never changes.
"""
import os, sys, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2prop
from lookup3 import hashlittle

KNOWN = ['pull_force', 'wire_durability', 'health', 'resistance_regen_rate', 'resistance_regen_delay', 'InputJumpVelocityGain',
         'reloadtime', 'max_spread_angle', 'impulse', 'max_speed', 'damage_explosion']

# (file, path suffix, operation, value, note)
RULES = [
    ('grapplingparams.bin', '/pull_force', 'mul', 1.6, 'stronger grapple pull'),
    ('grapplingparams.bin', '/#72104687', 'set', 120.0 ** 2, 'grapple range 90 m -> 120 m (stored squared)'),
    ('grapplingparams.bin', '/wire_durability', 'mul', 2.0, 'tethers hold twice as long'),
    ('player.bin', '/HealthSystem/health', 'set', 600.0, 'Rico health 400 -> 600'),
    ('player.bin', '/HealthSystem/resistance_regen_rate', 'mul', 1.8, 'faster recovery'),
    ('player.bin', '/HealthSystem/resistance_regen_delay', 'set', 2.5, 'recovery starts after 2.5 s instead of 5 s'),
    ('player.bin', '/JumpAndFall/InputJumpVelocityGain', 'mul', 1.2, 'higher jump'),
    ('weapons.bin', '/reloadtime', 'mul', 0.7, 'faster reloads'),
    ('weapons.bin', '/max_spread_angle', 'mul', 0.8, 'tighter aim'),
    ('weapons.bin', '/impulse', 'mul', 1.6, 'explosions push objects harder'),
    ('vehicletypes.bin', '/max_speed', 'mul', 1.15, 'livelier vehicles'),
]

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('out'); ap.add_argument('--names')
    a = ap.parse_args()
    names = jc2prop.load_names(a.names); names.update({hashlittle(w.encode()): w for w in KNOWN})
    os.makedirs(a.out, exist_ok=True); log = []
    for fname in sorted({r[0] for r in RULES}):
        data = open(os.path.join(a.src, fname), 'rb').read()
        vals = jc2prop.parse(data, names); changes = {}
        for f, suffix, op, x, note in RULES:
            if f != fname: continue
            hits = [(p, t, v) for p, t, o, v in vals if p.endswith(suffix) and t in ('float', 'int')]
            for p, t, v in hits:
                new = v * x if op == 'mul' else x
                changes[p] = int(round(new)) if t == 'int' else float(new)
                log.append({'file': fname, 'path': p, 'old': v, 'new': changes[p], 'why': note})
        out = jc2prop.patch(data, vals, changes)
        assert len(out) == len(data)
        open(os.path.join(a.out, fname), 'wb').write(out)
        # verify: re-parse, every intended value changed, nothing else changed
        after = {p: v for p, t, o, v in jc2prop.parse(out, names)}
        before = {p: v for p, t, o, v in vals}
        diff = {p for p in before if before[p] != after[p]}
        assert diff == {p for p in changes if before[p] != changes[p]}, fname
    json.dump(log, open(os.path.join(a.out, '..', 'gameplay_changes.json'), 'w'), indent=1)
    from collections import Counter
    c = Counter((e['file'], e['why']) for e in log)
    for (f, why), n in sorted(c.items()): print(f'{f:20s} {n:4d} values  {why}')

if __name__ == '__main__':
    main()

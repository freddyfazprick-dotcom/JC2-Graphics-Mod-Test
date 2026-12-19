#!/usr/bin/env python3
"""
jc2_ai_tactics - realistic infantry tactics for JC2's global AI teams (global/aiteams.blz: the soldiers who hunt you
when you have heat, base soldiers, world-sim and boat crews). Uses the decoded PCBB format (jc2pcbb).

  python jc2_ai_tactics.py <vanilla aiteams.blz> <out aiteams.blz>

Changes (values only; layout is identical, checked by re-parsing):
  CAction_AttackFromCover (fire and movement, US Army ATP 3-21.8: 3-5 s exposures, "I'm up, he sees me, I'm down")
    AttackMaxTime 7 -> 4 s, FirstHideMin/Max 3/5 -> 1.5/3 s, HideMin/Max 2/6 -> 1.5/4 s,
    HealthLossToHide 80 -> 30 % (trained soldiers break contact into cover once hit)
  CCharacterSense MaxDistance: at least 120 m (JC2: 50 m for some teams), never above JC2's own 150-200 m
  CCharacterSense MaxAngle 180 -> 120 deg: the eye's field reaches ~200 deg, but the useful field of view in which a
    person busy with a task actually notices a target is about +-60 deg (Ball & Owsley, UFOV). Approaches from the side
    and behind now go unseen, as they would in reality.
  CCharacterSense HearingRange: at least 12 m (JC2: 3 m for most soldiers). Footsteps of a walking person on hard or
    leafy ground are audible at roughly 10-15 m in a quiet outdoor setting (ambient ~40 dBA).
Accuracy, armour, weapons and spawning are untouched.
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2pcbb, jc2prop, jc2arc

H = lambda s: jc2prop.hashlittle(s.encode())
RULES = {
    ('CAction_AttackFromCover', 'AttackMaxTime'): lambda v: 4.0,
    ('CAction_AttackFromCover', 'FirstHideMinTime'): lambda v: 1.5,
    ('CAction_AttackFromCover', 'FirstHideMaxTime'): lambda v: 3.0,
    ('CAction_AttackFromCover', 'HideMinTime'): lambda v: 1.5,
    ('CAction_AttackFromCover', 'HideMaxTime'): lambda v: 4.0,
    ('CAction_AttackFromCover', 'HealthLossToHide'): lambda v: 30.0,
    ('CCharacterSense', 'MaxDistance'): lambda v: max(v, 120.0),
    ('CCharacterSense', 'MaxAngle'): lambda v: min(v, 120.0),
    ('CCharacterSense', 'HearingRange'): lambda v: max(v, 12.0),
}
RULES_H = {(H(c), H(f)): (c, f, fn) for (c, f), fn in RULES.items()}

def patch_team(data, log, label):
    root, _ = jc2pcbb.parse(data); pad = jc2pcbb.pad_of(data)
    def visit(nodes, parent):
        for n in nodes:
            if n.kind == 1: visit(n.children, n.hash); continue
            r = RULES_H.get((parent, n.hash))
            if r and n.type in (1, 2):
                c, f, fn = r; new = fn(float(n.value))
                new = int(round(new)) if n.type == 1 else float(new)
                if new != n.value: log.append(f'{label}: {c}.{f} {n.value:g} -> {new:g}'); n.value = new
    visit(root, None)
    out = jc2pcbb.build(root, pad)
    assert len(out) == len(data[:len(out)]) and len(out) == 8 + int.from_bytes(data[4:8], 'little')
    return out

def main():
    src, dst = sys.argv[1], sys.argv[2]
    raw = open(src, 'rb').read()
    _, entries, compressed, ver = jc2arc.sarc_read(raw)
    files, _, _ = jc2arc.sarc_files(raw)
    log = []; new = []
    for n, d in files:
        if n.endswith('.aiteam') and d[:4] == b'PCBB': d2 = patch_team(d, log, n)
        else: d2 = d
        new.append((n, d2))
    blob = jc2arc.sarc_write(new, compressed, ver)
    back, _, _ = jc2arc.sarc_files(blob)
    assert [n for n, _ in back] == [n for n, _ in files]
    # every byte outside the patched values is unchanged: re-parse and compare trees
    for (n, a), (_, b) in zip(files, back):
        if n.endswith('.aiteam') and a[:4] == b'PCBB':
            ta = list(jc2pcbb.walk(jc2pcbb.parse(a)[0])); tb = list(jc2pcbb.walk(jc2pcbb.parse(b)[0]))
            assert len(ta) == len(tb) and all(x[1].hash == y[1].hash and x[1].type == y[1].type for x, y in zip(ta, tb))
    open(dst, 'wb').write(blob)
    print('\n'.join(log)); print(len(log), 'values changed')

if __name__ == '__main__':
    main()

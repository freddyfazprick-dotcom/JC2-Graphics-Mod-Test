#!/usr/bin/env python3
"""
jc2_mission_ai - apply the jc2_ai_tactics rules (field of view, hearing, sight distance, fire-and-movement timings) to
the soldier teams inside every mission container (.blz/.nlz/.flz/.ee), not just global/aiteams.blz.

  python jc2_mission_ai.py <extracted missions folder> <out dropzone>

Each changed container is written under its own file name (the dropzone overrides by name); unchanged ones are skipped.
Every container is re-read after writing and must list the same files with only the patched teams different.
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc, jc2pcbb
from jc2_ai_tactics import patch_team

def main():
    src, out = sys.argv[1], sys.argv[2]; os.makedirs(out, exist_ok=True)
    total = 0; written = 0; seen = set()
    for root, _, files in os.walk(src):
        for f in sorted(files):
            if not f.endswith(('.blz', '.nlz', '.flz', '.ee')): continue
            p = os.path.join(root, f); raw = open(p, 'rb').read()
            try: _, _, comp, ver = jc2arc.sarc_read(raw); items, _, _ = jc2arc.sarc_files(raw)
            except Exception: continue
            log = []; new = []
            for n, d in items:
                d2 = patch_team(d, log, f'{f}/{n}') if n.endswith('.aiteam') and d[:4] == b'PCBB' else d
                new.append((n, d2))
            if not log: continue
            assert f not in seen, f'duplicate container name {f}'; seen.add(f)
            blob = jc2arc.sarc_write(new, comp, ver)
            back, _, _ = jc2arc.sarc_files(blob)
            assert [n for n, _ in back] == [n for n, _ in items] and all(a == b for (_, a), (_, b) in zip(back, new))
            open(os.path.join(out, f), 'wb').write(blob); written += 1; total += len(log)
    print(f'{written} mission containers patched, {total} values changed')

if __name__ == '__main__':
    main()

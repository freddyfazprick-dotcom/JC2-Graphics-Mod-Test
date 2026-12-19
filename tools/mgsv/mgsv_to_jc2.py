#!/usr/bin/env python3
"""
mgsv_to_jc2 - one-step MGSV -> JC2 gameplay conversion (reference data in, original JC2 patches out).

  python mgsv_to_jc2.py <MGSV master folder> <JC2 pack root> --names <JC2 namelist dir> [--out reference_dir]

What it does
  1. Opens MGSV's archives (master/0/00.dat, 01.dat, chunk0.dat and any master/1/*/0/*.dat) with mgsv_qar and reads its
     gameplay tables (weapon/bullet/blast parameters, damage, camouflage). They are parsed to JSON in --out for
     reference only: nothing from MGSV is written into JC2 files.
  2. Applies the JC2 conversions that implement MGSV-style tactical gameplay with real-world numbers:
       - weapon dispersion per gun (jc2_handling)
       - guard field of view and hearing, fire-and-movement timings (jc2_ai_tactics; --missions: every mission too)
     to the Real Life pack's weapons.bin (both variants) and aiteams.blz, from the backed-up originals each run.
  3. Prints a comparison of MGSV's bullet tuning against the real cartridges used in JC2.

What it does not do: copy MGSV models, textures, animations, sounds, levels or code into JC2.
"""
import os, sys, re, json, glob, shutil, argparse, subprocess
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import mgsv_qar

TABLES = ('/Assets/tpp/level_asset/weapon/ParameterTables/EquipParameterTables',
          '/Assets/tpp/level_asset/weapon/ParameterTables/parts/EquipParameters',
          '/Assets/tpp/level_asset/damage/ParameterTables/DamageParameterTables',
          '/Assets/tpp/level_asset/chara/player/game_object/player2_camouf_param')

def lua_table(text):
    """parse a Lua table literal of numbers, strings, identifiers and nested tables into Python lists/dicts"""
    tok = re.findall(r'"(?:\\.|[^"])*"|[{}=,]|[A-Za-z_][\w.]*|-?\d*\.?\d+(?:[eE][-+]?\d+)?', text); i = 0
    def val():
        nonlocal i
        t = tok[i]; i += 1
        if t == '{':
            arr, d = [], {}
            while tok[i] != '}':
                if i + 1 < len(tok) and tok[i + 1] == '=' and re.fullmatch(r'[A-Za-z_]\w*', tok[i]):
                    k = tok[i]; i += 2; d[k] = val()
                else: arr.append(val())
                if tok[i] == ',': i += 1
            i += 1
            return d if d and not arr else (dict(d, _list=arr) if d else arr)
        if t.startswith('"'): return t[1:-1]
        try: return float(t) if re.search(r'[.eE]', t) else int(t)
        except ValueError: return t
    return val()

def extract_reference(master, out, names):
    found = {}
    archives = sorted(glob.glob(os.path.join(master, '1', '*', '0', '*.dat')), reverse=True) + \
               [os.path.join(master, '0', '01.dat'), os.path.join(master, '0', '00.dat'), os.path.join(master, 'chunk0.dat')]
    for a in archives:
        if not os.path.exists(a): continue
        q = mgsv_qar.Qar(a)
        for e in q.entries:
            n, ok = q.name(e, names); base = n.rsplit('.', 1)[0]
            if ok and base in TABLES and base not in found:       # updates first: newest version wins
                found[base] = q.read(e).decode('latin1')
    os.makedirs(out, exist_ok=True)
    ref = {}
    for base, text in found.items():
        best = None; i = 0
        while True:                                   # the largest top-level table literal in the file
            j = text.find('{', i)
            if j < 0: break
            d = 0
            for k in range(j, len(text)):
                d += text[k] == '{'; d -= text[k] == '}'
                if d == 0: break
            if best is None or k - j > best[1] - best[0]: best = (j, k)
            i = k + 1
        try: ref[os.path.basename(base)] = lua_table(text[best[0]:best[1] + 1]) if best else {}
        except Exception as ex: ref[os.path.basename(base)] = {'_error': str(ex)}
        json.dump(ref[os.path.basename(base)], open(os.path.join(out, os.path.basename(base) + '.json'), 'w'), indent=1)
    return ref

def bullet_report(ref):
    t = ref.get('EquipParameters', {})
    rows = t.get('bullet') if isinstance(t, dict) else None
    if not rows: return
    print('MGSV bullet tuning (speed m/s, gravity m/s^2) vs the real cartridges used in JC2:')
    real = {'Hg9x19mm': 381, '556': 910, '762': 850, '12GA': 400}
    for r in rows:
        if isinstance(r, list) and len(r) > 3 and isinstance(r[1], (int, float)):
            key = next((k for k in real if k in str(r[0])), None)
            if key: print(f'  {str(r[0]):40s} MGSV {r[1]:>5} m/s, gravity {r[3]:>4}   real {real[key]} m/s, 9.81')

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('master'); ap.add_argument('pack'); ap.add_argument('--names', required=True)
    ap.add_argument('--dictionary', default=os.path.join(HERE, 'qar_dictionary_PathCode64_HashStringMatches.txt'))
    ap.add_argument('--out', default='mgsv_reference')
    ap.add_argument('--missions', help='extracted JC2 missions folder (vanilla): also patch every mission\'s soldiers')
    a = ap.parse_args()
    names = mgsv_qar.load_names([a.dictionary]) if os.path.exists(a.dictionary) else {}
    ref = extract_reference(a.master, a.out, names)
    print('reference tables read:', ', '.join(sorted(ref)) or 'none (check --dictionary)')
    bullet_report(ref)
    tools = os.path.join(os.path.dirname(HERE))
    rl = os.path.join(a.pack, 'Gameplay - Real Life (all-in-one)')
    orig = os.path.join(rl, 'originals'); os.makedirs(orig, exist_ok=True)
    targets = [os.path.join(rl, 'dropzone', 'weapons.bin')] + glob.glob(os.path.join(rl, 'Without infinite ammo', 'dropzone', '*'))
    for t in targets:
        b = os.path.join(orig, os.path.basename(os.path.dirname(os.path.dirname(t))) + '__' + os.path.basename(t))
        if not os.path.exists(b): shutil.copy(t, b)
        subprocess.check_call([sys.executable, os.path.join(tools, 'jc2_handling.py'), b, t, '--names', a.names])
    ai = os.path.join(rl, 'dropzone', 'aiteams.blz'); b = os.path.join(orig, 'aiteams.blz')
    if not os.path.exists(b): shutil.copy(ai, b)
    subprocess.check_call([sys.executable, os.path.join(tools, 'jc2_ai_tactics.py'), b, ai])
    if a.missions:   # mission soldiers: same senses, written into the Real Life dropzone
        subprocess.check_call([sys.executable, os.path.join(tools, 'jc2_mission_ai.py'), a.missions, os.path.join(rl, 'dropzone')])
    print('done: JC2 files updated in', rl)

if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""
jc2_fps_ammo - "Infinite Ammo" and "FPS (CoD style)" gameplay mods for Just Cause 2, made by patching the game's own
settings files in place (same byte layout; only the listed values change).

  python jc2_fps_ammo.py <vanilla settings dir> <JC4 Feel dropzone dir> <pack root> [--names <namelist dir>]

Infinite ammo: every weapon's own `unlimited_ammo` flag (the one the game already uses for mounted miniguns) is set to 1.

FPS (CoD style), on-foot only - vehicles, parachute, wingsuit-style freefall, swimming, grapple reels and ragdoll keep
JC2's third-person cameras, so traversal stays readable:
  * camera moved to Rico's eyes (1.64 m), 20 cm in front of the head so the face and hair never fill the screen
  * hip-fire FOV 52 deg vertical (about 80 deg horizontal at 16:9, CoD's default), ADS 34 deg (~1.5x zoom like an
    iron sight / red dot), scoped sniper keeps JC2's 15 deg
  * crouch camera at crouched eye height
  * stronger, visible recoil kick (recoil_camerafactor x1.6) as in modern shooters
Camera preset field meanings (measured from the file): #15ed1fea = look-at point, #80cf2614 = camera position
(x right, y up, z behind), #cdead79e / #e2083586 = position / look-at used when the camera is pushed in by a wall,
#4995a552 = vertical field of view in degrees.
"""
import os, sys, json, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2prop

TARGET, POS, WALL_POS, WALL_TARGET, FOV = '#15ed1fea', '#80cf2614', '#cdead79e', '#e2083586', '#4995a552'
EYE, CROUCH_EYE, AHEAD, BACK = 1.64, 1.15, -0.32, -0.20     # camera 0.12 m behind a look-at point 0.32 m in front

# preset id -> (eye height, fov or None to keep, why)
FPS_PRESETS = {
    0: (EYE, 52.0, 'on foot: first person, 80 deg horizontal FOV'),
    26: (EYE, 34.0, 'aim down sights (~1.5x)'),
    3: (EYE, None, 'sniper scope: first person, scope zoom kept'),
    5: (EYE, None, 'sniper scope on roof: first person, zoom kept'),
    6: (EYE, 52.0, 'standing on a vehicle roof: first person'),
    67: (EYE, 34.0, 'aiming on a vehicle roof (ADS)'),
    69: (CROUCH_EYE, 52.0, 'crouch: first person at crouched eye height'),
}
SHOULDER = (0.38, 1.62, 1.15)          # the "close shoulder" variant: tight CoD-style third-person

def patch_file(path, changes_fn, names):
    data = open(path, 'rb').read(); vals = jc2prop.parse(data, names)
    ch = changes_fn(vals)
    out = jc2prop.patch(data, vals, {p: v for p, (v, _) in ch.items()})
    assert len(out) == len(data)
    after = {p: v for p, t, o, v in jc2prop.parse(out, names)}
    before = {p: v for p, t, o, v in vals}
    changed = {p for p in before if before[p] != after[p]}
    assert changed <= set(ch), 'unexpected change'
    return out, [{'path': p, 'old': before[p], 'new': v, 'why': why} for p, (v, why) in ch.items() if before[p] != v]

def infinite_ammo(vals):
    return {p: (1, 'unlimited ammo') for p, t, o, v in vals if p.endswith('/unlimited_ammo') and t == 'int'}

def cod_recoil(vals):
    return {p: (float(v) * 1.6, 'stronger recoil kick') for p, t, o, v in vals if p.endswith('/recoil_camerafactor') and t == 'float'}

def fps_camera(shoulder=False):
    def fn(vals):
        ch = {}
        byp = {p: v for p, t, o, v in vals}
        for pid, (eye, fov, why) in FPS_PRESETS.items():
            base = f'/0/settings/{pid}/'
            if shoulder:
                x, y, z = SHOULDER; y = y if eye == EYE else CROUCH_EYE
                tgt, pos = (x, y, 0.0), (x, y, z)
            else:
                tgt, pos = (0.0, eye, AHEAD), (0.0, eye, BACK)
            for key, val in ((TARGET, tgt), (POS, pos), (WALL_TARGET, tgt), (WALL_POS, pos)):
                if base + key in byp: ch[base + key] = (val, why)
            if fov and base + FOV in byp: ch[base + FOV] = (fov, why)
        return ch
    return fn

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('vanilla'); ap.add_argument('jc4'); ap.add_argument('root'); ap.add_argument('--names')
    a = ap.parse_args()
    names = jc2prop.load_names(a.names)
    V = lambda f: os.path.join(a.vanilla, f)
    def write(rel, data):
        p = os.path.join(a.root, rel); os.makedirs(os.path.dirname(p), exist_ok=True); open(p, 'wb').write(data)
    log = {}
    def tmpfile(data):
        p = os.path.join(a.root, '.tmp.bin'); open(p, 'wb').write(data); return p

    # --- Infinite ammo (two bases)
    out, l = patch_file(V('weapons.bin'), infinite_ammo, names)
    write('Gameplay - Infinite Ammo/dropzone/weapons.bin', out); log['infinite_ammo'] = l
    out, _ = patch_file(os.path.join(a.jc4, 'weapons.bin'), infinite_ammo, names)
    write('Gameplay - Infinite Ammo/with JC4 Feel or FPS/dropzone/weapons.bin', out)

    # --- FPS (CoD style): camera + recoil on top of JC4 Feel's weapons/player
    cam, lc = patch_file(V('camera_settings.bin'), fps_camera(False), names)
    write('Gameplay - FPS (CoD style)/dropzone/camera_settings.bin', cam)
    w, lw = patch_file(os.path.join(a.jc4, 'weapons.bin'), cod_recoil, names)
    write('Gameplay - FPS (CoD style)/dropzone/weapons.bin', w)
    wi, _ = patch_file(tmpfile(w), infinite_ammo, names)
    write('Gameplay - FPS (CoD style)/Optional - infinite ammo version/dropzone/weapons.bin', wi)
    sh, ls_ = patch_file(V('camera_settings.bin'), fps_camera(True), names)
    write('Gameplay - FPS (CoD style)/Optional - close shoulder camera instead/dropzone/camera_settings.bin', sh)
    os.remove(os.path.join(a.root, '.tmp.bin'))
    log['fps_camera'] = lc; log['fps_recoil'] = lw; log['shoulder_camera'] = ls_
    json.dump(log, open(os.path.join(a.root, 'Gameplay - FPS (CoD style)', 'changes.json'), 'w'), indent=1, default=str)
    for k, v in log.items(): print(f'{k:16s} {len(v):4d} values changed')

if __name__ == '__main__':
    main()

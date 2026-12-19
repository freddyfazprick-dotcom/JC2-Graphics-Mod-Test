#!/usr/bin/env python3
"""
jc2_vehicles - real-world vehicle dynamics for every Just Cause 2 car, truck, motorcycle and armoured vehicle.

  python jc2_vehicles.py <dir of vanilla vehicle .ee/.eez> <out dropzone> [--names <namelist dir>] [--report out.json]

Patches each vehicle's own dynamics file (.mvdoll, inside its .ee / .eez container) in place. Recovered field names
(hash -> name, by matching candidate identifiers against the stored Jenkins hashes): TopSpeed (km/h), GearRatios,
Gears, ClutchDelay, ReverseSpeed, max_angle / max_steer_angle, TorqueFactor*, bullet_health, impact_damage_factor.
Units were checked by power balance: at JC2's vanilla top speeds, the drag force 1/2 rho Cd A v^2 times v matches the
engine's torque * rpm only if TopSpeed is km/h and torque is N*m, so real engineering data can be used directly.

What changes, per vehicle, from a real reference vehicle of the same type (manufacturer data / published tests):
  * total mass (chassis + wheels) = real kerb mass
  * drag coefficient Cd and frontal area A = real values (wind-tunnel data typical of the body type); sea-level
    air density 1.225 kg/m^3 (ISA) instead of JC2's 0.8-1.6
  * lift: road cars ~0 to slight downforce, supercars real downforce; no fictional extra gravity (JC2 adds -2 m/s^2
    "ExtraGravity" to every car so they stick to the road; real cars only have 9.81 m/s^2)
  * engine: real peak torque (N*m), the rpm of peak torque and the real redline; a real torque curve shape (petrol
    holds ~80 % of peak torque at the redline, a diesel ~70 %, at idle 55-65 %; JC2 drops to 45 %)
  * real top speed (km/h)
  * tyres: real peak tyre-road friction (road tyre ~1.0, performance ~1.15, truck ~0.8; the surface table in Real Life
    then scales it per surface); sliding friction ~80 % of peak
  * brakes: enough brake torque to reach the tyre limit (~1 g on dry asphalt) like real brakes, front-biased
  * armour: tanks, APCs and armoured transports are proof against small-arms fire as real ones are (rockets, grenades
    and explosives still work); civilian cars take twice the gunfire to disable (bullets rarely stop a real car fast)
Aircraft, helicopters and boats are left as they are: their lift / thrust model is tuned as a whole and cannot be
retuned safely without testing in the game.
"""
import os, sys, glob, json, argparse, collections, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2prop
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__))))
from jc2arc import sarc_files, sarc_write, sarc_read

TOP_SPEED = 'TopSpeed'
# kind: P = petrol, D = diesel, M = motorcycle petrol, S = superbike
# mass kg, Cd, A m^2, peak torque N*m, rpm at peak torque, redline rpm, top km/h, kind, tyre peak mu, lift coeff, armour
#   reference vehicles of the same type and era (manufacturer specifications; drag data from published wind-tunnel
#   figures for each body type: sedans 0.30-0.42, SUVs 0.37-0.45, pickups/vans 0.45-0.55, trucks/buses 0.55-0.8,
#   open buggies/ATVs/bikes with rider 0.6-0.9, tracked/armoured ~1.0)
SPEC = {
 'v001_sedan':             (1050, 0.42, 1.95,  150, 3500, 6000, 160, 'P', 1.00, -0.02, 'civ'),   # older compact sedan
 'v002_combi':             (1450, 0.33, 2.25,  220, 4000, 6500, 200, 'P', 1.00, -0.02, 'civ'),   # mid estate
 'v002_police':            (1750, 0.33, 2.30,  380, 4000, 6500, 225, 'P', 1.05, -0.05, 'civ'),   # police interceptor
 'v002_sedan':             (1400, 0.31, 2.20,  220, 4000, 6500, 205, 'P', 1.00, -0.02, 'civ'),
 'v002_sedan_taxi':        (1400, 0.31, 2.20,  220, 4000, 6500, 205, 'P', 1.00, -0.02, 'civ'),
 'v002_sport':             (1450, 0.30, 2.10,  350, 4500, 7000, 245, 'P', 1.10, -0.08, 'civ'),   # sport sedan
 'v003_cover':             (1850, 0.48, 2.90,  300, 2200, 4500, 160, 'D', 0.95, -0.02, 'civ'),   # light pickup
 'v003_hardtop':           (1900, 0.47, 2.90,  300, 2200, 4500, 160, 'D', 0.95, -0.02, 'civ'),
 'v003_tourist':           (1900, 0.48, 2.90,  300, 2200, 4500, 160, 'D', 0.95, -0.02, 'civ'),
 'v003_icecream':          (2600, 0.55, 3.60,  330, 2000, 4200, 130, 'D', 0.90, -0.02, 'civ'),   # light van
 'v003_icecreamdlc':       (2600, 0.55, 3.60,  330, 2000, 4200, 130, 'D', 0.90, -0.02, 'civ'),
 'v003_lorry':             (2600, 0.55, 3.60,  330, 2000, 4200, 130, 'D', 0.90, -0.02, 'civ'),
 'v003_work':              (2500, 0.55, 3.50,  330, 2000, 4200, 130, 'D', 0.90, -0.02, 'civ'),
 'v004_truck':             (8000, 0.70, 6.50,  750, 1500, 2800, 110, 'D', 0.80,  0.00, 'civ'),   # medium truck
 'v004_truck_garbage':    (11000, 0.80, 7.00,  900, 1400, 2600,  90, 'D', 0.80,  0.00, 'civ'),
 'v005_tuktuk':             (380, 0.65, 2.00,   20, 4500, 7500,  70, 'M', 0.90,  0.00, 'civ'),   # 200 cc auto-rickshaw
 'v006_moped':              (105, 0.80, 0.55,    4, 6500, 9000,  45, 'M', 1.00,  0.00, 'civ'),   # 50 cc moped
 'v006_vespa':              (130, 0.75, 0.60,   11, 6000, 9000,  95, 'M', 1.00,  0.00, 'civ'),   # 125 cc scooter
 'v055_vespa':              (130, 0.75, 0.60,   11, 6000, 9000,  95, 'M', 1.00,  0.00, 'civ'),
 'v007_classic_mc':         (250, 0.90, 0.65,  110, 3500, 6000, 180, 'M', 1.10,  0.00, 'civ'),   # cruiser
 'v007_heavy':              (300, 0.90, 0.70,  150, 3000, 6500, 190, 'M', 1.10,  0.00, 'civ'),   # heavy tourer
 'v007_military':          (160, 0.90, 0.60,   60, 6500, 9500, 150, 'M', 1.00,  0.00, 'mil'),   # military trail bike
 'v052_motorcross':         (110, 0.90, 0.55,   50, 7500, 11500, 140, 'M', 1.00,  0.00, 'civ'),  # 450 cc motocross
 'v052_classic':            (200, 0.90, 0.65,   70, 4500, 7000, 160, 'M', 1.05,  0.00, 'civ'),   # classic roadster bike
 'v007_sport':              (200, 0.60, 0.50,  115, 10500, 13500, 290, 'S', 1.20, -0.02, 'civ'), # 1000 cc superbike
 'v012_military_tank_small': (17500, 1.00, 6.50, 1900, 1800, 2600, 70, 'D', 0.90, 0.00, 'armour'), # light tank
 'v014_jeep':              (2450, 0.45, 3.20,  450, 1800, 4000, 175, 'D', 0.95, -0.02, 'civ'),   # large 4x4
 'v015_military_vehicle':  (2700, 0.70, 4.20,  520, 1800, 3400, 113, 'D', 0.90,  0.00, 'mil'),   # light tactical truck
 'v016_military_apc':     (14000, 1.00, 7.50, 1250, 1800, 2600,  85, 'D', 0.90,  0.00, 'armour'), # 8x8 APC
 'v017_military_jeep':     (2400, 0.55, 3.30,  420, 2000, 4500, 150, 'D', 0.90, -0.02, 'mil'),   # military light 4x4
 'v018_military_buggy':    (1300, 0.85, 2.60,  230, 4000, 6000, 130, 'P', 0.95,  0.00, 'mil'),   # fast-attack vehicle
 'v020_sugga':             (2200, 0.40, 2.80,  420, 3500, 6000, 200, 'P', 1.00, -0.03, 'civ'),   # SUV
 'v022_heavydrop_jeep':    (2700, 0.70, 4.20,  520, 1800, 3400, 113, 'D', 0.90,  0.00, 'mil'),
 'v023_customcar':         (1600, 0.38, 2.10,  550, 4000, 6500, 250, 'P', 1.05, -0.05, 'civ'),   # muscle car
 'v024_sportscar':         (1100, 0.33, 1.80,  210, 5000, 7500, 225, 'P', 1.10, -0.08, 'civ'),   # light roadster
 'v025_sportcar':          (1450, 0.31, 2.00,  470, 4500, 7500, 285, 'P', 1.15, -0.12, 'civ'),   # GT
 'v028_luxuary_sportcar':  (1600, 0.30, 2.05,  620, 5000, 8500, 315, 'P', 1.15, -0.18, 'civ'),   # V12 grand tourer
 'v030_super_sportcar':    (1600, 0.33, 2.00,  660, 5500, 8500, 330, 'P', 1.20, -0.25, 'civ'),   # supercar
 'v034_sport_buggy':        (900, 0.75, 2.00,  250, 4000, 7000, 160, 'P', 0.95,  0.00, 'civ'),   # dune buggy
 'v035_sport_custom':      (1700, 0.40, 2.20,  600, 4000, 6500, 260, 'P', 1.05, -0.05, 'civ'),   # muscle car
 'v036_city_jeep':         (1800, 0.37, 2.60,  330, 3000, 6000, 190, 'P', 1.00, -0.02, 'civ'),   # compact SUV
 'v037_sheldon_truck':    (15000, 0.80, 7.50, 2000, 1300, 2400, 100, 'D', 0.80,  0.00, 'mil'),   # 6x6 heavy truck
 'v041_tractor':           (3500, 1.00, 4.00,  550, 1500, 2400,  40, 'D', 0.70,  0.00, 'civ'),   # farm tractor
 'v044truck':             (12000, 0.75, 7.50, 1800, 1300, 2400, 105, 'D', 0.80,  0.00, 'civ'),   # heavy truck
 'v045_firetruck':        (15000, 0.80, 8.50, 1600, 1400, 2500, 110, 'D', 0.80,  0.00, 'civ'),   # fire engine
 'v046_buscoach':         (13000, 0.55, 8.00, 2000, 1200, 2300, 105, 'D', 0.80,  0.00, 'civ'),   # coach
 'v047_jeep_small':        (1100, 0.51, 2.30,  130, 4000, 6500, 140, 'P', 0.95, -0.02, 'civ'),   # small 4x4
 'v048_bus_civ':          (10000, 0.70, 7.00, 1000, 1500, 2600,  90, 'D', 0.80,  0.00, 'civ'),   # city bus
 'v050_large_super_truck': (9000, 0.70, 9.00, 2500, 1200, 2200, 110, 'D', 0.80,  0.00, 'civ'),   # semi tractor unit
 'v056_atv':                (270, 0.90, 1.10,   55, 6000, 8500, 100, 'M', 0.95,  0.00, 'civ'),   # quad bike
 'v108_armored_transport': (8000, 0.60, 6.50, 1100, 1700, 3000, 120, 'D', 0.85,  0.00, 'armour'), # armoured cash truck
 'v109_limo':              (2900, 0.34, 2.40,  460, 4000, 6000, 210, 'P', 1.00, -0.03, 'civ'),   # stretch limousine
}
CURVE = {'P': (0.65, 0.80), 'D': (0.55, 0.70), 'M': (0.60, 0.80), 'S': (0.55, 0.85)}   # torque at idle, at redline
G = 9.81

def spec_for(stem):
    s = stem.split('.', 1)[1] if '.' in stem else stem
    best = None
    for k in SPEC:
        if s == k or s.startswith(k):
            if best is None or len(k) > len(best): best = k
    return best

class Mod:
    def __init__(self, data, names):
        self.data = data; self.vals = jc2prop.parse(data, names); self.ch = {}; self.strs = {}
        self.cls = {}
        for p, t, o, v in self.vals:
            if p.endswith('/_class'): self.cls[p.rsplit('/', 1)[0]] = v
    def each(self, cls, field):
        for p, t, o, v in self.vals:
            par, f = p.rsplit('/', 1)
            if f == field and self.cls.get(par) == cls: yield p, t, v
    def set(self, p, t, v):
        self.ch[p] = int(round(v)) if t == 'int' else float(v)
    def setall(self, cls, field, v):
        for p, t, _ in self.each(cls, field): self.set(p, t, v)
    def build(self):
        out = bytearray(jc2prop.patch(self.data, self.vals, self.ch))
        for p in sorted(self.strs, key=lambda p: -[o for q, t, o, v in self.vals if q == p][0]):
            o = [o for q, t, o, v in self.vals if q == p][0]; ln = struct.unpack_from('<H', out, o - 2)[0]
            nul = ln > 0 and out[o + ln - 1] == 0; raw = self.strs[p].encode('ascii') + (b'\0' if nul else b'')
            out[o - 2:o + ln] = struct.pack('<H', len(raw)) + raw
        return bytes(out)

KEEP_GRIP = False
REAL_HANDLING = False
TEX = {}   # remastered textures to bake into the containers (name -> path)

def texture_for(name, d):
    """the pack's remastered texture, only when it is the same texture: same format (alpha kept), same aspect"""
    p = TEX.get(os.path.basename(name).lower())
    if not p: return None
    r = open(p, 'rb').read()
    if r[:4] != b'DDS ' or r[84:88] != d[84:88]: return None
    h0, w0 = struct.unpack_from('<II', d, 12); h1, w1 = struct.unpack_from('<II', r, 12)
    if h1 * w0 != w1 * h0 or h1 < h0: return None
    if (struct.unpack_from('<I', d, 28)[0] > 1) != (struct.unpack_from('<I', r, 28)[0] > 1): return None
    return r

def patch_mvdoll(data, names, sp, log):
    mass, cd, area, tq, rpm_pk, redline, top, kind, mu, lift, armour = sp
    m = Mod(data, names); before = {}
    if REAL_HANDLING:   # experimental real-world dynamics (off by default: JC2 tunes tyres and suspension around its own physics)
        # wheel masses: total vehicle mass = chassis + wheels
        wheels = [v for _, _, v in m.each('CWheelModule', 'mass')]
        nw = [v for p, t, o, v in m.vals if p.endswith('/nof_wheels')]
        n_wheels = max(nw) if nw else len(wheels)
        wmass = (sum(wheels) / len(wheels)) * n_wheels if wheels else 0
        chassis = max(mass - wmass, mass * 0.5)
        for p, t, v in m.each('CCarPhysicalBaseModule', 'ChassiMass'): before['ChassiMass'] = v; m.set(p, t, chassis)
        m.setall('CCarPhysicalBaseModule', 'DragCoefficent', cd)
        m.setall('CCarPhysicalBaseModule', 'FrontalArea', area)
        m.setall('CCarPhysicalBaseModule', 'LiftCoefficent', lift)
        m.setall('CCarGlobalModule', 'AirDensity', 1.225)
        m.setall('CCarGlobalModule', 'ExtraGravity', 0.0)
        t0, t1 = CURVE[kind]
        for p, t, v in m.each('CCarEngineModule', 'torque_opt'): before['torque'] = v; m.set(p, t, tq)
        m.setall('CCarEngineModule', 'rpm_opt', rpm_pk)
        for p, t, v in m.each('CCarEngineModule', 'rpm_max'): before['redline'] = v; m.set(p, t, redline)
        m.setall('CCarEngineModule', 'torque_min', t0)
        m.setall('CCarEngineModule', 'torque_max', t1)
        for p, t, v in m.each('CCarEngineModule', 'rpm_min'):                  # idle must stay well below peak torque
            if v > rpm_pk * 0.6: m.set(p, t, rpm_pk * 0.5)
        for p, t, v in m.each('CCarTransmissionModule', '#dd70f454'): before['top'] = v; m.set(p, t, top)
        # tyres: real peak friction, sliding ~80 % of peak
        for p, t, v in m.each('CWheelModule', 'max_friction'):
            before['mu'] = v
            if not KEEP_GRIP: m.set(p, t, mu)
        if not KEEP_GRIP: m.setall('CWheelModule', 'friction', mu * 0.8)
        # brakes: reach the tyre limit (front axle ~65 % of braking), like real brakes
        radii = [v for _, _, v in m.each('CWheelModule', 'radius') if v > 0.1]
        r = sum(radii) / len(radii) if radii else 0.35
        brakes = [(p, t, v) for p, t, v in m.each('CBrakeModule', 'max_brake_torque') if v > 0]
        if brakes:
            need = mu * mass * G * r * 1.15 / max(len(brakes), 1) * 1.3        # per braked wheel incl. front bias headroom
            for p, t, v in brakes:
                if v < need: m.set(p, t, need)
    # armour
    if armour == 'armour':
        for p, t, v in m.each('CVehicleDamageModule', 'bullet_armor'): m.set(p, t, max(v * 20, 1000))
    elif armour == 'civ':
        for p, t, v in m.each('CVehicleDamageModule', 'bullet_armor'): m.set(p, t, v * 2)
    elif armour == 'mil':
        for p, t, v in m.each('CVehicleDamageModule', 'bullet_armor'): m.set(p, t, v * 3)
    out = m.build()
    chk = {p: v for p, t, o, v in jc2prop.parse(out, names)}
    for p, v in m.ch.items():
        assert abs(chk[p] - v) <= 1e-3 * max(1, abs(v)), (p, chk[p], v)
    if not REAL_HANDLING: log.update({'handling': 'JC2 (unchanged)', 'armour': armour, 'fields_changed': len(m.ch)}); return out
    log.update({'before': before, 'after': dict(mass=mass, chassis=round(chassis), Cd=cd, A=area, torque=tq,
                                                   redline=redline, top_kmh=top, tyre_mu=mu, lift=lift, armour=armour),
                'fields_changed': len(m.ch)})
    return out

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('out'); ap.add_argument('--names'); ap.add_argument('--report'); ap.add_argument('--keep-grip', action='store_true'); ap.add_argument('--real-handling', action='store_true'); ap.add_argument('--textures', help='pack root: bake its remastered textures in')
    a = ap.parse_args()
    global KEEP_GRIP, REAL_HANDLING; KEEP_GRIP = a.keep_grip; REAL_HANDLING = a.real_handling
    if a.textures:
        for r in sorted(glob.glob(os.path.join(a.textures, '*', 'dropzone'))):
            if 'HUD' in r: continue
            for f in os.listdir(r):
                if f.lower().endswith('.dds'): TEX.setdefault(f.lower(), os.path.join(r, f))
    names = jc2prop.load_names(a.names); os.makedirs(a.out, exist_ok=True)
    report = {}; skipped = []
    for p in sorted(glob.glob(os.path.join(a.src, '*.ee')) + glob.glob(os.path.join(a.src, '*.eez'))):
        base = os.path.basename(p); stem = base.rsplit('.', 1)[0]
        if not stem.startswith('lave.'): continue
        k = spec_for(stem)
        if not k: skipped.append(base); continue
        raw = open(p, 'rb').read()
        _, entries, compressed, ver = sarc_read(raw)
        files, _, _ = sarc_files(raw)
        new = []; log = {'spec': k}
        for n, d in files:
            if n.endswith('.mvdoll'): d = patch_mvdoll(d, names, SPEC[k], log)
            elif d[:4] == b'DDS ' and TEX:
                r = texture_for(n, d)
                if r: d = r; log['textures'] = log.get('textures', 0) + 1
            new.append((n, d))
        blob = sarc_write(new, compressed, ver)
        # round trip: identical files except the dynamics file
        back, _, _ = sarc_files(blob)
        assert [n for n, _ in back] == [n for n, _ in files]
        assert all(b == d for (n, b), (_, d) in zip(back, new))
        open(os.path.join(a.out, base), 'wb').write(blob)
        report[base] = log
    if a.report: json.dump(report, open(a.report, 'w'), indent=1)
    print('vehicles patched:', len(report), ' no spec (left vanilla):', skipped)

if __name__ == '__main__':
    main()

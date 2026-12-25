#!/usr/bin/env python3
"""
jc2_makeclips - the mod's own movement and close-combat clips for Just Cause 2.

  python3 jc2_makeclips.py <game clips folder> <biped.bsk> <CMU BVH folder> <output folder>

Crouch-walking comes from motion capture (CMU library), everything else is posed here with a small rig: hips, chest, head,
hands and feet get key positions, arms and legs are solved from them. The game's clips only lend their file layout, so
the output contains parts of the game and is never published.
Coordinates for the poses: (left, up, forward) in metres, angles in degrees; Rico's own space is x = -left, z = -forward.
"""
import os, sys, numpy as np
from jc2anim import qmul, qrot, qinv, read_clip, write_clip, read_skeleton
import jc2_retarget as T

I4 = np.array([0., 0, 0, 1])
def v(p): p = np.asarray(p, float); return np.stack([-p[..., 0], p[..., 1], -p[..., 2]], -1)
def turn(yaw=0, pitch=0, roll=0):
    """yaw: to the left, pitch: leaning forward, roll: to the left."""
    r = np.radians
    return qmul(qmul(T.quat([0, 1, 0], r(yaw)), T.quat([1, 0, 0], -r(pitch))), T.quat([0, 0, 1], r(roll)))
def frame(d, p):
    """Rotation matrix whose first column is d and whose second lies towards p."""
    a = T.norm(d); b = p - (p * a).sum(-1, keepdims=True) * a; b = T.norm(b); return np.stack([a, b, np.cross(a, b)], -1)
def from_matrix(M):
    q = np.empty(M.shape[:-2] + (4,)); m = M.reshape(-1, 3, 3); o = q.reshape(-1, 4)
    for i, a in enumerate(m):
        t = np.trace(a)
        if t > 0: s = np.sqrt(t + 1) * 2; o[i] = [(a[2, 1] - a[1, 2]) / s, (a[0, 2] - a[2, 0]) / s, (a[1, 0] - a[0, 1]) / s, s / 4]
        else:
            k = int(np.argmax(np.diag(a))); j, l = (k + 1) % 3, (k + 2) % 3; s = np.sqrt(max(1 + a[k, k] - a[j, j] - a[l, l], 1e-9)) * 2
            o[i, k] = s / 4; o[i, j] = (a[j, k] + a[k, j]) / s; o[i, l] = (a[l, k] + a[k, l]) / s; o[i, 3] = (a[l, j] - a[j, l]) / s
    return o.reshape(q.shape)

LIMB = {'Arm': ('Arm', 'ForeArm', 'Hand'), 'Leg': ('UpLeg', 'Leg', 'Foot')}
def limb(m, sk, side, kind, target, pole):
    """Solves an arm or leg: the end joint reaches target, the elbow or knee points towards pole (world directions)."""
    A, B, C = (side + x for x in LIMB[kind]); P, R = T.fk(m, sk); R0 = T.rest_world(sk); ix = sk.bones.index
    d1, d2 = R0[ix(B)] - R0[ix(A)], R0[ix(C)] - R0[ix(B)]; l1, l2 = np.linalg.norm(d1), np.linalg.norm(d2)
    p0 = np.array([0., 0, -1]) if kind == 'Leg' else np.array([0., 0, 1])
    t = target - P[A]; dist = np.clip(np.linalg.norm(t, axis=1), 0.1, (l1 + l2) * 0.998); u = T.norm(t)
    pole = np.broadcast_to(pole, t.shape); w = T.norm(pole - (pole * u).sum(1, keepdims=True) * u)
    x = (l1 ** 2 - l2 ** 2 + dist ** 2) / (2 * dist); y = np.sqrt(np.maximum(l1 ** 2 - x ** 2, 0)); mid = u * x[:, None] + w * y[:, None]
    for bone, d0, d in ((A, d1, mid), (B, d2, u * dist[:, None] - mid)):
        m.rot[bone] = T.norm(from_matrix(frame(d, w) @ frame(d0, p0).T))

KEYS = dict(hips=(0, .93, 0), yaw=0., pitch=0., roll=0., cyaw=0., cpitch=0., croll=0., hyaw=0., hpitch=0.,
            fl=(.11, .10, 0), fr=(-.11, .10, 0), fly=8., fry=-8., flp=0., frp=0., kl=(.15, 0, 1), kr=(-.15, 0, 1),
            hl=(.24, .92, .06), hr=(-.24, .92, .06), el=(.5, -.2, -1), er=(-.5, -.2, -1), hlr=0., hrr=0.)
def rig(sk, keys, seconds, smooth=True):
    """keys: [(time 0-1, {what changes})]. Everything not named keeps its last value."""
    n = round(seconds * 30) + 1; cur = {k: np.asarray(x, float) for k, x in KEYS.items()}; ts = []; vals = []
    for t, d in keys: cur = {**cur, **{k: np.asarray(x, float) for k, x in d.items()}}; ts.append(t); vals.append(cur)
    at = np.linspace(0, 1, n); K = {}
    for k in KEYS:
        a = np.stack([x[k] for x in vals]); out = np.zeros((n,) + a.shape[1:])
        for i, t in enumerate(at):
            j = min(max(np.searchsorted(ts, t, 'right') - 1, 0), len(ts) - 1); e = min(j + 1, len(ts) - 1); f = 0 if e == j else (t - ts[j]) / (ts[e] - ts[j])
            if smooth: f = f * f * (3 - 2 * f)
            out[i] = a[j] + (a[e] - a[j]) * f
        K[k] = out
    m = T.Move(); m.dt = 1 / 30; m.hips = v(K['hips']); m.rot = {}; one = np.tile(I4, (n, 1))
    H = turn(K['yaw'], K['pitch'], K['roll']); Ch = qmul(H, turn(K['cyaw'], K['cpitch'], K['croll'])); Hd = turn(K['yaw'] + K['cyaw'] * .5 + K['hyaw'], K['hpitch'])
    m.rot['Hips'] = H; m.rot['Spine'] = T.norm(T.slerp(H, Ch, .5)); m.rot['Spine1'] = Ch; m.rot['Neck'] = T.norm(T.slerp(Ch, Hd, .4)); m.rot['Head'] = Hd
    for s, S, sgn in (('l', 'Left', 1), ('r', 'Right', -1)):
        m.rot[S + 'Shoulder'] = Ch.copy()
        for b in ('Arm', 'ForeArm', 'Hand', 'UpLeg', 'Leg', 'Foot', 'ToeBase'): m.rot[S + b] = one.copy()
    for s, S in (('l', 'Left'), ('r', 'Right')):
        limb(m, sk, S, 'Leg', v(K['f' + s] - [0, .035, 0]), v(K['k' + s])); limb(m, sk, S, 'Arm', v(K['h' + s]), v(K['e' + s]))
        m.rot[S + 'Foot'] = turn(K['f' + s + 'y'], K['f' + s + 'p']); m.rot[S + 'ToeBase'] = turn(K['f' + s + 'y'], np.where(K['f' + s + 'p'] > 90, K['f' + s + 'p'], np.minimum(K['f' + s + 'p'], 25) * .4))
        sg = 1 if s == 'l' else -1
        m.rot[S + 'Hand'] = qmul(m.rot[S + 'ForeArm'], T.quat([1, 0, 0], np.radians(K['h' + s + 'r']) * sg))
    return m

def resample(m, n):
    """The same movement in n frames (linear in time)."""
    k = len(m.hips); x = np.linspace(0, k - 1, n); a = np.minimum(x.astype(int), k - 2); f = (x - a)[:, None]; o = T.Move(); o.dt = m.dt
    o.hips = m.hips[a] * (1 - f) + m.hips[a + 1] * f; o.rot = {b: T.norm(T.slerp(r[a], r[a + 1], f)) for b, r in m.rot.items()}; return o
def repeat(m, k):
    o = T.Move(); o.dt = m.dt; c = lambda a: np.concatenate([a[:-1]] * k + [a[-1:]]); o.hips = c(m.hips); o.rot = {b: c(r) for b, r in m.rot.items()}; return o
def shift(m, k):
    o = T.Move(); o.dt = m.dt; c = lambda a: np.concatenate([a[:-1]] * 2)[k:k + len(a)] if k else a
    o.hips = c(m.hips); o.rot = {b: c(r) for b, r in m.rot.items()}
    return o

class Maker:
    def __init__(self, clips, bsk, mocap, out):
        self.clips, self.mocap, self.out = clips, mocap, out; self.sk = read_skeleton(open(bsk, 'rb').read()); self.made = {}; os.makedirs(out, exist_ok=True)
    def raw(self, name): return open(os.path.join(self.clips, name + '.ban'), 'rb').read()
    def save(self, name, m, travel=0.0, seconds=None, like='run_fwd', left=0.0):
        """travel, left: metres forward and to the left over the whole clip, or one number per frame."""
        t = self.raw(like); c = read_clip(t); rot, pos = T.tracks(m, c, self.sk); n = len(m.hips); mo = np.zeros((n, 4)); tr = np.linspace(0, 1, n)
        mo[:, 2] = -np.asarray(travel) if np.ndim(travel) else -travel * tr
        mo[:, 0] = -np.asarray(left) if np.ndim(left) else -left * tr
        b = write_clip(t, rot, pos, mo, seconds or (n - 1) / 30); open(os.path.join(self.out, name + '.ban'), 'wb').write(b); self.made[name] = read_clip(b)

    def walk(self):
        """One crouched step cycle walked on the spot, and how far it travels. Feet on the ground, facing forward."""
        sk = self.sk; m = T.retarget(T.Bvh(os.path.join(self.mocap, '136_09.bvh')), sk, 450, 1130); T.rotate_y(m, -np.median(T.heading(m)))
        _, s, e = T.loop(m, sk, 24, 45); c = T.cut(m, s, e); d = c.hips[-1] - c.hips[0]; w = np.linspace(0, 1, len(c.hips))[:, None]
        c.hips[:, [0, 2]] -= c.hips[0, [0, 2]] + d[[0, 2]] * w; c.hips[:, 0] -= c.hips[:, 0].mean(); T.close(c)
        P, _ = T.fk(c, sk); low = np.minimum(P['LeftToeBase'][:, 1], P['RightToeBase'][:, 1]); c.hips[:, 1] -= np.median(low) - 0.02
        toe = np.argmin(P['LeftToeBase'][:-1, 2]); return shift(c, int(toe + round(.08 * (len(w) - 1))) % (len(w) - 1)), -d[2]

    def gait(self, c, travel, stride, down=0., yaw=0., chest=None, head=None, lean=0., cycles=1, bend=0., width=.09):
        """A variation of the crouched walk: longer steps, lower, body turned away from the direction of travel, leaning."""
        sk = self.sk; P, R = T.fk(c, sk); o = T.Move(); o.dt = c.dt; o.rot = {k: r.copy() for k, r in c.rot.items()}; o.hips = c.hips.copy(); o.hips[:, 1] -= down
        chest = yaw if chest is None else chest; head = chest if head is None else head
        T_ = lambda a: T.quat([0, 1, 0], np.radians(a))
        for b in o.rot:
            a = head if b == 'Head' else (chest + head) / 2 if b == 'Neck' else chest if b == 'Spine1' or any(x in b for x in ('Shoulder', 'Arm', 'Hand')) else (yaw + chest) / 2 if b == 'Spine' else yaw
            o.rot[b] = qmul(T_(a), o.rot[b])
        if bend:
            q = turn(0, bend)
            for b in ('Spine', 'Spine1', 'LeftShoulder', 'RightShoulder'): o.rot[b] = qmul(qmul(T_(chest), q), qmul(T_(-chest), o.rot[b]))
        if lean:
            q = T.quat([0, 0, 1], np.radians(lean))
            for b in ('Hips', 'Spine', 'Spine1', 'LeftShoulder', 'RightShoulder', 'Neck'): o.rot[b] = qmul(q, o.rot[b])
        for S, sg in (('Left', -1), ('Right', 1)):
            f = P[S + 'Foot'].copy(); f[:, 2] = c.hips[:, 2].mean() + (f[:, 2] - c.hips[:, 2].mean()) * stride
            if yaw: f[:, 0] = f[:, 0] * .3 + sg * width * (np.cos(np.radians(yaw)) if abs(yaw) < 60 else (-1 if yaw < 0 else 1) * -sg * (.9 if S == 'Left' else -.9))
            k = np.radians(yaw * .75); limb(o, sk, S, 'Leg', f, np.array([-np.sin(k) + sg * .12, 0, -np.cos(k)]))
            o.rot[S + 'Foot'] = qmul(T_(yaw * .75), R[S + 'Foot']); o.rot[S + 'ToeBase'] = qmul(T_(yaw * .75), R[S + 'ToeBase'])
        n = 36 // cycles + 1; o = repeat(resample(o, n), cycles); return o, travel * stride * cycles

    def crouch(self):
        c, tr = self.walk(); g = lambda **k: self.gait(c, tr, **k)
        S = dict(wk_fwd=dict(stride=.70), run_fwd=dict(stride=1.25, bend=4), run_lean_lft=dict(stride=1.25, bend=4, lean=9, chest=12, head=20),
                 run_lean_rgt=dict(stride=1.25, bend=4, lean=-9, chest=-12, head=-20), run_fwd_up=dict(stride=1.15, bend=16, down=.05),
                 run_fwd_down=dict(stride=1.15, bend=-8, down=.06), dash_fwd=dict(stride=1.35, bend=12))
        for k, a in S.items(): m, t = g(**a); self.save('jm_cr_' + k, m, t)
        turns = dict(run_rgt=(42, 58, 81), runstrafe_rgt=(84, 114, 162), wk_rgt=(44, 41, 45), wkstrafe_rgt=(102, 134, 92))      # hips, chest and head against the way he goes
        for k, a in turns.items():
            for sg in (1, -1): m, t = g(stride=1.15 if k[0] == 'r' else .70, yaw=sg * a[0], chest=sg * a[1], head=sg * a[2]); self.save('jm_cr_' + (k if sg > 0 else k.replace('rgt', 'lft')), m, t)

    def prone(self):
        sk = self.sk; flat = dict(hips=(0, .15, -.25), pitch=86, cpitch=-14, hpitch=8, fl=(.17, .07, -1.12), fr=(-.17, .07, -1.12), flp=165, frp=165, kl=(1, .1, .1), kr=(-1, .1, .1),
                                  hl=(.20, .05, .42), hr=(-.20, .05, .42), el=(1, -.6, 0), er=(-1, -.6, 0))
        self.save('jm_prone_idle', rig(sk, [(0, flat), (.5, dict(hips=(0, .155, -.25), cpitch=-15.5, hpitch=6)), (1, flat)], 3.0), like='cr_idle')
        def crawl(turn_=0, k=1.0, lift=0):
            a = dict(fl=(.34, .07, -.78), hr=(-.21, .05, .62), hl=(.22, .05, .26), fr=(-.17, .07, -1.14), roll=6, yaw=5 + turn_, cyaw=-9 + turn_, hips=(.02, .165 + lift, -.25))
            b = dict(fr=(-.34, .07, -.78), hl=(.21, .05, .62), hr=(-.22, .05, .26), fl=(.17, .07, -1.14), roll=-6, yaw=-5 + turn_, cyaw=9 + turn_, hips=(-.02, .165 + lift, -.25))
            up_r = dict(hr=(-.24, .14, .46), fl=(.26, .10, -.98)); up_l = dict(hl=(.24, .14, .46), fr=(-.26, .10, -.98))
            return rig(sk, [(0, {**flat, **a}), (.25, {**up_l, 'roll': 0, 'yaw': turn_, 'cyaw': turn_}), (.5, b), (.75, {**up_r, 'roll': 0, 'yaw': turn_, 'cyaw': turn_}), (1, a)], 1.2)
        for n, a, tr in (('wk_fwd', {}, .50), ('run_fwd', {}, .80), ('run_lean_lft', dict(turn_=10), .80), ('run_lean_rgt', dict(turn_=-10), .80), ('run_fwd_up', dict(lift=.03), .7), ('run_fwd_down', {}, .8), ('dash_fwd', dict(lift=.02), 1.0)):
            self.save('jm_prone_' + n, crawl(**a), tr)
        self.flat = flat
        kneel = dict(hips=(0, .45, 0), pitch=20, cpitch=8, hpitch=5, yaw=0, fl=(.13, .10, .22), fr=(-.13, .14, -.30), frp=55, hl=(.22, .55, .30), hr=(-.22, .55, .28), kl=(.3, .2, 1), kr=(-.2, -.2, 1))
        hands = dict(hips=(0, .40, -.16), pitch=62, cpitch=0, hpitch=20, hl=(.22, .06, .45), hr=(-.22, .06, .45), fl=(.17, .10, -.55), fr=(-.17, .10, -.75), flp=70, frp=75, kl=(.5, -.4, .6), kr=(-.5, -.4, .6), el=(1, 0, -.6), er=(-1, 0, -.6))
        self.save('jm_prone_down', rig(sk, [(0, kneel), (.5, hands), (1, flat)], .6), like='crouch_dn')
        self.save('jm_prone_up', rig(sk, [(0, flat), (.5, hands), (1, kneel)], .6), like='crouch_dn')

    def dive(self):
        """A leap forward that ends lying down, and rolling over to either side."""
        sk, flat = self.sk, self.flat; ease = lambda x: x * x * (3 - 2 * x)
        m = rig(sk, [(0, dict(hips=(0, .84, 0), pitch=24, cpitch=8, hpitch=0, fl=(.11, .10, .34), fr=(-.11, .16, -.36), frp=45, hl=(.26, 1.02, .30), hr=(-.26, 1.0, .10))),
                     (.18, dict(hips=(0, .80, .08), pitch=52, cpitch=0, hpitch=4, fl=(.12, .12, -.42), flp=55, fr=(-.13, .36, -.66), frp=95, hl=(.22, 1.12, .78), hr=(-.22, 1.10, .74), kl=(.3, -.3, 1), kr=(-.3, -.6, 1), el=(1, -.4, 0), er=(-1, -.4, 0))),
                     (.42, dict(hips=(0, .64, 0), pitch=82, cpitch=-8, hpitch=6, fl=(.13, .56, -.92), flp=140, fr=(-.13, .66, -.90), frp=145, hl=(.21, .56, .82), hr=(-.21, .56, .82))),
                     (.62, dict(hips=(0, .40, -.10), pitch=94, cpitch=-14, hpitch=4, fl=(.15, .62, -.98), fr=(-.15, .66, -.96), hl=(.23, .07, .62), hr=(-.23, .07, .62))),
                     (.80, dict(hips=(0, .17, -.22), pitch=88, cpitch=-16, hpitch=2, fl=(.17, .30, -1.08), fr=(-.17, .34, -1.06), flp=160, frp=160, hl=(.22, .05, .48), hr=(-.22, .05, .48))), (1, flat)], .9, smooth=False)
        n = len(m.hips); speed = np.interp(np.linspace(0, 1, n), [0, .5, .68, .85, 1], [4.6, 4.6, 2.4, .5, 0]); way = np.concatenate([[0], np.cumsum((speed[1:] + speed[:-1]) / 2 / 30)]); self.save('jm_dive', m, way, like='crouch_dn')
        tuck = dict(hips=(0, .16, -.25), cpitch=-4, hpitch=30, hl=(.10, .14, .16), hr=(-.10, .14, .16), el=(1, 0, -.4), er=(-1, 0, -.4), fl=(.07, .10, -1.16), fr=(-.07, .10, -1.16), kl=(.2, -1, .1), kr=(-.2, -1, .1))
        for side, sg in (('left', 1), ('right', -1)):
            m = rig(sk, [(0, flat), (.22, tuck), (.78, {}), (1, flat)], .85); n = len(m.hips); at = np.linspace(0, 1, n); f = ease(np.clip((at - .06) / .86, 0, 1)); q = T.quat([0, 0, 1], 2 * np.pi * f * sg); up = .16 + .05 * np.sin(np.pi * np.clip(f, 0, 1)) + .03 * np.abs(np.sin(2 * np.pi * f))
            c = np.stack([np.zeros(n), np.full(n, .16), np.zeros(n)], 1); m.hips = qrot(q, m.hips - c) + np.stack([np.zeros(n), up, np.zeros(n)], 1)
            for b in m.rot: m.rot[b] = T.norm(qmul(q, m.rot[b]))
            self.save('jm_roll_' + side, m, left=1.15 * f * sg, like='crouch_dn')

    def carry(self):
        """A man over the left shoulder: his legs hang down in front, the left arm holds them."""
        sk = self.sk; C = dict(hips=(-.03, .89, -.02), pitch=7, cpitch=5, croll=-5, hpitch=2, hyaw=-5, fl=(.13, .10, .10), fr=(-.14, .10, -.10), hl=(.15, 1.16, .30), el=(1, -.9, .1), hr=(-.30, .95, .10), er=(-.5, -.2, -1))
        self.save('jm_carry_idle', rig(sk, [(0, C), (.5, dict(hips=(-.03, .882, -.02), cpitch=6.5)), (1, C)], 2.0), like='cr_idle')
        def steps(s, lean, down=0.):
            y = .87 - down; a = dict(fl=(.11, .10, s), flp=-8, fr=(-.12, .13, -s), frp=35, hips=(-.02, y - .02, -.02), hr=(-.30, .97, .24), yaw=lean - 4); b = dict(fr=(-.12, .10, s), frp=-8, fl=(.11, .13, -s), flp=35, hips=(-.05, y - .02, -.02), hr=(-.31, .97, -.06), yaw=lean + 4)
            return rig(sk, [(0, {**C, **a}), (.25, dict(fl=(.11, .10, 0), flp=0, fr=(-.12, .20, .04), frp=25, hips=(0, y + .015, -.02), yaw=lean)), (.5, b), (.75, dict(fr=(-.12, .10, 0), frp=0, fl=(.11, .20, .04), flp=25, hips=(-.06, y + .015, -.02), yaw=lean)), (1, a)], 1.0, smooth=False)
        for n, s, lean, down in (('wk_fwd', .24, 0, 0), ('run_fwd', .38, 0, .01), ('run_lean_lft', .38, 8, .01), ('run_lean_rgt', .38, -8, .01), ('run_fwd_up', .34, 0, .03), ('run_fwd_down', .32, 0, .03), ('dash_fwd', .42, 0, .03)): self.save('jm_carry_' + n, steps(s, lean, down), 4 * s)
        # he is placed cqc::HELD_AT (0.42 m) ahead of the one who carries him and faces the same way
        L = dict(hips=(.17, 1.60, -.40), yaw=180, pitch=112, cpitch=26, hpitch=165, hyaw=8, fl=(.10, .82, -.05), fr=(.25, .80, -.03), fly=180, fry=180, flp=50, frp=55, kl=(0, .3, 1), kr=(0, .3, 1), hl=(.06, .72, -.78), hr=(.30, .70, -.80), el=(-.4, 0, -1), er=(.4, 0, -1))
        self.save('jm_carried', rig(sk, [(0, L), (.5, dict(hips=(.17, 1.592, -.40), hl=(.07, .71, -.76), hr=(.29, .69, -.82), hyaw=-6, fl=(.10, .81, -.03), fr=(.25, .79, -.05))), (1, L)], 1.0), like='cr_idle')

    def climb(self):
        """Over a wall, onto it, up to an edge and along it. No clip travels: JC2Mod draws the path (climb.rs, way()).
        Heights and distances of the hands follow from that path: the edge is where the hands are."""
        sk = self.sk; run = dict(hips=(0, .90, 0), pitch=8, fl=(.11, .10, .24), fr=(-.11, .16, -.30), frp=35, hl=(.24, 1.00, -.10), hr=(-.24, 1.10, .28)); one = 'crouch_dn'
        stand = dict(hips=(0, .90, 0), yaw=0, pitch=4, roll=0, cpitch=2, croll=0, hpitch=0, fl=(.12, .10, .06), flp=0, fr=(-.12, .10, -.10), frp=5, kl=(.15, 0, 1), kr=(-.15, 0, 1), hl=(.25, .94, .10), hr=(-.25, .94, .08), el=(.5, -.2, -1), er=(-.5, -.2, -1))
        def hands(up, ahead, w=.22): return dict(hl=(w, up, ahead), hr=(-w, up, ahead))
        up = dict(hips=(0, .74, .02), pitch=38, cpitch=6, hpitch=5, fr=(-.14, .26, .20), frp=0, kr=(-.35, .3, 1), fl=(.12, .16, -.36), flp=55, **hands(.30, .42, .26))        # one foot on top, the other follows
        self.save('jm_vault', rig(sk, [(0, run), (.30, dict(hips=(0, .84, .02), pitch=26, cpitch=6, fl=(.11, .13, -.28), flp=50, fr=(-.15, .42, .22), frp=0, hl=(.24, .65, .44), hr=(-.27, 1.06, .34))),
                                       (.55, dict(hips=(-.05, .93, -.02), pitch=44, roll=-14, cpitch=0, fl=(-.02, .66, -.34), flp=50, fr=(-.24, .64, .14), frp=10, hl=(.25, .46, -.06), hr=(-.34, 1.12, .30))),
                                       (.78, dict(hips=(-.02, .94, 0), pitch=18, roll=-4, fl=(.08, .46, -.08), flp=25, fr=(-.13, .24, .34), frp=-10, hl=(.30, .92, -.26), hr=(-.32, 1.10, .20))), (1, dict(hips=(0, .84, 0), pitch=12, roll=0, fl=(.11, .15, -.24), flp=35, fr=(-.12, .10, .20), frp=0, hl=(.27, .98, .14), hr=(-.27, 1.0, .02)))], .75), like=one)
        self.save('jm_mount', rig(sk, [(0, run), (.35, dict(hips=(0, .88, .0), pitch=30, cpitch=6, fl=(.11, .16, -.26), flp=50, fr=(-.16, .46, .20), frp=0, kr=(-.35, .3, 1), **hands(.72, .42))), (.70, up), (1, stand)], .80), like=one)
        press = dict(hips=(0, .92, -.06), pitch=24, cpitch=8, hpitch=0, fl=(.12, .12, .10), flp=35, fr=(-.17, .46, .17), frp=20, kr=(-.5, .4, 1), el=(.8, .2, -1), er=(-.8, .2, -1))
        self.save('jm_climb', rig(sk, [(0, {**run, 'hips': (0, .80, 0), 'pitch': 14}), (.20, dict(hips=(0, .97, -.02), pitch=4, cpitch=0, hpitch=-16, fl=(.12, .13, .02), flp=45, fr=(-.13, .30, .20), frp=20, **hands(1.47, .42))), (.60, {**press, **hands(.82, .38)}), (.82, up), (1, stand)], 1.0), like=one)
        hang = dict(hips=(0, 1.00, .02), pitch=-2, cpitch=0, hpitch=-14, fl=(.12, .24, .12), flp=40, kl=(.3, .1, 1), fr=(-.12, .19, .08), frp=45, kr=(-.3, .1, 1), el=(.7, -.5, .2), er=(-.7, -.5, .2), **hands(2.02, .39))
        self.save('jm_reach', rig(sk, [(0, {**run, 'hips': (0, .76, 0), 'pitch': 14, 'fr': (-.11, .10, -.12)}), (.45, dict(hips=(0, .97, 0), pitch=0, cpitch=0, hpitch=-20, fl=(.11, .14, -.02), flp=55, fr=(-.12, .18, -.06), frp=55, hl=(.22, 1.86, .28), hr=(-.22, 1.86, .28), el=(.7, -.2, -.3), er=(-.7, -.2, -.3))), (1, hang)], .40), like=one)
        self.save('jm_hang', rig(sk, [(0, hang), (.5, dict(hips=(0, .988, .015), hpitch=-11, fl=(.12, .225, .10), fr=(-.12, .18, .095))), (1, hang)], 2.4), like='cr_idle')
        for side, sg in (('left', 1), ('right', -1)):            # hand over hand, 0.65 m a second as in climb.rs
            r = .16; a, b = ('l', 'r') if sg > 0 else ('r', 'l'); x = lambda h, d: ((.22 if h == 'l' else -.22) + sg * d, 2.02, .39); lift = lambda h, d: ((.22 if h == 'l' else -.22) + sg * d, 2.09, .34)
            leg = lambda d, z: dict(fl=(.12 - sg * d, .22, z), fr=(-.12 - sg * d, .20, z))
            k = [(0, {**hang, 'h' + a: x(a, r), 'h' + b: x(b, -r), 'roll': -3 * sg, **leg(.06, .10)}), (.25, {'h' + a: x(a, 0), 'h' + b: lift(b, 0), 'roll': 0, **leg(.0, .12)}), (.5, {'h' + a: x(a, -r), 'h' + b: x(b, r), 'roll': 3 * sg, **leg(.03, .08)}), (.75, {'h' + a: lift(a, 0), 'h' + b: x(b, 0), 'roll': 0, **leg(.08, .12)})]
            self.save('jm_hang_' + side, rig(sk, k + [(1, k[0][1])], 1.0, smooth=False), like='cr_idle')
        self.save('jm_pull', rig(sk, [(0, hang), (.12, dict(hips=(0, .985, .0), fl=(.12, .20, .16), fr=(-.13, .34, .20), frp=25)), (.55, {**press, 'hips': (0, .96, -.06), **hands(1.07, .39)}), (.82, {**up, **hands(.32, .42, .26)}), (1, stand)], 1.2), like=one)

    HOLD = dict(hips=(0, .86, -.03), pitch=4, cpitch=6, cyaw=-10, hpitch=4, hyaw=-6, fl=(.14, .10, .16), fr=(-.17, .10, -.24), fry=-28, frp=8, kl=(.2, 0, 1), kr=(-.5, 0, 1),
                hl=(-.13, 1.36, .30), el=(.9, -.25, .45), hr=(-.20, 1.10, .26), er=(-.8, -.5, -.6), hlr=60)
    HELD = dict(hips=(0, .84, .02), pitch=-7, cpitch=-5, hpitch=-14, fl=(.13, .10, .14), fr=(-.13, .10, .04), kl=(.2, 0, 1), kr=(-.2, 0, 1),
                hl=(.05, 1.35, .17), hr=(-.10, 1.33, .17), el=(1, -.8, .2), er=(-1, -.8, .2))
    def cqc(self):
        sk = self.sk; ready = dict(hips=(0, .87, 0), pitch=6, cpitch=10, yaw=-18, cyaw=-6, hyaw=18, fl=(.13, .10, .18), fr=(-.15, .10, -.20), fry=-35, hl=(.13, 1.30, .30), hr=(-.14, 1.24, .20), el=(.6, -1, 0), er=(-.6, -1, 0)); H, V = self.HOLD, self.HELD
        # strikes: a left, a right and an elbow; the game's own kick ends the row
        self.save('jm_cqc_jab', rig(sk, [(0, ready), (.12, dict(hl=(.18, 1.28, .10), yaw=-24)), (.32, dict(hl=(.02, 1.47, .84), yaw=-34, cyaw=-16, cpitch=14, hips=(0, .84, .12), fl=(.12, .10, .38))), (.5, {}), (1, {**ready, 'hips': (0, .87, .12), 'fl': (.13, .10, .30), 'fr': (-.15, .10, -.08)})], .5), .25, like='cc_kick')
        self.save('jm_cqc_cross', rig(sk, [(0, ready), (.18, dict(hr=(-.24, 1.26, .02), yaw=-30, cyaw=-14)), (.4, dict(hr=(.04, 1.48, .86), yaw=22, cyaw=20, cpitch=14, hips=(0, .84, .12), frp=45, hyaw=-10, hl=(.16, 1.32, .16))), (.55, {}), (1, {**ready, 'frp': 0, 'hips': (0, .87, .06)})], .57), .25, like='cc_kick')
        self.save('jm_cqc_elbow', rig(sk, [(0, ready), (.25, dict(hr=(-.30, 1.42, .06), er=(-1, .1, -.3), yaw=-36, cyaw=-18)), (.45, dict(hr=(.12, 1.42, .26), er=(-.2, .15, 1), yaw=30, cyaw=24, hips=(0, .82, .18), frp=45, hyaw=-14)), (.6, {}), (1, {**ready, 'frp': 0})], .6), .3, like='cc_kick')
        # the grab, the hold and what follows
        self.save('jm_cqc_grab', rig(sk, [(0, ready), (.35, dict(hl=(.28, 1.42, .42), hr=(-.26, 1.2, .40), el=(1, 0, .2), hips=(0, .87, .04), yaw=0, cyaw=0, hyaw=0, cpitch=14)), (.7, dict(hl=(-.02, 1.42, .50), hr=(-.22, 1.12, .30), el=(1, -.1, .6))), (1, H)], .43), .0, like='cc_kick')
        breathe = rig(sk, [(0, H), (.5, dict(hips=(0, .868, -.035), cpitch=5, hyaw=6)), (1, H)], 1.2); self.save('jm_cqc_hold_idle', breathe)
        def steps(d, lean=0):
            f = lambda a, b: {**dict(fl=(.14, .10, a), fr=(-.16, .10, b), hips=(0, .85, -.03), yaw=lean), }
            return rig(sk, [(0, {**H, **f(.30, -.34)}), (.25, dict(fl=(.14, .10, .0), fr=(-.16, .17, .02), hips=(0, .87, -.03), frp=20)), (.5, {**f(-.30, .30), 'frp': 0, 'flp': 25}), (.75, dict(fl=(.14, .17, .02), fr=(-.16, .10, .0), hips=(0, .87, -.03), flp=20)), (1, {**f(.30, -.34), 'flp': 0, 'frp': 8})], 1.2, smooth=False)
        for n, tr in (('wk_fwd', 1.2), ('run_fwd', 1.3), ('run_lean_lft', 1.3), ('run_lean_rgt', 1.3), ('run_fwd_up', 1.2), ('run_fwd_down', 1.2), ('dash_fwd', 1.4)):
            self.save('jm_cqc_hold_' + n, steps(1, 8 if n.endswith('lft') else -8 if n.endswith('rgt') else 0), tr)
        tight = dict(hl=(-.02, 1.33, .22), hr=(-.10, 1.36, .16), er=(-1, -.2, -.2), hips=(0, .80, -.10), pitch=-6, cpitch=4, roll=2)
        self.save('jm_cqc_choke', rig(sk, [(0, H), (.12, tight), (.3, {**tight, 'roll': -3}), (.45, {**tight, 'roll': 3, 'hips': (0, .78, -.11)}), (.62, {**tight, 'hips': (0, .76, -.12)}), (.82, dict(hips=(0, .62, -.10), pitch=22, hl=(.05, .95, .34), hr=(-.15, .95, .34), fr=(-.17, .12, -.34), frp=35)), (1, ready)], 2.8), 0, like='cc_kick')
        self.save('jm_cqc_throw', rig(sk, [(0, H), (.2, dict(yaw=-22, hips=(0, .80, -.02), hr=(-.24, 1.15, .30))), (.45, dict(yaw=55, cyaw=30, pitch=26, hips=(.04, .78, .08), hl=(.42, 1.05, .30), hr=(.18, 1.0, .46), fr=(-.12, .10, .12), frp=20, hyaw=10)), (.62, dict(yaw=75, cyaw=34, pitch=32, hl=(.52, .70, .10), hr=(.36, .72, .34))), (1, ready)], .9), .1, like='cc_kick')
        self.save('jm_cqc_slam', rig(sk, [(0, ready), (.22, dict(hl=(.16, 1.38, .46), hr=(-.16, 1.30, .46), hips=(0, .84, .10))), (.5, dict(yaw=-60, cyaw=-26, pitch=22, hips=(0, .74, .10), hl=(-.25, .95, .46), hr=(-.42, .80, .20), fl=(.10, .10, .36))), (.7, dict(pitch=36, hips=(0, .62, .08), hl=(-.28, .45, .44), hr=(-.44, .40, .24))), (1, ready)], .85), .2, like='cc_kick')
        # the other man
        self.save('jm_cqc_held', rig(sk, [(0, V), (.25, dict(hips=(.03, .83, .02), roll=3, hyaw=7)), (.5, dict(hips=(0, .845, .02), roll=0, hyaw=0)), (.75, dict(hips=(-.03, .83, .02), roll=-3, hyaw=-7)), (1, V)], 2.0), like='cr_idle')
        self.save('jm_cqc_held_walk', rig(sk, [(0, {**V, 'fl': (.13, .10, .32), 'fr': (-.13, .12, -.22)}), (.25, dict(fl=(.13, .10, .04), fr=(-.13, .17, .06))), (.5, dict(fl=(.13, .12, -.22), fr=(-.13, .10, .32))), (.75, dict(fl=(.13, .17, .06), fr=(-.13, .10, .04))), (1, dict(fl=(.13, .10, .32), fr=(-.13, .12, -.22)))], 1.2, smooth=False), like='cr_idle')
        self.save('jm_cqc_talk', rig(sk, [(0, {**V, 'hips': (0, .74, -.02), 'hl': (.30, 1.35, .24), 'hr': (-.30, 1.35, .24), 'hyaw': 10}), (.3, dict(hyaw=-8, hpitch=-6, hl=(.32, 1.38, .22))), (.6, dict(hyaw=4, hpitch=-16, hr=(-.33, 1.39, .22))), (1, {**V, 'hips': (0, .74, -.02), 'hl': (.30, 1.35, .24), 'hr': (-.30, 1.35, .24), 'hyaw': 10})], 2.4), like='cr_idle')
        limp = dict(hips=(0, .60, -.02), pitch=14, cpitch=26, hpitch=48, hyaw=10, hl=(.24, .62, .12), hr=(-.24, .60, .10), el=(.6, .1, -1), er=(-.6, .1, -1), fl=(.14, .10, .30), fr=(-.14, .10, .22))
        self.save('jm_cqc_choked', rig(sk, [(0, V), (.12, dict(hips=(0, .80, .0), pitch=-14, hpitch=-26)), (.25, dict(hips=(.04, .79, 0), fl=(.13, .22, .34), roll=5)), (.38, dict(hips=(-.04, .79, 0), fl=(.13, .10, .2), fr=(-.13, .24, .34), roll=-5)), (.52, dict(hips=(0, .77, 0), fr=(-.13, .10, .24), roll=0, hl=(.14, 1.25, .2), hr=(-.16, 1.22, .2))), (.72, limp), (1, {**limp, 'hips': (0, .36, -.05), 'pitch': 24, 'fl': (.18, .10, .52), 'fr': (-.18, .10, .46), 'hl': (.3, .3, .1), 'hr': (-.3, .3, .1)})], 2.8), like='cc_kick')
        self.save('jm_cqc_thrown', rig(sk, [(0, V), (.35, dict(hips=(.10, .95, .25), roll=40, pitch=30, fl=(.05, .50, -.05), fr=(-.35, .75, .0), hl=(.55, 1.2, .5), hr=(-.1, 1.5, .5))), (.7, dict(hips=(.35, .85, .70), roll=95, pitch=70, fl=(-.15, 1.05, .25), fr=(-.45, 1.3, .35), hl=(.8, .5, .9), hr=(.4, .6, 1.2))), (1, dict(hips=(.50, .35, .95), roll=150, pitch=95, fl=(.2, .9, 1.2), fr=(-.1, .9, 1.35), hl=(.9, .2, .5), hr=(.3, .2, .5)))], .7), like='cc_kick')
        up = dict(hips=(0, .92, 0), hl=(.27, 1.78, .06), hr=(-.27, 1.78, .06), el=(1, -.2, .1), er=(-1, -.2, .1), hpitch=8)
        self.save('jm_hands_up', rig(sk, [(0, up), (.5, dict(hyaw=8, hl=(.28, 1.76, .07), hips=(0, .915, 0))), (1, up)], 2.4), like='cr_idle')

if __name__ == '__main__':
    k = Maker(*sys.argv[1:5]); k.crouch(); k.prone(); k.dive(); k.carry(); k.climb(); k.cqc(); print(len(k.made), 'clips')

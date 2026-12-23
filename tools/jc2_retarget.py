#!/usr/bin/env python3
"""
jc2_retarget - motion capture (BVH) onto Just Cause 2's skeleton.

Works on the CMU motion capture library in its BVH form (mocap.cs.cmu.edu, free to use; the BVH conversion starts every
file with a T-pose, which is what the two skeletons are matched by). Source: 30 frames a second are kept, the actor's
travel becomes the clip's own motion, and feet are kept on the ground with a two-bone leg solve.
"""
import numpy as np
from jc2anim import qmul, qrot, qinv

def quat(axis, a):
    axis = np.asarray(axis, float); a = np.asarray(a, float)[..., None] / 2
    return np.concatenate([axis * np.sin(a), np.cos(a)], -1)
def norm(v): return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-9)
def between(a, b):
    """The shortest turn from direction a to direction b."""
    a, b = np.broadcast_arrays(norm(np.asarray(a, float)), norm(np.asarray(b, float)))
    return norm(np.concatenate([np.cross(a, b), 1 + (a * b).sum(-1, keepdims=True)], -1))
def slerp(a, b, t):
    d = (a * b).sum(-1, keepdims=True); b = np.where(d < 0, -b, b); d = np.clip(np.abs(d), 0, 1); th = np.arccos(d)
    s = np.sin(th); t = np.asarray(t, float)
    return norm(np.where(s < 1e-4, a + (b - a) * t, (np.sin((1 - t) * th) * a + np.sin(t * th) * b) / np.maximum(s, 1e-9)))

class Bvh:
    def __init__(self, path):
        self.names, self.parent, self.offset, chan = [], [], [], []
        stack = []; end = False; lines = iter(open(path)); n = 0
        for l in lines:
            w = l.split()
            if not w: continue
            if w[0] in ('ROOT', 'JOINT'): self.names.append(w[1]); self.parent.append(stack[-1] if stack else -1); cur = len(self.names) - 1; end = False
            elif w[0] == 'End': end = True
            elif w[0] == '{': stack.append(-2 if end else cur)
            elif w[0] == '}': stack.pop(); end = False
            elif w[0] == 'OFFSET' and not end: self.offset.append([float(x) for x in w[1:4]])
            elif w[0] == 'CHANNELS': chan.append((n, w[2:])); n += int(w[1])
            elif w[0] == 'MOTION': break
        next(lines); self.dt = float(next(lines).split()[2])
        d = np.array([[float(x) for x in l.split()] for l in lines if l.strip()]); nf = len(d)
        self.offset = np.array(self.offset); m = len(self.names)
        self.rot = np.zeros((nf, m, 4)); self.pos = np.zeros((nf, m, 3)); ax = {'X': [1, 0, 0], 'Y': [0, 1, 0], 'Z': [0, 0, 1]}
        for j in range(m):
            o, cs = chan[j]; q = np.tile([0., 0, 0, 1], (nf, 1)); p = np.tile(self.offset[j], (nf, 1)).astype(float)
            for k, c in enumerate(cs):
                v = d[:, o + k]
                if c.endswith('rotation'): q = qmul(q, quat(ax[c[0]], np.radians(v)))
                elif self.parent[j] < 0: p[:, 'XYZ'.index(c[0])] = v
            i = self.parent[j]
            if i < 0: self.rot[:, j], self.pos[:, j] = q, p
            else: self.rot[:, j] = qmul(self.rot[:, i], q); self.pos[:, j] = self.pos[:, i] + qrot(self.rot[:, i], p)
        self.ix = {n: i for i, n in enumerate(self.names)}

# Rico's bone -> the actor's, and the child that gives the bone its direction (Rico's child, the actor's child)
MAP = {'Hips': ('Hips', None, None), 'Spine': ('Spine', None, None), 'Spine1': ('Spine1', None, None), 'Neck': ('Neck', None, None), 'Head': ('Head', None, None)}
for s in ('Left', 'Right'):
    MAP.update({s + 'Shoulder': (s + 'Shoulder', None, None), s + 'Arm': (s + 'Arm', s + 'ForeArm', s + 'ForeArm'),
                s + 'ForeArm': (s + 'ForeArm', s + 'Hand', s + 'Hand'), s + 'Hand': (s + 'Hand', s + 'HandMiddle1', None),
                s + 'UpLeg': (s + 'UpLeg', s + 'Leg', s + 'Leg'), s + 'Leg': (s + 'Leg', s + 'Foot', s + 'Foot'),
                s + 'Foot': (s + 'Foot', None, None), s + 'ToeBase': (s + 'ToeBase', None, None)})
ROLL = {'ArmRoll', 'ForeArmRoll', 'UpLegRoll', 'LegRoll'}
TURN = np.array([0., 1, 0, 0])      # the actor's T-pose looks along +Z, Rico's along -Z

class Move:
    """World rotations and hip positions on Rico's skeleton; travel [frames, xyz] and heading (radians) apart from them."""

def rest_world(sk):
    p = np.zeros((len(sk.bones), 3))
    for i, j in enumerate(sk.parent):
        if j >= 0: p[i] = p[j] + sk.pos[i]
    return p

def retarget(b, sk, start, stop, fps=30):
    """Frames [start, stop) of the capture (its own frame numbers) as world rotations per Rico bone."""
    step = max(1, round(1 / fps / b.dt)); fr = np.arange(start, stop, step); R0 = rest_world(sk); bi = {n: i for i, n in enumerate(sk.bones)}
    m = Move(); m.dt = b.dt * step; m.rot = {}
    for n, (src, child, schild) in MAP.items():
        j = b.ix[src]; d = qmul(b.rot[fr, j], qinv(b.rot[0, j]))
        d = qmul(qmul(TURN, d), qinv(TURN))
        if child and schild:                            # the two T-poses are not quite the same: line the limb up first
            a = R0[bi[child]] - R0[bi[n]]; c = qrot(TURN, b.pos[0, b.ix[schild]] - b.pos[0, j]); d = qmul(d, between(a, c))
        m.rot[n] = norm(d)
    leg = np.linalg.norm(b.pos[0, b.ix['LeftUpLeg']] - b.pos[0, b.ix['LeftLeg']]) + np.linalg.norm(b.pos[0, b.ix['LeftLeg']] - b.pos[0, b.ix['LeftFoot']])
    own = np.linalg.norm(R0[bi['LeftUpLeg']] - R0[bi['LeftLeg']]) + np.linalg.norm(R0[bi['LeftLeg']] - R0[bi['LeftFoot']])
    m.scale = own / leg; m.hips = qrot(TURN, b.pos[fr, 0]) * m.scale
    m.ground = 0.0
    return m

def fk(m, sk):
    """World position of the main bones for a Move (roll bones and fingers follow their parents)."""
    n = len(m.hips); P = {}; R = {}
    for i, name in enumerate(sk.bones):
        j = sk.parent[i]
        if name == 'Reference': R[i] = np.tile([0., 0, 0, 1], (n, 1)); P[i] = np.zeros((n, 3)); continue
        R[i] = m.rot[name] if name in m.rot else R[j]
        P[i] = m.hips if name == 'Hips' else P[j] + qrot(R[j], np.tile(sk.pos[i], (n, 1)))
    return {sk.bones[i]: P[i] for i in P}, {sk.bones[i]: R[i] for i in R}

def heading(m):
    f = qrot(m.rot['Hips'], np.array([0., 0, -1])); return np.arctan2(-f[:, 0], -f[:, 2])   # 0 = Rico's forward

def rotate_y(m, a):
    q = quat([0, 1, 0], np.asarray(a, float)); q = np.broadcast_to(q, (len(m.hips), 4))
    for k in m.rot: m.rot[k] = qmul(q, m.rot[k])
    m.hips = qrot(q, m.hips)

def loop(m, sk, lo, hi, first=0, last=None):
    """The stretch of lo..hi frames whose ends match best (pose and speed), as (first, last)."""
    P, _ = fk(m, sk); X = np.stack([P[k] - m.hips * [1, 0, 1] for k in ('Hips', 'LeftFoot', 'RightFoot', 'LeftLeg', 'RightLeg', 'LeftHand', 'RightHand', 'Head')], 1)
    V = np.gradient(X, axis=0) * 4; F = np.concatenate([X, V], 1).reshape(len(X), -1); best = (9e9, 0, 0); last = last or len(X)
    for n in range(lo, hi + 1):
        for s in range(first, last - n):
            e = np.abs(F[s] - F[s + n]).mean()
            if e < best[0]: best = (e, s, s + n)
    return best

def cut(m, s, e):
    c = Move(); c.dt = m.dt; c.rot = {k: v[s:e + 1].copy() for k, v in m.rot.items()}; c.hips = m.hips[s:e + 1].copy(); return c

def close(m, blend=0.35):
    """Bends the last part of a loop so that its last frame is its first one."""
    n = len(m.hips); w = np.clip((np.arange(n) / (n - 1) - (1 - blend)) / blend, 0, 1); w = w * w * (3 - 2 * w)
    for k, r in m.rot.items(): m.rot[k] = norm(slerp(r, qmul(qmul(r[0], qinv(r[-1]))[None], r), w[:, None]))
    m.hips[:, 1] += (m.hips[0, 1] - m.hips[-1, 1]) * w

def leg_ik(m, sk, side, target, foot=None):
    """Turns thigh and shin so that the ankle reaches target, keeping the knee's plane."""
    P, R = fk(m, sk); h, k, a = P[side + 'UpLeg'], P[side + 'Leg'], P[side + 'Foot']
    l1 = np.linalg.norm(k - h, axis=1); l2 = np.linalg.norm(a - k, axis=1); t = target - h; d = np.clip(np.linalg.norm(t, axis=1), 0.12, (l1 + l2) * 0.998); u = norm(t)
    pole = k - h; pole = pole - (pole * u).sum(1, keepdims=True) * u; pole = norm(pole)
    x = (l1 ** 2 - l2 ** 2 + d ** 2) / (2 * d); y = np.sqrt(np.maximum(l1 ** 2 - x ** 2, 0)); k2 = h + u * x[:, None] + pole * y[:, None]
    m.rot[side + 'UpLeg'] = norm(qmul(between(k - h, k2 - h), m.rot[side + 'UpLeg']))
    P, R = fk(m, sk); m.rot[side + 'Leg'] = norm(qmul(between(P[side + 'Foot'] - P[side + 'Leg'], h + u * d[:, None] - P[side + 'Leg']), m.rot[side + 'Leg']))

def tracks(m, clip, sk):
    """Local rotations and positions for the tracks of a game clip; bones the capture does not have keep the clip's first frame."""
    n = len(m.hips); rot = np.repeat(clip.rot[:1], n, 0); pos = np.repeat(clip.pos[:1], n, 0); W = {'Reference': np.tile([0., 0, 0, 1], (n, 1))}
    for i, b in enumerate(sk.bones):
        j = sk.bones[sk.parent[i]] if sk.parent[i] >= 0 else None
        if j is None: continue
        if b in m.rot: W[b] = m.rot[b]
        elif any(b.endswith(r) for r in ROLL): W[b] = W[j]
        else:
            W[b] = qmul(W[j], np.repeat(clip.rot[:1, clip.bones.index(b)], n, 0)) if b in clip.bones else W[j]
        if b in clip.bones:
            t = clip.bones.index(b)
            if b in m.rot or any(b.endswith(r) for r in ROLL): rot[:, t] = qmul(qinv(W[j]), W[b])
            if b == 'Hips': pos[:, t] = m.hips
    return rot, pos

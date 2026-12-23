#!/usr/bin/env python3
"""
jc2anim - read and write Just Cause 2 animation clips (.ban) and skeletons (.bsk).

Both are Havok 5.5.0-r1 packfiles. A clip holds one hkaSplineSkeletalAnimation (one rotation, translation and scale per
bone, relative to its parent) and one hkaDefaultAnimatedReferenceFrame (how the character's own frame moves: this is what
walks Rico forward). write_clip() puts new motion into the packfile of an existing clip, so every class record and
annotation track stays what the game expects.

  python jc2anim.py info <file.ban|file.bsk>
"""
import struct, sys
import numpy as np

# ---------------------------------------------------------------- packfile
class Pack:
    def __init__(self, data):
        self.d = bytes(data)
        if self.d[40:54] != b'Havok-5.5.0-r1': raise ValueError('not a Havok 5.5.0 packfile')
        self.sec = {}
        for i in range(struct.unpack_from('<i', self.d, 20)[0]):
            o = 64 + 48 * i; self.sec[self.d[o:o + 19].split(b'\0')[0].decode()] = (o + 20,) + struct.unpack_from('<7i', self.d, o + 20)
        self.dhdr, self.base, lf, gf, vf, ex, im, end = self.sec['__data__']; self.end = end
        self.body = self.d[self.base:self.base + lf]
        def rows(a, b, n):
            for o in range(self.base + a, self.base + b - 4 * n + 1, 4 * n):
                r = struct.unpack_from('<%di' % n, self.d, o)
                if r[0] >= 0: yield r
        self.local = list(rows(lf, gf, 2)); self.glob = list(rows(gf, vf, 3)); self.virt = list(rows(vf, ex, 3))
        self.lp = dict(self.local); self.gp = {a: c for a, b, c in self.glob}
        cn = self.sec['__classnames__'][1]
        self.objs = [(a, self.d[cn + c:self.d.index(b'\0', cn + c)].decode()) for a, b, c in self.virt]
    def find(self, cls): return next(a for a, n in self.objs if n == cls)
    def u(self, o, fmt='<i'): v = struct.unpack_from(fmt, self.body, o); return v[0] if len(v) == 1 else v

    def rebuild(self, start, stop, new, patches):
        """Replaces body[start:stop] (both 16-aligned object payload, no pointers inside) and moves everything after it."""
        assert len(new) % 16 == 0 and start % 16 == 0 and stop % 16 == 0
        mv = len(new) - (stop - start); at = lambda a: a if a < stop else a + mv
        body = bytearray(self.body[:start] + new + self.body[stop:])
        for o, fmt, *v in patches: struct.pack_into(fmt, body, at(o), *v)
        def table(rows, n):
            t = b''.join(struct.pack('<%di' % n, *r) for r in rows)
            return t + b'\xff' * (-len(t) % 16)
        lf = table([(at(a), at(b)) for a, b in self.local], 2)
        gf = table([(at(a), b, at(c)) for a, b, c in self.glob], 3)
        vf = table([(at(a), b, c) for a, b, c in self.virt], 3)
        o1 = len(body); o2 = o1 + len(lf); o3 = o2 + len(gf); o4 = o3 + len(vf)
        out = bytearray(self.d[:self.base]) + body + lf + gf + vf
        struct.pack_into('<6i', out, self.dhdr + 4, o1, o2, o3, o4, o4, o4)
        return bytes(out)

# ---------------------------------------------------------------- spline channels
def _span(knots, n, p, t):
    if t >= knots[n + 1]: return n
    lo = p
    while lo < n and t >= knots[lo + 1]: lo += 1
    return lo

def _basis(knots, n, p, t):
    """The p+1 control point weights that are not zero at time t, and the index of the first one."""
    k = _span(knots, n, p, t); w = [1.0]
    for j in range(1, p + 1):
        nw = [0.0] * (j + 1)
        for i in range(j):
            a, b = knots[k - j + 1 + i], knots[k + 1 + i]; f = (t - a) / (b - a) if b > a else 0.0
            nw[i] += w[i] * (1 - f); nw[i + 1] += w[i] * f
        w = nw
    return k - p, w

def _unpack48(b):
    x, y, z = struct.unpack('<3H', b)
    miss = ((y >> 14) & 2) | (x >> 15); neg = z >> 15
    v = [((c & 0x7fff) - 16383) * 0.000043161 for c in (x, y, z)]
    w = max(0.0, 1 - sum(c * c for c in v)) ** .5
    v.insert(miss, -w if neg else w); return v

def _unpack40(b):
    v = int.from_bytes(b, 'little'); miss = (v >> 36) & 3; neg = (v >> 38) & 1
    c = [((v >> s & 0xfff) - 2047) * 0.000345436 for s in (0, 12, 24)]
    w = max(0.0, 1 - sum(x * x for x in c)) ** .5
    c.insert(miss, -w if neg else w); return c

def _pack40(q):
    m = max(range(4), key=lambda i: abs(q[i])); v = 0
    for s, i in zip((0, 12, 24), [i for i in range(4) if i != m]):
        v |= min(4095, max(0, int(round(q[i] / 0.000345436)) + 2047)) << s
    return (v | m << 36 | (1 << 38 if q[m] < 0 else 0)).to_bytes(5, 'little')

ROT = {1: (5, 1, _unpack40), 2: (6, 2, _unpack48), 5: (16, 4, lambda b: list(struct.unpack('<4f', b)))}

class Clip:
    """rot [frames, bones, xyzw], pos and scl [frames, bones, xyz], motion [frames, xyz + turn], duration in seconds"""

def read_clip(data):
    pk = Pack(data); a = pk.find('hkaSplineSkeletalAnimation'); c = Clip(); c.pack = pk; c.at = a
    c.duration = pk.u(a + 12, '<f'); nt = pk.u(a + 16); nf = pk.u(a + 0x24); c.frame = pk.u(a + 0x3c, '<f')
    if pk.u(a + 0x28) != 1: raise ValueError('more than one block')
    o0 = pk.lp[a + 0x70]; n = pk.u(a + 0x74); d = pk.body[o0:o0 + n]; o = 4 * nt; c.used = n
    c.rot = np.zeros((nf, nt, 4)); c.pos = np.zeros((nf, nt, 3)); c.scl = np.ones((nf, nt, 3)); c.kinds = []
    def knots(o):
        ni, p = struct.unpack_from('<HB', d, o); o += 3; k = list(d[o:o + ni + p + 2]); return ni, p, k, o + ni + p + 2
    al = lambda o, k: (o + k - 1) // k * k
    def vec(mask, quant, dst, o):
        st = [mask >> i & 1 for i in range(3)]; sp = [mask >> (4 + i) & 1 for i in range(3)]
        if not any(st) and not any(sp): return o
        if any(sp): ni, p, k, o = knots(o); o = al(o, 4)
        rng = [None] * 3
        for i in range(3):
            if sp[i]: rng[i] = struct.unpack_from('<2f', d, o); o += 8
            elif st[i]: dst[:, i] = struct.unpack_from('<f', d, o)[0]; o += 4
        if any(sp):
            ax = [i for i in range(3) if sp[i]]; w = 2 if quant else 1; m = 65535.0 if quant else 255.0
            q = np.frombuffer(d, '<u2' if quant else 'u1', (ni + 1) * len(ax), o).reshape(ni + 1, len(ax)) / m; o += w * (ni + 1) * len(ax)
            for f in range(nf):
                j, b = _basis(k, ni, p, f)
                for e, i in enumerate(ax): dst[f, i] = rng[i][0] + (rng[i][1] - rng[i][0]) * np.dot(b, q[j:j + p + 1, e])
        return al(o, 4)
    for t in range(nt):
        qt, pm, rm, sm = d[4 * t:4 * t + 4]; c.kinds.append((qt, pm, rm, sm))
        o = vec(pm, qt & 3, c.pos[:, t], o)
        rq = qt >> 2 & 15; c.rot[:, t, 3] = 1
        if rm:
            size, align, un = ROT[rq]
            if rm & 0xf0:
                ni, p, k, o = knots(o); o = al(o, align)
                cp = np.array([un(d[o + size * i:o + size * i + size]) for i in range(ni + 1)]); o += size * (ni + 1)
                for f in range(nf):
                    j, b = _basis(k, ni, p, f); c.rot[f, t] = np.dot(b, cp[j:j + p + 1])
            else: o = al(o, align); c.rot[:, t] = un(d[o:o + size]); o += size
            c.rot[:, t] /= np.linalg.norm(c.rot[:, t], axis=1, keepdims=True)
            o = al(o, 4)
        o = vec(sm, qt >> 6 & 3, c.scl[:, t], o)
    c.read = o
    r = pk.find('hkaDefaultAnimatedReferenceFrame'); s = pk.lp[r + 0x34]; m = pk.u(r + 0x38)
    at = pk.lp[a + 0x1c]                                # each track's annotation is named after the bone it moves
    c.bones = [pk.body[pk.lp[pk.gp[at + 4 * i]]:].split(b'\0')[0].decode().removesuffix('_AnimationTrack') for i in range(nt)]
    c.motion = np.array([pk.u(s + 16 * i, '<4f') for i in range(m)]); c.ref = r
    return c

def write_clip(template, rot, pos, motion, duration, scl=None):
    """New motion in the packfile of an existing clip (its bytes): rot [frames, tracks, xyzw] and pos [frames, tracks, xyz]
    for the template's own tracks, motion [frames, 4]. Every frame becomes a control point of a linear spline."""
    t = read_clip(template); pk = t.pack; nf, nt = rot.shape[:2]
    if nt != t.rot.shape[1] or not 2 <= nf <= 255: raise ValueError('wrong number of tracks or frames')
    knots = struct.pack('<HB', nf - 1, 1) + bytes([0] + list(range(nf)) + [nf - 1])
    head = bytearray(); out = bytearray()
    def align(k): out.extend(b'\0' * (-(4 * nt + len(out)) % k))
    def vec(v, rest):
        still = np.ptp(v, axis=0) < 1e-5; mask = 0
        if still.all():
            if np.abs(v[0] - rest).max() < 1e-6: return 0
            out.extend(struct.pack('<3f', *v[0])); return 7
        out.extend(knots); align(4); q = []
        for i in range(3):
            if still[i]: out.extend(struct.pack('<f', v[0, i])); mask |= 1 << i
            else:
                lo, hi = np.float32(v[:, i].min()), np.float32(v[:, i].max()); out.extend(struct.pack('<2f', lo, hi)); mask |= 16 << i
                q.append(np.clip(np.round((v[:, i] - lo) / (hi - lo) * 65535), 0, 65535))
        out.extend(np.stack(q, 1).astype('<u2').tobytes()); align(4); return mask
    for b in range(nt):
        pm = vec(pos[:, b], np.zeros(3))
        r = rot[:, b] / np.linalg.norm(rot[:, b], axis=1, keepdims=True)
        for f in range(1, nf):                          # neighbours on the same side, or the blend goes the long way round
            if np.dot(r[f], r[f - 1]) < 0: r[f] = -r[f]
        if np.abs(r - r[0]).max() < 1e-5:
            if abs(abs(r[0, 3]) - 1) < 1e-7: rm = 0
            else: rm = 0x0f; out.extend(_pack40(r[0]))
        else:
            rm = 0xf0; out.extend(knots)
            for q in r: out.extend(_pack40(q))
        align(4)
        sm = vec(scl[:, b], np.ones(3)) if scl is not None else 0
        head += bytes([0x45, pm, rm, sm])
    data = bytes(head + out); used = len(data); data += b'\0' * (-used % 16)
    a = t.at; d0 = pk.lp[a + 0x70]; d1 = t.ref; dt = duration / (nf - 1); size = len(data)
    full = pk.rebuild(d0, d1, data, [(a + 12, '<f', duration), (a + 0x24, '<i', nf), (a + 0x34, '<2f', 255 * dt, 1 / (255 * dt)),
                                     (a + 0x3c, '<f', dt), (a + 0x74, '<iI', size, size | 0xC0000000), (t.ref + 0x30, '<f', duration)])
    p2 = Pack(full); r = p2.find('hkaDefaultAnimatedReferenceFrame'); s0 = p2.lp[r + 0x34]
    end = min(o for o, _ in p2.objs if o > r)
    m = np.asarray(motion, '<f4'); m = m.tobytes()
    return p2.rebuild(s0, end, m, [(r + 0x38, '<i', len(motion))])

class Skeleton: pass
def read_skeleton(data):
    pk = Pack(data); a = pk.find('hkaSkeleton'); s = Skeleton(); s.pack = pk
    s.name = pk.body[pk.lp[a]:].split(b'\0')[0].decode() if a in pk.lp else ''
    s.at = a
    n = pk.u(a + 8); p = pk.lp[a + 4]; s.parent = list(struct.unpack_from('<%dh' % n, pk.body, p))
    b = pk.lp[a + 12]; s.bones = []
    for i in range(pk.u(a + 16)):
        q = pk.gp[b + 4 * i]; s.bones.append(pk.body[pk.lp[q]:].split(b'\0')[0].decode())
    r = pk.lp[a + 20]; m = pk.u(a + 24)
    x = np.array([pk.u(r + 48 * i, '<12f') for i in range(m)]); s.pos, s.rot, s.scl = x[:, :3], x[:, 4:8], x[:, 8:11]
    return s

def qmul(a, b):
    ax, ay, az, aw = np.moveaxis(np.asarray(a), -1, 0); bx, by, bz, bw = np.moveaxis(np.asarray(b), -1, 0)
    return np.stack([aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
                     aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz], -1)
def qrot(q, v):
    q = np.asarray(q); u = q[..., :3]; t = 2 * np.cross(u, v); return v + q[..., 3:4] * t + np.cross(u, t)
def qinv(q): return np.asarray(q) * [-1, -1, -1, 1]

def pose(clip, skel):
    """World rotation and position of every skeleton bone in every frame, without the clip's own travel."""
    nf = clip.rot.shape[0]; n = len(skel.bones); ix = {b: i for i, b in enumerate(clip.bones)}
    R = np.zeros((nf, n, 4)); P = np.zeros((nf, n, 3)); done = set()
    def go(i):
        if i in done: return
        t = ix.get(skel.bones[i])
        r = clip.rot[:, t] if t is not None else np.tile(skel.rot[i], (nf, 1))
        p = clip.pos[:, t] if t is not None else np.tile(skel.pos[i], (nf, 1))
        j = skel.parent[i]
        if j < 0: R[:, i], P[:, i] = r, p
        else: go(j); R[:, i] = qmul(R[:, j], r); P[:, i] = P[:, j] + qrot(R[:, j], p)
        done.add(i)
    for i in range(n): go(i)
    return R, P

if __name__ == '__main__':
    d = open(sys.argv[2], 'rb').read()
    if sys.argv[2].endswith('.bsk'):
        s = read_skeleton(d)
        for i, (b, p) in enumerate(zip(s.bones, s.parent)): print(i, p, b, s.pos[i].round(3), s.rot[i].round(3))
    else:
        c = read_clip(d); print('%.3f s, %d frames, %d bones, moves %s' % (c.duration, *c.rot.shape[:2], c.motion[-1].round(3)))

"""Bit-accurate interpreter for the SM4 pixel-shader subset JC2 uses (one pixel at a time).
Registers hold raw 32-bit patterns (numpy uint32[4]); float ops view them as float32. Comparisons write 0xFFFFFFFF masks.
Textures and derivatives come from callbacks so tests control them exactly."""
import re, numpy as np

INT_OPS = {'and', 'or', 'xor', 'not', 'iadd', 'imul', 'imad', 'ishl', 'ishr', 'ushr', 'ineg', 'ieq', 'ine', 'ilt', 'ige',
           'ult', 'uge', 'imax', 'imin', 'umax', 'umin'}
CMP = {'lt': np.less, 'ge': np.greater_equal, 'eq': np.equal, 'ne': np.not_equal}
ICMP = {'ieq': np.equal, 'ine': np.not_equal, 'ilt': np.less, 'ige': np.greater_equal}
C = 'xyzw'
f32 = lambda u: u.view(np.float32)
u32 = lambda f: np.asarray(f, dtype=np.float32).view(np.uint32)

class Machine:
    def __init__(self, cb, v, tex, deriv, sample_c=None):
        self.cb = cb            # {'cb0[4]': float array(4)}
        self.v = v              # {'v1': float array(4)}
        self.tex = tex          # tex(name, uv(float32[4]), lod=None) -> float array(4)
        self.deriv = deriv      # deriv('x'|'y', operand_text) -> float array(4)
        self.sample_c = sample_c or (lambda name, uv, ref: np.float32(1))
        self.r = {}; self.o = {}

    def reg(self, name):
        d = self.r if name[0] == 'r' else self.o
        return d.setdefault(name, np.zeros(4, np.uint32))

    def src(self, tok, as_int):
        tok = tok.strip(); neg = tok.startswith('-'); tok = tok.lstrip('-')
        ab = tok.startswith('|'); tok = tok.strip('|')
        m = re.fullmatch(r'l\(([^)]*)\)', tok)
        if m:
            vals = [x.strip() for x in m.group(1).split(',')]
            if as_int: u = np.array([int(x, 0) & 0xffffffff for x in vals], np.uint32)
            else: u = np.array([int(x, 16) if x.lower().startswith(('0x', '-0x')) and not x.startswith('-') else u32(np.float32(float(x))) for x in vals], np.uint32)
            if len(u) == 1: u = np.repeat(u, 4)
        else:
            mi = re.fullmatch(r'cb(\d)\[(r\d+)\.([xyzw]) \+ (\d+)\]\.([xyzw]+)', tok)     # relative index: cb0[r4.x + 15]
            if mi:
                idx = int(self.reg(mi.group(2))[C.index(mi.group(3))]) + int(mi.group(4))
                tok = f'cb{mi.group(1)}[{idx}].{mi.group(5)}'
            m = re.fullmatch(r'(cb\d\[\d+\]|[rvo]\d+)\.([xyzw]+)', tok)
            if not m: raise ValueError('operand ' + tok)
            b = m.group(1)
            if b.startswith('cb'): base = u32(np.asarray(self.cb[b], np.float32))
            elif b[0] == 'v': base = u32(np.asarray(self.v[b], np.float32))
            else: base = self.reg(b)
            u = np.array([base[C.index(c)] for c in (m.group(2) * 4)[:4]], np.uint32)
        if as_int:
            if neg: u = (-(u.astype(np.int64))).astype(np.uint32)
            return u
        x = f32(u.copy())
        if ab: x = np.abs(x)
        if neg: x = -x
        return x

    def dst(self, tok, val_u32, sat):
        m = re.fullmatch(r'([ro]\d+)\.([xyzw]+)', tok.strip()); reg = self.reg(m.group(1))
        if sat: val_u32 = u32(np.clip(np.nan_to_num(f32(val_u32.copy()), nan=0.0), 0, 1))
        for c in m.group(2): reg[C.index(c)] = val_u32[C.index(c)]

    def run(self, lines):
        stack = []                       # active flags for nested ifs
        active = lambda: all(stack)
        for l in lines:
            op, _, rest = l.partition(' ')
            if op.startswith('dcl_') or op in ('ps_4_0', 'ps_4_1'): continue
            if op in ('if_nz', 'if_z'):
                c = self.src(rest, True)[0] != 0 if active() else False
                stack.append(c if op == 'if_nz' else (not c) if active() else False); continue
            if op == 'else':
                parent = all(stack[:-1]); stack[-1] = parent and not stack[-1]; continue
            if op == 'endif': stack.pop(); continue
            if not active(): continue
            if op in ('ret',): break
            if op.startswith('discard'): continue
            sat = op.endswith('_sat'); op = op.replace('_sat', '')
            a = re.split(r',\s*(?![^()]*\))', rest)
            if op == 'sincos':
                x = self.src(a[2], False)
                if a[0].strip() != 'null': self.dst(a[0], u32(np.sin(x)), sat)
                if a[1].strip() != 'null': self.dst(a[1], u32(np.cos(x)), sat)
                continue
            if op in ('sample', 'sample_l', 'sample_b', 'sample_d'):
                uv = self.src(a[1], False); name = a[2].strip().split('.')[0]
                val = np.asarray(self.tex(name, uv), np.float32)
                sw = a[2].strip().split('.')[1]; val = np.array([val[C.index(c)] for c in (sw * 4)[:4]], np.float32)
                self.dst(a[0], u32(val), sat); continue
            if op == 'ld':                        # integer texel fetch: callback returns raw 32-bit data
                coord = self.src(a[1], True); name = a[2].strip().split('.')[0]
                val = np.asarray(self.tex(name, coord)); sw = a[2].strip().split('.')[1]
                val = val.view(np.uint32) if val.dtype == np.float32 else val.astype(np.uint32)
                self.dst(a[0], np.array([val[C.index(c)] for c in (sw * 4)[:4]], np.uint32), sat); continue
            if op in ('sample_c_lz', 'sample_c'):
                uv = self.src(a[1], False); name = a[2].strip().split('.')[0]; ref = self.src(a[4], False)[0]
                self.dst(a[0], u32(np.repeat(np.float32(self.sample_c(name, uv, ref)), 4)), sat); continue
            if op in ('deriv_rtx', 'deriv_rty'):
                self.dst(a[0], u32(np.asarray(self.deriv(op[-1], a[1].strip()), np.float32)), sat); continue
            as_int = op in INT_OPS
            s = [self.src(x, as_int or op in ('movc',) and k == 0) for k, x in enumerate(a[1:])]
            if op == 'movc':
                cond = self.src(a[1], True); x1 = u32(np.asarray(self.src(a[2], False))); x2 = u32(np.asarray(self.src(a[3], False)))
                self.dst(a[0], np.where(cond != 0, x1, x2).astype(np.uint32), sat); continue
            if op in CMP:
                self.dst(a[0], np.where(CMP[op](s[0], s[1]), np.uint32(0xffffffff), np.uint32(0)).astype(np.uint32), False); continue
            if op in ICMP:
                self.dst(a[0], np.where(ICMP[op](s[0].astype(np.int32), s[1].astype(np.int32)), np.uint32(0xffffffff), np.uint32(0)).astype(np.uint32), False); continue
            with np.errstate(all='ignore'):
                F = {'mov': lambda: s[0], 'add': lambda: s[0] + s[1], 'mul': lambda: s[0] * s[1], 'mad': lambda: s[0] * s[1] + s[2],
                     'div': lambda: s[0] / s[1], 'min': lambda: np.minimum(s[0], s[1]), 'max': lambda: np.maximum(s[0], s[1]),
                     'exp': lambda: np.exp2(s[0]), 'log': lambda: np.log2(s[0]), 'rsq': lambda: 1 / np.sqrt(s[0]), 'sqrt': lambda: np.sqrt(s[0]),
                     'frc': lambda: s[0] - np.floor(s[0]), 'round_ni': lambda: np.floor(s[0]), 'round_pi': lambda: np.ceil(s[0]),
                     'round_z': lambda: np.trunc(s[0]), 'round_ne': lambda: np.round(s[0]),
                     'dp2': lambda: np.repeat(np.float32(s[0][:2] @ s[1][:2]), 4), 'dp3': lambda: np.repeat(np.float32(s[0][:3] @ s[1][:3]), 4),
                     'dp4': lambda: np.repeat(np.float32(s[0] @ s[1]), 4),
                     'itof': lambda: s[0].view(np.int32).astype(np.float32), 'utof': lambda: s[0].astype(np.float32)}.get(op)
                if F:
                    src_int = op in ('itof', 'utof')
                    if src_int: s = [self.src(x, True) for x in a[1:]]
                    self.dst(a[0], u32(np.asarray(F(), np.float32)), sat); continue
                I = {'and': lambda: s[0] & s[1], 'or': lambda: s[0] | s[1], 'xor': lambda: s[0] ^ s[1], 'not': lambda: ~s[0],
                     'iadd': lambda: (s[0].astype(np.int64) + s[1].astype(np.int64)).astype(np.uint32),
                     'imul': lambda: (s[0].astype(np.int64) * s[1].astype(np.int64)).astype(np.uint32),
                     'ishl': lambda: (s[0] << (s[1] & 31)).astype(np.uint32), 'ushr': lambda: (s[0] >> (s[1] & 31)).astype(np.uint32),
                     'ishr': lambda: (s[0].view(np.int32) >> (s[1] & 31).astype(np.int32)).view(np.uint32),
                     'ineg': lambda: (-(s[0].astype(np.int64))).astype(np.uint32)}.get(op)
                if I: self.dst(a[0], np.asarray(I(), np.uint32), sat); continue
                if op in ('ftoi', 'ftou'):
                    x = self.src(a[1], False); self.dst(a[0], np.nan_to_num(x).astype(np.int64).astype(np.uint32), sat); continue
            raise ValueError('unsupported op ' + op + ' in: ' + l)
        return {k: f32(v.copy()) for k, v in self.o.items()}, {k: f32(v.copy()) for k, v in self.r.items()}

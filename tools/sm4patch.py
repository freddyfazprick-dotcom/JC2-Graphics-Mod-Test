"""Instruction-level patching for SM4 DXBC. SM4 control flow is structured (no jump targets),
so inserting or replacing instructions only requires fixing the SHDR length."""
import struct, re
import dxbc

OPC = {n: i for i, n in enumerate(dxbc.OPS)}
COMP = {'x': 0, 'y': 1, 'z': 2, 'w': 3}

def _f(v): return struct.unpack('<I', struct.pack('<f', v))[0]

def op_reg(kind, idx, comps, dest=False):
    """Temp/input/output register operand. dest -> write mask; source -> 1 component select or 4-swizzle."""
    typ = {'r': 0, 'v': 1, 'o': 2}[kind]
    if dest:
        m = sum(1 << COMP[c] for c in comps)
        return [2 | (0 << 2) | (m << 4) | (typ << 12) | (1 << 20), idx]
    if len(comps) == 1:
        return [2 | (2 << 2) | (COMP[comps] << 4) | (typ << 12) | (1 << 20), idx]
    sw = 0
    for k, c in enumerate((comps * 4)[:4]): sw |= COMP[c] << (2 * k)
    return [2 | (1 << 2) | (sw << 4) | (typ << 12) | (1 << 20), idx]

def op_cb(slot, elem, comps):
    if len(comps) == 1:
        return [2 | (2 << 2) | (COMP[comps] << 4) | (8 << 12) | (2 << 20), slot, elem]
    sw = 0
    for k, c in enumerate((comps * 4)[:4]): sw |= COMP[c] << (2 * k)
    return [2 | (1 << 2) | (sw << 4) | (8 << 12) | (2 << 20), slot, elem]

def op_res(idx, comps):
    """texture resource operand t#, 4-component swizzle"""
    sw = 0
    for k, c in enumerate((comps * 4)[:4]): sw |= COMP[c] << (2 * k)
    return [2 | (1 << 2) | (sw << 4) | (7 << 12) | (1 << 20), idx]

def op_samp(idx):
    """sampler operand s#"""
    return [0 | (6 << 12) | (1 << 20), idx]

def op_imm(v):
    return [1 | (4 << 12), _f(v)]

def instr(name, *operands, sat=False):
    body = [d for o in operands for d in o]
    return [OPC[name] | ((1 << 13) if sat else 0) | ((len(body) + 1) << 24)] + body

def op_imm4(vals):
    return [2 | (4 << 12)] + [_f(v) for v in vals]

def with_neg(op):
    """add the 'negate' source modifier (extended operand token)"""
    return [op[0] | (1 << 31), 1 | (1 << 6)] + op[1:]

def parse_operand_text(t):
    """'r0.w' | '-r1.xyzx' | 'cb0[3].y' | 'l(2.0)' | 'l(1, 2, 3, 0)' -> operand dword list (source form)."""
    t = t.strip()
    if t.startswith('-') and not t.startswith('-|'): return with_neg(parse_operand_text(t[1:]))
    m = re.fullmatch(r'l\(([^)]*)\)', t)
    if m:
        vals = [float(v) for v in m.group(1).split(',')]
        return op_imm(vals[0]) if len(vals) == 1 else op_imm4(vals)
    m = re.fullmatch(r'(-?)\|(.+)\|', t)
    if m: o = parse_operand_text(m.group(2)); return [o[0] | (1 << 31), 1 | ((3 if m.group(1) else 2) << 6)] + o[1:]
    m = re.fullmatch(r'cb(\d+)\[(\d+)\]\.([xyzw]+)', t)
    if m: return op_cb(int(m.group(1)), int(m.group(2)), m.group(3))
    m = re.fullmatch(r'([rvo])(\d+)\.([xyzw]+)', t)
    if m: return op_reg(m.group(1), int(m.group(2)), m.group(3))
    m = re.fullmatch(r't(\d+)\.([xyzw]{4})', t)
    if m: return op_res(int(m.group(1)), m.group(2))
    m = re.fullmatch(r's(\d+)', t)
    if m: return op_samp(int(m.group(1)))
    raise ValueError(t)

def asm(line):
    """Tiny assembler for 'op dst, src, src' with temps, cb, and scalar immediates; also if_nz/else/endif."""
    if line in ('else', 'endif'): return instr(line)
    op, rest = line.split(None, 1)
    if op == 'if_nz':
        b = parse_operand_text(rest); return [OPC['if'] | (1 << 18) | ((len(b) + 1) << 24)] + b
    sat = op.endswith('_sat'); op = op[:-4] if sat else op
    args, depth, cur = [], 0, ''
    for ch in rest:                       # split on commas outside l(...)
        if ch == '(': depth += 1
        if ch == ')': depth -= 1
        if ch == ',' and depth == 0: args.append(cur.strip()); cur = ''
        else: cur += ch
    args.append(cur.strip())
    m = re.fullmatch(r'([rvo])(\d+)\.([xyzw]+)', args[0])
    dst = op_reg(m.group(1), int(m.group(2)), m.group(3), dest=True)
    if op == 'resinfo': args[1:2] = [f'l({struct.unpack("<f", struct.pack("<I", int(args[1][2:-1])))[0]!r})']   # integer mip number
    return instr(op, dst, *[parse_operand_text(a) for a in args[1:]], sat=sat)

class Program:
    def __init__(self, blob):
        self.chunks = dxbc.chunks(blob)
        shdr = dict(self.chunks)['SHDR']
        w = list(struct.unpack('<%dI' % (len(shdr) // 4), shdr))
        self.head = w[:2]; self.ins = []
        i = 2
        while i < w[1]:
            tok = w[i]
            ln = w[i + 1] if (tok & 0x7ff) == OPC['customdata'] else (tok >> 24) & 0x7f
            self.ins.append(w[i:i + ln]); i += ln

    def text(self):
        """disassembly per instruction (index-aligned with self.ins)"""
        out = []
        for ins in self.ins:
            fake = struct.pack('<%dI' % (len(ins) + 2), 0x40, len(ins) + 2, *ins)
            out.append(dxbc.disasm(fake)[1].split(':', 1)[1].strip())
        return out

    def find(self, pattern, start=0):
        rx = re.compile(pattern); t = self.text()
        return [k for k in range(start, len(t)) if rx.fullmatch(t[k])]

    def temps(self):
        for ins in self.ins:
            if ins[0] & 0x7ff == OPC['dcl_temps']: return ins[1]
        return 0

    def build(self):
        body = [d for ins in self.ins for d in ins]
        shdr = struct.pack('<%dI' % (len(body) + 2), self.head[0], len(body) + 2, *body)
        return dxbc.build([(t, shdr if t == 'SHDR' else d) for t, d in self.chunks])

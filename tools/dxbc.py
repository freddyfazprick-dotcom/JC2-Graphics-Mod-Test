#!/usr/bin/env python3
"""Minimal DXBC (Shader Model 4.x) toolkit: container, checksum, RDEF/ISGN/OSGN, SHDR disassembler."""
import struct, sys, math

# ---------------------------------------------------------------- checksum (modified MD5)
_S = [7,12,17,22]*4 + [5,9,14,20]*4 + [4,11,16,23]*4 + [6,10,15,21]*4
_K = [int(abs(math.sin(i + 1)) * 2**32) & 0xffffffff for i in range(64)]
def _rol(x, c): return ((x << c) | (x >> (32 - c))) & 0xffffffff
def _md5_block(st, blk):
    M = struct.unpack('<16I', blk); a, b, c, d = st
    for i in range(64):
        if i < 16: f = (b & c) | (~b & d); g = i
        elif i < 32: f = (d & b) | (~d & c); g = (5 * i + 1) % 16
        elif i < 48: f = b ^ c ^ d; g = (3 * i + 5) % 16
        else: f = c ^ (b | (~d & 0xffffffff)); g = (7 * i) % 16
        f = (f + a + _K[i] + M[g]) & 0xffffffff
        a, d, c = d, c, b
        b = (b + _rol(f, _S[i])) & 0xffffffff
    return [(x + y) & 0xffffffff for x, y in zip(st, (a, b, c, d))]
def checksum(blob):
    data = blob[20:]; n = len(data); bits = (n * 8) & 0xffffffff
    st = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476]
    full = n - n % 64
    for o in range(0, full, 64): st = _md5_block(st, data[o:o + 64])
    last = data[full:]; cnt = len(last)
    if cnt < 56:
        blk = struct.pack('<I', bits) + last + b'\x80' + b'\0' * (60 - 4 - cnt - 1) + struct.pack('<I', (bits >> 2) | 1)
        st = _md5_block(st, blk)
    else:
        st = _md5_block(st, last + b'\x80' + b'\0' * (64 - cnt - 1))
        st = _md5_block(st, struct.pack('<I', bits) + b'\0' * 56 + struct.pack('<I', (bits >> 2) | 1))
    return struct.pack('<4I', *st)

# ---------------------------------------------------------------- container
def chunks(blob):
    assert blob[:4] == b'DXBC'
    total, count = struct.unpack_from('<II', blob, 24)
    offs = struct.unpack_from('<%dI' % count, blob, 32)
    out = []
    for o in offs:
        tag = blob[o:o + 4].decode(); size = struct.unpack_from('<I', blob, o + 4)[0]
        out.append((tag, blob[o + 8:o + 8 + size]))
    return out

def build(chs):
    """chs: list of (tag, bytes) -> DXBC blob with valid checksum."""
    hdr = 32 + 4 * len(chs)
    body = b''; offs = []
    for tag, data in chs:
        offs.append(hdr + len(body)); body += tag.encode() + struct.pack('<I', len(data)) + data
    blob = bytearray(b'DXBC' + b'\0' * 16 + struct.pack('<II', 1, hdr + len(body)) + struct.pack('<I', len(chs)) +
                     struct.pack('<%dI' % len(chs), *offs) + body)
    blob[4:20] = checksum(bytes(blob))
    return bytes(blob)

def cstr(b, o): return b[o:b.index(b'\0', o)].decode('latin1')

# ---------------------------------------------------------------- RDEF / signatures
RES_TYPES = {0: 'cbuffer', 1: 'tbuffer', 2: 'texture', 3: 'sampler'}
DIMS = {1: 'buffer', 2: '1d', 3: '1darray', 4: '2d', 5: '2darray', 6: '2dms', 7: '2dmsarray', 8: '3d', 9: 'cube'}
SHDR_DIMS = {1: 'buffer', 2: '1d', 3: '2d', 4: '2dms', 5: '3d', 6: 'cube', 7: '1darray', 8: '2darray', 9: '2dmsarray'}
def rdef(d):
    cbc, cbo, bc, bo = struct.unpack_from('<4I', d, 0)
    res = []
    for i in range(bc):
        n, t, rt, dim, ns, bp, bcnt, fl = struct.unpack_from('<8I', d, bo + 32 * i)
        res.append(dict(name=cstr(d, n), type=RES_TYPES.get(t, t), dim=DIMS.get(dim, dim), bind=bp, count=bcnt))
    cbs = []
    for i in range(cbc):
        n, vc, vo, sz, fl, ty = struct.unpack_from('<6I', d, cbo + 24 * i)
        vars_ = []
        for j in range(vc):
            vn, so, vs, vf, vt, dv = struct.unpack_from('<6I', d, vo + 24 * j)
            cls, typ, rows, cols, elems, members, moff = struct.unpack_from('<5HHI', d, vt)[:7] if False else (*struct.unpack_from('<6H', d, vt), 0)
            vars_.append(dict(name=cstr(d, vn), offset=so, size=vs, used=bool(vf & 2), rows=rows, cols=cols, elems=elems))
        cbs.append(dict(name=cstr(d, n), size=sz, vars=vars_))
    creator = cstr(d, struct.unpack_from('<I', d, 24)[0]) if len(d) > 28 else ''
    return res, cbs, creator

SV = {0: '', 1: 'SV_Position', 2: 'SV_ClipDistance', 3: 'SV_CullDistance', 4: 'SV_RenderTargetArrayIndex', 5: 'SV_ViewportArrayIndex',
      6: 'SV_VertexID', 7: 'SV_PrimitiveID', 8: 'SV_InstanceID', 9: 'SV_IsFrontFace', 10: 'SV_SampleIndex', 64: 'SV_Target', 65: 'SV_Depth'}
def sig(d):
    n = struct.unpack_from('<I', d, 0)[0]; out = []
    for i in range(n):
        nm, idx, sv, ct, reg, mask, rw = struct.unpack_from('<6IBB', d, 8 + 24 * i)[:7]
        out.append(dict(name=cstr(d, nm), index=idx, sv=SV.get(sv, sv), reg=reg, mask=mask, rw=rw))
    return out

# ---------------------------------------------------------------- SHDR disassembler
OPS = ('add and break breakc call callc case continue continuec cut default deriv_rtx deriv_rty discard div dp2 dp3 dp4 else emit '
       'emitthencut endif endloop endswitch eq exp frc ftoi ftou ge iadd if ieq ige ilt imad imax imin imul ine ineg ishl ishr itof '
       'label ld ld_ms log loop lt mad min max customdata mov movc mul ne nop not or resinfo ret retc round_ne round_ni round_pi '
       'round_z rsq sample sample_c sample_c_lz sample_l sample_d sample_b sqrt switch sincos udiv ult uge umul umad umax umin ushr '
       'utof xor dcl_resource dcl_constantbuffer dcl_sampler dcl_indexrange dcl_outputtopology dcl_inputprimitive dcl_maxout '
       'dcl_input dcl_input_sgv dcl_input_siv dcl_input_ps dcl_input_ps_sgv dcl_input_ps_siv dcl_output dcl_output_sgv '
       'dcl_output_siv dcl_temps dcl_indexableTemp dcl_globalFlags reserved lod gather4 sample_pos sample_info').split()
REG = {0: 'r', 1: 'v', 2: 'o', 3: 'x', 4: 'l', 5: 'd', 6: 's', 7: 't', 8: 'cb', 9: 'icb', 10: 'label', 11: 'vPrim', 12: 'oDepth', 13: 'null'}
INTERP = {0: '', 1: 'constant', 2: 'linear', 3: 'linear centroid', 4: 'linear noperspective', 5: 'linear noperspective centroid',
          6: 'linear sample', 7: 'linear noperspective sample'}
INT_OPS = {'and', 'iadd', 'ieq', 'ige', 'ilt', 'imad', 'imax', 'imin', 'imul', 'ine', 'ineg', 'ishl', 'ishr', 'itof', 'not', 'or',
           'xor', 'udiv', 'ult', 'uge', 'umul', 'umad', 'umax', 'umin', 'ushr', 'utof', 'switch', 'case'}

def fmt_imm(v, as_int):
    if as_int: return str(struct.unpack('<i', struct.pack('<I', v))[0])
    f = struct.unpack('<f', struct.pack('<I', v))[0]
    if v and (abs(f) < 1e-30 or abs(f) > 1e30): return '0x%08x' % v
    return ('%.9g' % f)

class Operand:
    def __init__(s): s.mod = ''
def parse_operand(w, i, as_int=False):
    tok = w[i]; i += 1
    ncomp = tok & 3; sel = (tok >> 2) & 3; typ = (tok >> 12) & 0xff; idim = (tok >> 20) & 3
    reps = [(tok >> 22) & 7, (tok >> 25) & 7, (tok >> 28) & 7]
    mod = ''
    if tok >> 31:
        ext = w[i]; i += 1
        if ext & 0x3f == 1: mod = {1: 'neg', 2: 'abs', 3: 'absneg'}.get((ext >> 6) & 0xff, '')
    if typ == 4:  # imm32
        n = 1 if ncomp == 1 else 4
        vals = w[i:i + n]; i += n
        return 'l(' + ', '.join(fmt_imm(v, as_int) for v in vals) + ')', i
    idx = []
    for d in range(idim):
        r = reps[d]
        if r == 0: idx.append(str(w[i])); i += 1
        elif r == 2: s_, i = parse_operand(w, i, True); idx.append(s_)
        elif r == 3: base = w[i]; i += 1; s_, i = parse_operand(w, i, True); idx.append('%s + %d' % (s_, base))
        else: idx.append('?'); i += 1
    name = REG.get(typ, 'T%d' % typ)
    if typ in (8, 9, 3) and len(idx) >= 1:
        s_ = name + idx[0] + ''.join('[%s]' % x for x in idx[1:]) if typ != 9 else name + ''.join('[%s]' % x for x in idx)
    elif idx:
        s_ = name + idx[0] + ''.join('[%s]' % x for x in idx[1:])
    else:
        s_ = name
    if ncomp == 2:
        c = 'xyzw'
        if sel == 0:
            m = (tok >> 4) & 15
            if m != 15 or True: s_ += '.' + ''.join(c[k] for k in range(4) if m >> k & 1) if m else ''
        elif sel == 1:
            sw = (tok >> 4) & 0xff; s_ += '.' + ''.join(c[(sw >> (2 * k)) & 3] for k in range(4))
        else:
            s_ += '.' + c[(tok >> 4) & 3]
    if mod == 'neg': s_ = '-' + s_
    elif mod == 'abs': s_ = '|' + s_ + '|'
    elif mod == 'absneg': s_ = '-|' + s_ + '|'
    return s_, i

def disasm(shdr):
    w = struct.unpack('<%dI' % (len(shdr) // 4), shdr)
    ver = w[0]; prog = {0: 'ps', 1: 'vs', 2: 'gs'}.get(ver >> 16, '?')
    out = ['%s_%d_%d' % (prog, (ver >> 4) & 15, ver & 15)]
    i = 2; n = w[1]; depth = 0
    while i < n:
        tok = w[i]; op = tok & 0x7ff; name = OPS[op] if op < len(OPS) else 'op%d' % op
        if name == 'customdata':
            ln = w[i + 1]
            cls = tok >> 11
            if cls == 3:  # immediate constant buffer
                vals = w[i + 2:i + ln]
                out.append('dcl_immediateConstantBuffer { ' + ', '.join(
                    '{' + ', '.join(fmt_imm(v, False) for v in vals[k:k + 4]) + '}' for k in range(0, len(vals), 4)) + ' }')
            else:
                out.append('customdata class %d (%d dwords)' % (cls, ln))
            i += ln; continue
        ln = (tok >> 24) & 0x7f
        end = i + ln; j = i + 1
        ext = tok >> 31
        while ext:
            ext = w[j] >> 31; j += 1
        sat = '_sat' if (tok >> 13) & 1 and not name.startswith('dcl') else ''
        if name in ('if', 'breakc', 'continuec', 'retc', 'discard', 'callc'):
            name += '_nz' if (tok >> 18) & 1 else '_z'
        if name in ('endif', 'endloop', 'endswitch', 'else'): depth -= 1
        ind = '  ' * max(depth, 0)
        args = []
        if name == 'dcl_temps': args = [str(w[j])]
        elif name == 'dcl_indexableTemp': args = ['x%d[%d], %d' % (w[j], w[j + 1], w[j + 2])]
        elif name == 'dcl_globalFlags': args = ['flags=0x%x' % ((tok >> 11) & 0x1fff)]
        elif name == 'dcl_resource':
            dim = SHDR_DIMS.get((tok >> 11) & 0x1f, '?'); o, j = parse_operand(w, j)
            rt = w[j]; types = {1: 'unorm', 2: 'snorm', 3: 'sint', 4: 'uint', 5: 'float'}
            name = 'dcl_resource_texture' + dim; args = ['(%s)' % types.get(rt & 15, rt & 15), o]
        elif name == 'dcl_sampler':
            o, j = parse_operand(w, j); args = [o, {0: 'default', 1: 'comparison', 2: 'mono'}.get((tok >> 11) & 15, '?')]
        elif name == 'dcl_constantbuffer':
            o, j = parse_operand(w, j); args = [o, 'dynamicIndexed' if (tok >> 11) & 1 else 'immediateIndexed']
        elif name.startswith('dcl_input_ps'):
            o, j = parse_operand(w, j); args = [INTERP.get((tok >> 11) & 15, ''), o]
            if j < end: args.append(SV.get(w[j], w[j]))
        elif name.startswith('dcl_'):
            while j < end:
                if name.endswith(('siv', 'sgv')) and j == end - 1: args.append(SV.get(w[j], w[j])); j += 1
                else: o, j = parse_operand(w, j); args.append(o)
        else:
            as_int = name in INT_OPS
            while j < end:
                o, j = parse_operand(w, j, as_int); args.append(o)
        out.append('%5d: %s%s%s %s' % (i, ind, name, sat, ', '.join(args)))
        if name in ('if_nz', 'if_z', 'loop', 'else', 'switch'): depth += 1
        i = end
    return out

def describe(blob):
    lines = []
    for tag, d in chunks(blob):
        if tag == 'RDEF':
            res, cbs, creator = rdef(d)
            lines.append('// compiler: ' + creator)
            for r in res: lines.append('// bind %-8s %-6s slot %d  %s' % (r['type'], r['dim'], r['bind'], r['name']))
            for cb in cbs:
                lines.append('// cbuffer %s (%d bytes)' % (cb['name'], cb['size']))
                for v in cb['vars']:
                    lines.append('//   c%-3d.%s %-40s %s' % (v['offset'] // 16, 'xyzw'[(v['offset'] % 16) // 4], v['name'] + ('' if v['size'] <= 16 else '[%d bytes]' % v['size']), '' if v['used'] else '(unused)'))
        elif tag in ('ISGN', 'OSGN'):
            for e in sig(d):
                lines.append('// %s %-14s %d  reg %d mask %s %s' % (tag, e['name'], e['index'], e['reg'], bin(e['mask'])[2:], e['sv']))
    for tag, d in chunks(blob):
        if tag == 'SHDR': lines += disasm(d)
    return '\n'.join(lines)

if __name__ == '__main__':
    blob = open(sys.argv[1], 'rb').read()
    if len(sys.argv) > 2 and sys.argv[2] == '--check':
        print('stored ', blob[4:20].hex()); print('computed', checksum(blob).hex())
    else:
        print(describe(blob))

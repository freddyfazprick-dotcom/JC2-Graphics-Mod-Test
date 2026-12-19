#!/usr/bin/env python3
"""JC2 shader patcher: applies quality patches to DX10_Shaders_F.shader_bundle.

usage: jc2_shaderpatch.py <original bundle> <output bundle> [--hbao-dirs 1.5] [--hbao-steps 1.5]
                          [--pcss 1.5] [--list]
Writes a new bundle; the original is never modified. Every patched shader gets a fresh DXBC checksum.
"""
import sys, os, struct, argparse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sm4patch as P
from jc2bundle import read, cstr
from lookup3 import hashlittle

def patch_hbao(blob, dirs, steps):
    pr = P.Program(blob)
    t = pr.text()
    k = t.index('mad r0.w, cb0[3].x, r0.w, -r1.w')                 # number of sampling directions
    pr.ins.insert(k + 1, P.asm('mul r0.w, r0.w, l(%r)' % dirs))
    t = pr.text()
    k = t.index('min r1.w, r1.w, cb0[3].y')                        # step count cap
    assert t[k - 1] == 'min r1.w, r2.w, r2.z' and t[k + 1] == 'ge r2.z, r1.w, l(1)', 'unexpected HBAO layout'
    pr.ins[k:k + 1] = [P.asm('mul r2.z, cb0[3].y, l(%r)' % steps), P.asm('min r1.w, r1.w, r2.z')]
    return pr.build(), 2

def patch_pcss(blob, k):
    """Widen the blocker-distance-driven PCSS penumbra by k (softer shadows far from contact)."""
    pr = P.Program(blob)
    t = pr.text(); n = 0
    import re
    for i in range(len(t) - 2, -1, -1):
        m = re.fullmatch(r'div (r\d+)\.w, (r\d+)\.z, \2\.w', t[i])
        if m and t[i + 1] == 'add %s.w, %s.w, l(0.0299999993)' % (m.group(1), m.group(1)):
            pr.ins.insert(i + 1, P.asm('mul %s.w, %s.w, l(%r)' % (m.group(1), m.group(1), k)))
            n += 1
    return (pr.build(), n) if n else (blob, 0)

def write_patched(src_path, dst_path, replacements):
    """Keep the original file layout; append replaced blobs to the end of the instance data."""
    b = bytearray(open(src_path, 'rb').read())
    magic, ver, icount, ioff, tcount, toff = struct.unpack_from('<4s5I', b, 0)
    nh, th, doff, dsize = struct.unpack_from('<4I', b, ioff)
    table_tail = bytes(b[ioff:])
    inst = bytearray(b[doff:doff + dsize])
    nptr, tptr, vsp, vsc, fsp, fsc = struct.unpack_from('<6I', inst, 0)
    cache = {}
    for key, p, c in (('vs', vsp, vsc), ('fs', fsp, fsc)):
        for i in range(c):
            e = p + 20 * i
            h, np_, dh, dp, ds = struct.unpack_from('<5I', inst, e)
            name = key + '/' + cstr(inst, np_)
            if name not in replacements: continue
            new = replacements[name]
            if new not in cache:
                while len(inst) % 16: inst.append(0)
                cache[new] = len(inst); inst += new
            # keep the original data hash: entries that shared bytecode before still share it after
            # patching, and anything in the game that looks shaders up by this hash keeps working
            struct.pack_into('<5I', inst, e, h, np_, dh, cache[new], len(new))
    while len(inst) % 4: inst.append(0)
    new_ioff = doff + len(inst)
    out = bytearray(b[:doff]) + inst
    struct.pack_into('<I', out, 12, new_ioff)
    out += table_tail
    struct.pack_into('<I', out, new_ioff + 12, len(inst))
    open(dst_path, 'wb').write(out)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('src'); ap.add_argument('dst')
    ap.add_argument('--hbao-dirs', type=float, default=0.0, help='multiply HBAO direction count (e.g. 1.5)')
    ap.add_argument('--hbao-steps', type=float, default=0.0, help='multiply HBAO step cap (e.g. 1.5)')
    ap.add_argument('--pcss', type=float, default=0.0, help='multiply PCSS penumbra width (e.g. 1.5)')
    a = ap.parse_args()
    lib = read(a.src)
    reps = {}; report = []
    if a.hbao_dirs or a.hbao_steps:
        for s in lib['fs']:
            if s['name'] == 'hbao_main':
                reps['fs/hbao_main'], n = patch_hbao(s['data'], a.hbao_dirs or 1.0, a.hbao_steps or 1.0)
                report.append('HBAO: directions x%s, steps x%s' % (a.hbao_dirs or 1.0, a.hbao_steps or 1.0))
    if a.pcss:
        cnt = 0
        for s in lib['fs']:
            new, n = patch_pcss(s['data'], a.pcss)
            if n: reps['fs/' + s['name']] = new; cnt += 1
        report.append('PCSS soft shadows x%s: %d shaders patched' % (a.pcss, cnt))
    write_patched(a.src, a.dst, reps)
    print('\n'.join(report)); print('wrote', a.dst)

if __name__ == '__main__':
    main()

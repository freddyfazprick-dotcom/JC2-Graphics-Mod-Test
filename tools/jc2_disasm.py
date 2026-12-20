#!/usr/bin/env python3
"""
jc2_disasm - whole-program disassembly of JustCause2.exe (32-bit), named and cross-referenced for modding.

  python jc2_disasm.py <JustCause2.exe> <out dir> [--map known_names.txt]

What it finds and names (nothing is guessed from outside the exe):
  * functions: entry point, every direct call target, every vtable slot, every Lua binding, code pointers in data
  * RTTI: every C++ class with a vtable (MSVC Complete Object Locators), its bases, and its virtual functions
    (Class::vf<N>); a function shared by several vtables keeps the first name and lists the rest
  * Lua bindings: tolua registrations (push fn / push "name" / call register) -> lua_<Name>
  * tolua wrappers that name themselves in their error text ("ferror in function 'X'")
  * imports: every call through the import table is shown as dll!function
  * strings (ASCII and UTF-16) referenced by code: shown inline and indexed
  * switch jump tables inside .text are shown as data, not garbage instructions
  * known_names.txt (address name [comment]) for names found by hand, e.g. g_CWorldTime

Output (game-derived: keep it private, never commit it):
  asm/<range>.asm      the listing, one file per 1 MB of code, every function with its callers
  functions.csv        address,size,name,kind,callers,callees,strings
  classes.txt          classes, bases, vtables, virtual functions
  strings.csv          string -> functions that use it
  lua_bindings.csv     Lua name -> function
  imports.csv          import -> calling functions
  ghidra_apply_names.py / ida_apply_names.idc   load the names into Ghidra or IDA
"""
import argparse, bisect, collections, csv, os, re, struct, sys, time
import capstone, pefile

HEX = re.compile(r'0x[0-9a-f]+')


class Exe:
    def __init__(self, path):
        self.pe = pefile.PE(path, fast_load=False)
        self.base = self.pe.OPTIONAL_HEADER.ImageBase
        self.img = self.pe.get_memory_mapped_image()
        self.secs = {}
        for s in self.pe.sections:
            n = s.Name.rstrip(b'\0').decode('latin1')
            lo = self.base + s.VirtualAddress
            self.secs[n] = (lo, lo + max(s.Misc_VirtualSize, s.SizeOfRawData))
        self.text = self.secs['.text']
        self.entry = self.base + self.pe.OPTIONAL_HEADER.AddressOfEntryPoint
        self.imports = {}
        for d in getattr(self.pe, 'DIRECTORY_ENTRY_IMPORT', []):
            dll = d.dll.decode('latin1')
            for i in d.imports:
                nm = i.name.decode('latin1') if i.name else f'ord{i.ordinal}'
                self.imports[i.address] = f'{dll}!{nm}'

    def in_text(self, a): return self.text[0] <= a < self.text[1]
    def in_data(self, a):
        return any(lo <= a < hi for n, (lo, hi) in self.secs.items() if n in ('.rdata', '.data'))
    def u32(self, a):
        o = a - self.base
        return struct.unpack_from('<I', self.img, o)[0] if 0 <= o <= len(self.img) - 4 else None
    def bytes(self, a, n):
        o = a - self.base
        return self.img[o:o + n]


def demangle_class(raw):
    """'.?AVCSun@CRenderBlock@NGraphicsEngine@@' -> 'NGraphicsEngine::CRenderBlock::CSun' (templates kept short)."""
    s = raw[4:] if raw.startswith(('.?AV', '.?AU')) else raw
    if s.endswith('@@'): s = s[:-2]
    if s.startswith('?$'):                       # template: name@args... keep it readable, not exact
        return 'tmpl<' + s[2:].split('@')[0] + '>' + ('<' + s.split('@V', 1)[1].split('@')[0] + '>' if '@V' in s else '')
    parts = [p for p in s.split('@') if p]
    return '::'.join(reversed(parts))


def find_strings(exe):
    strs = {}
    for n in ('.rdata', '.data'):
        lo, hi = exe.secs[n]
        b = exe.bytes(lo, hi - lo)
        for m in re.finditer(rb'[\x20-\x7e\t\r\n]{4,}\x00', b):
            strs[lo + m.start()] = m.group()[:-1].decode('latin1')
        for m in re.finditer(rb'(?:[\x20-\x7e]\x00){4,}\x00\x00', b):
            if (lo + m.start()) not in strs:
                strs[lo + m.start()] = 'L"' + m.group()[:-2].decode('utf-16le', 'replace') + '"'
    return strs


def find_rtti(exe, strs):
    """MSVC x86 RTTI: TypeDescriptor = name string - 8; COL{sig 0, off, cdoff, pTD, pCHD}; vtable[-1] = COL."""
    tds = {a - 8: demangle_class(s) for a, s in strs.items() if s.startswith(('.?AV', '.?AU'))}
    lo, hi = exe.secs['.rdata']
    rd = exe.bytes(lo, hi - lo)
    cols = {}
    for o in range(0, len(rd) - 20, 4):
        sig, off, cdo, ptd, pchd = struct.unpack_from('<5I', rd, o)
        if sig == 0 and ptd in tds and exe.in_data(pchd) and off < 0x10000:
            cols[lo + o] = (tds[ptd], off, pchd)
    classes = collections.OrderedDict()
    vt_of = {}
    for o in range(0, len(rd) - 8, 4):
        p = struct.unpack_from('<I', rd, o)[0]
        if p in cols:
            vt = lo + o + 4
            funcs = []
            a = vt
            while True:
                f = exe.u32(a)
                if f is None or not exe.in_text(f): break
                if a != vt and a in cols: break
                funcs.append(f); a += 4
                if len(funcs) > 2000: break
            if not funcs: continue
            name, off, pchd = cols[p]
            # bases from the class hierarchy descriptor
            bases = []
            try:
                nb = exe.u32(pchd + 8); arr = exe.u32(pchd + 12)
                for i in range(1, min(nb or 0, 64)):
                    bcd = exe.u32(arr + 4 * i)
                    td = exe.u32(bcd)
                    if td in tds: bases.append(tds[td])
            except Exception:
                pass
            classes.setdefault(name, {'vtables': [], 'bases': bases})
            classes[name]['vtables'].append((vt, off, funcs))
            vt_of[vt] = name
    return classes, vt_of


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('exe'); ap.add_argument('out')
    ap.add_argument('--map', help='known names: "0xADDR name [comment]" per line')
    ap.add_argument('--chunk', type=lambda x: int(x, 0), default=0x100000)
    a = ap.parse_args()
    t0 = time.time()
    exe = Exe(a.exe)
    os.makedirs(os.path.join(a.out, 'asm'), exist_ok=True)
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    tlo, thi = exe.text
    code = exe.bytes(tlo, thi - tlo)

    def log(*x): print(f'[{time.time() - t0:6.1f}s]', *x, flush=True)

    strs = find_strings(exe)
    log(f'{len(strs)} strings')
    classes, vt_of = find_rtti(exe, strs)
    log(f'{len(classes)} classes with vtables')

    names, kinds, notes = {}, {}, collections.defaultdict(list)
    def name(addr, n, kind, force=False):
        if addr in names and not force:
            if names[addr] != n: notes[addr].append(f'also {n}')
            return
        names[addr] = n; kinds[addr] = kind

    known_globals = {}
    if a.map and os.path.exists(a.map):
        for line in open(a.map, encoding='utf-8'):
            line = line.split('#', 1)[0].strip()
            if not line: continue
            p = line.split(None, 2)
            ad = int(p[0], 16)
            if exe.in_text(ad): name(ad, p[1], 'known', force=True)
            else: known_globals[ad] = p[1]
            if len(p) > 2: notes[ad].append(p[2])

    name(exe.entry, 'entry_point', 'entry')
    for cname, c in classes.items():
        for vt, off, funcs in c['vtables']:
            tag = cname if off == 0 else f'{cname}@{off:#x}'
            for i, f in enumerate(funcs):
                name(f, f'{tag}::vf{i}', 'virtual')

    # ---------------------------------------------------------------- pass 1: linear sweep for calls and pointers
    starts = set(names)
    calls_to = collections.defaultdict(set)      # target -> call sites
    # sweep once to find switch jump tables (MSVC puts them inside .text, right after the function),
    # then sweep again around them so the instructions after a table stay aligned
    jt_data = {}                                 # address -> comment
    for (ad, sz, mn, op) in md.disasm_lite(code, tlo):
        if mn == 'jmp' and '*4 + 0x' in op:
            m = re.search(r'\*4 \+ (0x[0-9a-f]+)\]', op)
            if m:
                tb = int(m.group(1), 16)
                if exe.in_text(tb) and tb not in jt_data:
                    k = 0
                    while k < 1024:
                        e = exe.u32(tb + 4 * k)
                        if e is None or not exe.in_text(e) or abs(e - ad) > 0x20000: break
                        jt_data[tb + 4 * k] = f'case {k} -> {e:#x}'; k += 1
    insns = []                                   # (addr, size, mnem, ops); mnem 'dd' = jump-table entry
    pos = tlo
    def sweep(lo, hi):
        p = lo
        while p < hi:
            last = p
            for (ad, sz, mn, op) in md.disasm_lite(code[p - tlo:hi - tlo], p):
                insns.append((ad, sz, mn, op)); last = ad + sz
            if last >= hi: break
            insns.append((last, 1, 'db', f'{code[last - tlo]:#04x}'))   # undecodable byte
            p = last + 1
    for tb in sorted(jt_data):
        if tb < pos: continue
        sweep(pos, tb)
        insns.append((tb, 4, 'dd', f'{exe.u32(tb):#x}'))
        pos = tb + 4
    sweep(pos, thi)
    insns.sort()
    log(f'{len(insns)} instructions, {len(jt_data)} jump-table entries')
    addr_idx = [i[0] for i in insns]
    for ad, sz, mn, op in insns:
        if mn == 'call' and op.startswith('0x'):
            t = int(op, 16)
            if exe.in_text(t): calls_to[t].add(ad); starts.add(t)
    # code pointers stored in data that land on a padded boundary
    for n in ('.rdata', '.data'):
        lo, hi = exe.secs[n]
        b = exe.bytes(lo, hi - lo)
        for o in range(0, len(b) - 3, 4):
            p = struct.unpack_from('<I', b, o)[0]
            if exe.in_text(p) and (p & 0xf) == 0 and exe.bytes(p - 1, 1) in (b'\xcc', b'\xc3', b'\x90'):
                starts.add(p)
    # padded function starts the sweep shows (after int3/ret padding, 16-aligned, a push ebp or sub esp...)
    for i in range(1, len(insns)):
        ad, sz, mn, op = insns[i]
        if ad & 0xf == 0 and insns[i - 1][2] in ('int3', 'ret', 'nop') and mn not in ('int3', 'nop', 'add'):
            starts.add(ad)

    # Lua: push fn ; push "name" ; push esi ; call register   (find the register function by its pattern)
    reg_fns = collections.Counter()
    for i in range(3, len(insns)):
        ad, sz, mn, op = insns[i]
        if mn == 'call' and op.startswith('0x') and insns[i - 1][2] == 'push' and insns[i - 2][2] == 'push' and insns[i - 3][2] == 'push':
            s2, s3 = insns[i - 2][3], insns[i - 3][3]
            if s2.startswith('0x') and s3.startswith('0x') and int(s2, 16) in strs and exe.in_text(int(s3, 16)):
                reg_fns[op] += 1
    lua = []
    for reg, cnt in reg_fns.most_common(4):
        if cnt < 50: break
        name(int(reg, 16), f'lua_register_function_{len(lua) and "b" or "a"}', 'lua-api')
        for i in range(3, len(insns)):
            if insns[i][2] == 'call' and insns[i][3] == reg and insns[i - 2][3].startswith('0x') and insns[i - 3][3].startswith('0x'):
                nm, fn = int(insns[i - 2][3], 16), int(insns[i - 3][3], 16)
                if nm in strs and exe.in_text(fn):
                    ln = re.sub(r'\W', '_', strs[nm])
                    lua.append((strs[nm], fn, insns[i][0]))
                    name(fn, f'lua_{ln}', 'lua'); starts.add(fn)
    log(f'{len(lua)} Lua bindings')

    for t in starts:
        if t not in names: names[t] = f'sub_{t:x}'; kinds[t] = 'sub'
    fstarts = sorted(t for t in names if exe.in_text(t))

    # tolua wrappers name themselves: "#ferror in function 'X'." / "invalid 'self' in function 'X'"
    ferr = {ad: m.group(1) for ad, s in strs.items() for m in [re.search(r"in function '([^']+)'", s)] if m}

    # ---------------------------------------------------------------- pass 2: per function
    def owner(ad):
        k = bisect.bisect_right(fstarts, ad) - 1
        return fstarts[k] if k >= 0 else None
    callers = collections.defaultdict(set); callees = collections.defaultdict(set)
    fstr = collections.defaultdict(set); str_users = collections.defaultdict(set)
    imp_users = collections.defaultdict(set); gl_users = collections.defaultdict(set)
    for ad, sz, mn, op in insns:
        f = owner(ad)
        if f is None: continue
        if mn == 'call':
            if op.startswith('0x'):
                t = int(op, 16)
                if t in names: callers[t].add(f); callees[f].add(t)
            m = re.search(r'dword ptr \[(0x[0-9a-f]+)\]', op)
            if m and int(m.group(1), 16) in exe.imports: imp_users[exe.imports[int(m.group(1), 16)]].add(f)
        for h in HEX.findall(op):
            v = int(h, 16)
            if v in strs: fstr[f].add(v); str_users[v].add(f)
            if v in known_globals: gl_users[v].add(f)
            if v in ferr and kinds.get(f) == 'sub':
                names[f] = f'tolua_{re.sub(r"\W", "_", ferr[v])}'; kinds[f] = 'tolua'
    log('cross-references done')

    # ---------------------------------------------------------------- singletons
    # CSingle<T>: the destructor clears the static instance pointer ("mov dword ptr [g_T], 0"). Look in the
    # destructor (vf0 of the class's own vtable) and the functions it calls directly.
    idx_of = {ad: k for k, (ad, *_r) in enumerate(insns)}
    fend = {f: (fstarts[k + 1] if k + 1 < len(fstarts) else thi) for k, f in enumerate(fstarts)}
    def body(f):
        k = idx_of.get(f)
        while k is not None and k < len(insns) and insns[k][0] < fend[f]:
            yield insns[k]; k += 1
    dlo, dhi = exe.secs['.data']
    singletons = {}
    for cname, c in classes.items():
        if not any('CSingle' in b for b in c['bases']): continue
        own = [funcs for vt, off, funcs in c['vtables'] if off == 0]
        if not own: continue
        todo = [own[0][0]]
        todo += [int(op, 16) for (_a, _s, mn, op) in body(own[0][0]) if mn == 'call' and op.startswith('0x') and int(op, 16) in fend]
        for f in todo[:8]:
            for (_a, _s, mn, op) in body(f):
                m = re.fullmatch(r'dword ptr \[(0x[0-9a-f]+)\], 0', op) if mn == 'mov' else None
                if m and dlo <= int(m.group(1), 16) < dhi:
                    g = int(m.group(1), 16)
                    if g not in known_globals:
                        singletons[g] = cname
                        known_globals[g] = 'g_' + re.sub(r'\W', '_', cname.split('::')[-1])
                        notes[g].append(f'{cname}* singleton instance')
                    break
            else:
                continue
            break
    # CAppSystemCreator<T>::vf1 creates T: "cmp [g_T], 0 ... mov [g_T], eax"
    for cname, c in classes.items():
        m = re.fullmatch(r'tmpl<CAppSystemCreator><(\w+)>', cname)
        if not m: continue
        target = m.group(1)
        full = next((k for k in classes if k == target or k.endswith('::' + target)), target)
        for vt, off, funcs in c['vtables']:
            if len(funcs) < 2: continue
            for (_a, _s, mn, op) in body(funcs[1]):
                mm = re.fullmatch(r'dword ptr \[(0x[0-9a-f]+)\], (eax|ecx|esi|edi)', op) if mn == 'mov' else None
                if mm and dlo <= int(mm.group(1), 16) < dhi:
                    g = int(mm.group(1), 16)
                    if g not in known_globals:
                        singletons[g] = full
                        known_globals[g] = 'g_' + re.sub(r'\W', '_', target)
                        notes[g].append(f'{full}* singleton instance (created by {cname}::vf1)')
                    break
    log(f'{len(singletons)} singleton instance pointers found')

    # ---------------------------------------------------------------- listing
    def label(v):
        if v in names: return names[v]
        if v in exe.imports: return exe.imports[v]
        if v in known_globals: return known_globals[v]
        return None

    def comment(op):
        out = []
        for h in HEX.findall(op):
            v = int(h, 16)
            if v in strs: out.append(repr(strs[v][:80]))
            elif v in exe.imports: out.append(exe.imports[v])
            elif v in known_globals: out.append(known_globals[v])
            elif v in vt_of: out.append(f'vtable {vt_of[v]}')
            elif v in names and not op.startswith('0x'): out.append(names[v])
            elif exe.in_text(v) and not op.startswith('0x') and owner(v) in names and owner(v) != v:
                out.append(f'{names[owner(v)]}+{v - owner(v):#x}')
        return out

    nfile = 0; fh = None; cur_chunk = None
    fset = set(fstarts)
    i = 0
    while i < len(insns):
        ad, sz, mn, op = insns[i]
        ch = (ad - tlo) // a.chunk
        if ch != cur_chunk:
            if fh: fh.close()
            cur_chunk = ch
            lo = tlo + ch * a.chunk
            fh = open(os.path.join(a.out, 'asm', f'{lo:08x}-{lo + a.chunk - 1:08x}.asm'), 'w', encoding='utf-8')
            fh.write(f'; JustCause2.exe .text {lo:#x}..{lo + a.chunk:#x} - generated by jc2_disasm.py (personal use, do not redistribute)\n')
            nfile += 1
        if ad in fset:
            fh.write(f'\n; ======================================================================\n')
            fh.write(f'; {names[ad]}   ({kinds.get(ad, "")})\n')
            for n_ in notes.get(ad, [])[:6]: fh.write(f';   {n_}\n')
            cs = sorted(callers.get(ad, ()))
            if cs: fh.write(f';   called by {len(cs)}: ' + ', '.join(names[c] for c in cs[:12]) + (' ...' if len(cs) > 12 else '') + '\n')
            fh.write(f'{names[ad]}:\n')
        if mn in ('dd', 'db'):
            fh.write(f'  {ad:08x}  {mn} {op}' + (f'        ; {jt_data[ad]}' if ad in jt_data else '') + '\n')
            i += 1
            continue
        lab = None
        if mn in ('call', 'jmp') or mn.startswith('j'):
            if op.startswith('0x'):
                t = int(op, 16)
                lab = label(t) or (f'{names[owner(t)]}+{t - owner(t):#x}' if exe.in_text(t) and owner(t) in names else None)
        cm = comment(op)
        hexb = exe.bytes(ad, sz).hex()
        line = f'  {ad:08x}  {hexb:<20s} {mn} {op}'
        extra = ([lab] if lab else []) + cm
        if extra: line = f'{line:<70s} ; ' + ' | '.join(extra)
        fh.write(line + '\n')
        i += 1
    if fh: fh.close()
    log(f'listing written ({nfile} files)')

    # ---------------------------------------------------------------- indexes
    sizes = {f: (fstarts[k + 1] if k + 1 < len(fstarts) else thi) - f for k, f in enumerate(fstarts)}
    with open(os.path.join(a.out, 'functions.csv'), 'w', newline='', encoding='utf-8') as f:
        w = csv.writer(f); w.writerow(['address', 'size', 'name', 'kind', 'callers', 'callees', 'strings'])
        for fa in fstarts:
            w.writerow([f'{fa:#x}', sizes[fa], names[fa], kinds.get(fa, ''), len(callers.get(fa, ())), len(callees.get(fa, ())),
                        ' | '.join(strs[s][:60] for s in sorted(fstr.get(fa, ()))[:6])])
    with open(os.path.join(a.out, 'classes.txt'), 'w', encoding='utf-8') as f:
        for cname, c in sorted(classes.items()):
            f.write(f'class {cname}' + (f' : {", ".join(c["bases"])}' if c['bases'] else '') + '\n')
            for vt, off, funcs in c['vtables']:
                f.write(f'  vtable {vt:#x} (subobject at +{off:#x}), {len(funcs)} virtual functions\n')
                for k, fn in enumerate(funcs): f.write(f'    [{k:3d}] {fn:#x} {names.get(fn, "")}\n')
    with open(os.path.join(a.out, 'strings.csv'), 'w', newline='', encoding='utf-8') as f:
        w = csv.writer(f); w.writerow(['address', 'string', 'used_by'])
        for s in sorted(str_users): w.writerow([f'{s:#x}', strs[s], ' '.join(names[u] for u in sorted(str_users[s]))])
    with open(os.path.join(a.out, 'lua_bindings.csv'), 'w', newline='', encoding='utf-8') as f:
        w = csv.writer(f); w.writerow(['lua_name', 'function', 'registered_at'])
        for n_, fn, at in sorted(lua): w.writerow([n_, f'{fn:#x}', f'{at:#x}'])
    with open(os.path.join(a.out, 'imports.csv'), 'w', newline='', encoding='utf-8') as f:
        w = csv.writer(f); w.writerow(['iat', 'import', 'used_by'])
        for iat, nm in sorted(exe.imports.items()):
            w.writerow([f'{iat:#x}', nm, ' '.join(names[u] for u in sorted(imp_users.get(nm, ())))])
    for ad, sz, mn, op in insns:
        for h in HEX.findall(op):
            v = int(h, 16)
            if v in singletons:
                f = owner(ad)
                if f is not None: gl_users[v].add(f)
    if known_globals:
        with open(os.path.join(a.out, 'globals.csv'), 'w', newline='', encoding='utf-8') as f:
            w = csv.writer(f); w.writerow(['address', 'name', 'note', 'used_by'])
            for g, n_ in sorted(known_globals.items()):
                w.writerow([f'{g:#x}', n_, ' '.join(notes.get(g, [])), ' '.join(names[u] for u in sorted(gl_users.get(g, ())))])
    # name import scripts
    def safe(n_): return re.sub(r'[^A-Za-z0-9_:@<>]', '_', n_)[:200]
    with open(os.path.join(a.out, 'ghidra_apply_names.py'), 'w', encoding='utf-8') as f:
        f.write('# Ghidra: Script Manager -> run with JustCause2.exe open. Applies jc2_disasm names.\n')
        f.write('from ghidra.program.model.symbol import SourceType\nnames = [\n')
        for fa in fstarts:
            if kinds.get(fa) != 'sub': f.write(f'  (0x{fa:x}, "{safe(names[fa]).replace("::", "__")}"),\n')
        for g, n_ in sorted(known_globals.items()): f.write(f'  (0x{g:x}, "{safe(n_)}"),\n')
        f.write(']\nfor a, n in names:\n    ad = toAddr(a)\n    fn = getFunctionAt(ad)\n'
                '    if fn is None and getInstructionAt(ad) is not None: fn = createFunction(ad, n)\n'
                '    if fn is not None: fn.setName(n, SourceType.USER_DEFINED)\n'
                '    else: createLabel(ad, n, True)\n')
    with open(os.path.join(a.out, 'ida_apply_names.idc'), 'w', encoding='utf-8') as f:
        f.write('#include <idc.idc>\nstatic main() {\n')
        for fa in fstarts:
            if kinds.get(fa) != 'sub': f.write(f'  add_func(0x{fa:x}); set_name(0x{fa:x}, "{safe(names[fa]).replace("::", "__")}", SN_NOWARN);\n')
        for g, n_ in sorted(known_globals.items()): f.write(f'  set_name(0x{g:x}, "{safe(n_)}", SN_NOWARN);\n')
        f.write('}\n')
    kc = collections.Counter(kinds.get(f, '') for f in fstarts)
    log(f'{len(fstarts)} functions: ' + ', '.join(f'{k} {v}' for k, v in kc.most_common()))


if __name__ == '__main__':
    main()

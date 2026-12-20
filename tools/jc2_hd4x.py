#!/usr/bin/env python3
"""
jc2_hd4x - real HD for JC2 containers: 4x textures (capped at the game's 2048 px limit) with POM height maps baked into
every normal map, in one pass.

  python jc2_hd4x.py <vanilla container> <out container> [--best <remaster container>] [--cache <dir>] [--weights <pth>]

Per texture (DDS inside the container):
  colour maps (diffuse, ao, mpm, ...)  Real-ESRGAN x4 (realesr-general-x4v3, numpy) from the GAME'S OWN texture (no
                                       compounding of earlier upscales); alpha upscaled with Lanczos; 1024 px and up
                                       only reach 2048 (Lanczos 2x, they are already detailed)
  normal maps (*_nrm*)                 from the remaster copy if there is one (it may carry material data in B),
                                       Lanczos to the new size, renormalised, height integrated from the normals
                                       (FFT Poisson, tileable) and stored 0..1 in alpha -> DXT5 (the remaster shaders'
                                       layout: RG normal, B material, A height)
  kept as is                           data textures (LUTs, gradients, noise), anything <= 32 px, non-power-of-two
Mip chains are rebuilt (colour in linear light, normals renormalised). Containers are written with the game's own packer
layout (jc2arc.sarc_write: 3 MB block rule) and re-read; every non-texture entry must be byte-identical.
Upscaled textures are cached by name (--cache) so a texture shared by many containers is upscaled once.
"""
import argparse, hashlib, io, os, struct, sys, tempfile
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc, jc2tex as T

MAXDIM = 2048
_net = None

def net(weights):
    global _net
    if _net is None:
        import esrgan_numpy as E
        cls = [v for v in E.__dict__.values() if isinstance(v, type) and hasattr(v, 'upscale')][0]
        _net = cls(weights)
    return _net

def dds_info(d):
    if d[:4] != b'DDS ': return None
    h, w = struct.unpack_from('<II', d, 12); mips = max(1, struct.unpack_from('<I', d, 28)[0])
    flags = struct.unpack_from('<I', d, 80)[0]
    fmt = d[84:88].decode('latin1') if flags & 4 else 'RGBA'
    caps2 = struct.unpack_from('<I', d, 112)[0]
    return w, h, mips, fmt, bool(caps2 & 0x200)          # cube maps are left alone

def decode(d):
    return np.asarray(Image.open(io.BytesIO(d)).convert('RGBA'), np.float32) / 255.0

def lanczos(img, w, h):
    out = [np.asarray(Image.fromarray(img[..., c].astype(np.float32), 'F').resize((w, h), Image.LANCZOS)) for c in range(img.shape[2])]
    return np.clip(np.stack(out, -1), 0, 1)

def cut(levels, w, h, mips):
    """stop the chain at the game's own smallest mip size (it often ends at 8x8 or 4x4, not 1x1)"""
    if mips <= 1: return levels[:1]
    smallest = max(1, min(w, h) >> (mips - 1))
    return [lv for lv in levels if min(lv.shape[0], lv.shape[1]) >= smallest] or levels[:1]

def encode(levels_u8, fmt):
    """DDS bytes for a mip chain (list of uint8 RGBA), via jc2tex.save."""
    fd, p = tempfile.mkstemp(suffix='.dds'); os.close(fd)
    try:
        T.save(p, levels_u8, fmt)
        return open(p, 'rb').read()
    finally:
        os.remove(p)

def is_normal(name):
    n = name.lower().rsplit('/', 1)[-1]
    return '_nrm' in n or n.endswith('_n.dds') or '_normal' in n

def upscale_texture(name, data, best, weights):
    """-> new DDS bytes, or None to keep the original."""
    info = dds_info(data)
    if not info: return None
    w, h, mips, fmt, cube = info
    if cube or T.is_data_texture(name) or max(w, h) <= 32 or (w & (w - 1)) or (h & (h - 1)): return None
    if fmt not in ('DXT1', 'DXT3', 'DXT5', 'RGBA'): return None
    f = min(4, MAXDIM // max(w, h))
    if f < 2: return None
    nw, nh = w * f, h * f
    if is_normal(name):
        src = best if (best is not None and dds_info(best)) else data
        img = lanczos(decode(src), nw, nh)
        n = T.decode_normal(img, True)
        # the alpha is free for height only if the game left it unused (DXT1, or constant), or the remaster put height there
        a0 = decode(data)[..., 3]
        free = fmt == 'DXT1' or float(a0.max() - a0.min()) < 0.02 or src is best
        if free:
            hgt = T.height_from_normal(n)
            lo, hi = np.percentile(hgt, 1), np.percentile(hgt, 99)
            alpha = np.clip((hgt - lo) / max(hi - lo, 1e-6), 0, 1)
        else:
            alpha = img[..., 3]                          # keep what the game stores there (spec/gloss mask...)
        out = T.encode_normal(n, True, alpha)
        out[..., 2] = img[..., 2]                        # material channel (B) as the remaster/game had it
        if mips > 1:
            levels = T.mip_chain(out, 'normal')          # renormalised normals + averaged alpha...
            bch = T.mip_chain(np.repeat(out[..., 2:3], 4, -1), 'data')   # ...and B gets its own plain-average chain
            for lv, bl in zip(levels, bch): lv[..., 2] = bl[..., 0]
        else:
            levels = [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
        return encode(cut(levels, w, h, mips), 'DXT5')
    img = decode(data)
    if max(w, h) <= 512:
        rgb = net(weights).upscale(np.ascontiguousarray(img[..., :3]))
        if f != 4: rgb = lanczos(rgb, nw, nh)
        rgb = 0.8 * rgb + 0.2 * lanczos(img[..., :3], nw, nh)   # keep some of the original grain (the net smooths it)
        a = lanczos(img[..., 3:], nw, nh)
        out = np.concatenate([np.clip(rgb, 0, 1), a], -1)
    else:
        out = lanczos(img, nw, nh)
    levels = T.mip_chain(out, 'color') if mips > 1 else [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
    return encode(cut(levels, w, h, mips), fmt)

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('vanilla'); ap.add_argument('out')
    ap.add_argument('--best'); ap.add_argument('--cache')
    ap.add_argument('--weights', default=os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'weights', 'realesr-general-x4v3.pth'))
    a = ap.parse_args()
    raw = open(a.vanilla, 'rb').read()
    _, _, comp, ver = jc2arc.sarc_read(raw)
    items, _, _ = jc2arc.sarc_files(raw)
    best = {}
    if a.best and os.path.exists(a.best):
        best = {n.lower(): d for n, d in jc2arc.sarc_files(open(a.best, 'rb').read())[0]}
    new = []; changed = 0; kept = 0
    for n, d in items:
        out = None
        if n.lower().endswith('.dds'):
            key = None
            if a.cache:
                os.makedirs(a.cache, exist_ok=True)
                key = os.path.join(a.cache, hashlib.sha1(n.lower().encode() + hashlib.sha1(d).digest()).hexdigest() + '.dds')
                if os.path.exists(key): out = open(key, 'rb').read()
            if out is None:
                try:
                    out = upscale_texture(n, d, best.get(n.lower()), a.weights)
                except Exception as e:
                    print(f'  keep {n}: {e}', flush=True); out = None
                if key and out: open(key, 'wb').write(out)
        if out: changed += 1
        else: kept += 1
        new.append((n, out or d))
    blob = jc2arc.sarc_write(new, comp, ver)
    back, _, _ = jc2arc.sarc_files(blob)
    assert [x for x, _ in back] == [x for x, _ in items], 'entry list changed'
    for (n0, d0), (n1, d1), (n2, d2) in zip(items, back, new):
        assert d1 == d2, f'{n1} did not read back'
        if not n0.lower().endswith('.dds'): assert d1 == d0, f'non-texture {n0} changed'
    open(a.out, 'wb').write(blob)
    print(f'{os.path.basename(a.out)}: {changed} textures upscaled/height-mapped, {kept} kept, '
          f'{len(raw) / 2**20:.1f} MB -> {len(blob) / 2**20:.1f} MB', flush=True)

if __name__ == '__main__':
    main()

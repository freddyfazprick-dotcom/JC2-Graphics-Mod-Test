#!/usr/bin/env python3
"""
jc2_complete - cover every remaining in-game texture the AI pass did not: material-property maps (_mpm), baked
ambient-occlusion maps (_aoc/_ao), small textures and stragglers. Each is enlarged 2x with a resampler that suits
what it stores, written in the game's own format, with mip levels exactly when the original had them.

  python jc2_complete.py <vanilla tex dir> <textures.json> <pack root>

  colour      linear-light Lanczos + gentle detail recovery (unsharp in log luminance), colour preserved
  normal      slopes resampled, re-normalised, same X/Y or XYZ encoding
  data-like   (_mpm, _aoc, _ao, _spc, masks) plain Lanczos on the stored values, no gamma, no sharpening
World-data textures (jc2tex.DATA_TEXTURES) are never touched.
"""
import os, sys, glob, json, struct
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T

def lanczos(ch, w, h):
    return np.asarray(Image.fromarray(ch.astype(np.float32), 'F').resize((w, h), Image.LANCZOS), np.float32)

def up_rgba(img, w, h, linear):
    c = img.copy()
    if linear: c[..., :3] = T.to_linear(c[..., :3])
    out = np.stack([lanczos(c[..., k], w, h) for k in range(4)], -1)
    out = np.clip(out, 0, 1)
    if linear: out[..., :3] = T.to_srgb(out[..., :3])
    return out

def recover_detail(rgb, amount=0.35):
    L = np.log(T.to_linear(rgb) @ T.LUMA + 1e-3)
    hp = L - T.gauss_wrap(L, 1.2)
    gain = np.exp(np.clip(hp * amount, -0.25, 0.25))[..., None]
    return T.to_srgb(T.to_linear(rgb) * gain)

def kind_of(name):
    n = name.lower()
    if n.endswith(('_nrm.dds', '_normal.dds')) or 'normalatlas' in n: return 'normal'
    if any(k in n for k in ('_mpm', '_aoc', '_ao.', '_spc', 'mask', '_alpha')): return 'data'
    return 'color'

def main():
    vdir, inv_path, root = sys.argv[1:4]
    inv = json.load(open(inv_path))
    loose = {n for n, v in inv.items() if any(x[1] is None for x in v)}
    have = {os.path.basename(p).lower() for p in glob.glob(os.path.join(root, '**', 'dropzone', '*.dds'), recursive=True)}
    done = {'color': 0, 'normal': 0, 'data': 0}; skipped = []
    for p in sorted(glob.glob(os.path.join(vdir, '*.dds'))):
        name = os.path.basename(p).lower()
        if name in have or T.is_data_texture(name): continue
        b = open(p, 'rb').read(128)
        h, w = struct.unpack_from('<II', b, 12); mips = struct.unpack_from('<I', b, 28)[0]
        if struct.unpack_from('<I', b, 112)[0] & 0x200: skipped.append((name, 'cube map')); continue
        fmt = T.dds_format(p)
        if fmt not in ('DXT1', 'DXT3', 'DXT5', 'RGBA'): skipped.append((name, fmt)); continue
        try: img = T.load(p)
        except Exception as e: skipped.append((name, str(e))); continue
        kind = kind_of(name); W, H = w * 2, h * 2
        if kind == 'normal':
            rg = img[..., 2].mean() < 0.1
            n = T.decode_normal(img, rg)
            s = n[..., :2] / np.maximum(n[..., 2:3], 0.2)
            s2 = np.stack([lanczos(s[..., k], W, H) for k in range(2)], -1)
            out = T.encode_normal(np.concatenate([s2, np.ones_like(s2[..., :1])], -1), rg, np.clip(lanczos(img[..., 3], W, H), 0, 1))
            T.RG_MODE = rg
        elif kind == 'data':
            out = up_rgba(img, W, H, linear=False)
        else:
            out = up_rgba(img, W, H, linear=True)
            out[..., :3] = recover_detail(out[..., :3])
        if fmt == 'DXT1' and (img[..., 3] < 0.5).any(): out[..., 3] = (out[..., 3] > 0.5).astype(np.float32)
        levels = T.mip_chain(out, {'color': 'color', 'normal': 'normal', 'data': 'data'}[kind]) if mips > 1 else \
                 [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
        dst = os.path.join(root, 'Install' if name in loose else 'Bundle Textures (after the test)', 'dropzone')
        os.makedirs(dst, exist_ok=True)
        T.save(os.path.join(dst, os.path.basename(p)), levels, fmt)
        done[kind] += 1
    print('covered:', done, 'skipped:', len(skipped), skipped[:10])

if __name__ == '__main__':
    main()

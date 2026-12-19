#!/usr/bin/env python3
"""
jc2finalize - turn AI-upscaled colour textures into game-ready JC2 DDS files, colour-locked to the originals,
and upgrade each matching normal map (2x, plus fine relief taken from the new colour detail).

  python jc2finalize.py <original tex dir> <upscaled .npy dir> <out dropzone dir>
"""
import os, sys, glob, json
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T
from jc2photoscan import rgb_to_lab, lab_to_rgb

def colour_lock(new, ref, spread=0.85):
    """Match the upscale's Lab mean exactly and its spread mostly, so the game keeps its original colours."""
    ln, lr = rgb_to_lab(new), rgb_to_lab(ref)
    mn, sn = ln.reshape(-1, 3).mean(0), ln.reshape(-1, 3).std(0) + 1e-3
    mr, sr = lr.reshape(-1, 3).mean(0), lr.reshape(-1, 3).std(0) + 1e-3
    gain = 1 + (sr / sn - 1) * spread
    return lab_to_rgb((ln - mn) * gain + mr)

def resize_f(ch, w, h):
    return np.asarray(Image.fromarray(ch.astype(np.float32), 'F').resize((w, h), Image.BICUBIC), np.float32)

def upgrade_normal(nrm, dif_up):
    """nrm: original normal map (HxWx4); dif_up: upscaled colour (2Hx2W). Returns 2x normal map in the same encoding."""
    h, w = nrm.shape[:2]
    rg = nrm[..., 2].mean() < 0.1                                  # X/Y only (Z rebuilt in shader) vs full XYZ
    n = T.decode_normal(nrm, rg)
    slope = n[..., :2] / np.maximum(n[..., 2:3], 0.2)
    up = np.stack([resize_f(slope[..., k], w * 2, h * 2) for k in range(2)], -1)
    # fine relief from the new colour detail, sign-matched to this map's convention
    L = np.log(T.to_linear(dif_up[..., :3]) @ T.LUMA + 0.01)
    L = L - T.gauss_wrap(L, 1.5)
    gx = (np.roll(L, -1, 1) - np.roll(L, 1, 1)) * 0.5
    gy = (np.roll(L, -1, 0) - np.roll(L, 1, 0)) * 0.5
    cx = np.corrcoef(gx.ravel(), up[..., 0].ravel())[0, 1]
    cy = np.corrcoef(gy.ravel(), up[..., 1].ravel())[0, 1]
    if np.isfinite(cx) and np.isfinite(cy) and abs(cx) + abs(cy) > 0.04:
        det = np.stack([gx * np.sign(cx), gy * np.sign(cy)], -1)
        k = 0.3 * np.sqrt((slope ** 2).mean() / max((det ** 2).mean(), 1e-8))
        up = up + det * min(k, 4.0)
    alpha = resize_f(nrm[..., 3], w * 2, h * 2)
    out = T.encode_normal(np.concatenate([up, np.ones_like(up[..., :1])], -1), rg, np.clip(alpha, 0, 1))
    return out, rg

def main():
    src, upd, out = sys.argv[1:4]
    os.makedirs(out, exist_ok=True)
    report = {'colour': [], 'normal': [], 'skipped': []}
    for npy in sorted(glob.glob(os.path.join(upd, '*.npy'))):
        name = os.path.basename(npy)[:-4]
        if T.is_data_texture(name):
            report['skipped'].append(name + ' (data texture)'); continue
        orig_path = os.path.join(src, name + '.dds')
        orig = T.load(orig_path); fmt = T.dds_format(orig_path)
        up = np.load(npy).astype(np.float32)
        ref = np.asarray(Image.fromarray((orig[..., :3] * 255).astype(np.uint8)).resize(up.shape[1::-1], Image.LANCZOS), np.float32) / 255
        rgb = colour_lock(up[..., :3], ref)
        a = np.clip(up[..., 3:], 0, 1)
        if fmt == 'DXT1' and (orig[..., 3] < 0.5).any():
            a = (a > 0.5).astype(np.float32)                       # DXT1 cut-out: keep alpha binary
        img = np.concatenate([rgb, a], -1)
        if fmt not in ('DXT1', 'DXT3', 'DXT5', 'RGBA'):
            fmt = 'RGBA' if fmt.startswith('RGB') else 'DXT5'
        T.save(os.path.join(out, name + '.dds'), T.mip_chain(img, 'color'), fmt)
        report['colour'].append(name)
        # matching normal map
        for suffix in ('_nrm', '_normal'):
            base = name[:-4] if name.endswith('_dif') else name
            npath = os.path.join(src, base + suffix + '.dds')
            if os.path.exists(npath):
                nrm = T.load(npath)
                if nrm.shape[0] * 2 != img.shape[0] or nrm.shape[1] * 2 != img.shape[1]:
                    report['skipped'].append(base + suffix); continue
                new, rg = upgrade_normal(nrm, img)
                T.RG_MODE = rg
                nf = T.dds_format(npath)
                T.save(os.path.join(out, base + suffix + '.dds'), T.mip_chain(new, 'normal'), nf if nf in ('DXT1', 'DXT3', 'DXT5', 'RGBA') else 'DXT5')
                report['normal'].append(base + suffix)
    json.dump(report, open(os.path.join(out, '..', 'finalize_report.json'), 'w'), indent=1)
    print('colour textures:', len(report['colour']), ' normal maps:', len(report['normal']), ' skipped:', len(report['skipped']))

if __name__ == '__main__':
    main()

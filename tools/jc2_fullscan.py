#!/usr/bin/env python3
"""
jc2_fullscan - optional full photoscan replacement for JC2's tileable world materials.

  python jc2_fullscan.py <jobs.json> <vanilla tex dir> <scan dir (diff/, nor/)> <out dropzone> [--workers 4]

Each job names a JC2 texture and its matched CC0 Poly Haven photoscan (same material family, closest appearance).
  colour:  the scan replaces the texture, then is colour-locked to JC2's original (Lab mean and 85 % of the spread)
           and checked against real-world albedo (3-90 %), so the game's palette and art direction stay
  normal:  the scan's own normal map replaces the matching _nrm. Both use the OpenGL convention (measured: JC2 x-/y+
           over 336 maps, Poly Haven the same). The game map's encoding (XY or XYZ) and alpha are kept
Format, size and mip layout follow the pack's current file, so nothing the game expects changes.
"""
import os, sys, json, struct, argparse
import numpy as np
from PIL import Image
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T
from jc2finalize import colour_lock
from jc2_albedo import soft_limit

def orient(img, rot, flip, normal=False):
    """apply the matched orientation (np.rot90 k times, then a horizontal flip). For OpenGL normal maps the vectors
    turn with the image: a 90-degree CCW turn maps (x, y) -> (-y, x); a horizontal flip negates x."""
    img = np.rot90(img, rot).copy()
    if normal:
        for _ in range(rot % 4): img[..., 0], img[..., 1] = -img[..., 1].copy(), img[..., 0].copy()
    if flip:
        img = img[:, ::-1].copy()
        if normal: img[..., 0] = -img[..., 0]
    return img

def mips_of(p): return struct.unpack_from('<I', open(p, 'rb').read(32), 28)[0]

def process(args):
    job, vdir, sdir, out = args
    name, path, scan = job['texture'], job['path'], job['scan']
    cur = T.load(path); fmt = T.dds_format(path); h, w = cur.shape[:2]
    van = T.load(os.path.join(vdir, name))[..., :3]
    rot, flip = job.get('rot', 0), job.get('flip', False)
    src = orient(np.asarray(Image.open(os.path.join(sdir, 'diff', scan + '.jpg')).convert('RGB'), np.float32) / 255, rot, flip)
    sc = np.asarray(Image.fromarray((src * 255).astype(np.uint8)).resize((w, h), Image.LANCZOS), np.float32) / 255
    ref = np.asarray(Image.fromarray((van * 255).astype(np.uint8)).resize((w, h), Image.LANCZOS), np.float32) / 255
    rgb = colour_lock(sc, ref)
    # HYBRID when the scan's layout only loosely matches JC2's (planks, shingles, panels): keep JC2's own large-scale
    # structure down to 1/128 of the texture (gaps, seams, edges) and take only the scan's finest photographic detail
    if job.get('structure', 1.0) < 0.22:
        sig = max(w, h) / 128.0
        lin_j = T.to_linear(np.clip(ref, 0, 1)); lin_s = T.to_linear(np.clip(rgb, 0, 1))
        low_j = np.stack([T.gauss_wrap(lin_j[..., k], sig) for k in range(3)], -1)
        low_s = np.stack([T.gauss_wrap(lin_s[..., k], sig) for k in range(3)], -1)
        rgb = T.to_srgb(np.clip(low_j * (lin_s / np.maximum(low_s, 1e-4)), 0, 1))
    lin = T.to_linear(np.clip(rgb, 0, 1)); L = lin @ T.LUMA
    rgb = T.to_srgb(lin * (soft_limit(L) / np.maximum(L, 1e-5))[..., None])
    out_img = np.concatenate([rgb, cur[..., 3:]], -1)
    lv = T.mip_chain(out_img, 'color') if mips_of(path) > 1 else [np.clip(np.round(out_img * 255), 0, 255).astype(np.uint8)]
    T.save(os.path.join(out, os.path.basename(path)), lv, fmt)
    nrm_done = False
    npth = path.replace('_dif.dds', '_nrm.dds'); nscan = os.path.join(sdir, 'nor', scan + '.jpg')
    if os.path.exists(npth) and os.path.exists(nscan):
        cn = T.load(npth); nfmt = T.dds_format(npth); nh, nw = cn.shape[:2]
        rg = cn[..., 2].mean() < 0.1
        sn0 = orient(np.asarray(Image.open(nscan).convert('RGB'), np.float32) / 255 * 2 - 1, rot, flip, normal=True)
        sn = np.stack([np.asarray(Image.fromarray(sn0[..., k].astype(np.float32), 'F').resize((nw, nh), Image.LANCZOS)) for k in range(3)], -1)
        sn /= np.maximum(np.linalg.norm(sn, axis=-1, keepdims=True), 1e-5)
        if job.get('structure', 1.0) < 0.22:            # hybrid relief: JC2's large-scale normals + the scan's fine relief
            sig = max(nw, nh) / 128.0
            jn = T.decode_normal(cn, rg); js = jn[..., :2] / np.maximum(jn[..., 2:3], 0.2); ss = sn[..., :2] / np.maximum(sn[..., 2:3], 0.2)
            mix = np.stack([T.gauss_wrap(js[..., k], sig) + ss[..., k] - T.gauss_wrap(ss[..., k], sig) for k in range(2)], -1)
            sn = np.concatenate([mix, np.ones_like(mix[..., :1])], -1); sn /= np.linalg.norm(sn, axis=-1, keepdims=True)
        enc = T.encode_normal(sn, rg, cn[..., 3]); T.RG_MODE = rg
        nl = T.mip_chain(enc, 'normal') if mips_of(npth) > 1 else [np.clip(np.round(enc * 255), 0, 255).astype(np.uint8)]
        T.save(os.path.join(out, os.path.basename(npth)), nl, nfmt); nrm_done = True
    return name, scan, nrm_done, ('hybrid' if job.get('structure', 1.0) < 0.22 else 'full')

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('jobs'); ap.add_argument('vanilla'); ap.add_argument('scans'); ap.add_argument('out'); ap.add_argument('--workers', type=int, default=4)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    jobs = json.load(open(a.jobs))
    with Pool(a.workers) as pool: res = pool.map(process, [(j, a.vanilla, a.scans, a.out) for j in jobs])
    json.dump([{'texture': n, 'photoscan': s, 'normal_map_replaced': b, 'mode': m} for n, s, b, m in res],
              open(os.path.join(a.out, '..', 'photoscans_used.json'), 'w'), indent=1)
    print('materials with photoscans:', len(res), '| full replacements:', sum(r[3] == 'full' for r in res), '| hybrids (JC2 layout + scan detail):', sum(r[3] == 'hybrid' for r in res), '| normal maps:', sum(r[2] for r in res))

if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""
jc2_photodetail - give JC2's tileable world materials (concrete, metal, wood, plaster, roofing, rock, bark, fabric,
asphalt...) real photographic micro-detail from CC0 photoscans (Poly Haven), and matching relief in their normal maps.

  python jc2_photodetail.py <candidates.json> <scan dir with *.jpg> <assets.json> [--workers 4]

For each texture the closest scan is chosen by material family (from the texture's name, then Poly Haven categories)
and by appearance (Lab colour statistics + coarseness at four scales). Only the scan's fine detail (features smaller
than ~1/200 of the texture: grain, pores, fibres) is blended into the texture's own fine band, in log luminance, so the game's colours,
layout and large shapes are kept exactly; the result is renormalised to the texture's original mean.
"""
import os, sys, json, glob, argparse
import numpy as np
from PIL import Image
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T
from jc2photoscan import features, W as FW

FAMILIES = [  # (name keywords, Poly Haven categories)
    (('metal', 'steel', 'plate', 'hull', 'grip', 'deck_walk', 'elevatordoor', 'mplates'), {'metal'}),
    (('conc', 'fundament', 'runway', 'concblock', 'cement'), {'concrete', 'plaster-concrete'}),
    (('asphalt', 'road'), {'asphalt', 'road'}),
    (('wood', 'plank', 'deck', 'crate', 'board'), {'wood', 'raw wood'}),
    (('bark', 'trunk'), {'bark'}),
    (('carpet', 'tarp', 'fabric', 'cloth', 'canvas'), {'fabric'}),
    (('plaster', 'wall', 'wallpaper'), {'plaster', 'plaster-concrete', 'wall'}),
    (('rock', 'stone', 'cliff', 'coral'), {'rock', 'sandstone'}),
    (('moss', 'dirt', 'ground', 'soil', 'mud'), {'terrain', 'natural'}),
]
EXCLUDE = ('roof', 'thatch', 'shingle', 'brick', 'tile', 'wheel', 'steering', 'monitor', 'window', 'halo', 'antenna', 'glass', 'undercarriage', 'satelite', 'zomg',
           '_line', 'bubble', 'berries', 'gold', 'decor', 'pu01', 'details')

def scan_features(path):
    im = Image.open(path).convert('RGB'); im.thumbnail((256, 256))
    return features(np.asarray(im, np.float32) / 255)

def family(name):
    for keys, cats in FAMILIES:
        if any(k in name for k in keys): return cats
    return None

def load_lib(scan_dir, assets):
    cache = os.path.join(scan_dir, '..', 'features.npz')
    keys = sorted(os.path.basename(p)[:-4] for p in glob.glob(os.path.join(scan_dir, '*.jpg')))
    if os.path.exists(cache):
        z = np.load(cache, allow_pickle=True)
        if list(z['keys']) == keys: return keys, z['f']
    with Pool(4) as pool: f = np.stack(pool.map(scan_features, [os.path.join(scan_dir, k + '.jpg') for k in keys]))
    np.savez(cache, keys=np.array(keys, dtype=object), f=f)
    return keys, f

def detail_band(logL, sigma): return logL - T.gauss_wrap(logL, sigma)

def process(job):
    name, path, scan_path, nrm_path = job
    fmt = T.dds_format(path)
    img = T.load(path); h, w = img.shape[:2]
    mips = struct_mips(path)
    rgb = img[..., :3]; lin = T.to_linear(rgb)
    Lo = np.log(lin @ T.LUMA + 2e-3)
    sigma = max(0.8, max(w, h) / 384.0)          # grain only: no scan structure (tiles, planks, cracks) comes through
    Do = detail_band(Lo, sigma)
    scan = np.asarray(Image.open(scan_path).convert('RGB').resize((w, h), Image.LANCZOS), np.float32) / 255
    Ls = np.log(T.to_linear(scan) @ T.LUMA + 2e-3)
    Ds = detail_band(Ls, sigma)
    k = (Do.std() * 1.15 + 1e-4) / (Ds.std() + 1e-4)
    k = min(k, 3.0)
    a = 0.5
    newD = Do * (1 - a) + Ds * k * a
    gain = np.exp(np.clip(newD - Do, -0.6, 0.6))[..., None]
    out_lin = lin * gain
    out_lin *= (lin.reshape(-1, 3).mean(0) / np.maximum(out_lin.reshape(-1, 3).mean(0), 1e-5))   # keep the mean colour
    out = np.concatenate([T.to_srgb(out_lin), img[..., 3:]], -1)
    levels = T.mip_chain(out, 'color') if mips > 1 else [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
    T.save(path, levels, fmt)
    nrm_done = False
    if nrm_path and os.path.exists(nrm_path):
        nfmt = T.dds_format(nrm_path); n_img = T.load(nrm_path); nh, nw = n_img.shape[:2]
        rg = n_img[..., 2].mean() < 0.1
        n = T.decode_normal(n_img, rg); slope = n[..., :2] / np.maximum(n[..., 2:3], 0.2)
        hgt = np.asarray(Image.fromarray((newD - Do).astype(np.float32), 'F').resize((nw, nh), Image.BILINEAR), np.float32)
        gx = (np.roll(hgt, -1, 1) - np.roll(hgt, 1, 1)) * 0.5; gy = (np.roll(hgt, -1, 0) - np.roll(hgt, 1, 0)) * 0.5
        # sign convention of this map, measured from the existing relief against the colour detail
        Dn = np.asarray(Image.fromarray(Do.astype(np.float32), 'F').resize((nw, nh), Image.BILINEAR), np.float32)
        cx = np.corrcoef(((np.roll(Dn, -1, 1) - np.roll(Dn, 1, 1))).ravel(), slope[..., 0].ravel())[0, 1]
        cy = np.corrcoef(((np.roll(Dn, -1, 0) - np.roll(Dn, 1, 0))).ravel(), slope[..., 1].ravel())[0, 1]
        if np.isfinite(cx) and np.isfinite(cy) and abs(cx) + abs(cy) > 0.04:
            det = np.stack([gx * np.sign(cx), gy * np.sign(cy)], -1)
            s = 0.35 * np.sqrt((slope ** 2).mean() / max((det ** 2).mean(), 1e-8))
            slope2 = slope + det * min(s, 4.0)
            nout = T.encode_normal(np.concatenate([slope2, np.ones_like(slope2[..., :1])], -1), rg, n_img[..., 3])
            T.RG_MODE = rg
            nm = struct_mips(nrm_path)
            nl = T.mip_chain(nout, 'normal') if nm > 1 else [np.clip(np.round(nout * 255), 0, 255).astype(np.uint8)]
            T.save(nrm_path, nl, nfmt); nrm_done = True
    return name, os.path.basename(scan_path)[:-4], nrm_done

def struct_mips(path):
    import struct
    return struct.unpack_from('<I', open(path, 'rb').read(32), 28)[0]

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('cands'); ap.add_argument('scans'); ap.add_argument('assets'); ap.add_argument('--workers', type=int, default=4)
    ap.add_argument('--report', default='photodetail_report.json')
    a = ap.parse_args()
    assets = json.load(open(a.assets))
    keys, F = load_lib(a.scans, assets)
    cats = [set(assets.get(k, {}).get('categories', [])) for k in keys]
    jobs = []
    for name, path, w, h in json.load(open(a.cands)):
        if any(x in name for x in EXCLUDE): continue
        img = T.load(path)[..., :3]
        im = Image.fromarray((img * 255).astype(np.uint8)); im.thumbnail((256, 256))
        f = features(np.asarray(im, np.float32) / 255)
        fam = family(name)
        d = (((F - f) * FW) ** 2).sum(1)
        if fam: d = np.where([bool(c & fam) for c in cats], d, np.inf)
        j = int(np.argmin(d))
        if not np.isfinite(d[j]): continue
        nrm = path.replace('_dif.dds', '_nrm.dds')
        jobs.append((name, path, os.path.join(a.scans, keys[j] + '.jpg'), nrm if os.path.exists(nrm) else None))
    with Pool(a.workers) as pool: res = pool.map(process, jobs)
    json.dump([{'texture': n, 'photoscan': s, 'normal_map_updated': b} for n, s, b in res], open(a.report, 'w'), indent=1)
    print('textures given photoscan detail:', len(res), '| normal maps updated:', sum(r[2] for r in res))

if __name__ == '__main__':
    main()

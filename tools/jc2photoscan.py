#!/usr/bin/env python3
"""
jc2photoscan - rebuild JC2's terrain material atlases from CC0 photoscans (Poly Haven).

For every 512 px tile of diffuseatlas_N_dif / normalatlas_N the closest photoscanned material is found
(colour in Lab + contrast + texture coarseness), colour-matched back to the original tile so the game's palette
and art direction survive, and written together with its real scanned normal map.

  python jc2photoscan.py fetch   <work dir>                       # downloads ~150 CC0 ground/rock/sand/snow scans (1k)
  python jc2photoscan.py build   <work dir> <src dropzone> <out dropzone> [--atlas 0 1] [--tile 512] [--color 0.85]
  python jc2photoscan.py preview <src dropzone> <out dropzone> <out.png>

Poly Haven assets are CC0 (public domain), so the results can be shipped in a mod. Credit appreciated: polyhaven.com
JC2 conventions (measured from the game's atlases): 8x4 tiles, normals store X/Y only in R/G, OpenGL (Y+) orientation.
"""
import argparse, io, json, os, sys, urllib.request
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T

UA = {'User-Agent': 'jc2-photoscan-remaster'}
API = 'https://api.polyhaven.com/assets?t=textures'
URL = 'https://dl.polyhaven.org/file/ph-assets/Textures/jpg/{res}/{k}/{k}_{map}_{res}.jpg'
WANT = {'terrain', 'rock', 'sand', 'gravel', 'snow', 'asphalt'}
BAD = {'man made', 'indoor', 'collection: moon', 'aerial', 'wood', 'brick', 'tiles', 'fabric', 'metal', 'roofing',
       'plaster', 'plaster-concrete', 'concrete', 'cobblestone', 'wall'}
EXTRA = ['excavated_soil_wall', 'farm_soil', 'leafy_grass', 'mossy_sandstone', 'mud_forest', 'sparse_grass',
         'winter_leaves', 'withered_grass']

def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
        return r.read()

# ------------------------------------------------------------------ fetch
def cmd_fetch(a):
    os.makedirs(os.path.join(a.work, 'diff'), exist_ok=True)
    d = json.loads(get(API))
    keys = sorted({k for k, v in d.items() if set(v.get('categories', [])) & WANT and not set(v.get('categories', [])) & BAD}
                  | {k for k in EXTRA if k in d}
                  | {k for k, v in d.items() if 'asphalt' in v.get('categories', []) and 'aerial' not in v.get('categories', [])})
    keys = [k for k in keys if k not in ('baseball_playground', 'asphalt_floor', 'cobblestone_embedded_asphalt')]
    json.dump(keys, open(os.path.join(a.work, 'candidates.json'), 'w'))
    for k in keys:
        p = os.path.join(a.work, 'diff', f'{k}_diff_1k.jpg')
        if os.path.exists(p): continue
        try: open(p, 'wb').write(get(URL.format(res='1k', k=k, map='diff')))
        except Exception as e: print('skip', k, e)
    print('candidates:', len(keys))

# ------------------------------------------------------------------ colour + features
def rgb_to_lab(rgb):
    lin = T.to_linear(rgb)
    M = np.array([[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]], np.float32)
    xyz = lin @ M.T / np.array([0.9505, 1.0, 1.089], np.float32)
    f = np.where(xyz > 0.008856, np.cbrt(xyz), 7.787 * xyz + 16 / 116)
    return np.stack([116 * f[..., 1] - 16, 500 * (f[..., 0] - f[..., 1]), 200 * (f[..., 1] - f[..., 2])], -1)

def lab_to_rgb(lab):
    fy = (lab[..., 0] + 16) / 116; fx = fy + lab[..., 1] / 500; fz = fy - lab[..., 2] / 200
    f = np.stack([fx, fy, fz], -1)
    xyz = np.where(f > 0.2069, f ** 3, (f - 16 / 116) / 7.787) * np.array([0.9505, 1.0, 1.089], np.float32)
    Mi = np.array([[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]], np.float32)
    return T.to_srgb(np.clip(xyz @ Mi.T, 0, 1))

def features(rgb):
    lab = rgb_to_lab(rgb)
    L = lab[..., 0]
    bands = []
    prev = L
    for s in (1.0, 2.5, 6.0, 15.0):
        low = T.gauss_wrap(L, s); bands.append(np.log(np.std(prev - low) + 1e-3)); prev = low
    mean = lab.reshape(-1, 3).mean(0); std = lab.reshape(-1, 3).std(0)
    hue_sat = np.array([np.hypot(mean[1], mean[2])])
    return np.concatenate([mean, std, hue_sat, bands]).astype(np.float32)

# weights: material identity first (colour family, coarseness), absolute brightness second (we re-grade it)
W = np.array([0.6, 1.4, 1.4, 0.5, 0.4, 0.4, 0.8, 0.8, 0.9, 0.9, 0.7], np.float32)

def half(img):
    """exact 2:1 downsample in linear light - keeps a tileable image tileable"""
    return T.mip_chain(np.concatenate([img, np.ones_like(img[..., :1])], -1), 'color')[1][..., :3].astype(np.float32) / 255

def load_scan(path, tile):
    im = np.asarray(Image.open(path).convert('RGB'), np.float32) / 255
    while im.shape[0] > tile: im = half(im)
    if im.shape[0] < tile: im = np.asarray(Image.fromarray((im * 255).astype(np.uint8)).resize((tile, tile), Image.LANCZOS), np.float32) / 255
    return im

def color_match(src, ref, amount):
    """Move the photo's Lab statistics onto the original tile's (mean fully, spread mostly)."""
    ls, lr = rgb_to_lab(src), rgb_to_lab(ref)
    ms, ss = ls.reshape(-1, 3).mean(0), ls.reshape(-1, 3).std(0) + 1e-3
    mr, sr = lr.reshape(-1, 3).mean(0), lr.reshape(-1, 3).std(0) + 1e-3
    gain = 1 + (sr / ss - 1) * np.array([0.7, 0.85, 0.85])        # keep some of the photo's own contrast
    out = (ls - ms) * gain + mr
    out = ls + (out - ls) * amount
    return lab_to_rgb(out)

def structure_transfer(photo, ref, sigma, amount):
    """Original tile's large-scale layout (patches, colour variation) + the photo's fine detail."""
    lp, lr = rgb_to_lab(photo), rgb_to_lab(ref)
    low_r = T.gauss_wrap(lr, sigma); low_p = T.gauss_wrap(lp, sigma)
    out = lp + (low_r - low_p) * amount
    return lab_to_rgb(out)

def normal_tile(work, key, tile, ref_tile, sigma=0.0):
    p = os.path.join(work, 'nor', f'{key}_nor_gl_1k.jpg')
    if not os.path.exists(p):
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, 'wb').write(get(URL.format(res='1k', k=key, map='nor_gl')))
    n = np.asarray(Image.open(p).convert('RGB'), np.float32) / 255 * 2 - 1
    while n.shape[0] > tile:
        h, w = n.shape[:2]; n = n.reshape(h // 2, 2, w // 2, 2, 3).mean((1, 3))
    slope = n[..., :2] / np.maximum(n[..., 2:3], 0.2)
    # match the original tile's overall relief strength so lighting/shadows keep their tuning
    ro = T.decode_normal(ref_tile, True); rs = ro[..., :2] / np.maximum(ro[..., 2:3], 0.2)
    k = np.clip(np.sqrt((rs ** 2).mean() / max((slope ** 2).mean(), 1e-6)), 0.6, 1.8)
    slope *= k * 1.1
    if sigma > 0:   # keep the original big rock/ridge forms, take the photo's fine relief
        slope = T.gauss_wrap(rs, sigma) + (slope - T.gauss_wrap(slope, sigma))
    return T.encode_normal(np.concatenate([slope, np.ones_like(slope[..., :1])], -1), True)

# ------------------------------------------------------------------ build
def cmd_build(a):
    keys = [k for k in json.load(open(os.path.join(a.work, 'candidates.json')))
            if os.path.exists(os.path.join(a.work, 'diff', f'{k}_diff_1k.jpg'))]
    cache = os.path.join(a.work, f'features_{a.tile}.npz')
    if os.path.exists(cache):
        z = np.load(cache, allow_pickle=True); keys, F = list(z['keys']), z['F']
    else:
        F = np.stack([features(load_scan(os.path.join(a.work, 'diff', f'{k}_diff_1k.jpg'), a.tile)) for k in keys])
        np.savez(cache, keys=np.array(keys, dtype=object), F=F)
    os.makedirs(a.out, exist_ok=True)
    report = {}
    for n in a.atlas:
        D = T.load(os.path.join(a.src, f'diffuseatlas_{n}_dif.dds'))
        N = T.load(os.path.join(a.src, f'normalatlas_{n}.dds'))
        th, tw = D.shape[0] // 4, D.shape[1] // 8
        if (th, tw) != (a.tile, a.tile):
            D = np.asarray(Image.fromarray((D * 255).astype(np.uint8)).resize((a.tile * 8, a.tile * 4), Image.LANCZOS), np.float32) / 255
            N = T.encode_normal(T.decode_normal(np.asarray(Image.fromarray((N * 255).astype(np.uint8)).resize((a.tile * 8, a.tile * 4), Image.LANCZOS), np.float32) / 255, True), True)
        outD, outN = D.copy(), N.copy()
        tf = [features(D[sl][..., :3]) for sl in T.tiles(D, 8, 4)]
        allF = np.concatenate([F, np.stack(tf)]); mu, sd = allF.mean(0), allF.std(0) + 1e-6
        Fn = (F - mu) / sd
        uses = {}
        order = []
        for i, (sl, f) in enumerate(zip(T.tiles(D, 8, 4), tf)):
            dist = np.sqrt((((Fn - (f - mu) / sd) * W) ** 2).sum(1))
            order.append((i, sl, dist))
        # most distinctive tiles pick first; each scan used at most twice per atlas for variety
        order.sort(key=lambda x: x[2].min())
        for i, sl, dist in order:
            ref = D[sl][..., :3]
            if ref.std() < 0.012:                                       # flat utility tile (solid colour) - leave it
                report[f'{n}:{i}'] = 'kept (flat)'; continue
            for j in np.argsort(dist):
                if uses.get(keys[j], 0) < 2: break
            if dist[j] > a.max_dist:                                    # nothing in the library is close enough
                report[f'{n}:{i}'] = 'kept (best %s %.2f too far)' % (keys[j], dist[j]); continue
            k = keys[j]; uses[k] = uses.get(k, 0) + 1
            photo = load_scan(os.path.join(a.work, 'diff', f'{k}_diff_1k.jpg'), a.tile)
            photo = color_match(photo, ref, a.color)
            sigma = a.tile / 32.0
            if a.structure > 0:
                photo = structure_transfer(photo, ref, sigma, a.structure)
            # final JC2 colour lock: remove any residual average-colour offset (Lab) against the original tile
            lp, lr = rgb_to_lab(photo), rgb_to_lab(ref)
            photo = lab_to_rgb(lp + (lr.reshape(-1, 3).mean(0) - lp.reshape(-1, 3).mean(0)))
            outD[sl][..., :3] = photo
            outN[sl] = normal_tile(a.work, k, a.tile, N[sl], sigma if a.structure > 0 else 0.0)
            report[f'{n}:{i}'] = '%s (%.2f)' % (k, dist[j])
        T.RG_MODE = True
        T.save(os.path.join(a.out, f'diffuseatlas_{n}_dif.dds'), T.mip_chain(outD, 'color'), 'DXT1')
        T.save(os.path.join(a.out, f'normalatlas_{n}.dds'), T.mip_chain(outN, 'normal'), 'DXT1')
    json.dump(report, open(os.path.join(a.out, 'photoscan_sources.json'), 'w'), indent=1)
    for k, v in sorted(report.items(), key=lambda kv: (int(kv[0].split(':')[0]), int(kv[0].split(':')[1]))): print(k, v)

def cmd_preview(a):
    rows = []
    for n in (0, 1):
        x = T.load(os.path.join(a.src, f'diffuseatlas_{n}_dif.dds'))[..., :3]
        y = T.load(os.path.join(a.out, f'diffuseatlas_{n}_dif.dds'))[..., :3]
        if y.shape != x.shape:
            y = np.asarray(Image.fromarray((y * 255).astype(np.uint8)).resize(x.shape[1::-1], Image.LANCZOS), np.float32) / 255
        rows += [x, y]
    s = np.concatenate(rows, 0)
    Image.fromarray((s * 255).astype(np.uint8)).resize((s.shape[1] // 4, s.shape[0] // 4), Image.LANCZOS).save(a.png)

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest='cmd', required=True)
    p = sp.add_parser('fetch'); p.add_argument('work'); p.set_defaults(f=cmd_fetch)
    p = sp.add_parser('build'); p.add_argument('work'); p.add_argument('src'); p.add_argument('out')
    p.add_argument('--atlas', type=int, nargs='+', default=[0, 1]); p.add_argument('--tile', type=int, default=512)
    p.add_argument('--color', type=float, default=0.85, help='0 = raw photo colours, 1 = fully re-graded to the original')
    p.add_argument('--structure', type=float, default=1.0, help="keep the original tile's large-scale layout (0 = pure photo)")
    p.add_argument('--max-dist', type=float, default=3.0, help='keep the original tile when no scan is this close')
    p.set_defaults(f=cmd_build)
    p = sp.add_parser('preview'); p.add_argument('src'); p.add_argument('out'); p.add_argument('png'); p.set_defaults(f=cmd_preview)
    a = ap.parse_args(); a.f(a)

if __name__ == '__main__':
    main()

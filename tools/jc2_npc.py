#!/usr/bin/env python3
"""
jc2_npc - photoreal skin and fabric for JC2's characters (main characters, soldiers, civilians).

  python jc2_npc.py <pack root> <scan dir (diff/, nor/)> [--workers 4] [--only NAME]

SKIN (physically based, after the two-pigment model of human skin):
  Skin colour is set by melanin and haemoglobin. In optical density (OD = -ln reflectance) each pigment adds its own
  spectral absorption, so every skin texel is decomposed as OD = m * A_mel + h * A_hb + s * (1,1,1) (s = shading/
  scattering), following Tsumura et al. (2003, "Image-based skin color and texture analysis/synthesis").
  Absorption vectors at 610 / 550 / 465 nm:  melanin ~ lambda^-3.46 (Jacques 2013) -> (0.33, 0.47, 0.82);
  oxy-haemoglobin molar extinction (Prahl) ~1.5k / 43k / 33k -> (0.03, 0.79, 0.61).
  Realistic variation is added in each pigment (blood blotchiness at mid scale, fine melanin variation / freckles) and
  the colour rebuilt; pore and micro-wrinkle relief is added to the normal map. Faces keep their identity: only small
  amplitude, physically shaped variation is added.
FABRIC: clothing regions (non-skin) are clustered by colour and each cluster gets the weave detail and fine relief of
  a matching CC0 Poly Haven fabric scan (denim, leather, canvas/linen, jersey, poplin, fleece...).
Hair, glasses, tattoos and eyes are left alone. Format, size and mips follow the pack's files.
"""
import os, sys, re, glob, struct, argparse
import numpy as np
from PIL import Image
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T
from jc2photoscan import rgb_to_lab

A_MEL = np.array([0.33, 0.47, 0.82]); A_MEL /= np.linalg.norm(A_MEL)
A_HB = np.array([0.03, 0.79, 0.61]); A_HB /= np.linalg.norm(A_HB)
A_S = np.ones(3) / np.sqrt(3)
BASIS = np.stack([A_MEL, A_HB, A_S], 1)            # OD = BASIS @ (m, h, s)
BASIS_INV = np.linalg.inv(BASIS)
SKIP = re.compile(r'(hair|glasses|tattoo|eye|teeth|lash|beard|moustache|_ao)')
FABRICS = {  # family -> candidate scans
    'denim': ['denim_fabric', 'denim_fabric_03', 'denim_fabric_04', 'denim_fabric_05'],
    'leather': ['fabric_leather_01', 'fabric_leather_02', 'scuba_suede'],
    'canvas': ['rough_linen', 'hessian_230', 'caban', 'poly_wool_herringbone'],
    'knit': ['cotton_jersey', 'jersey_melange', 'jogging_melange', 'knitted_fleece', 'polar_fleece', 'waffle_pique_cotton'],
    'woven': ['stretch_poplin', 'bi_stretch', 'terlenka', 'crepe_satin', 'ribbed_corduroy'],
}

def noise(shape, sigma, rng):
    n = T.gauss_wrap(rng.standard_normal(shape).astype(np.float32), sigma)
    return n / (n.std() + 1e-6)

def skin_mask(rgb):
    y = rgb @ np.array([0.299, 0.587, 0.114]); cb = 0.5 + (rgb[..., 2] - y) * 0.564; cr = 0.5 + (rgb[..., 0] - y) * 0.713
    m = ((cr > 0.53) & (cr < 0.69) & (cb > 0.30) & (cb < 0.52) & (y > 0.12) & (y < 0.95)).astype(np.float32)
    lum = np.log(T.to_linear(rgb) @ T.LUMA + 1e-3)
    var = T.gauss_wrap((lum - T.gauss_wrap(lum, 2.0)) ** 2, 3.0)
    m *= np.clip(1.6 - var / 0.02, 0, 1)                       # skin is smooth; textured beige cloth is not
    # physical gates: living skin always holds blood (haemoglobin > 0) and scatters light strongly (scattering OD
    # floor > 0); khaki / beige cloth has no haemoglobin signature, saturated orange dye has a negative scattering term
    c = (-np.log(np.clip(T.to_linear(rgb), 1e-4, 1))) @ BASIS_INV.T
    m *= np.clip((c[..., 1] - 0.25) / 0.2, 0, 1) * np.clip((c[..., 2] - 0.4) / 0.4, 0, 1)
    return np.clip(T.gauss_wrap(m, 2.0) * 1.4 - 0.2, 0, 1)

def hair_mask(rgb):
    """hair (and fur / feathers): strong, highly oriented strand structure -> structure-tensor energy and coherence"""
    L = T.gauss_wrap(np.log(T.to_linear(rgb) @ T.LUMA + 1e-3), 1.0)
    gx = (np.roll(L, -1, 1) - np.roll(L, 1, 1)) / 2; gy = (np.roll(L, -1, 0) - np.roll(L, 1, 0)) / 2
    jxx = T.gauss_wrap(gx * gx, 4.0); jyy = T.gauss_wrap(gy * gy, 4.0); jxy = T.gauss_wrap(gx * gy, 4.0)
    tr = jxx + jyy; coh = np.sqrt((jxx - jyy) ** 2 + 4 * jxy ** 2) / (tr + 1e-4)
    m = np.clip((tr - 0.004) / 0.006, 0, 1) * np.clip((coh - 0.4) / 0.2, 0, 1)
    return np.clip(T.gauss_wrap(m, 3.0) * 2.0, 0, 1)

def scan_detail(scan, w, h, tile=2.0):
    """high-pass luminance (log) and slope detail of a fabric scan, tiled `tile` times across the texture"""
    d = np.asarray(Image.open(scan[0]).convert('RGB').resize((int(w / tile), int(h / tile)), Image.LANCZOS), np.float32) / 255
    n = np.asarray(Image.open(scan[1]).convert('RGB').resize((int(w / tile), int(h / tile)), Image.LANCZOS), np.float32) / 255 * 2 - 1
    d = np.tile(d, (int(np.ceil(tile)), int(np.ceil(tile)), 1))[:h, :w]; n = np.tile(n, (int(np.ceil(tile)), int(np.ceil(tile)), 1))[:h, :w]
    L = np.log(T.to_linear(d) @ T.LUMA + 1e-3); Ld = L - T.gauss_wrap(L, 3.0)
    sl = n[..., :2] / np.maximum(n[..., 2:3], 0.3); sl = sl - np.stack([T.gauss_wrap(sl[..., k], 3.0) for k in range(2)], -1)
    return Ld / (Ld.std() + 1e-6), sl / (np.sqrt((sl ** 2).mean()) + 1e-6)

def fabric_family(lab_mean, rgb_mean, tex_std):
    r, g, b = rgb_mean; L = lab_mean[0]
    sat = (max(rgb_mean) - min(rgb_mean)) / max(max(rgb_mean), 1e-3)
    if b > r * 1.08 and b > g * 0.98 and sat > 0.12: return 'denim'
    if L < 22 and tex_std < 0.06: return 'leather'
    if g >= r * 0.92 and g > b * 1.08 and sat > 0.1: return 'canvas'          # olive / khaki military cloth
    if tex_std > 0.09: return 'knit'
    return 'woven'

def mips_of(p): return struct.unpack_from('<I', open(p, 'rb').read(32), 28)[0]

def process(args):
    path, sdir, seed = args
    name = os.path.basename(path)
    rng = np.random.default_rng(seed)
    img = T.load(path); fmt = T.dds_format(path); h, w = img.shape[:2]
    rgb = img[..., :3]; alpha = img[..., 3]
    opaque = (alpha > 0.5) if fmt != 'DXT1' or (alpha < 0.5).any() else np.ones((h, w), bool)
    hm = hair_mask(rgb)
    sk = skin_mask(rgb) * opaque * (1 - hm)
    lin = T.to_linear(rgb)
    # ---- skin: melanin / haemoglobin decomposition and physically shaped variation
    od = -np.log(np.clip(lin, 1e-4, 1)); coef = od @ BASIS_INV.T             # (m, h, s) per texel
    hb_var = 0.08 * noise((h, w), max(w / 220, 1.5), rng) + 0.05 * noise((h, w), max(w / 700, 0.8), rng)   # blood blotchiness + capillaries
    mel_var = 0.05 * noise((h, w), max(w / 900, 0.7), rng) + 0.03 * np.maximum(noise((h, w), max(w / 500, 1.0), rng) - 1.6, 0)  # fine pigment + freckles
    # variation in absolute optical density, the same for every skin tone (proportional variation would mottle dark
    # skin far more than light skin): reference amounts ~ a light-to-medium skin (melanin OD ~1.5, haemoglobin ~0.8)
    coef2 = coef.copy()
    coef2[..., 0] += np.minimum(np.maximum(coef[..., 0], 0), 1.5) * mel_var
    coef2[..., 1] += np.minimum(np.maximum(coef[..., 1], 0), 0.8) * hb_var
    lin_skin = np.exp(-(coef2 @ BASIS.T))
    out_lin = lin * (1 - sk[..., None]) + lin_skin * sk[..., None]
    # ---- fabric: cluster the clothing colours, add a matching scan's weave
    cloth = opaque & (sk < 0.3) & (hm < 0.2)
    used = {}; details = {}; fab_mask = {}
    if cloth.mean() > 0.02:
        small = np.asarray(Image.fromarray((rgb * 255).astype(np.uint8)).resize((128, 128)), np.float32) / 255
        cs = np.asarray(Image.fromarray((cloth * 255).astype(np.uint8)).resize((128, 128))) > 127
        px = small[cs]
        if len(px) > 50:
            k = min(5, len(px) // 20)
            cent = px[rng.choice(len(px), k, replace=False)]
            for _ in range(12):
                lab = ((px[:, None] - cent[None]) ** 2).sum(-1).argmin(1)
                cent = np.stack([px[lab == i].mean(0) if (lab == i).any() else cent[i] for i in range(k)])
            full_lab = ((rgb[..., None, :] - cent[None, None]) ** 2).sum(-1).argmin(-1)
            L = np.log(lin @ T.LUMA + 1e-3); tex_std = (L - T.gauss_wrap(L, 2.0))
            for i in range(k):
                m = cloth & (full_lab == i)
                if m.mean() < 0.01: continue
                fam = fabric_family(rgb_to_lab(cent[i][None, None])[0, 0], cent[i], float(tex_std[m].std()))
                scan = FABRICS[fam][seed % len(FABRICS[fam])]
                sp = (os.path.join(sdir, 'diff', scan + '.jpg'), os.path.join(sdir, 'nor', scan + '.jpg'))
                if not all(os.path.exists(x) for x in sp): continue
                if scan not in details: details[scan] = scan_detail(sp, w, h)
                Ld, _ = details[scan]
                local_std = np.sqrt(T.gauss_wrap(tex_std ** 2, 4.0)) + 0.02
                mm = T.gauss_wrap(m.astype(np.float32), 1.5) * (1 - hm)
                out_lin *= np.exp(np.clip(Ld * local_std * 0.9 * mm, -0.35, 0.35))[..., None]
                used[scan] = used.get(scan, 0) + int(m.sum())
                fab_mask[scan] = fab_mask.get(scan, 0) + mm
    out = np.concatenate([T.to_srgb(np.clip(out_lin, 0, 1)), img[..., 3:]], -1)
    lv = T.mip_chain(out, 'color') if mips_of(path) > 1 else [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
    T.save(path, lv, fmt)
    # ---- normal map: pores + micro-wrinkles on skin, fabric relief on clothing
    npth = path.replace('_dif.dds', '_nrm.dds'); nrm_done = False
    if os.path.exists(npth):
        cn = T.load(npth); nfmt = T.dds_format(npth); nh, nw = cn.shape[:2]
        rg = cn[..., 2].mean() < 0.1
        nn = T.decode_normal(cn, rg); sl = nn[..., :2] / np.maximum(nn[..., 2:3], 0.2)
        rs = lambda a: np.asarray(Image.fromarray(a.astype(np.float32), 'F').resize((nw, nh), Image.BILINEAR), np.float32)
        skn = rs(sk); amp = np.sqrt((sl ** 2).mean()) + 0.05
        # pores: small dimples (negative height) on a jittered lattice; wrinkles: anisotropic fine noise
        pore = np.maximum(noise((nh, nw), max(nw / 1400, 0.6), rng) - 1.2, 0) * -1.0
        wrinkle = noise((nh, nw), max(nw / 900, 0.7), rng) * 0.35
        hgt = (pore + wrinkle) * skn
        gx = (np.roll(hgt, -1, 1) - np.roll(hgt, 1, 1)) * 0.5; gy = (np.roll(hgt, -1, 0) - np.roll(hgt, 1, 0)) * 0.5
        sl[..., 0] += -gx * amp * 0.6; sl[..., 1] += gy * amp * 0.6           # OpenGL convention (JC2 maps)
        for scan, fm in fab_mask.items():
            fs = details[scan][1]
            fsr = np.stack([rs(fs[..., k]) for k in range(2)], -1)
            sl += fsr * amp * 0.35 * np.clip(rs(fm), 0, 1)[..., None]
        new = np.concatenate([sl, np.ones_like(sl[..., :1])], -1); new /= np.linalg.norm(new, axis=-1, keepdims=True)
        enc = T.encode_normal(new, rg, cn[..., 3]); T.RG_MODE = rg
        nl = T.mip_chain(enc, 'normal') if mips_of(npth) > 1 else [np.clip(np.round(enc * 255), 0, 255).astype(np.uint8)]
        T.save(npth, nl, nfmt); nrm_done = True
    return name, round(float(sk.mean()) * 100, 1), used, nrm_done

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('root'); ap.add_argument('scans'); ap.add_argument('--workers', type=int, default=4); ap.add_argument('--only')
    a = ap.parse_args()
    files = sorted(p for p in glob.glob(os.path.join(a.root, '*', 'dropzone', '*_dif.dds'))
                   if re.match(r'(pd_|mc\d)', os.path.basename(p)) and not SKIP.search(os.path.basename(p)))
    if a.only: files = [p for p in files if a.only in p]
    with Pool(a.workers) as pool: res = pool.map(process, [(p, a.scans, i * 7919 + 13) for i, p in enumerate(files)])
    for n, skp, used, nd in res: print(f'{n:34s} skin {skp:5.1f}%  fabrics {", ".join(used) or "-"}  normal {"yes" if nd else "no"}')
    print('characters done:', len(res))

if __name__ == '__main__':
    main()

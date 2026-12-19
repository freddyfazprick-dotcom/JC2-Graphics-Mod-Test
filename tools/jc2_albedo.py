#!/usr/bin/env python3
"""
jc2_albedo - physically based albedo calibration for every world colour texture (the Fox Engine / PBR practice of
validating base colours against measured real-world reflectance).

  python jc2_albedo.py <pack root> [--backup <dir>] [--workers 4]

Real surfaces reflect between ~3-4 % (charcoal, fresh asphalt) and ~90 % (fresh snow) of light. Painted-in shadows and
blown-out whites in game textures fall outside that range and break physically based lighting (black holes in bounce
light, glowing whites). Each texel's linear luminance is softly limited to [0.03, 0.90] with its hue and saturation kept;
texels already in range are untouched. UI, text, skies, light sources and effects are skipped.
"""
import os, re, sys, glob, struct, shutil, argparse
import numpy as np
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T

SKIP = re.compile(r'^(hud|fe_|db_|str_|bm_|gui|cch|pda|ts_|arial|smallfont|terminal|credits|lens|sun|moon|star|sky|cloud|cirrus|'
                  r'precip|weather|fire|fumefx|explosion|nuke|muzzle|spark|lightning|flare|glow|light|lamp|neon|bullet_tracer|'
                  r'bullet_trail|water|wave|fog|benchmark|particle|smoke|key001_03_screen|cutscene_prop_tv|.*_emissive|.*lights)')
# dark or transparent by design (glass, shadows, eyes, multiply decals, screens, signs): not physical albedo
EXCLUDE = re.compile(r'(glass|window|transp|dummy|shadow|_eye|eye0|eyes|decal|dec_|blood|crack|dirt|tint|mask|black|_ao|alpha|holes|bullet|skid|footstep|graffiti|poster|sign|logo|text|screen|monitor|tv)')
LO, HI = 0.03, 0.90

def soft_limit(L):
    """Continuous, monotonic: [0, 2*LO] -> [LO, 2*LO] (deep blacks lifted to 3 %), above 0.9*HI rolled smoothly into HI."""
    k = HI * 0.9
    lo = LO + 0.5 * L
    hi = k + (HI - k) * (1 - np.exp(-(L - k) / (HI - k)))
    return np.where(L < 2 * LO, lo, np.where(L > k, hi, L))

def process(path):
    name = os.path.basename(path).lower()
    try:
        fmt = T.dds_format(path)
        b = open(path, 'rb').read(128)
        if struct.unpack_from('<I', b, 112)[0] & 0x200: return None
        img = T.load(path)
    except Exception:
        return None
    lin = T.to_linear(img[..., :3]); L = lin @ T.LUMA
    mask = img[..., 3] > 0.5 if fmt != 'DXT1' or (img[..., 3] < 0.5).any() else np.ones(L.shape, bool)
    out_of = ((L < LO) | (L > HI)) & mask
    frac = out_of.mean()
    if frac < 0.005: return None
    L2 = soft_limit(L)
    gain = np.where(mask, L2 / np.maximum(L, 1e-5), 1.0)[..., None]
    rgb = T.to_srgb(np.clip(lin * gain, 0, 1))
    out = np.concatenate([rgb, img[..., 3:]], -1)
    mips = struct.unpack_from('<I', b, 28)[0]
    levels = T.mip_chain(out, 'color') if mips > 1 else [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
    T.save(path, levels, fmt)
    return name, round(float(frac) * 100, 2)

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('root'); ap.add_argument('--backup'); ap.add_argument('--workers', type=int, default=4)
    a = ap.parse_args()
    files = [p for p in glob.glob(os.path.join(a.root, '*', 'dropzone', '*_dif.dds'))
             if not SKIP.match(os.path.basename(p).lower()) and not EXCLUDE.search(os.path.basename(p).lower()) and 'HUD and menu' not in p and not T.is_data_texture(os.path.basename(p))]
    if a.backup:
        os.makedirs(a.backup, exist_ok=True)
        for p in files: shutil.copy(p, os.path.join(a.backup, os.path.basename(p)))
    with Pool(a.workers) as pool: res = [r for r in pool.map(process, files, chunksize=8) if r]
    print(f'checked {len(files)} world colour textures, calibrated {len(res)}')
    for n, f in sorted(res, key=lambda r: -r[1])[:15]: print(f'  {n}: {f}% of texels were outside real-world albedo')

if __name__ == '__main__':
    main()

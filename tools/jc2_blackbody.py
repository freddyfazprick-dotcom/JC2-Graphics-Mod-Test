#!/usr/bin/env python3
"""
jc2_blackbody - physically based colour for JC2's fire, explosion and muzzle-flash sprites.

  python jc2_blackbody.py <texture.dds> ... [--tmin 1000] [--tmax 1700]

The yellow-orange of a fire is thermal radiation from glowing soot, so its colour is set by temperature. Each pixel's
brightness (the sprite's own emission) is mapped to a temperature between --tmin and --tmax with the Stefan-Boltzmann
law (radiance ~ T^4). The colour of that temperature is Planck's law integrated against the CIE 1931 2-degree
colour-matching functions (multi-lobe fit of Wyman, Sloan & Shirley 2013), converted to linear sRGB. The pixel keeps
its brightness and alpha. Only flame pixels change (warm hue, saturated); smoke, sparks and the transparent background
keep their values.
Typical temperatures: hydrocarbon fireballs and burning vehicles ~1100-1500 K, muzzle flash gas ~1500-2000 K.
"""
import os, sys, argparse, struct
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T

def cie_xyz(lam):
    """CIE 1931 2-degree colour-matching functions, Wyman/Sloan/Shirley 2013 multi-lobe fit (lam in nm)."""
    def g(x, mu, s1, s2): return np.exp(-0.5 * ((x - mu) / np.where(x < mu, s1, s2)) ** 2)
    x = 1.056 * g(lam, 599.8, 37.9, 31.0) + 0.362 * g(lam, 442.0, 16.0, 26.7) - 0.065 * g(lam, 501.1, 20.4, 26.2)
    y = 0.821 * g(lam, 568.8, 46.9, 40.5) + 0.286 * g(lam, 530.9, 16.3, 31.1)
    z = 1.217 * g(lam, 437.0, 11.8, 36.0) + 0.681 * g(lam, 459.0, 26.0, 13.8)
    return np.stack([x, y, z], -1)

def planck(lam_nm, T_k):
    h, c, k = 6.62607015e-34, 2.99792458e8, 1.380649e-23
    lam = lam_nm * 1e-9
    return (2 * h * c * c / lam ** 5) / np.expm1(h * c / (lam * k * T_k))

LAM = np.arange(380.0, 781.0, 1.0)
CMF = cie_xyz(LAM)
XYZ2RGB = np.array([[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]])

def blackbody_rgb(T_k):
    """Linear sRGB chromaticity of a blackbody at T (luminance normalised to 1)."""
    xyz = (planck(LAM, T_k)[:, None] * CMF).sum(0)
    rgb = XYZ2RGB @ (xyz / xyz[1])
    rgb = np.maximum(rgb, 0)
    return rgb / max(rgb @ np.array([0.2126, 0.7152, 0.0722]), 1e-9)

def recolour(img, tmin, tmax):
    rgb = img[..., :3]; lin = T.to_linear(rgb)
    L = lin @ T.LUMA
    mx, mn = rgb.max(-1), rgb.min(-1)
    sat = (mx - mn) / np.maximum(mx, 1e-4)
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    warm = (r >= g) & (g >= b * 0.9)                                  # red -> yellow hues only
    flame = warm * np.clip((sat - 0.25) / 0.35, 0, 1) * np.clip(mx / 0.15, 0, 1)
    # temperature from emission: L ~ T^4 between the coolest and hottest flame in the sprite
    Ln = np.clip(L / max(np.percentile(L[flame > 0.5], 99.5) if (flame > 0.5).any() else 1.0, 1e-4), 0, 1)
    Tk = (tmin ** 4 + Ln * (tmax ** 4 - tmin ** 4)) ** 0.25
    table_T = np.linspace(tmin, tmax, 64)
    table = np.stack([blackbody_rgb(t) for t in table_T])
    idx = np.clip((Tk - tmin) / (tmax - tmin) * 63, 0, 63)
    i0 = np.floor(idx).astype(int); i1 = np.minimum(i0 + 1, 63); f = (idx - i0)[..., None]
    chroma = table[i0] * (1 - f) + table[i1] * f
    new_lin = np.clip(chroma * L[..., None], 0, 1)
    out_lin = lin * (1 - flame[..., None]) + new_lin * flame[..., None]
    return np.concatenate([T.to_srgb(out_lin), img[..., 3:]], -1), float(flame.mean())

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('files', nargs='+'); ap.add_argument('--tmin', type=float, default=1000); ap.add_argument('--tmax', type=float, default=1700)
    ap.add_argument('--dry', action='store_true')
    a = ap.parse_args()
    for t in (1000, 1300, 1700, 2000):
        print(f'{t} K -> linear sRGB {np.round(blackbody_rgb(t), 3)}')
    for p in a.files:
        img = T.load(p); fmt = T.dds_format(p); mips = struct.unpack_from('<I', open(p, 'rb').read(32), 28)[0]
        out, frac = recolour(img, a.tmin, a.tmax)
        if not a.dry:
            levels = T.mip_chain(out, 'color') if mips > 1 else [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
            T.save(p, levels, fmt)
        print(f'{os.path.basename(p)}: {frac * 100:.1f}% of pixels are flame' + ('' if a.dry else ', recoloured'))
    return out

if __name__ == '__main__':
    main()

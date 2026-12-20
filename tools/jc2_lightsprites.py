#!/usr/bin/env python3
"""
jc2_lightsprites - realistic replacements for JC2's light sprites (lamp halos, headlight glare, lens flares, the sun).

  python jc2_lightsprites.py <folder with the vanilla sprites> <out folder> [--preview sheet.png]

Every sprite is rebuilt from optics, not painted, at 4x the vanilla size, and scaled so its total brightness equals
the vanilla sprite's (the game's exposure and bloom stay balanced):
  halo.dds, lens5.dds   lamp glare as the eye sees it: the CIE 2002 disability-glare spread function
                        (Vos & van den Berg: 10/t^3 + 5/t^2 + 0.1 p/t, t in degrees), the lamp's own bright core,
                        the ciliary corona (fine radial streaks from lens-fibre scattering, Simpson 1953) and the
                        lenticular halo ring at ~2 deg with red outside / blue inside. No hard rings: the vanilla
                        halo alpha was quantised into visible steps.
  vehiclehalo1_dif.dds  headlight glare: the same spread function, the core stretched 1.6x sideways like a
                        headlamp's lens, faint horizontal streak from windscreen/lens scatter.
  lensflare_dif.dds     camera flare elements (4 cells): diffraction starburst of a 7-blade aperture (14 spikes),
                        a heptagonal aperture ghost with a brighter rim and slight colour fringe, a ring ghost,
                        a small sharp heptagon ghost.
  sun_dif.dds           the solar disc with limb darkening (Eddington, I/I0 = 0.4 + 0.6 mu) and an anti-aliased
                        edge, same apparent size as vanilla.
  sun_gradient_dif.dds  the solar aureole: forward scattering by aerosols falls as a power law (~theta^-2.4,
                        Deirmendjian) rather than vanilla's Gaussian.
  sunbeam_dif.dds       the sun's star: 6 thin diffraction spikes (hexagonal aperture) over a soft glare, in place of
                        the vanilla fat 6-point star.
All are written as DXT5 (alpha sprites; DXT3's 4-bit alpha is what banded the vanilla halo) or as the vanilla format
where the game stores colour only (DXT1) or uncompressed RGBA.
"""
import os, sys, argparse, struct
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T

def grid(w, h=None):
    h = h or w
    y, x = np.mgrid[:h, :w].astype(np.float64)
    x = (x + 0.5) / w * 2 - 1; y = (y + 0.5) / h * 2 - 1
    return x, y

def cie_glare(theta_deg, p=0.5):
    t = np.maximum(theta_deg, 0.05)
    return 10 / t ** 3 + 5 / t ** 2 + 0.1 * p / t

def window(r, start=0.75):
    """smooth fade to exactly zero at the sprite edge (no visible square)"""
    s = np.clip((r - start) / (1 - start), 0, 1)
    return np.where(r >= 1, 0, (1 - s * s) ** 2)

def corona(x, y, n=180, seed=7):
    """ciliary corona: fine radial streaks, random strength per angle, smoothed"""
    rng = np.random.default_rng(seed)
    k = rng.random(n) ** 3
    k = np.convolve(np.concatenate([k[-2:], k, k[:2]]), [0.25, 0.5, 0.25], 'same')[2:-2]
    a = (np.arctan2(y, x) / (2 * np.pi) + 0.5) * n
    i0 = np.floor(a).astype(int) % n; f = a - np.floor(a)
    return k[i0] * (1 - f) + k[(i0 + 1) % n] * f

def eye_glare(w, fov_deg, core_deg, sx=1.0, streak=0.0, seed=7):
    """-> (rgb linear HxWx3, luminance) of a point light seen by the eye, sprite spanning fov_deg across"""
    x, y = grid(w); r = np.hypot(x / sx, y); r_true = np.hypot(x, y)
    th = r * fov_deg / 2
    g = cie_glare(th) / cie_glare(core_deg)                  # 1 at the core radius
    core = np.exp(-(th / core_deg) ** 2 * 2)
    cor = corona(x, y, seed=seed)
    cor_amt = np.clip((th - core_deg) / (fov_deg * 0.15), 0, 1) * np.exp(-th / (fov_deg * 0.3))
    lum = np.minimum(g, 1.0) * 0.55 * (1 + 0.9 * cor_amt * (cor - 0.3)) + core
    if streak:
        lum += streak * np.exp(-(y / 0.012) ** 2) * np.exp(-np.abs(x) * 3)
    # lenticular halo: ring at ~2 deg (scaled to the sprite), red outside, blue inside
    ring_deg = fov_deg * 0.33
    rgb = np.stack([lum, lum, lum], -1)
    for c, off in ((0, +0.04), (1, 0.0), (2, -0.04)):           # ~5% of the glare there, red ring outermost
        rr = ring_deg * (1 + off)
        rgb[..., c] *= 1 + 0.12 * np.exp(-((th - rr) / (fov_deg * 0.02)) ** 2)
    wdw = window(r_true)
    return rgb * wdw[..., None], lum * wdw

def polygon_sdf(x, y, n, rot=0.0):
    a = np.arctan2(y, x) - rot
    seg = 2 * np.pi / n
    return np.hypot(x, y) * np.cos((a % seg) - seg / 2) / np.cos(seg / 2)   # 1 on the polygon edge

def starburst(w, spikes, width, length, seed=3):
    x, y = grid(w); r = np.hypot(x, y); a = np.arctan2(y, x)
    out = np.zeros_like(r)
    rng = np.random.default_rng(seed)
    for k in range(spikes):
        ang = k * 2 * np.pi / spikes
        d = np.abs(np.sin(a - ang)) * r                       # distance from the spike line
        along = np.cos(a - ang) * r
        out += (along > 0) * np.exp(-(d / width) ** 2) * np.exp(-along / length) * (0.8 + 0.4 * rng.random())
    return out

def soft_match(f, ref_mean):
    """1 - exp(-k f) with k chosen so the mean equals ref_mean: a lamp's glare saturates softly, never into a flat disc"""
    lo, hi = 1e-4, 1e4
    for _ in range(60):
        k = (lo * hi) ** 0.5
        if (1 - np.exp(-k * f)).mean() < ref_mean: lo = k
        else: hi = k
    return 1 - np.exp(-k * f)

def match(new, ref_mean):
    m = new.mean()
    return new * (ref_mean / m) if m > 0 else new

def mips_of(img):
    levels = [img]
    while min(levels[-1].shape[:2]) > 4:
        h, w = levels[-1].shape[:2]
        levels.append(np.asarray(Image.fromarray(levels[-1]).resize((w // 2, h // 2), Image.BOX)))
    return levels

def to8(a): return (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)

def srgb8(lin): return to8(T.to_srgb(np.clip(lin, 0, 1)))

def vanilla(path):
    a = np.asarray(Image.open(path).convert('RGBA'), np.float64) / 255
    d = open(path, 'rb').read()
    return a, struct.unpack_from('<I', d, 28)[0]

def build(src, dst):
    out = {}
    # --- halo.dds: alpha = glare, rgb = near-white with the halo ring's colour (the lamp colour tints it in game)
    v, _ = vanilla(os.path.join(src, 'halo.dds'))
    rgb, lum = eye_glare(512, fov_deg=16, core_deg=0.5, seed=11)
    a = soft_match(lum, v[..., 3].mean())
    col = np.clip(rgb / np.maximum(lum[..., None], 1e-4), 0, 2)          # chroma only
    col = col / np.maximum(col.max(-1, keepdims=True), 1e-4)
    vm = v[..., :3].reshape(-1, 3).sum(0); tint = vm / vm.max()          # vanilla's average tint, kept
    img = np.concatenate([srgb8(col * tint), to8(a)[..., None]], -1)
    out['halo.dds'] = (mips_of(img), 'DXT5')
    # --- lens5.dds: rgb-only glare (additive)
    v, _ = vanilla(os.path.join(src, 'lens5.dds'))
    rgb, lum = eye_glare(512, fov_deg=24, core_deg=0.35, seed=5)
    lin = T.to_linear(v[..., :3]).mean()
    rgb = rgb / np.maximum(lum[..., None], 1e-6) * soft_match(lum, lin)[..., None]
    out['lens5.dds'] = (mips_of(np.concatenate([srgb8(rgb), np.full(rgb.shape[:2] + (1,), 255, np.uint8)], -1)), 'DXT1')
    # --- vehiclehalo1_dif.dds: headlight glare (rgb-only)
    v, _ = vanilla(os.path.join(src, 'vehiclehalo1_dif.dds'))
    rgb, lum = eye_glare(1024, fov_deg=14, core_deg=0.6, sx=1.6, streak=0.25, seed=21)
    lin = T.to_linear(v[..., :3]).mean()
    rgb = rgb / np.maximum(lum[..., None], 1e-6) * soft_match(lum, lin)[..., None]
    out['vehiclehalo1_dif.dds'] = (mips_of(np.concatenate([srgb8(rgb), np.full(rgb.shape[:2] + (1,), 255, np.uint8)], -1)), 'DXT1')
    # --- lensflare_dif.dds: 4 cells side by side
    v, _ = vanilla(os.path.join(src, 'lensflare_dif.dds'))
    C = 256
    x, y = grid(C); r = np.hypot(x, y)
    cells = []
    sb = starburst(C, 14, 0.012, 0.35) + 0.9 * np.exp(-(r / 0.06) ** 2) + 0.15 * np.exp(-r / 0.18)
    cells.append(np.stack([sb] * 3, -1) * window(r)[..., None])
    rgbs = []
    for c, s in ((0, 1.02), (1, 1.0), (2, 0.98)):                        # heptagon ghost, colour fringe at the rim
        d = polygon_sdf(x, y, 7, 0.2) / (0.78 * s)
        fill = 1 / (1 + np.exp((d - 1) / 0.012)); rim = np.exp(-((d - 0.97) / 0.035) ** 2)
        rgbs.append(0.22 * fill + 0.35 * rim)
    cells.append(np.stack(rgbs, -1) * np.array([0.9, 1.0, 1.05]))
    ring = np.exp(-((r - 0.72) / 0.05) ** 2) * 0.5 + 0.05 * (r < 0.72)
    cells.append(np.stack([ring * 1.05, ring, ring * 0.9], -1))
    d = polygon_sdf(x, y, 7, 0.2) / 0.35
    small = 1 / (1 + np.exp((d - 1) / 0.02)) * 0.6
    cells.append(np.stack([small * 0.85, small * 0.95, small], -1))
    flare = np.concatenate(cells, 1)
    van_cells = [T.to_linear(v[:, i * 128:(i + 1) * 128, :3]).mean() for i in range(4)]
    for i in range(4):
        cell = flare[:, i * C:(i + 1) * C]
        flare[:, i * C:(i + 1) * C] = cell * (van_cells[i] / max(cell.mean(), 1e-6))
    out['lensflare_dif.dds'] = ([np.concatenate([srgb8(flare), np.full(flare.shape[:2] + (1,), 255, np.uint8)], -1)], 'DXT1')
    # --- sun_dif.dds: limb-darkened disc, same apparent size (vanilla's 50% alpha radius)
    v, _ = vanilla(os.path.join(src, 'sun_dif.dds'))
    S = 256; x, y = grid(S); r = np.hypot(x, y)
    vx, vy = grid(v.shape[1]); vr = np.hypot(vx, vy)
    r50 = float(vr[(v[..., 3] > 0.45) & (v[..., 3] < 0.55)].mean())
    mu = np.sqrt(np.clip(1 - (r / r50) ** 2, 0, 1))
    disc = (0.4 + 0.6 * mu) * np.clip((r50 - r) * S / 2 + 0.5, 0, 1)
    aur = 0.12 * (np.maximum(r, r50) / r50) ** -2.4 * (r > r50 * 0.98) * window(r)
    a = np.clip(disc + aur, 0, 1)
    lim = np.clip(0.4 + 0.6 * mu, 0.4, 1)                               # limb also reddens slightly
    col = np.stack([np.ones_like(r), 0.97 + 0.03 * lim, 0.92 + 0.08 * lim], -1)
    out['sun_dif.dds'] = (mips_of(np.concatenate([srgb8(col), to8(a)[..., None]], -1)), 'DXT5')
    # --- sun_gradient_dif.dds: aureole power law, same total
    v, _ = vanilla(os.path.join(src, 'sun_gradient_dif.dds'))
    S = 512; x, y = grid(S); r = np.hypot(x, y)
    au = (1 + (r / 0.12) ** 2) ** -1.2 * window(r, 0.6)
    a = soft_match(au, v[..., 3].mean())
    out['sun_gradient_dif.dds'] = (mips_of(np.concatenate([np.full((S, S, 3), 255, np.uint8), to8(a)[..., None]], -1)), 'RGBA')
    # --- sunbeam_dif.dds: 6 thin diffraction spikes + glare
    v, _ = vanilla(os.path.join(src, 'sunbeam_dif.dds'))
    S = 256; x, y = grid(S); r = np.hypot(x, y)
    sp = starburst(S, 6, 0.018, 0.30, seed=9) + 0.8 * np.exp(-(r / 0.12) ** 2) + 0.25 * np.exp(-r / 0.25)
    a = soft_match(np.clip(sp * window(r), 0, None), v[..., 3].mean())
    out['sunbeam_dif.dds'] = (mips_of(np.concatenate([np.full((S, S, 3), 255, np.uint8), to8(np.clip(a, 0, 1))[..., None]], -1)), 'RGBA')
    os.makedirs(dst, exist_ok=True)
    for n, (levels, fmt) in out.items():
        T.save(os.path.join(dst, n), levels, fmt)
    return out

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('src'); ap.add_argument('dst'); ap.add_argument('--preview')
    a = ap.parse_args()
    out = build(a.src, a.dst)
    for n, (levels, fmt) in out.items():
        print(f'{n}: {levels[0].shape[1]}x{levels[0].shape[0]} {fmt}, {len(levels)} mips')
    if a.preview:
        rows = []
        for n in out:
            new = np.asarray(Image.open(os.path.join(a.dst, n)).convert('RGBA'))
            old = np.asarray(Image.open(os.path.join(a.src, n)).convert('RGBA'))
            def show(im):
                rgb = im[..., :3].astype(float) * (im[..., 3:] / 255.0)
                return Image.fromarray(rgb.astype(np.uint8)).resize((512, int(512 * im.shape[0] / im.shape[1])))
            o, w = show(old), show(new)
            row = Image.new('RGB', (1024, o.height)); row.paste(o, (0, 0)); row.paste(w, (512, 0)); rows.append(row)
        sheet = Image.new('RGB', (1024, sum(r.height for r in rows))); yy = 0
        for r in rows: sheet.paste(r, (0, yy)); yy += r.height
        sheet.save(a.preview)

if __name__ == '__main__': main()

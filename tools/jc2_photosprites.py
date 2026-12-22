#!/usr/bin/env python3
"""
jc2_photosprites - JC2's lamp glows from photographs of real lamps.

  python jc2_photosprites.py <folder with street_lamp_c.npy> <vanilla sprites> <out> [--preview p.png]

Source: "Street Lamp", a Poly Haven night HDRI (CC0), 8K: one lamp against a black sky, cut out as a flat 14 x 14 degree
HDR view. It makes halo.dds (lamps), vehiclehalo1_dif.dds (headlights) and lens5.dds (small lights); the colour of the
light comes from the game.
The star around a light is diffraction at the lens aperture, which is always symmetric about the light. Houses and
trees are not: taking the smaller of the picture and its half-turn copy leaves the light and removes the scene. What is
left of the leaves goes by averaging outward along each ray only, which keeps the star sharp.

The game draws a halo's COLOUR (its alpha follows it), so the colour itself must fade to black at the edge. An earlier
version kept the colour white and put the glow in the alpha only: every lamp showed a flat grey disc. check() refuses
to write a sprite like that.
"""
import argparse, os, sys
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T
from jc2_lightsprites import grid, window, soft_match, mips_of, to8

LUM = np.array([.2126, .7152, .0722])

def light_only(crop):
    """-> luminance of the light itself, 0 at the edge"""
    a = crop @ LUM; a = np.minimum(a, a[::-1, ::-1])
    n = a.shape[0]; x, y = grid(n); r = np.hypot(x, y)
    a = np.clip(a - np.median(a[(r > .85) & (r < 1)]), 0, None)     # the night sky's own light
    # polar picture (angle x radius), averaged along the radius in log brightness, more the further out
    na, nr = 1440, n // 2
    th, rr = np.meshgrid(np.arange(na) * 2 * np.pi / na, (np.arange(nr) + .5) / nr, indexing='ij')
    pol = np.log(bilinear(a, (rr * np.cos(th) + 1) * n / 2 - .5, (rr * np.sin(th) + 1) * n / 2 - .5) + a.max() * 1e-8)
    out = np.empty_like(pol); i = np.arange(nr)
    for k in range(nr):
        w = np.exp(-.5 * ((i - k) / max(.35, .16 * k)) ** 2); out[:, k] = pol @ w / w.sum()
    base = np.sort(out, 0)[na // 8]                                  # dark gaps are leaves in front of the glow
    out = np.maximum(out, base)
    ang = (np.arctan2(y, x) / (2 * np.pi) % 1) * na
    pad = np.concatenate([out, out[:1]], 0)
    a = np.exp(bilinear(pad, np.clip(r * nr - .5, 0, nr - 1), ang))
    return np.clip(a - a[(r > .97) & (r < 1)].mean(), 0, None) * window(r, .45)

def bilinear(a, x, y):
    h, w = a.shape; x = np.clip(x, 0, w - 1.001); y = np.clip(y, 0, h - 1.001); i, j = x.astype(int), y.astype(int); f, g = x - i, y - j
    return (a[j, i] * (1 - f) + a[j, i + 1] * f) * (1 - g) + (a[j + 1, i] * (1 - f) + a[j + 1, i + 1] * f) * g

def resize(a, n): return np.clip(np.asarray(Image.fromarray(a.astype(np.float32), 'F').resize((n, n), Image.BOX if n < a.shape[0] else Image.BICUBIC), float), 0, None)

def zoom(a, k):
    n = a.shape[0]; m = int(n / k / 2); return a[n // 2 - m:n // 2 + m, n // 2 - m:n // 2 + m]

def sprite(a, n, mean, tint):
    """stored values: soft saturation like a camera's, fitted to `mean` in the sRGB values the game blends"""
    a = resize(a, n); x, y = grid(n); r = np.hypot(x, y); a = a * window(r, .5)
    v = soft_match(a ** (1 / 2.2), mean) * window(r, .6)
    return to8(v[..., None] * tint), to8(v)

def check(name, rgb):
    n = rgb.shape[0]; x, y = grid(n); r = np.hypot(x, y); g = rgb.max(-1) / 255.0
    ring = [g[(r >= b) & (r < b + .1)].mean() for b in np.arange(0, 1, .1)]
    assert g[r > .97].max() < .02 and ring[8] < .06 and g.max() > .9 and ring[0] == max(ring), (name, 'does not fade to black', ring)
    return ring

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('lamps'); ap.add_argument('vanilla'); ap.add_argument('out'); ap.add_argument('--preview'); a = ap.parse_args()
    lamp = light_only(np.load(os.path.join(a.lamps, 'street_lamp_c.npy'))[0].astype(float))
    os.makedirs(a.out, exist_ok=True); rows = []
    # photographs hold more of their light in the core than the painted originals: 0.8 of the vanilla total looks the same
    for name, src, n, fmt in (('halo.dds', lamp, 512, 'DXT5'), ('vehiclehalo1_dif.dds', zoom(lamp, 1.15), 512, 'DXT1'), ('lens5.dds', lamp, 256, 'DXT1')):
        v = np.asarray(Image.open(os.path.join(a.vanilla, name)).convert('RGBA'), float) / 255
        t = (v[..., :3] * v[..., :3].max(-1, keepdims=True)).reshape(-1, 3).sum(0); t /= t.max()
        rgb, al = sprite(src, n, v[..., :3].max(-1).mean() * .8, t)
        ring = check(name, rgb)
        img = np.concatenate([rgb, al[..., None] if fmt == 'DXT5' else np.full((n, n, 1), 255, np.uint8)], -1)
        p = os.path.join(a.out, name); T.save(p, mips_of(img), fmt)
        back = np.asarray(Image.open(p).convert('RGBA')); check(name, back[..., :3])
        print(name, n, fmt, 'brightness from centre to edge', [round(float(q), 2) for q in ring])
        rows.append(np.concatenate([np.asarray(Image.fromarray((v[..., :3] * 255).astype('u1')).resize((400, 400))), np.asarray(Image.fromarray(back[..., :3]).resize((400, 400)))], 1))
    if a.preview: Image.fromarray(np.concatenate(rows, 0)).save(a.preview)

if __name__ == '__main__': main()

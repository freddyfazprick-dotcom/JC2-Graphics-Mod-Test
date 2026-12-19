#!/usr/bin/env python3
"""
jc2tex - Just Cause 2 texture remaster pipeline (PBR-style albedo + normal maps)

Reads the game's DDS textures, rebuilds them with physically based conventions and writes
game-ready DDS files (same name, same block format, full mip chain) for the dropzone folder.

  python jc2tex.py albedo  <in.dds> <out.dds> [--tiles 8x4] [--delight 0.6] [--detail 0.35]
  python jc2tex.py normal  <in.dds> <out.dds> [--tiles 8x4] [--strength 1.25] [--detail 0.6] [--rg]
  python jc2tex.py height2normal <in.dds|png> <out.dds> [--strength 2.0]      (for textures with no normal map)
  python jc2tex.py preview <a.dds> <b.dds> <out.png>                           (before/after crop)
  python jc2tex.py batch   <source dropzone folder> <output dropzone folder>   (the curated JC2 set)

Requirements: Python 3.9+, numpy, Pillow >= 11 (for the DXT encoder). `pip install numpy pillow`
"""
import argparse, io, os, struct, sys
import numpy as np
from PIL import Image

# --------------------------------------------------------------------------- DDS I/O
DDSD_CAPS, DDSD_HEIGHT, DDSD_WIDTH, DDSD_PIXELFORMAT, DDSD_MIPMAPCOUNT, DDSD_LINEARSIZE = 1, 2, 4, 0x1000, 0x20000, 0x80000
DDSCAPS_COMPLEX, DDSCAPS_TEXTURE, DDSCAPS_MIPMAP = 0x8, 0x1000, 0x400000

# Textures that hold data, not pictures (world material/climate maps, lookup tables, noise, calibration).
# Their texel values are read as numbers by the game's shaders: they must never be upscaled, filtered or recompressed.
DATA_TEXTURES = {
    'globalmetamaterials.dds', 'globalmetaweights.dds', 'climatezonemap.dds', 'texturezonemap.dds',
    'ambientocclusionmap.dds', 'g_noise.dds', 'g_noise_2.dds', 'road_noise.dds', 'metalflake.dds',
    'gradient.dds', 'g_gradient_dif.dds', 'g_gradient_2_dif.dds', 'ts_gradient_dif.dds', 'skygradient_dif.dds',
    'sun_gradient_dif.dds', 'windowref.dds', 'fe_gamma_line_a_dif.dds', 'fe_gamma_line_b_dif.dds', 'default_material.dds',
    'globalslopes.dds', 'data.dds', 'filmgrain.dds', 'default_normals.dds', 'default_map.dds', 'default_weights.dds',
}

def is_data_texture(name):
    n = name.lower().rsplit('/', 1)[-1]
    if not n.endswith('.dds'): n += '.dds'
    return n in DATA_TEXTURES or any(k in n for k in ('zonemap', 'globalmeta', 'lookup', '_lut'))

def dds_format(path):
    b = open(path, 'rb').read(128)
    flags = struct.unpack_from('<I', b, 80)[0]
    return b[84:88].decode('latin1') if flags & 4 else 'RGBA'

def load(path):
    """-> float32 RGBA array in [0,1] (top mip only)."""
    im = Image.open(path)
    return np.asarray(im.convert('RGBA'), dtype=np.float32) / 255.0

def _encode_level(rgba8, fmt):
    im = Image.fromarray(rgba8, 'RGBA' if fmt != 'DXT1' else 'RGBA')
    if fmt == 'RGBA':
        a = rgba8[..., [2, 1, 0, 3]]            # A8R8G8B8 in memory = BGRA
        return a.tobytes()
    buf = io.BytesIO()
    im.save(buf, 'DDS', pixel_format=fmt)
    data = buf.getvalue()[128:]
    bw, bh = max(1, (rgba8.shape[1] + 3) // 4), max(1, (rgba8.shape[0] + 3) // 4)
    expect = bw * bh * (8 if fmt == 'DXT1' else 16)
    assert len(data) == expect, (fmt, rgba8.shape, len(data), expect)
    return data

def save(path, mips, fmt):
    """mips: list of uint8 RGBA arrays, largest first. fmt: DXT1 | DXT3 | DXT5 | RGBA"""
    h, w = mips[0].shape[:2]
    payload = b''.join(_encode_level(m, fmt) for m in mips)
    if fmt == 'RGBA':
        pf = struct.pack('<8I', 32, 0x41, 0, 32, 0x00FF0000, 0x0000FF00, 0x000000FF, 0xFF000000)
        flags = DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PIXELFORMAT | DDSD_MIPMAPCOUNT | 0x8
        pitch = w * 4
    else:
        pf = struct.pack('<2I4s5I', 32, 4, fmt.encode(), 0, 0, 0, 0, 0)
        flags = DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PIXELFORMAT | DDSD_MIPMAPCOUNT | DDSD_LINEARSIZE
        pitch = len(_encode_level(mips[0][:4, :4], fmt)) * ((w + 3) // 4) * ((h + 3) // 4) // 1
        pitch = max(1, (w + 3) // 4) * max(1, (h + 3) // 4) * (8 if fmt == 'DXT1' else 16)
    hdr = struct.pack('<4s7I44x', b'DDS ', 124, flags, h, w, pitch, 0, len(mips)) + pf + \
          struct.pack('<5I', DDSCAPS_TEXTURE | DDSCAPS_COMPLEX | DDSCAPS_MIPMAP, 0, 0, 0, 0)
    assert len(hdr) == 128
    with open(path, 'wb') as f:
        f.write(hdr + payload)

# --------------------------------------------------------------------------- colour helpers
def to_linear(c): return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
def to_srgb(c):
    c = np.clip(c, 0, 1)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(c, 1 / 2.4) - 0.055)
LUMA = np.array([0.2126, 0.7152, 0.0722], np.float32)

def mip_chain(img, kind):
    """kind: 'color' (linear-light average), 'normal' (renormalised), 'data' (plain average)."""
    levels = [img]
    cur = img
    while cur.shape[0] > 1 or cur.shape[1] > 1:
        h, w = cur.shape[:2]
        nh, nw = max(1, h // 2), max(1, w // 2)
        c = cur[:nh * 2 if h > 1 else 1, :nw * 2 if w > 1 else 1]
        if kind == 'color':
            lin = np.concatenate([to_linear(c[..., :3]), c[..., 3:]], -1)
            lin = lin.reshape(nh, lin.shape[0] // nh, nw, lin.shape[1] // nw, 4).mean((1, 3))
            cur = np.concatenate([to_srgb(lin[..., :3]), lin[..., 3:]], -1)
        else:
            cur = c.reshape(nh, c.shape[0] // nh, nw, c.shape[1] // nw, 4).mean((1, 3))
            if kind == 'normal':
                cur = encode_normal(decode_normal(cur, RG_MODE), RG_MODE, cur[..., 3])
        levels.append(cur)
    return [np.clip(np.round(l * 255), 0, 255).astype(np.uint8) for l in levels]

# --------------------------------------------------------------------------- tile-aware frequency tools
def tiles(img, tx, ty):
    h, w = img.shape[:2]
    th, tw = h // ty, w // tx
    for j in range(ty):
        for i in range(tx):
            yield (slice(j * th, (j + 1) * th), slice(i * tw, (i + 1) * tw))

def gauss_wrap(x, sigma):
    """Gaussian blur with wrap-around (FFT), perfect for tileable textures. x: HxW or HxWxC"""
    h, w = x.shape[:2]
    fy = np.fft.fftfreq(h)[:, None]; fx = np.fft.rfftfreq(w)[None, :]
    g = np.exp(-2 * (np.pi * sigma) ** 2 * (fx ** 2 + fy ** 2))
    if x.ndim == 2:
        return np.fft.irfft2(np.fft.rfft2(x) * g, s=(h, w))
    return np.stack([np.fft.irfft2(np.fft.rfft2(x[..., k]) * g, s=(h, w)) for k in range(x.shape[2])], -1)

# --------------------------------------------------------------------------- albedo (PBR base colour)
def remaster_albedo(img, tx, ty, delight=0.6, detail=0.35, sat=1.05):
    """Remove baked large-scale lighting, restore micro contrast, clamp into the physically valid albedo range."""
    out = img.copy()
    for sl in tiles(img, tx, ty):
        t = img[sl]
        lin = to_linear(t[..., :3])
        L = lin @ LUMA + 1e-4
        size = t.shape[0]
        low = gauss_wrap(np.log(L), size / 8.0)                      # baked shading lives in the low frequencies
        mean = np.log(L).mean()
        flat = np.exp((mean - low) * delight)                          # divide it back out (in log space)
        lin = lin * flat[..., None]
        # micro detail: boost the band between ~1.5 and ~6 px (pores, grit, grain)
        Ld = lin @ LUMA + 1e-4
        band = np.log(Ld) - gauss_wrap(np.log(Ld), 3.0)
        lin = lin * np.exp(band * detail)[..., None]
        # saturation around luminance
        Ln = (lin @ LUMA)[..., None]
        lin = Ln + (lin - Ln) * sat
        # PBR albedo range: no real dielectric is darker than ~0.02 or brighter than ~0.9 linear
        lin = np.clip(lin, 0.02, 0.90)
        out[sl][..., :3] = to_srgb(lin)
    return out

# --------------------------------------------------------------------------- normals
RG_MODE = True   # JC2 terrain atlases store X,Y in R,G and rebuild Z in the shader

def decode_normal(t, rg):
    x = t[..., 0] * 2 - 1; y = t[..., 1] * 2 - 1
    z = np.sqrt(np.clip(1 - x * x - y * y, 0, 1)) if rg else t[..., 2] * 2 - 1
    n = np.stack([x, y, z], -1)
    return n / np.maximum(np.linalg.norm(n, axis=-1, keepdims=True), 1e-6)

def encode_normal(n, rg, alpha=None):
    n = n / np.maximum(np.linalg.norm(n, axis=-1, keepdims=True), 1e-6)
    out = np.empty(n.shape[:2] + (4,), np.float32)
    out[..., 0] = n[..., 0] * 0.5 + 0.5
    out[..., 1] = n[..., 1] * 0.5 + 0.5
    out[..., 2] = 0.0 if rg else n[..., 2] * 0.5 + 0.5
    out[..., 3] = 1.0 if alpha is None else alpha
    return out

def height_from_normal(n):
    """Poisson-integrate a tileable normal map into a height field (FFT, wrap-around)."""
    h, w = n.shape[:2]
    z = np.maximum(n[..., 2], 0.2)
    gx, gy = -n[..., 0] / z, -n[..., 1] / z            # dh/dx, dh/dy
    fy = np.fft.fftfreq(h)[:, None]; fx = np.fft.fftfreq(w)[None, :]
    denom = (2j * np.pi * fx) ** 2 + (2j * np.pi * fy) ** 2
    denom[0, 0] = 1
    H = (np.fft.fft2(gx) * (2j * np.pi * fx) + np.fft.fft2(gy) * (2j * np.pi * fy)) / denom
    H[0, 0] = 0
    return np.real(np.fft.ifft2(H))

def normal_from_height(hgt, strength):
    gx = (np.roll(hgt, -1, 1) - np.roll(hgt, 1, 1)) * 0.5
    gy = (np.roll(hgt, -1, 0) - np.roll(hgt, 1, 0)) * 0.5
    n = np.stack([-gx * strength, -gy * strength, np.ones_like(hgt)], -1)
    return n / np.linalg.norm(n, axis=-1, keepdims=True)

def remaster_normal(img, tx, ty, strength=1.15, detail=0.35, rg=True):
    """Work directly on the slopes (X/Y): scale overall relief, emphasise fine relief, renormalise.
    strength=1, detail=0 reproduces the input exactly (up to 8-bit rounding)."""
    out = img.copy()
    for sl in tiles(img, tx, ty):
        t = img[sl]
        n = decode_normal(t, rg)
        slope = n[..., :2] / np.maximum(n[..., 2:3], 0.2)          # tangent-space gradient
        fine = slope - gauss_wrap(slope, 2.0)                       # sub-4px relief: grit, pores, cracks
        # boost fine relief less where it is already strong, so busy tiles do not turn to noise
        energy = np.sqrt(np.maximum(gauss_wrap((fine ** 2).sum(-1), 4.0), 0.0))[..., None]
        gain = detail / (1.0 + energy * 4.0)
        slope = slope * strength + fine * gain
        n2 = np.concatenate([slope, np.ones_like(slope[..., :1])], -1)
        out[sl] = encode_normal(n2, rg, t[..., 3])
    return out

# --------------------------------------------------------------------------- commands
def parse_tiles(s):
    a, b = s.lower().split('x'); return int(a), int(b)

def cmd_albedo(a):
    img = load(a.inp); tx, ty = parse_tiles(a.tiles)
    res = remaster_albedo(img, tx, ty, a.delight, a.detail, a.sat)
    save(a.out, mip_chain(res, 'color'), a.format or dds_format(a.inp))

def cmd_normal(a):
    global RG_MODE
    RG_MODE = a.rg
    img = load(a.inp); tx, ty = parse_tiles(a.tiles)
    res = remaster_normal(img, tx, ty, a.strength, a.detail, a.rg)
    save(a.out, mip_chain(res, 'normal'), a.format or dds_format(a.inp))

def cmd_height2normal(a):
    global RG_MODE
    RG_MODE = a.rg
    img = load(a.inp)
    lin = to_linear(img[..., :3]) @ LUMA
    hgt = np.log(lin + 0.01)
    hgt = hgt - gauss_wrap(hgt, img.shape[0] / 16)            # remove shading, keep relief
    res = encode_normal(normal_from_height(hgt, a.strength), a.rg)
    save(a.out, mip_chain(res, 'normal'), a.format or 'DXT1')

def cmd_preview(a):
    x = load(a.a); y = load(a.b)
    h, w = x.shape[:2]
    if y.shape != x.shape:
        y = np.asarray(Image.fromarray((y * 255).astype(np.uint8)).resize((w, h), Image.LANCZOS), np.float32) / 255
    crop = lambda im: im[:min(h, 1024), :min(w, 2048), :3]
    s = np.concatenate([crop(x), crop(y)], 0)
    Image.fromarray((s * 255).astype(np.uint8)).save(a.out)

# The curated JC2 set: (file, kind, options)
BATCH = [
    ('diffuseatlas_0_dif.dds', 'albedo', dict(tiles='8x4')),
    ('diffuseatlas_1_dif.dds', 'albedo', dict(tiles='8x4')),
    ('normalatlas_0.dds',      'normal', dict(tiles='8x4', rg=True)),
    ('normalatlas_1.dds',      'normal', dict(tiles='8x4', rg=True)),
    ('detail_asphalt_dif.dds', 'albedo', dict(tiles='1x1', delight=0.4)),
    ('base_atlas_dif.dds',     'albedo', dict(tiles='1x1', delight=0.0, detail=0.25)),
    ('base_dirtroad_atlas_dif.dds', 'albedo', dict(tiles='1x1', delight=0.0, detail=0.25)),
]

def cmd_batch(a):
    os.makedirs(a.out, exist_ok=True)
    for name, kind, opt in BATCH:
        src = os.path.join(a.inp, name)
        if not os.path.exists(src):
            print('skip (missing)', name); continue
        ns = argparse.Namespace(inp=src, out=os.path.join(a.out, name), format=None,
                                tiles=opt.get('tiles', '1x1'), delight=opt.get('delight', 0.6),
                                detail=opt.get('detail', 0.35), sat=1.05,
                                strength=opt.get('strength', 1.15), rg=opt.get('rg', True))
        print('->', name, kind); (cmd_albedo if kind == 'albedo' else cmd_normal)(ns)

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest='cmd', required=True)
    p = sp.add_parser('albedo'); p.add_argument('inp'); p.add_argument('out'); p.add_argument('--tiles', default='1x1')
    p.add_argument('--delight', type=float, default=0.6); p.add_argument('--detail', type=float, default=0.35)
    p.add_argument('--sat', type=float, default=1.05); p.add_argument('--format'); p.set_defaults(f=cmd_albedo)
    p = sp.add_parser('normal'); p.add_argument('inp'); p.add_argument('out'); p.add_argument('--tiles', default='1x1')
    p.add_argument('--strength', type=float, default=1.15); p.add_argument('--detail', type=float, default=0.35)
    p.add_argument('--rg', action='store_true', help='X/Y only in R/G (JC2 terrain atlases)'); p.add_argument('--format')
    p.set_defaults(f=cmd_normal)
    p = sp.add_parser('height2normal'); p.add_argument('inp'); p.add_argument('out')
    p.add_argument('--strength', type=float, default=2.0); p.add_argument('--rg', action='store_true'); p.add_argument('--format')
    p.set_defaults(f=cmd_height2normal)
    p = sp.add_parser('preview'); p.add_argument('a'); p.add_argument('b'); p.add_argument('out'); p.set_defaults(f=cmd_preview)
    p = sp.add_parser('batch'); p.add_argument('inp'); p.add_argument('out'); p.set_defaults(f=cmd_batch)
    a = ap.parse_args(); a.f(a)

if __name__ == '__main__':
    main()

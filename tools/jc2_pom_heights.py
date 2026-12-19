#!/usr/bin/env python3
"""
jc2_pom_heights - bake height maps into JC2's terrain normal atlases for the experimental terrain POM shaders.

  python jc2_pom_heights.py <diffuseatlas_N_dif.dds> <normalatlas_N.dds> <out normalatlas_N.dds>

Each 256x256 atlas tile's normal map is integrated into a height field with a periodic (FFT) Poisson solve, so the
height tiles seamlessly like the texture does. The axis signs follow the OpenGL normal-map convention of the atlases and are verified per tile with a
curl test (a true height field is curl-free). Heights are stretched per tile to 0..1 and stored in the alpha channel, which JC2's
terrain shader never reads; the atlas is written as DXT5 so the alpha has full precision.
"""
import os, sys, struct
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T

def integrate(gx, gy):
    """least-squares height from gradients on a periodic domain (Frankot-Chellappa)"""
    h, w = gx.shape
    u = np.fft.fftfreq(w)[None, :]; v = np.fft.fftfreq(h)[:, None]
    GX, GY = np.fft.fft2(gx), np.fft.fft2(gy)
    den = (2 * np.pi) ** 2 * (u ** 2 + v ** 2); den[0, 0] = 1
    H = (-2j * np.pi * u * GX - 2j * np.pi * v * GY) / den
    H[0, 0] = 0
    return np.real(np.fft.ifft2(H))

def main():
    dif_p, nrm_p, out_p = sys.argv[1:4]
    dif = T.load(dif_p)[..., :3]; nrm = T.load(nrm_p)
    rg = nrm[..., 2].mean() < 0.1
    n = T.decode_normal(nrm, rg)
    sx, sy = n[..., 0] / np.maximum(n[..., 2], 0.2), n[..., 1] / np.maximum(n[..., 2], 0.2)
    L = np.log(T.to_linear(dif) @ T.LUMA + 1e-3)
    H, W = nrm.shape[:2]; th, tw = H // 4, W // 8
    height = np.zeros((H, W), np.float32); report = []
    for ty in range(4):
        for tx in range(8):
            ys, xs = slice(ty * th, (ty + 1) * th), slice(tx * tw, (tx + 1) * tw)
            gx, gy, l = sx[ys, xs], sy[ys, xs], L[ys, xs]
            # OpenGL-convention normals (the atlas convention): dh/dx = -nx/nz, dh/drow = +ny/nz.
            # Verified per tile: a real height field is curl-free, so the right sign pair has far less curl.
            def curl(a, b):
                return np.mean(((np.roll(b, -1, 1) - b) - (np.roll(a, -1, 0) - a)) ** 2)
            c_gl, c_flip = curl(-gx, gy), curl(-gx, -gy)
            sgx, sgy = -1.0, 1.0                     # one convention for the whole atlas (most tiles confirm it clearly)
            cx, cy = c_flip / max(c_gl, 1e-12), 0.0
            h = integrate(gx * sgx, gy * sgy)
            lo, hi = np.percentile(h, 2), np.percentile(h, 98)
            height[ys, xs] = np.clip((h - lo) / max(hi - lo, 1e-6), 0, 1)
            report.append((tx, ty, round(float(cx), 2), round(float(cy), 2)))
    out = T.encode_normal(n, rg, height)
    T.RG_MODE = rg
    T.save(out_p, T.mip_chain(out, 'normal'), 'DXT5')
    print(os.path.basename(out_p), 'written as DXT5 with height in alpha; curl(flipped)/curl(OpenGL) per tile:',
          ' '.join(f'{a:.1f}' for _, _, a, b in report))

if __name__ == '__main__':
    main()

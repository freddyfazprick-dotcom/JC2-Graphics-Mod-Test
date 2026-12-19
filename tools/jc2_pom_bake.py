#!/usr/bin/env python3
"""
jc2_pom_bake - bake parallax height into the alpha channel of the normal maps used by JC2's general, lambert and
car-paint models (the shaders that read it since Engine Remaster v10). Output is DXT5 with the same size and mip count.

  python jc2_pom_bake.py <pack root> <tex_users.json> [--only NAME] [--sign auto|+1|-1] [--report out.json]

Height from the normal map's own slopes: dh/du = -nx/nz, dh/dv = sy * ny/nz, integrated with an FFT Poisson solve
(Frankot-Chellappa; textures tile, so the periodic solution is exact for them). The two signs are decided from data,
not assumed:
  * relative sign of the axes: a real height field is curl-free, so per texture the sign pair with less curl wins
  * overall sign (bump vs dent): artists bake cavity shading into colour maps (mortar, cracks and seams are darker), so
    the right sign makes height correlate positively with the colour map's brightness, measured over the whole set
Large-scale drift is removed (high-pass at 1/8 of the texture), then the height is normalised to 0..1 (1 = top).
Only normal maps used exclusively by General / Lambert / CarPaint render blocks are touched (others may read alpha).
"""
import os, sys, glob, json, struct, argparse
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2tex as T

OK_USERS = {'General', 'Lambert', 'CarPaint'}

def integrate(gx, gy):
    h, w = gx.shape
    u = np.fft.fftfreq(w)[None, :]; v = np.fft.fftfreq(h)[:, None]
    GX, GY = np.fft.fft2(gx), np.fft.fft2(gy)
    den = (2j * np.pi) * (u * u + v * v); den[0, 0] = 1
    H = (u * GX + v * GY) / den; H[0, 0] = 0
    return np.real(np.fft.ifft2(H))

def curl(gx, gy):
    return float(np.mean(np.abs(np.gradient(gy, axis=1) - np.gradient(gx, axis=0))))

def slopes(nrm_rgb):
    n = nrm_rgb * 2 - 1; n /= np.linalg.norm(n, axis=-1, keepdims=True) + 1e-6
    nz = np.maximum(n[..., 2], 0.2)
    return -n[..., 0] / nz, n[..., 1] / nz

def height(nrm_rgb, sx, sy, overall):
    gx, gy = slopes(nrm_rgb); gx *= sx; gy *= sy
    h = integrate(gx, gy) * overall
    h -= T.gauss_wrap(h, max(h.shape) / 8.0)                       # local relief only
    lo, hi = np.percentile(h, 1), np.percentile(h, 99)
    return np.clip((h - lo) / max(hi - lo, 1e-6), 0, 1)

def best_pair(nrm_rgb):
    gx, gy = slopes(nrm_rgb)
    return min(((1, 1), (1, -1)), key=lambda s: curl(gx * s[0], gy * s[1]))

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('root'); ap.add_argument('users'); ap.add_argument('--only'); ap.add_argument('--sign', default='auto')
    ap.add_argument('--report'); ap.add_argument('--dry', action='store_true')
    a = ap.parse_args()
    users = json.load(open(a.users))
    pack = {}
    for p in glob.glob(os.path.join(a.root, '**', 'dropzone', '**', '*.dds'), recursive=True):
        pack.setdefault(os.path.basename(p).lower(), []).append(p)
    todo = sorted(t for t, u in users.items() if '_nrm' in t and set(u) <= OK_USERS and t in pack)
    if a.only: todo = [t for t in todo if a.only in t]
    # decide the overall sign from the brightness correlation over textures with a matching colour map
    if a.sign == 'auto':
        votes = []
        for t in todo:
            dif = t.replace('_nrm', '_dif')
            if dif not in pack: continue
            n = T.load(pack[t][0])[..., :3]; c = T.load(pack[dif][0])[..., :3]
            if c.shape[:2] != n.shape[:2]:
                from PIL import Image
                c = np.asarray(Image.fromarray((c * 255).astype(np.uint8)).resize(n.shape[1::-1]), np.float32) / 255
            sx, sy = best_pair(n)
            h = height(n, sx, sy, 1.0)
            lum = c @ np.array([0.2126, 0.7152, 0.0722]); lum = lum - T.gauss_wrap(lum, max(lum.shape) / 8.0)
            votes.append(float(np.corrcoef(h.ravel(), lum.ravel())[0, 1]))
        votes = np.array(votes); votes = votes[np.isfinite(votes)]          # flat textures have no correlation
        overall = 1.0 if np.median(votes) > 0 else -1.0
        print(f'overall sign from {len(votes)} colour/normal pairs: median brightness correlation {np.median(votes):+.3f} '
              f'({np.mean(votes > 0) * 100:.0f}% positive) -> {"+1" if overall > 0 else "-1 (flipped)"}')
    else:
        overall = float(a.sign)
    report = {}
    if a.dry: return
    T.RG_MODE = False
    for t in todo:
        p = pack[t][0]
        img = T.load(p); n = img[..., :3]
        sx, sy = best_pair(n)
        h = height(n, sx, sy, overall)
        out = np.concatenate([n, h[..., None]], -1).astype(np.float32)
        mips = struct.unpack_from('<I', open(p, 'rb').read(32), 28)[0]
        lv = T.mip_chain(out, 'normal') if mips > 1 else [np.clip(np.round(out * 255), 0, 255).astype(np.uint8)]
        lv = lv[:max(mips, 1)]
        T.save(p, lv, 'DXT5')
        report[t] = {'file': p, 'axis_signs': [sx, sy], 'mips': mips}
    if a.report: json.dump({'overall_sign': overall, 'textures': report}, open(a.report, 'w'), indent=1)
    print(f'baked height into {len(report)} normal maps (DXT5)')

if __name__ == '__main__':
    main()

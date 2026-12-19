#!/usr/bin/env python3
"""
Real-ESRGAN "realesr-general-x4v3" (SRVGGNetCompact) inference in pure numpy - no PyTorch needed.
Weights: https://github.com/xinntao/Real-ESRGAN/releases (BSD-3-Clause, by Xintao Wang et al.)

  python esrgan_numpy.py <weights.pth> <in.png> <out.png>
"""
import pickle, sys, zipfile
import numpy as np

# ------------------------------------------------------------------ torch-free .pth reader
class _Storage:
    def __init__(self, key, dtype): self.key, self.dtype = key, dtype

def load_pth(path):
    z = zipfile.ZipFile(path)
    root = z.namelist()[0].split('/')[0]
    DT = {'FloatStorage': np.float32, 'HalfStorage': np.float16, 'LongStorage': np.int64, 'IntStorage': np.int32}

    def rebuild(storage, offset, size, stride, *args):
        raw = np.frombuffer(z.read(f'{root}/data/{storage.key}'), dtype=storage.dtype)
        if not size: return raw[offset:offset + 1].reshape(())
        return np.lib.stride_tricks.as_strided(raw[offset:], shape=size,
                                               strides=[s * raw.itemsize for s in stride]).copy()

    class U(pickle.Unpickler):
        def find_class(self, mod, name):
            if name == '_rebuild_tensor_v2': return rebuild
            if name in DT: return name
            if mod == 'collections' and name == 'OrderedDict':
                import collections; return collections.OrderedDict
            if name == '_rebuild_parameter': return lambda t, *a: t
            raise pickle.UnpicklingError(f'blocked {mod}.{name}')   # never execute arbitrary code from a weights file
        def persistent_load(self, pid):
            _, typ, key, loc, n = pid
            return _Storage(key, DT[typ])

    obj = U(__import__('io').BytesIO(z.read(f'{root}/data.pkl'))).load()
    return obj.get('params', obj.get('params_ema', obj))

# ------------------------------------------------------------------ network
class SRVGG:
    def __init__(self, path):
        p = load_pth(path)
        idx = sorted({int(k.split('.')[1]) for k in p})
        self.layers = []
        for i in idx:
            w = p[f'body.{i}.weight']
            if w.ndim == 4:   # conv: (out, in, 3, 3) -> per-tap matrices (9, in, out)
                self.layers.append(('conv', np.ascontiguousarray(w.transpose(2, 3, 1, 0).reshape(9, w.shape[1], w.shape[0])),
                                    p[f'body.{i}.bias'].astype(np.float32)))
            else:
                self.layers.append(('prelu', w.reshape(-1).astype(np.float32), None))
        self.scale = int(round(np.sqrt(self.layers[-1][1].shape[2] // 3)))

    @staticmethod
    def conv(x, w, b):
        """3x3 conv as one GEMM: gather the 9 taps side by side (im2col) then a single (HW x 9C) @ (9C x O) multiply."""
        h, wd, c = x.shape
        xp = np.pad(x, ((1, 1), (1, 1), (0, 0)), mode='edge')
        cols = np.empty((h, wd, 9 * c), np.float32)
        k = 0
        for dy in range(3):
            for dx in range(3):
                cols[..., k * c:(k + 1) * c] = xp[dy:dy + h, dx:dx + wd]; k += 1
        return (cols.reshape(-1, 9 * c) @ w.reshape(9 * c, -1) + b).reshape(h, wd, -1)

    def forward(self, img):
        x = img
        for kind, w, b in self.layers:
            if kind == 'conv': x = self.conv(x, w, b)
            else: x = np.where(x >= 0, x, x * w)
        h, wd, _ = img.shape; s = self.scale
        x = x.reshape(h, wd, 3, s, s).transpose(0, 3, 1, 4, 2).reshape(h * s, wd * s, 3)   # pixel shuffle
        return x + np.repeat(np.repeat(img, s, 0), s, 1)                                    # + nearest upsample

    def upscale(self, img, tile=96, pad=10):
        """img: HxWx3 float32 0..1 -> (H*s)x(W*s)x3. Tiled with overlap; wrap padding keeps tileable textures seamless."""
        h, w, _ = img.shape; s = self.scale
        out = np.zeros((h * s, w * s, 3), np.float32)
        src = np.pad(img, ((pad, pad), (pad, pad), (0, 0)), mode='wrap')
        for y in range(0, h, tile):
            for x in range(0, w, tile):
                th, tw = min(tile, h - y), min(tile, w - x)
                t = self.forward(src[y:y + th + 2 * pad, x:x + tw + 2 * pad])
                out[y * s:(y + th) * s, x * s:(x + tw) * s] = t[pad * s:(pad + th) * s, pad * s:(pad + tw) * s]
        return np.clip(out, 0, 1)

if __name__ == '__main__':
    from PIL import Image
    net = SRVGG(sys.argv[1])
    im = np.asarray(Image.open(sys.argv[2]).convert('RGB'), np.float32) / 255
    Image.fromarray((net.upscale(im) * 255 + 0.5).astype(np.uint8)).save(sys.argv[3])

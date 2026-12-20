#!/usr/bin/env python3
"""Halve a single-level DXT1 .dds: decode, 2x2 box filter, re-encode (vectorised numpy, range-fit encoder).
Used for textures stored without a mip chain, where dropping the top mip is impossible."""
import struct
import numpy as np


def _565(c):
    r = ((c >> 11) & 31) * 255 // 31; g = ((c >> 5) & 63) * 255 // 63; b = (c & 31) * 255 // 31
    return np.stack([r, g, b], -1).astype(np.float32)


def decode(data, w, h):
    bw, bh = max(1, w // 4), max(1, h // 4)
    blk = np.frombuffer(data, dtype='<u2', count=bw * bh * 4).reshape(bh, bw, 4)
    c0, c1 = blk[..., 0].astype(np.int32), blk[..., 1].astype(np.int32)
    idx = (blk[..., 2].astype(np.uint32) | (blk[..., 3].astype(np.uint32) << 16))
    p0, p1 = _565(c0), _565(c1)
    four = (c0 > c1)[..., None]
    p2 = np.where(four, (2 * p0 + p1) / 3, (p0 + p1) / 2); p3 = np.where(four, (p0 + 2 * p1) / 3, 0.0)
    pal = np.stack([p0, p1, p2, p3], 2)                                  # bh, bw, 4, 3
    sel = (idx[..., None] >> (2 * np.arange(16, dtype=np.uint32))) & 3   # bh, bw, 16
    px = np.take_along_axis(pal, sel[..., None].astype(np.int64).repeat(3, -1), 2)   # bh, bw, 16, 3
    return px.reshape(bh, bw, 4, 4, 3).transpose(0, 2, 1, 3, 4).reshape(bh * 4, bw * 4, 3)


def _to565(c):
    c = np.clip(np.rint(c), 0, 255).astype(np.int32)
    return ((c[..., 0] * 31 + 127) // 255 << 11) | ((c[..., 1] * 63 + 127) // 255 << 5) | ((c[..., 2] * 31 + 127) // 255)


def encode(img):
    h, w, _ = img.shape
    b = img.reshape(h // 4, 4, w // 4, 4, 3).transpose(0, 2, 1, 3, 4).reshape(h // 4, w // 4, 16, 3).astype(np.float32)
    mean = b.mean(2, keepdims=True); d = b - mean
    # principal axis by power iteration on the 3x3 covariance (per block)
    cov = np.einsum('...ni,...nj->...ij', d, d)
    ax = np.ones((h // 4, w // 4, 3), np.float32)
    for _ in range(4):
        ax = np.einsum('...ij,...j->...i', cov, ax); ax /= np.maximum(np.linalg.norm(ax, axis=-1, keepdims=True), 1e-6)
    t = np.einsum('...ni,...i->...n', d, ax)
    lo = mean[..., 0, :] + ax * t.min(-1, keepdims=True); hi = mean[..., 0, :] + ax * t.max(-1, keepdims=True)
    c0, c1 = _to565(hi), _to565(lo)
    swap = c0 < c1; c0, c1 = np.where(swap, c1, c0), np.where(swap, c0, c1)
    p0, p1 = _565(c0), _565(c1)
    same = c0 == c1
    pal = np.stack([p0, p1, (2 * p0 + p1) / 3, (p0 + 2 * p1) / 3], 2)
    dist = ((b[..., :, None, :] - pal[..., None, :, :]) ** 2).sum(-1)         # bh, bw, 16, 4
    sel = dist.argmin(-1).astype(np.uint32); sel[same] = 0
    idx = (sel << (2 * np.arange(16, dtype=np.uint32))).sum(-1).astype(np.uint32)
    out = np.empty((h // 4, w // 4, 4), '<u2')
    out[..., 0] = c0; out[..., 1] = c1; out[..., 2] = idx & 0xFFFF; out[..., 3] = idx >> 16
    return out.tobytes()


def halve_dds(x):
    """4096 single-level DXT1 .dds -> 2048 single-level DXT1 .dds (header updated)."""
    h, w = struct.unpack_from('<II', x, 12)
    assert x[84:88] == b'DXT1'
    img = decode(x[128:], w, h)
    small = img.reshape(h // 2, 2, w // 2, 2, 3).mean(axis=(1, 3))
    nd = bytearray(x[:128]); struct.pack_into('<II', nd, 12, h // 2, w // 2)
    struct.pack_into('<I', nd, 20, (w // 8) * (h // 8) * 8)
    return bytes(nd) + encode(small)

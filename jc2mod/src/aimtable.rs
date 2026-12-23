//! The game's camera presets as an array in memory: which bytes are a preset, and which two are the aim cameras.
//! Pure code without Windows calls (tests: `rustc --edition 2021 --test src/aimtable.rs`).

/// Size of one preset.
pub const STRIDE: usize = 0x178;
/// The game's own values, used to recognise the presets in memory: id, look-at point, position, sensitivity.
pub const PRESETS: [(u32, [f32; 3], [f32; 3], f32); 2] = [
    (26, [0.55, 1.55, 0.0], [0.55, 1.55, 3.0], 0.5),
    (67, [0.55, 1.25, 0.0], [0.55, 1.25, 2.5], 0.5),
];

fn same(b: &[u8], o: usize, v: &[f32]) -> bool { v.iter().enumerate().all(|(i, x)| { let p = o + i * 4; (f32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) - x).abs() < 1e-4 }) }
/// The preset array as it is right now: (begin, end), or None if the pointers make no sense.
pub fn table(begin: u32, end: u32) -> Option<(usize, usize)> {
    let (b, e) = (begin as usize, end as usize);
    let n = e.checked_sub(b)?;
    (b >= 0x10000 && b & 3 == 0 && n > 0 && n % STRIDE == 0 && n / STRIDE <= 1000).then_some((b, e))
}
/// Where the two aim cameras are in a copy of the array that starts at `base`; only the game's own values count, so a
/// changed camera_settings.bin from another mod is left alone.
pub fn find_in(base: usize, b: &[u8]) -> [usize; 2] {
    let mut out = [0; 2];
    for (k, e) in b.chunks_exact(STRIDE).enumerate() {
        for (i, p) in PRESETS.iter().enumerate() {
            if e[..4] == p.0.to_le_bytes() && same(e, 0x30, &p.1) && same(e, 0x84, &p.2) && same(e, 0xe4, &[p.3]) { out[i] = base + k * STRIDE; }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn preset(id: u32, look: [f32; 3], pos: [f32; 3], sens: f32) -> Vec<u8> {
        let mut e = vec![0u8; STRIDE]; e[..4].copy_from_slice(&id.to_le_bytes());
        for k in 0..3 { e[0x30 + k * 4..0x34 + k * 4].copy_from_slice(&look[k].to_le_bytes()); e[0x84 + k * 4..0x88 + k * 4].copy_from_slice(&pos[k].to_le_bytes()); }
        e[0xe4..0xe8].copy_from_slice(&sens.to_le_bytes()); e
    }
    #[test] fn finds_the_live_presets() {
        let (a, b) = (PRESETS[0], PRESETS[1]);
        let v = [preset(1, a.1, a.2, a.3), preset(a.0, a.1, a.2, a.3), preset(40, [0.0; 3], [0.0; 3], 1.0), preset(b.0, b.1, b.2, b.3)].concat();
        assert_eq!(find_in(0x1000, &v), [0x1000 + STRIDE, 0x1000 + 3 * STRIDE]);
        assert_eq!(find_in(0x1000, &preset(a.0, [1.0; 3], a.2, a.3)), [0; 2]);          // another mod's values
        assert_eq!(find_in(0x1000, &[]), [0; 2]);
    }
    #[test] fn bad_tables_are_refused() {
        let s = STRIDE as u32;
        assert_eq!(table(0x20000, 0x20000 + 90 * s), Some((0x20000, 0x20000 + 90 * STRIDE)));
        for (b, e) in [(0, 0), (0x20000, 0x20000), (0x20000, 0x1fffc), (0x20000, 0x20004), (0x20001, 0x20001 + s), (0x100, 0x100 + s), (0x20000, 0x20000 + 1001 * s)] { assert_eq!(table(b, e), None, "{b:#x} {e:#x}"); }
    }
}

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

/// Fields of view are degrees in camera_settings.bin and radians in memory (the array's loader converts at 0x7d45ea), and
/// the game cuts a live camera's off at 1.4 (80 degrees).
pub const LIVE_FOV_MAX: f32 = 1.4;
/// The on-foot camera's field of view (degrees, vertical).
pub const HIP_FOV: f32 = 40.0;

/// Field of view (degrees, vertical) over the shoulder and down the sight, and how far behind Rico the camera sits (m).
/// The game's own aim: 20 degrees from 3 m behind. No weapon aims wider than that.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Profile { pub name: &'static str, pub aim: f32, pub sight: f32, pub back: f32 }
pub fn profile(weapon_type: u32) -> Profile {
    let (name, aim, sight, back) = match weapon_type {
        2 => ("pistol", 20.0, 16.0, 2.0),
        4 => ("revolver", 19.0, 15.0, 2.0),
        6 => ("sawed-off shotgun", 20.0, 18.0, 2.1),
        5 => ("submachine gun", 20.0, 16.0, 2.0),
        13 => ("shotgun", 20.0, 17.0, 2.1),
        11 => ("assault rifle", 18.0, 12.0, 2.0),
        28 | 131 => ("machine gun", 18.0, 13.0, 2.3),
        14 => ("sniper rifle", 16.0, 10.0, 2.1),
        16 | 66 => ("rocket launcher", 19.0, 13.0, 2.4),
        17 => ("grenade launcher", 20.0, 16.0, 2.2),
        26 => ("minigun", 20.0, 18.0, 2.6),
        _ => ("other", 20.0, 16.0, 2.2),
    };
    Profile { name, aim, sight, back }
}
/// Aim sensitivity that keeps the distance the crosshair covers on screen the same at every zoom (the game's: 0.5 at 20).
pub fn sensitivity(fov: f32) -> f32 { (fov.to_radians() * 0.5).tan() / (HIP_FOV.to_radians() * 0.5).tan() }

/// One camera view: the look-at point and position beside Rico, the same pair for when a wall is behind, field of view in degrees.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View { pub look: [f32; 3], pub pos: [f32; 3], pub wall_look: [f32; 3], pub wall_pos: [f32; 3], pub fov: f32 }

fn put3(at: usize, v: &[f32; 3], put: &mut dyn FnMut(usize, f32)) { for (k, x) in v.iter().enumerate() { put(at + k * 4, *x); } }
/// A view into a preset: the game reads it once, when it switches to that camera.
pub fn write_preset(at: usize, v: &View, put: &mut dyn FnMut(usize, f32)) {
    put3(at + 0x30, &v.look, put); put3(at + 0x3c, &v.wall_look, put); put3(at + 0x84, &v.pos, put); put3(at + 0x90, &v.wall_pos, put);
    put(at + 0xc0, v.fov.to_radians()); put(at + 0xe4, sensitivity(v.fov));
}
/// The manager's two live cameras (0x838720 fills one from a preset at every switch; 0x62be20 and 0x67c330 read it every frame).
pub const LIVE: usize = 0x18c;
pub const LIVE_STRIDE: usize = 0xa8;
pub const LIVE_COLLISION: usize = 0x90;
pub const LIVE_INPUT: usize = 0x94;
/// A view into the live camera, where the player sees it at once. `collision` and `input` are its two parts that keep a copy of
/// the wall pair and of the sensitivity, when they are of the kind that does.
pub fn write_live(cam: usize, collision: Option<usize>, input: Option<usize>, v: &View, put: &mut dyn FnMut(usize, f32)) {
    put3(cam + 0x10, &v.pos, put); put3(cam + 0x1c, &v.look, put);
    put(cam + 0x70, v.fov.to_radians().min(LIVE_FOV_MAX));
    if let Some(c) = collision { put3(c + 0x44, &v.wall_pos, put); put3(c + 0x50, &v.wall_look, put); }
    if let Some(i) = input { put(i + 4, sensitivity(v.fov)); }
}
/// Which of PRESETS the manager is using now, from its active index (a position in the array, not an id).
pub fn active_aim(begin: usize, active: u32, presets: &[usize; 2]) -> Option<usize> {
    let at = begin.checked_add((active as usize).checked_mul(STRIDE)?)?;
    presets.iter().position(|&p| p != 0 && p == at)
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
    fn written(f: impl Fn(&mut dyn FnMut(usize, f32))) -> std::collections::HashMap<usize, f32> { let mut m = std::collections::HashMap::new(); f(&mut |a, v| { m.insert(a, v); }); m }
    const V: View = View { look: [1.0, 2.0, 3.0], pos: [4.0, 5.0, 6.0], wall_look: [7.0, 8.0, 9.0], wall_pos: [10.0, 11.0, 12.0], fov: 20.0 };
    const TYPES: [u32; 15] = [2, 4, 5, 6, 11, 13, 14, 16, 17, 26, 28, 66, 131, 0, 999];
    #[test] fn aiming_never_zooms_out() {
        for t in TYPES {
            let p = profile(t);
            assert!(p.sight < p.aim && p.aim <= 20.0, "{p:?}");                            // the game's own aim is 20 degrees
            for fov in [p.aim, p.sight] {
                let v = View { fov, ..V };
                for f in [written(|w| write_preset(0, &v, w))[&0xc0], written(|w| write_live(0, None, None, &v, w))[&0x70]] {
                    assert!((f.to_degrees() - fov).abs() < 1e-3 && f < HIP_FOV.to_radians(), "{fov} degrees was written as {f}");
                }
            }
        }
    }
    #[test] fn sensitivity_matches_the_games() { assert!((sensitivity(20.0) - 0.5).abs() < 0.02); assert!((sensitivity(HIP_FOV) - 1.0).abs() < 1e-6); }
    #[test] fn the_live_camera_gets_the_whole_view() {
        let m = written(|w| write_live(0x1000, Some(0x2000), Some(0x3000), &V, w));
        for (a, v) in [(0x1010, V.pos), (0x101c, V.look), (0x2044, V.wall_pos), (0x2050, V.wall_look)] { for k in 0..3 { assert_eq!(m[&(a + k * 4)], v[k]); } }
        assert_eq!(m[&0x3004], sensitivity(20.0)); assert_eq!(m.len(), 14);
        assert_eq!(written(|w| write_live(0x1000, None, None, &V, w)).len(), 7);
    }
    #[test] fn only_the_aim_cameras_count_as_active() {
        let p = [0x20000 + 5 * STRIDE, 0x20000 + 9 * STRIDE];
        assert_eq!(active_aim(0x20000, 5, &p), Some(0)); assert_eq!(active_aim(0x20000, 9, &p), Some(1));
        for a in [0, 4, 26, u32::MAX] { assert_eq!(active_aim(0x20000, a, &p), None); }
        assert_eq!(active_aim(0, 0, &[0, 0]), None);
    }
}

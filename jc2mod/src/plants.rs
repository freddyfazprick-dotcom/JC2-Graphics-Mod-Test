//! The plants around Rico, as the game has them: bushes to hide in.
//!
//! From the disassembly (Steam 2026-12 layout):
//!   grid      *0x1382034: 7 x 7 squares of 64 m, 0x1a78 bytes each (0xa98f10); +8 up to 256 plants of 0x1c bytes, +0x1988
//!             how many there are
//!   plant     +0xe one byte, 0xff = nothing to bump into (type +0x94, 0xa85a60), +0x10 its model in the world
//!   model     position at +0x34 + 12 * i and axes at +0x58 + 36 * i, i = *0x13c16f8 (0xa85df0); +0xc4 its shape, whose
//!             lower and upper corner are at +4 and +0x10 (0xa85c42)
//! One square is read per step, so the whole grid takes less than a second. Only reading, and every read is checked.
use crate::iat::{copy, get};
use crate::mem::p;
use crate::tactics::{flat, sub, V3};

const GRID: usize = 0x0138_2034; const SIDE: usize = 0x0108_b8fb; const FRAME: usize = 0x013c_16f8;
const SQUARE: usize = 0x1a78; const COUNT: usize = 0x1988; const ONE: usize = 0x1c;
/// Plants further away than this do not matter.
const REACH: f32 = 70.0;

/// A plant he can walk into: where it stands, how wide its leaves reach, how high it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plant { pub pos: V3, pub wide: f32, pub top: f32 }
#[derive(Default, Clone, Debug)]
pub struct Plants { squares: Vec<Vec<Plant>>, next: usize }
/// The code those addresses come from.
pub fn known_build() -> bool {
    crate::mem::holds(&[(0x00a8_9a0a, &[0x03, 0x0d, 0x34, 0x20, 0x38, 0x01]), (0x00a8_99e5, &[0x0f, 0xbe, 0x35, 0xfb, 0xb8, 0x08, 0x01]), (0x00a8_5df3, &[0xa1, 0xf8, 0x16, 0x3c, 0x01]), (0x00a8_5c42, &[0x8b, 0x80, 0xc4, 0x00, 0x00, 0x00]), (0x00a8_5cd7, &[0x80, 0x7e, 0x0e, 0xff])])
}
impl Plants {
    pub fn step(&mut self, me: V3) {
        let n = get::<u8>(SIDE).unwrap_or(0) as usize; let Some(grid) = p(GRID).filter(|_| (1..=15).contains(&n)) else { self.squares.clear(); return };
        if self.squares.len() != n * n { self.squares = vec![vec![]; n * n]; self.next = 0; }
        let i = self.next % (n * n); self.next = i + 1; self.squares[i] = square(grid + i * SQUARE, me).unwrap_or_default();
    }
    /// Those near enough to matter, nearest first.
    pub fn near(&self, me: V3, reach: f32, most: usize) -> Vec<Plant> {
        let mut l: Vec<(f32, Plant)> = self.squares.iter().flatten().map(|p| (flat(sub(p.pos, me)), *p)).filter(|p| p.0 < reach).collect(); l.sort_by(|a, b| a.0.total_cmp(&b.0)); l.truncate(most); l.into_iter().map(|p| p.1).collect()
    }
}
fn square(at: usize, me: V3) -> Option<Vec<Plant>> {
    let mut b = vec![0u8; COUNT + 4]; if !copy(at, &mut b) { return None; }
    let w = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]); let n = (w(COUNT) as usize).min(256); let i = get::<u32>(FRAME).filter(|&i| i < 2)? as usize;
    Some((0..n).filter_map(|k| {
        let o = 8 + k * ONE; let model = w(o + 0x10) as usize; if b[o + 0xe] != 0xff || model < 0x10000 || model & 3 != 0 { return None; }
        let pos = get::<V3>(model + 0x34 + 12 * i)?; if !pos.iter().all(|v| v.is_finite()) || flat(sub(pos, me)) > REACH { return None; }
        let axis = get::<V3>(model + 0x58 + 36 * i)?; let scale = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt(); let box_ = get::<[f32; 6]>(p(model + 0xc4)? + 4)?;
        plant(pos, scale, box_)
    }).collect())
}
/// What a shape of that size is worth: grass is too low, and a tree's crown is not where he is.
fn plant(pos: V3, scale: f32, b: [f32; 6]) -> Option<Plant> {
    if !(0.05..20.0).contains(&scale) || !b.iter().all(|v| v.is_finite()) { return None; }
    let wide = (b[3] - b[0]).min(b[5] - b[2]) * 0.5 * scale * 0.85; let top = b[4] * scale; ((0.45..6.0).contains(&wide) && (0.55..7.5).contains(&top)).then_some(Plant { pos, wide, top })
}

/// 0-1: how much of someone at `at`, `tall` metres high, is behind leaves.
pub fn cover(plants: &[Plant], at: V3, tall: f32) -> f32 {
    plants.iter().map(|p| { let d = sub(at, p.pos); let far = flat(d) / p.wide; if far >= 1.0 || d[1] < -2.0 { return 0.0; } let high = ((p.top - d[1]) / tall.max(0.3)).clamp(0.0, 1.0); (1.0 - far * far * far) * high }).fold(0.0, |a: f32, b| 1.0 - (1.0 - a) * (1.0 - 0.9 * b))
}
/// 0-1: how much of the view from `eye` to `at` goes through plants on the way.
pub fn between(plants: &[Plant], eye: V3, at: V3) -> f32 {
    let w = sub(at, eye); let l2 = w[0] * w[0] + w[2] * w[2]; if l2 < 1.0 { return 0.0; }
    let left: f32 = plants.iter().map(|p| {
        let d = sub(p.pos, eye); let t = (d[0] * w[0] + d[2] * w[2]) / l2; if !(0.02..0.98).contains(&t) { return 1.0; }
        let (x, z) = (eye[0] + w[0] * t - p.pos[0], eye[2] + w[2] * t - p.pos[2]); let far = (x * x + z * z).sqrt() / p.wide; let y = eye[1] + w[1] * t - p.pos[1]; if far >= 1.0 || y < -0.3 || y > p.top { 1.0 } else { 0.35 + 0.65 * far * far }
    }).product(); 1.0 - left
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn sizes_of_the_games_plants() {
        let at = [0.0; 3]; let s = |b| plant(at, 1.0, b);
        for b in [[-1.06, -0.21, -0.75, 0.78, 1.25, 1.0], [-3.06, -0.26, -2.68, 2.79, 2.54, 2.67], [-0.91, -0.29, -0.97, 0.8, 0.98, 0.7], [-1.39, -0.53, -1.43, 1.3, 3.54, 1.83], [-1.88, -0.15, -1.81, 2.01, 2.27, 1.45]] { assert!(s(b).is_some(), "{b:?}"); }
        assert!(s([-0.26, -0.14, -0.27, 0.24, 0.67, 0.42]).is_none(), "a poppy"); assert!(s([-8.42, -1.44, -8.04, 10.08, 15.92, 9.68]).is_none(), "a tree"); assert!(plant(at, f32::NAN, [0.0; 6]).is_none());
    }
    #[test] fn hidden_in_and_behind() {
        let b = [Plant { pos: [0.0, 10.0, 0.0], wide: 1.5, top: 1.3 }]; let at = |x: f32| [x, 10.0, 0.0];
        assert!(cover(&b, at(0.2), 1.1) > 0.85); assert!(cover(&b, at(0.2), 1.8) < 0.7, "it only reaches to his chest"); assert_eq!(cover(&b, at(1.6), 1.1), 0.0); assert!(cover(&b, at(1.2), 1.1) < cover(&b, at(0.6), 1.1)); assert_eq!(cover(&b, [0.0, 4.0, 0.0], 1.1), 0.0);
        let eye = [-20.0, 11.6, 0.0]; assert!(between(&b, eye, [3.0, 10.9, 0.0]) > 0.6); assert_eq!(between(&b, eye, [3.0, 14.0, 0.0]), 0.0, "over it"); assert_eq!(between(&b, eye, [3.0, 10.9, 12.0]), 0.0);
        let two = [b[0], Plant { pos: [0.5, 10.0, 0.0], ..b[0] }]; assert!(cover(&two, at(0.4), 1.8) > cover(&b, at(0.4), 1.8));
    }
}

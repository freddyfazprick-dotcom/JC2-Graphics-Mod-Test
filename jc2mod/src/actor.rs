//! A person in the game world. Reading is always safe; everything that moves him belongs on the simulation thread.
use crate::iat::poke;
use crate::mem::{f, is, p, u, v3, weak};
use crate::native;
use crate::tactics::{dot, sub, V3};

pub const CHARACTER: u32 = 0x00eb_881c;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Actor(pub usize);
impl Actor {
    pub fn of(id: u32) -> Option<Actor> { is(id as usize, CHARACTER).then_some(Actor(id as usize)) }

    pub fn pos(self) -> Option<V3> { v3(self.0 + 0x18c) }
    /// The way he looks, on the ground.
    pub fn facing(self) -> Option<V3> { let z = v3(self.0 + 0x17c)?; let l = (z[0] * z[0] + z[2] * z[2]).sqrt(); (l > 0.1).then(|| [-z[0] / l, 0.0, -z[2] / l]) }
    pub fn health(self) -> f32 { f(self.0 + 0xe8).unwrap_or(0.0) }
    pub fn full(self) -> f32 { f(self.0 + 0xe4).filter(|v| *v > 0.0 && *v < 1.0e6).unwrap_or(0.0) }
    pub fn set_health(self, v: f32) -> bool { v.is_finite() && v > 0.0 && poke(self.0 + 0xe8, v) }
    pub fn set_full(self, v: f32) -> bool { v.is_finite() && v > 0.0 && poke(self.0 + 0xe4, v) }
    pub fn faction(self) -> i32 { u(self.0 + 0x480).map(|v| v as i32).unwrap_or(-1) }
    pub fn rides(self) -> bool { weak(self.0 + 0x2e0).is_some() }
    pub fn state(self) -> u32 { crate::mods::player::state(self.0).unwrap_or(0) }
    /// The weapon state of his inventory; 0 = nothing in his hands.
    pub fn armed(self) -> bool { u(self.0 + 0x484).and_then(|i| u(i as usize + 0x64)).unwrap_or(0) != 0 }

    /// True if the game has that state and he is in it now.
    pub fn force(self, state: u32) -> bool { native::force(self.0, state); self.state() == state }
    pub fn send(self, action: u32) { native::send(self.0, action) }
    pub fn disarm(self) { native::put_away(self.0) }
    /// Stands him at `at`, looking along `dir`. `gently`: he keeps doing what he does.
    pub fn place(self, at: V3, dir: V3, gently: bool) -> bool {
        let Some(m) = matrix(at, dir) else { return false };
        if gently { native::shift(self.0, &m) } else { native::teleport(self.0, &m) } true
    }
    /// The game's physics lets him be (on) or carries him again (off), as the game itself does it for its cutscenes (0x82f6fd, 0x563308).
    pub fn ghost(self, on: bool) {
        if let Some(body) = p(self.0 + 0x230).and_then(|b| p(b + 0x80)) { poke(body + 0xb0, on as u8); }
        if let Some(v) = u(self.0 + 0x590) { poke(self.0 + 0x590, if on { v | 0x100 } else { v & !0x100 }); }
    }
    pub fn turn_to(self, to: V3) { if let Some(at) = self.pos() { self.place(at, sub(to, at), true); } }
    /// How far he is from where and how he should stand (metres; the turn counts too).
    pub fn off(self, at: V3, dir: V3) -> f32 { let (Some(here), Some(d)) = (self.pos(), self.facing()) else { return 0.0 }; let w = sub(here, at); dot(w, w).sqrt() + (1.0 - dot(d, dir)).max(0.0) }

}
/// The game's kind of matrix: rows x, y, z, position; people look along -z.
pub fn matrix(at: V3, dir: V3) -> Option<[f32; 16]> {
    let l = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt(); if !(l > 1e-3) || !at.iter().all(|v| v.is_finite()) { return None; }
    let (zx, zz) = (-dir[0] / l, -dir[2] / l);
    Some([zz, 0.0, -zx, 0.0, 0.0, 1.0, 0.0, 0.0, zx, 0.0, zz, 0.0, at[0], at[1], at[2], 1.0])
}

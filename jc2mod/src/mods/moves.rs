//! The way Rico moves: crouch-walk, lying down, diving, rolling, carrying. ops.rs calls it on the simulation thread.
//!
//! Movement mode (character +0xa74): every tick the game sets it to 0, lets the controller change it, then moves him
//! (0x707720). In mode 0 he moves by his animation plus the push at +0x2b0; in mode 2 by the push alone, and the
//! controller (0x7ab1bf) asks for 2 whenever it counts him as crouching (0x572ca0: four states, S_CROUCH_WALK among
//! them), because the game's own crouch only ever stands still. This mod's states travel by their animations, so in
//! them the mode goes back to 0 in between, unless the game itself pushes him.
//! The push is in his own axes: x to the right, z behind him (0x7077b0 adds it to the animation's speed and turns the sum).
//! Shape (+0x5ac): the capsule the physics should use, 0 upright, 1 low (0x696990 changes to it when there is room).
use crate::actor::Actor;
use crate::climb::{self, Climb, Edge, Kind, Pose, Then, Want};
use crate::controls::{act, Cmd};
use crate::iat::{get, poke};
use crate::mem::{f, p, u, v3};
use crate::names::hash;
use crate::stealth::Stance;
use crate::tactics::{flat, V3};
use super::player as body;

pub const CROUCH_WALK: u32 = hash("S_CROUCH_WALK"); pub const CROUCH_STRAFE: u32 = hash("S_CROUCH_STRAFE");
pub const PRONE_DOWN: u32 = hash("S_JM_PRONE_DOWN"); pub const PRONE: u32 = hash("S_JM_PRONE"); pub const CRAWL: u32 = hash("S_JM_CRAWL"); pub const PRONE_UP: u32 = hash("S_JM_PRONE_UP");
pub const DIVE: u32 = hash("S_JM_DIVE"); const ROLL_LEFT: u32 = hash("S_JM_ROLL_LEFT"); const ROLL_RIGHT: u32 = hash("S_JM_ROLL_RIGHT");
pub const HOLD_WALK: u32 = hash("S_JM_HOLD_WALK"); pub const CARRY: u32 = hash("S_JM_CARRY"); pub const CARRY_WALK: u32 = hash("S_JM_CARRY_WALK");
const RELEASE: u32 = hash("ACT_JM_RELEASE");
const RISE: u32 = hash("ACT_JM_RISE"); const STAND: u32 = hash("ACT_JM_STAND");
/// (state, travels by its animation, needs the low shape, speed in m/s if the animation ever fails to carry him)
const OWN: [(u32, bool, f32); 17] = [(CROUCH_WALK, false, 1.2), (CROUCH_STRAFE, true, 1.0), (PRONE_DOWN, true, 0.0), (PRONE_UP, true, 0.0), (PRONE, true, 0.0), (CRAWL, true, 0.65), (DIVE, true, 0.0), (ROLL_LEFT, true, 0.0), (ROLL_RIGHT, true, 0.0),
    (HOLD_WALK, false, 1.0), (CARRY_WALK, false, 1.4), (hash("S_JM_JAB"), false, 0.0), (hash("S_JM_CROSS"), false, 0.0), (hash("S_JM_ELBOW"), false, 0.0), (hash("S_JM_GRAB"), false, 0.0), (hash("S_JM_THROW"), false, 0.0), (hash("S_JM_SLAM"), false, 0.0)];

const fn state_of(p: Pose) -> u32 { match p { Pose::Vault => hash("S_JM_VAULT"), Pose::Mount => hash("S_JM_MOUNT"), Pose::Climb => hash("S_JM_CLIMB"), Pose::Reach => hash("S_JM_REACH"), Pose::Hang => hash("S_JM_HANG"), Pose::Left => hash("S_JM_HANG_LEFT"), Pose::Right => hash("S_JM_HANG_RIGHT"), Pose::Pull => hash("S_JM_PULL") } }

fn input(me: Actor) -> Option<usize> { p(me.0 + 0xa34) }
/// How far the player steers, 0-1.
pub fn stick(me: Actor) -> f32 { input(me).and_then(|b| f(b + 0x6c)).unwrap_or(0.0) }
/// The game's option "toggle crouch" (setting 0x28).
fn toggles() -> bool { p(0x0119_6074).and_then(|s| u(s + 0x8c + 0x28 * 4)).unwrap_or(0) != 0 }
fn toggled(me: Actor) -> bool { input(me).and_then(|b| get::<u8>(b + 0x33b)).unwrap_or(0) != 0 }

#[derive(Default)]
pub struct Moves { low: bool, still: f32, told: u32, missing: bool, way: V3, climb: Option<Climb>, edge: Option<Edge>, look: f32, rest: f32, up: bool, drop: bool, height: Option<f32> }
impl Moves {
    /// He is to stay crouched although nobody holds the game's key (controls.rs holds it for him).
    pub fn low(&self) -> bool { self.low }
    fn crouch(&mut self, me: Actor, on: bool) { if toggles() { self.low = false; if let Some(b) = input(me) { poke(b + 0x33b, on as u8); } } else { self.low = on; } }
    /// The game takes over: a vehicle, death.
    pub fn stop(&mut self, me: Actor) { self.low = false; self.still = 0.0; self.edge = None; self.height = None; if self.climb.take().is_some() { me.ghost(false); } }
    /// What the wall in front of him is good for, if he stands before one.
    pub fn edge(&self) -> Option<Kind> { self.edge.map(|e| e.kind) }
    pub fn climbs(&self) -> bool { self.climb.is_some() }
    pub fn hangs(&self) -> bool { self.climb.is_some_and(|c| c.hangs()) }
    fn begin(&mut self, me: Actor, e: Edge) -> bool {
        let (Some(at), Some(dir)) = (me.pos(), me.facing()) else { return true }; let c = Climb::new(e, at, dir); if e.kind != Kind::Vault && me.armed() { me.disarm(); }
        if !self.into(me, state_of(c.pose)) { return false; } self.crouch(me, false); self.edge = None; (self.up, self.drop) = (false, false); me.ghost(true); self.climb = Some(c); true
    }
    /// One step up a wall. The path is drawn here, so nothing else may move him.
    fn climbing(&mut self, me: Actor, map: usize, dt: f32) {
        let Some(mut c) = self.climb.take() else { return };
        if me.state() != state_of(c.pose) { me.ghost(false); self.rest = 0.6; return; }                     // hit, blown away, the grapple: the game has him
        let [side, ahead] = crate::controls::steer(map); let want = Want { side, ahead, up: std::mem::take(&mut self.up), drop: std::mem::take(&mut self.drop) };
        let was = c.pose; let then = c.step(&want, dt, &|a, d, l| crate::native::ray(a, d, l, me.0)); if c.pose != was { me.force(state_of(c.pose)); }
        me.place(c.feet, c.dir, true); poke(me.0 + 0x2b0, [0.0f32; 3]); poke(me.0 + 0xa74, 0u32);
        if then == Then::On { me.ghost(true); self.climb = Some(c); return; }
        me.ghost(false); me.send(RELEASE); self.rest = if then == Then::Fall { 0.9 } else { 0.15 };
    }
    /// Looks at what is in front of him, a few times a second, and catches an edge he falls past.
    fn walls(&mut self, me: Actor, map: usize, speed: f32, dt: f32) {
        self.rest = (self.rest - dt).max(0.0); let (Some(at), Some(dir)) = (me.pos(), me.facing()) else { return }; let rise = self.height.replace(at[1]).map_or(0.0, |h| (at[1] - h) / dt.max(1e-3));
        if self.missing || self.rest > 0.0 { self.edge = None; return; } let ray = |a, d, l| crate::native::ray(a, d, l, me.0);
        if body::grounded(me.0) {
            self.look -= dt; if self.look > 0.0 { return; } self.look = 0.07;
            self.edge = climb::find(at, dir, if speed > 4.5 { climb::RUN } else { climb::JUMP }, &ray).filter(|e| speed > 0.5 || flat([e.at[0] - at[0], 0.0, e.at[2] - at[2]]) < 0.9);
        } else {
            self.edge = None;
            if body::falls(me.0) && (-11.0..0.5).contains(&rise) && crate::controls::steer(map)[1] > 0.4 { if let Some(e) = climb::grab(at, dir, &ray) { self.begin(me, e); } }
        }
    }
    /// Puts him into a state of the mod's own; false if its loose files are not there.
    fn into(&mut self, me: Actor, state: u32) -> bool {
        if me.force(state) { return true; }
        if !self.missing { self.missing = true; crate::log!("Movement: this mod's own movements are not in the game - its loose files (dropzone) are missing or another mod replaces them"); } false
    }
    /// What the keys ask for. True: there was nothing he could do because the files are missing.
    pub fn obey(&mut self, me: Actor, c: Cmd, stance: Stance) -> bool {
        let s = me.state(); let lies = s == PRONE || s == CRAWL; let up = matches!(stance, Stance::Stand | Stance::Crouch);
        match c {
            Cmd::Climb | Cmd::Stance if self.climb.is_some() => { if c == Cmd::Climb { self.up = true } else { self.drop = true } }
            Cmd::Climb => if let Some(e) = self.edge { return !self.begin(me, e); },
            _ if self.climb.is_some() => {}
            Cmd::Stance if lies => { self.crouch(me, true); me.send(RISE); }
            Cmd::Stance if up => self.crouch(me, stance == Stance::Stand),
            Cmd::Lie if lies => { self.crouch(me, false); me.send(RISE); }
            Cmd::Lie if up && !self.missing => { self.crouch(me, false); return !self.into(me, PRONE_DOWN); }
            Cmd::Dive if up && !self.missing => { self.crouch(me, false); if flat(self.way) > 0.5 { if let Some(at) = me.pos() { me.turn_to([at[0] + self.way[0], at[1], at[2] + self.way[2]]); } } return !self.into(me, DIVE); }
            Cmd::Roll(left) if lies => { return !self.into(me, if left { ROLL_LEFT } else { ROLL_RIGHT }); }
            _ => {}
        }
        false
    }
    /// Every tick, after the controller and before the game moves him. `speed`: metres per second over the ground, `way` the same as a vector.
    pub fn tick(&mut self, me: Actor, map: usize, speed: f32, way: V3, dt: f32) {
        self.way = way; if self.climb.is_some() { self.climbing(me, map, dt); return; } self.walls(me, map, speed, dt); if self.climb.is_some() { return; } let s = me.state();
        if matches!(s, CROUCH_WALK | CROUCH_STRAFE) && !toggled(me) && !self.low && !crate::native::pressed(map, act::CROUCH) { me.send(STAND); }
        let Some(&(_, low, pace)) = OWN.iter().find(|o| o.0 == s) else { self.still = 0.0; return };
        let push = v3(me.0 + 0x2b0).unwrap_or([0.0; 3]); let mode = u(me.0 + 0xa74).unwrap_or(99);
        if mode == 2 && flat(push) < 0.05 { poke(me.0 + 0xa74, 0u32); }
        if low { poke(me.0 + 0x5ac, 1u32); }
        // a walk that gets nowhere: say what the game thinks, and push him
        let walks = pace > 0.0 && matches!(mode, 0 | 2) && stick(me) > 0.5; self.still = if walks && (speed < pace * 0.25 || self.still > 1.0e3 && speed < pace * 1.6) { self.still + dt } else { 0.0 };
        if self.still < 0.4 { return; }
        if self.told < 6 { self.told += 1; crate::log!("Movement: he walks but stands still (state {s:#x}, mode {mode}, shape {}, push {push:?}, {speed:.2} m/s) - pushing him", u(me.0 + 0x5ac).unwrap_or(99)); }
        self.still = 2.0e3; if flat(push) < 0.05 { poke(me.0 + 0x2b0, [0.0, 0.0, -pace]); }
    }
}

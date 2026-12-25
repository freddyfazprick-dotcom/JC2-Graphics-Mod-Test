//! What the player is doing, and the game's clock.
//!
//! From the disassembly (Steam 2026-12 layout):
//!   stance    character +0x48c rules -> +0x30 state machine -> +0xc: the running state, whose +0xc is its id; without
//!             one, the id is at rules +0x44 (0x8df200). The ids are made at start-up from the states' names and kept in the variables below (0x572ca0
//!             compares four of them for "crouched").
//!   shot      character +0xa08: the clock's milliseconds at his last shot (0x638020)
//!   clock     *0x118fd24 +4: +4 paused, +0x10 frames per second, +0x20 time scale, +0x40 milliseconds (0x4e1d90)
use crate::mem::{f, p, u};
use crate::names::hash;
use crate::stealth::{self, Stance};
use crate::tactics::{sub, dot, V3};

const CLOCK: usize = 0x0118_fd24;
const STATES: [(usize, Stance); 18] = [
    (0x0119_6838, Stance::Crouch), (0x0119_711c, Stance::Crouch), (0x0119_6658, Stance::Crouch), (0x0119_672c, Stance::Crouch), (0x0119_6d48, Stance::Crouch),
    (0x0119_697c, Stance::Cover), (0x0119_6a1c, Stance::Cover), (0x0119_6570, Stance::Cover), (0x0119_6ac0, Stance::Cover), (0x0119_6768, Stance::Cover),
    (0x0119_66cc, Stance::Crouch),                                                              // S_COVER_HEAD: he looks over it
    (0x0119_6f34, Stance::Swim), (0x0119_6c4c, Stance::Swim), (0x0119_6c34, Stance::Dive), (0x0119_6fd0, Stance::Dive),
    (0x0119_65ac, Stance::Air), (0x0119_64dc, Stance::Air), (0x0119_6f84, Stance::Cover),       // the last: ducked in a vehicle
];

/// The states this mod adds to the player's state machine (tools/jc2_moves.py).
const OWN: [(u32, Stance); 17] = [(hash("S_CROUCH_WALK"), Stance::Crouch), (hash("S_CROUCH_STRAFE"), Stance::Crouch),
    (hash("S_JM_PRONE_DOWN"), Stance::Prone), (hash("S_JM_PRONE"), Stance::Prone), (hash("S_JM_CRAWL"), Stance::Prone), (hash("S_JM_PRONE_UP"), Stance::Prone),
    (hash("S_JM_DIVE"), Stance::Prone), (hash("S_JM_ROLL_LEFT"), Stance::Prone), (hash("S_JM_ROLL_RIGHT"), Stance::Prone),
    (hash("S_JM_VAULT"), Stance::Hang), (hash("S_JM_MOUNT"), Stance::Hang), (hash("S_JM_CLIMB"), Stance::Hang), (hash("S_JM_REACH"), Stance::Hang), (hash("S_JM_HANG"), Stance::Hang), (hash("S_JM_HANG_LEFT"), Stance::Hang), (hash("S_JM_HANG_RIGHT"), Stance::Hang),
    (hash("S_JM_PULL"), Stance::Hang)];
/// The states in which he has the ground under his feet. In all others (ladders, vehicle roofs, the grapple, falling) the keys are the game's.
const GROUND: [u32; 57] = [
    hash("S_UPRIGHT_IDLE"), hash("S_UPRIGHT_BASIC_NAVIGATION"), hash("S_UPRIGHT_IDLE_VARIED"), hash("S_UPRIGHT_ROTATE_CCW"), hash("S_UPRIGHT_ROTATE_CCW_INTERUPT"), hash("S_UPRIGHT_ROTATE_CW"),
    hash("S_UPRIGHT_ROTATE_CW_INTERUPT"), hash("S_UPRIGHT_START"), hash("S_UPRIGHT_STOP"), hash("S_UPRIGHT_STRAFE"), hash("S_UPRIGHT_TURN_180"), hash("S_CROUCH"), hash("S_DOWN_TO_CROUCH"),
    hash("S_UP_FROM_CROUCH"), hash("S_CROUCH_WALK"), hash("S_CROUCH_STRAFE"), hash("S_CROUCHING"), hash("S_RUN_STRAFE_LEFT_TURN"), hash("S_RUN_STRAFE_LEFT_TURN_INTERRUPT"),
    hash("S_RUN_STRAFE_RIGHT_TURN"), hash("S_RUN_STRAFE_RIGHT_TURN_INTERRUPT"), hash("S_STRAFE_STOP_CCW"), hash("S_STRAFE_STOP_CW"), hash("S_STEP_BACKWARD"), hash("S_DASH"), hash("S_DASH_STOP"),
    hash("S_INSTANT_DASH"), hash("S_JUMP_LAND"), hash("S_JUMP_LAND_HEAVY"), hash("S_JUMP_LAND_INTERRUPT"), hash("S_JUMP_RUNNING_LAND"), hash("S_JUMP_RUNNING_LAND_INTERRUPT"), hash("S_LANDING_HARD"),
    hash("S_LANDING_ROLL"), hash("S_EVADE"), hash("S_EVADE_INTERRUPT"), hash("S_CLOSE_COMBAT_KICK"), hash("S_CLOSE_COMBAT_RUNNING_KICK"), hash("S_HITREACT_STUMBLE_BACKWARD"),
    hash("S_HITREACT_STUMBLE_FORWARD"), hash("S_HITREACT_STUMBLE_LEFT"), hash("S_HITREACT_STUMBLE_RIGHT"), hash("S_HITREACT_STUMBLE_HEAD"), hash("S_HITREACT_GET_UP"),
    hash("S_HITREACT_GET_UP_BLENDIN"), hash("S_JM_JAB"), hash("S_JM_CROSS"), hash("S_JM_ELBOW"), hash("S_JM_GRAB"), hash("S_JM_HOLD"), hash("S_JM_HOLD_WALK"), hash("S_JM_CHOKE"), hash("S_JM_THROW"),
    hash("S_JM_SLAM"), hash("S_JM_CARRY"), hash("S_JM_CARRY_WALK"), hash("S_JM_PRONE_UP"),];
/// Falling without a parachute.
const FALLS: [u32; 9] = [
    hash("S_FALL"), hash("S_JUMP_FLIGHT_SPRINT_FORWARD"), hash("S_JUMP_FLIGHT_STANDING"), hash("S_JUMP_TO_FALL_TRANSITION"), hash("S_HANG_TO_FALL"), hash("S_REELED_RELEASE_TO_FALL"),
    hash("S_REELED_IN_RELEASE_DROP"), hash("S_LADDER_DROP_TO_FALL"), hash("S_STUNT_FALL"),];
pub fn grounded(person: usize) -> bool { state(person).is_some_and(|s| GROUND.contains(&s)) }
pub fn falls(person: usize) -> bool { state(person).is_some_and(|s| FALLS.contains(&s)) }

/// Id of the animation state that runs.
pub fn state(person: usize) -> Option<u32> {
    let rules = p(person + 0x48c)?;
    let running = u(p(rules + 0x30)? + 0xc)?;
    u(if running == 0 { rules + 0x44 } else { running as usize + 0xc }).filter(|&v| v != 0)
}
pub fn stance(person: usize, rides: bool) -> Stance {
    let now = state(person);
    let of = STATES.iter().find(|s| now.is_some() && u(s.0) == now).map(|s| s.1).or_else(|| OWN.iter().find(|s| now == Some(s.0)).map(|s| s.1));
    match of { Some(Stance::Cover) if rides => Stance::Cover, _ if rides => Stance::Ride, Some(s) => s, None if falls(person) => Stance::Air, None => Stance::Stand }
}
fn clock() -> Option<usize> { p(CLOCK).map(|c| c + 4).filter(|&c| f(c + 0x10).is_some_and(|v| v > 0.0 && v < 100_000.0)) }
pub fn shot_lately(person: usize) -> bool {
    let (Some(now), Some(at)) = (clock().and_then(|c| u(c + 0x40)), u(person + 0xa08)) else { return false };
    at != 0 && now.wrapping_sub(at) < 2000
}
/// He has fired within the last tenth of a second or so: the sounds that start now are his.
pub fn shot_now(person: usize) -> bool { let (Some(now), Some(at)) = (game_ms(), u(person + 0xa08)) else { return false }; at != 0 && now.wrapping_sub(at) < 150 }
/// The clock's milliseconds at his last shot.
pub fn shot_at(person: usize) -> u32 { u(person + 0xa08).unwrap_or(0) }
/// The weapon in his hand and whether there is one in each, picked like 0x7b6f20 does.
pub fn held(person: usize) -> Option<(usize, bool)> {
    let inv = p(person + 0x484)?; let (st, has) = (u(inv + 0x64)?, |o: usize| u(inv + o).unwrap_or(0) != 0);
    let slot = if has(0x4c) && st == 3 { 2 } else if has(0x44) && (st == 4 || st == 2) { 1 } else if has(0x3c) && st == 1 { 0 } else if has(0x5c) && st == 5 { 4 } else { return None };
    Some((p(inv + slot * 8 + 0x3c)?, st == 4 && has(0x3c) && has(0x44)))
}
/// Its number in weapons.bin.
pub fn kind_of(weapon: usize) -> Option<u32> { u(p(weapon + 0x224)?) }
/// All the guns he carries.
pub fn carried(person: usize) -> Vec<u32> { let Some(inv) = p(person + 0x484) else { return vec![] }; (0..5).filter_map(|i| kind_of(p(inv + i * 8 + 0x3c)?)).filter(|&k| k > 0 && k < 1000).collect() }
/// The game's own milliseconds: they stand still in menus and run slowly in slow motion.
pub fn game_ms() -> Option<u32> { u(clock()? + 0x40) }
pub fn time_scale() -> Option<f32> { f(clock()? + 0x20) }
pub fn set_time_scale(v: f32) -> bool { clock().is_some_and(|c| crate::iat::poke(c + 0x20, v)) }

/// How much light the lamps nearby throw on him, 0-1.
pub fn lit(pos: V3) -> f32 {
    let mut l = vec![super::lights::Jc2Light::default(); super::lights::MAX];
    let n = super::lights::read(&mut l); let chest = [pos[0], pos[1] + 1.1, pos[2]];
    stealth::lit(l[..n].iter().map(|l| { let d = sub(l.pos, chest); (dot(d, d).sqrt(), l.range, l.intensity * (0.21 * l.color[0] + 0.72 * l.color[1] + 0.07 * l.color[2])) }))
}

/// The code these addresses come from: crouched test, state machine, last shot, clock.
pub fn known_build() -> bool {
    crate::mem::holds(&[(0x0057_2cc8, &[0x8b, 0x8e, 0x8c, 0x04, 0x00, 0x00]), (0x008d_f203, &[0x83, 0x7e, 0x30, 0x00]), (0x008d_f264, &[0x8d, 0x46, 0x44]), (0x0063_8036, &[0x8b, 0x8e, 0x08, 0x0a, 0x00, 0x00]),
                        (0x0063_8026, &[0x8b, 0x0d, 0x24, 0xfd, 0x18, 0x01]), (0x004e_1edb, &[0xf3, 0x0f, 0x59, 0x46, 0x20]), (0x004e_1e7d, &[0x89, 0x4e, 0x40])])
}

//! A place on the game's own simulation thread.
//!
//! Rico on foot is steered by one object, the COnFootController in the character manager's list of controllers
//! (*0x118fb24 +0x35a0: a sorted vector of name hash, object, reference block). Each tick the game calls its method 6
//! (0x821a90: this, pointer to the character's shared pointer, input device) through the object's method table. The
//! object lives on the heap, so it can be given a copy of that table with this entry led through here; the game's code
//! and its constants stay as they are.
use crate::mem::{holds, p, u};
use crate::names::hash;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

const MANAGER: usize = 0x0118_fb24;
const TABLE: usize = 0x00ec_2470;
const STEP: usize = 0x0082_1a90;
const NAME: u32 = hash("COnFootController");
static COPY: [AtomicUsize; 15] = [const { AtomicUsize::new(0) }; 15];       // the type information, then the 14 methods
static READY: AtomicBool = AtomicBool::new(false);
static AT: AtomicUsize = AtomicUsize::new(0);
pub static TICKS: AtomicU32 = AtomicU32::new(0);

unsafe extern "thiscall" fn step(this: usize, who: *const usize, input: usize) -> u32 {
    let game: unsafe extern "thiscall" fn(usize, *const usize, usize) -> u32 = core::mem::transmute(STEP);
    let r = game(this, who, input);
    let part = if who.is_null() { 0 } else { *who };
    if part > 0x1_0000 { TICKS.fetch_add(1, Ordering::Relaxed); crate::mods::ops::tick(part - 0xf0, input); }
    r
}
pub fn install() -> bool {
    if !holds(&[(STEP, &[0x55, 0x8b, 0xec, 0x8b, 0x45, 0x08, 0x53, 0x56, 0x8b, 0x30, 0x85, 0xf6, 0x8b, 0xd9]), (0x0082_1c13, &[0xc2, 0x08, 0x00])]) || u(TABLE + 24) != Some(STEP as u32) { return false; }
    for (i, c) in COPY.iter().enumerate() { let Some(v) = u(TABLE - 4 + i * 4) else { return false }; c.store(v as usize, Ordering::Relaxed); }
    COPY[7].store(step as *const () as usize, Ordering::Relaxed);
    READY.store(true, Ordering::Release); true
}
/// Looks for the controller (it is made when a game is loaded, perhaps again later) and connects it. Cheap: about once
/// a second is enough.
pub fn attach() {
    if !READY.load(Ordering::Acquire) { return; }
    let mine = &COPY[1] as *const _ as usize; let old = AT.load(Ordering::Relaxed);
    if old != 0 && u(old) == Some(mine as u32) { return; }
    let Some(m) = p(MANAGER) else { return }; let (Some(b), Some(e)) = (p(m + 0x35a4), p(m + 0x35a8)) else { return };
    if e < b || (e - b) % 12 != 0 || (e - b) / 12 > 200 { return; }
    for at in (b..e).step_by(12) {
        if u(at) != Some(NAME) { continue; }
        let Some(o) = p(at + 4) else { return }; if u(o) != Some(TABLE as u32) { return; }
        if crate::iat::poke(o, mine as u32) { AT.store(o, Ordering::Relaxed); crate::log!("Core: running on the game's simulation thread (controller {o:#x})"); }
        return;
    }
}

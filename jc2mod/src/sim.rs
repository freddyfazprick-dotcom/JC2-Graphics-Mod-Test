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
    input::attach(); camera::attach();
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

/// The input manager (*0x118fb64), whose method 2 at +4 brings the records of all actions up to date once per frame;
/// controls.rs looks at them right after it. The same way in: a copy of the method table.
mod input {
    use super::*;
    const MANAGER: usize = 0x0118_fb64;
    const TABLE: usize = 0x00e5_e07c;
    const UPDATE: usize = 0x0098_53d0;
    static COPY: [AtomicUsize; 10] = [const { AtomicUsize::new(0) }; 10];       // the type information, then the 9 methods
    static READY: AtomicBool = AtomicBool::new(false);
    unsafe extern "thiscall" fn update(this: usize) { let game: unsafe extern "thiscall" fn(usize) = core::mem::transmute(UPDATE); game(this); crate::controls::updated(); }
    pub fn install() -> bool {
        if !holds(&[(UPDATE, &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x0c, 0x56, 0x8b, 0xf1, 0x80, 0x7e, 0x14, 0x00]), (0x0098_5481, &[0xc3]), (0x0098_54a3, &[0xf3, 0x0f, 0x10, 0x45, 0x08])]) || u(TABLE + 8) != Some(UPDATE as u32) { return false; }
        for (i, c) in COPY.iter().enumerate() { let Some(v) = u(TABLE - 4 + i * 4) else { return false }; c.store(v as usize, Ordering::Relaxed); }
        COPY[3].store(update as *const () as usize, Ordering::Relaxed); READY.store(true, Ordering::Release); true
    }
    pub fn attach() {
        if !READY.load(Ordering::Acquire) { return; }
        let mine = &COPY[1] as *const _ as usize; let Some(m) = p(MANAGER) else { return }; if u(m + 4) != Some(TABLE as u32) { return; }
        if crate::iat::poke(m + 4, mine as u32) { crate::log!("Controls: connected to the game's input ({m:#x})"); }
    }
}
pub use input::install as install_input;

/// The camera manager (*0x11900f8), whose method 6 works out the camera once per frame; aim.rs follows it. The same way in.
mod camera {
    use super::*;
    const MANAGER: usize = 0x0119_00f8;
    const TABLE: usize = 0x00eb_8774;
    const UPDATE: usize = 0x0081_c960;
    const SET_ITEM: usize = 0x0074_1620;       // CWeapon: its place in the world (this: weapon +4; matrix)
    const BONE: usize = 0x0067_7d60;           // the place of one of a person's bones in the world (number, matrix)
    static COPY: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];         // the type information, then the 7 methods
    static READY: AtomicBool = AtomicBool::new(false);
    static AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    unsafe extern "thiscall" fn update(this: usize, arg: usize) {
        let game: unsafe extern "thiscall" fn(usize, usize) = core::mem::transmute(UPDATE); game(this, arg);
        let now = std::time::Instant::now(); let dt = AT.lock().map(|mut a| a.replace(now).map_or(0.0, |a| (now - a).as_secs_f32())).unwrap_or(0.0); crate::mods::aim::camera(dt.min(0.1));
    }
    pub fn install() -> bool {
        if !holds(&[(UPDATE, &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x44, 0x53, 0x8b, 0xd9, 0x80, 0x7b, 0x0c, 0x00]), (0x0081_ca0c, &[0x8d, 0xb8, 0x64, 0x02, 0x00, 0x00]), (0x0063_3f66, &[0x85, 0xc9, 0x74, 0x3d, 0x80, 0x7d, 0x0c, 0x00]),
                    (SET_ITEM, &[0x55, 0x8b, 0xec, 0x8b, 0x45, 0x08, 0x81, 0xec, 0x80, 0x00, 0x00, 0x00]), (BONE, &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x40, 0x8b, 0x45, 0x08, 0x56, 0x8b, 0x75, 0x0c])]) || u(TABLE + 24) != Some(UPDATE as u32) || u(0x00e3_8350) != Some(SET_ITEM as u32) { return false; }
        for (i, c) in COPY.iter().enumerate() { let Some(v) = u(TABLE - 4 + i * 4) else { return false }; c.store(v as usize, Ordering::Relaxed); }
        COPY[7].store(update as *const () as usize, Ordering::Relaxed); READY.store(true, Ordering::Release); true
    }
    pub fn attach() {
        if !READY.load(Ordering::Acquire) { return; }
        let mine = &COPY[1] as *const _ as usize; let Some(m) = p(MANAGER) else { return }; if u(m) != Some(TABLE as u32) { return; }
        if crate::iat::poke(m, mine as u32) { crate::log!("Aim: connected to the game's camera ({m:#x})"); }
    }
    pub fn set_item(weapon: usize, m: &[f32; 16]) { unsafe { let f: unsafe extern "thiscall" fn(usize, *const f32) = core::mem::transmute(SET_ITEM); f(weapon + 4, m.as_ptr()); } }
    /// Where his head is; its number among the bones is in the person, +0x434.
    pub fn head(person: usize) -> Option<[f32; 3]> {
        p(person + 0x2f8)?; let n = u(person + 0x434).filter(|n| *n < 200)?; let mut m = [f32::NAN; 16];
        unsafe { let f: unsafe extern "thiscall" fn(usize, u32, *mut f32) = core::mem::transmute(BONE); f(person, n, m.as_mut_ptr()); } m[12..15].iter().all(|v| v.is_finite()).then_some([m[12], m[13], m[14]])
    }
}
pub use camera::{head, install as install_camera, set_item};

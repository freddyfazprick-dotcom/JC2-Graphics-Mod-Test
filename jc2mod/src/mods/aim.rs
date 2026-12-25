//! Aim: an over-the-shoulder aim with its own numbers for every gun, a view down the gun's own sights, and a shoulder swap.
//!
//! JC2 aims every hand weapon through one camera preset (26, "Shoulder cam"; 67 on a vehicle's roof): the camera stays
//! 3 m behind Rico and only zooms in 2x. Here the camera moves in over the shoulder, and one key goes on to the sights:
//! the eye is put behind the front sight of the gun as he holds it (sight.rs), the gun is brought in line with the view,
//! and the distance under which the game cuts things away goes down to 0.1 m so that the gun is there at all.
//! All numbers come from JC2Mod_guns.ini, which is read again whenever it changes.
//!
//! What it uses, from the disassembly (Steam 2026-12 layout):
//!   player    = *(*g_CCharacterManager + 0x3570); +0x300 aim state (0 none, 1 shoulder, 2/3 scope), +0x48 CCharacter
//!   weapons   = *(character + 0x484); the one in hand is picked like 0x7b6f20 does; *(weapon + 0x224) = its settings,
//!               which start with the weapon type of weapons.bin; weapon +0x54 its place in the world (set by 0x741620)
//!   camera    = *(*g_CCameraManager + 0x10): +0x24 and +0x264 its place in the world, +0x624 the near distance,
//!               +4 a byte that has the rest worked out again. The camera manager's method 6 (0x81c960) fills them in
//!               once per frame; sim.rs calls `camera` right after it.
//!   preset    : +0 id, +0x30 look-at point, +0x3c the same against a wall, +0x84 position, +0x90 the same against a
//!               wall, +0xc0 vertical field of view in RADIANS, +0xe4 aim sensitivity (loader 0x808070)
//!   manager   = *g_CCameraControlManager: +0x40/+0x44 the preset array (0x178 bytes each), +0x18 which of them is in
//!               use, +0x10 which of the two live cameras at +0x18c shows it
//!   live      : 0x838720 copies the preset into a live camera when the game switches to it, and never looks at the
//!               preset again. A change while aiming (sight, shoulder, weapon) has to go into the live camera: +0x10
//!               position, +0x1c look-at point, +0x70 field of view, *(+0x90) collision, *(+0x94) mouse input.
//! Everything is looked up again every frame, so nothing is ever written to memory the game has given back.
//! The game keeps toggling the aim itself; only the numbers of its aim cameras are written, which is ordinary data.
//! Scoped weapons (the sniper) keep the game's scope.
use crate::config::Config;
use crate::aimtable::{active_aim, find_in, table, write_live, write_preset, View, LIVE, LIVE_COLLISION, LIVE_INPUT, LIVE_STRIDE, PRESETS, STRIDE};
use crate::iat::readable;
use crate::sight::{self, Gun, Hands, M4};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

const SMOOTH: f32 = 0.07;       // seconds: how quickly the view moves between the shoulders and from gun to gun
/// Everything nearer than this is cut away while he looks down the sights; the game's own number for close cameras.
const NEAR: f32 = 0.1;

struct State {
    table: (usize, usize),              // the preset array the addresses below belong to (begin, end)
    presets: [usize; 2],                // address of each of PRESETS, 0 = not there
    cur: [f32; 5],                      // x, height above the preset's own, back, ahead of the look-at point, field of view (degrees)
    sight: bool, left: bool, keys: [bool; 2], weapon: u32, aimed: u32, logged: u32, shown: u32,
    guns: Vec<Gun>, stamp: Option<std::time::SystemTime>, look: f32,      // the file, when it was written, when to look again
    up: f32, hands: Hands, shot: u32, tilt: [f32; 2], how: u32, dirty: f32, // how far the sights are up, 0 to 1; what the eye went to last
}
static ON: AtomicBool = AtomicBool::new(false);
static ST: Mutex<State> = Mutex::new(State { table: (0, 0), presets: [0; 2], cur: [0.46, 0.05, 2.0, 0.0, 20.0], sight: false, left: false, keys: [false; 2], weapon: 0, aimed: 0, logged: 0, shown: 0,
    guns: Vec::new(), stamp: None, look: 0.0, up: 0.0, hands: Hands::NEW, shot: 0, tilt: [0.0; 2], how: 9, dirty: 0.0 });
static KEYS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static CHAR_MGR: AtomicU32 = AtomicU32::new(0);
static CAM_MGR: AtomicU32 = AtomicU32::new(0);

fn rd(a: usize) -> Option<u32> { if a & 3 != 0 { None } else { crate::iat::get(a) } }
fn ptr(a: usize) -> Option<usize> { rd(a).map(|v| v as usize).filter(|&v| v >= 0x10000) }

fn hero() -> Option<(usize, usize)> { let player = ptr(ptr(CHAR_MGR.load(Ordering::Relaxed) as usize)? + 0x3570)?; Some((player, ptr(player + 0x48)?)) }
use super::player::held;
pub fn both() -> bool { ON.load(Ordering::Relaxed) && hero().and_then(|h| held(h.1)).is_some_and(|w| w.1) }
/// (aim state, weapon type) of the player, when there is one.
fn player() -> Option<(u32, Option<u32>)> { let (player, person) = hero()?; Some((rd(player + 0x300)?, held(person).and_then(|w| rd(ptr(w.0 + 0x224)?)))) }

fn file() -> std::path::PathBuf { crate::module_dir().join("JC2Mod_guns.ini") }
/// Reads the file when it is new or has changed, and writes it when it is not there or the menu has changed a number.
fn settings(s: &mut State, dt: f32) {
    if s.dirty > 0.0 { s.dirty -= dt; if s.dirty <= 0.0 { let _ = std::fs::write(file(), sight::write(&s.guns)); s.stamp = std::fs::metadata(file()).and_then(|m| m.modified()).ok(); } return; }
    s.look -= dt; if s.look > 0.0 { return; } s.look = 1.0; let now = std::fs::metadata(file()).and_then(|m| m.modified()).ok(); if now.is_some() && now == s.stamp && !s.guns.is_empty() { return; }
    let first = s.guns.is_empty();
    match std::fs::read(file()) { Ok(b) => { s.guns = sight::read(&String::from_utf8_lossy(&b)); if !first { crate::log!("Aim: JC2Mod_guns.ini read again"); } } Err(_) if first => { s.guns = sight::defaults(); let _ = std::fs::write(file(), sight::write(&s.guns)); } Err(_) => {} }
    s.stamp = std::fs::metadata(file()).and_then(|m| m.modified()).ok();
}
/// For the menu: the gun in his hands (or the last one), and changing one of its numbers.
pub fn gun() -> Option<Gun> { let s = ST.lock().ok()?; (!s.guns.is_empty() && s.weapon != 0).then(|| sight::of(&s.guns, s.weapon)) }
pub fn change(field: usize, steps: f32) {
    let Ok(mut s) = ST.lock() else { return }; if s.guns.is_empty() || s.weapon == 0 { return; } let mut g = sight::of(&s.guns, s.weapon); let Some(f) = sight::FIELDS.get(field) else { return };
    g.n[field] = (((g.n[field] + steps * f.step) / f.step).round() * f.step).clamp(f.lo, f.hi); sight::put(&mut s.guns, g); s.dirty = 0.8;
}
pub fn reset() { let Ok(mut s) = ST.lock() else { return }; let k = s.weapon; let g = sight::of(&sight::defaults(), k); if k != 0 { sight::put(&mut s.guns, g); s.dirty = 0.1; } }

fn live_table() -> Option<(usize, usize)> {
    let m = ptr(CAM_MGR.load(Ordering::Relaxed) as usize)?;
    table(rd(m + 0x40)?, rd(m + 0x44)?)
}
/// The numbers of one of PRESETS for (x, height, back, ahead, field of view).
fn view(idx: usize, c: &[f32; 5]) -> View {
    let y = PRESETS[idx].1[1] + c[1];
    let (look, pos) = ([c[0], y, -c[3]], [c[0], y, c[2]]);
    // pushed against a wall, the camera comes in over the head side of the shoulder
    let (wall_look, wall_pos) = ([c[0] * 0.4, y + 0.08, 0.0], [c[0] * 0.4, y + 0.08, c[2]]);
    View { look, pos, wall_look, wall_pos, fov: c[4] }
}
fn put(at: usize, v: f32) { crate::iat::poke(at, v); }
fn rest(presets: &[usize; 2], c: &[f32; 5]) {
    for (i, &at) in presets.iter().enumerate() {
        let mut now = [0u8; 0xe8];
        if at != 0 && crate::iat::copy(at, &mut now) && now[..4] == PRESETS[i].0.to_le_bytes() { write_preset(at, &view(i, c), &mut put); }   // else: gone (level reload)
    }
}
/// The live camera, when it shows one of the aim cameras: (which of PRESETS, address, collision part, input part).
fn live(s: &State) -> Option<(usize, usize, Option<usize>, Option<usize>)> {
    let m = ptr(CAM_MGR.load(Ordering::Relaxed) as usize)?;
    let which = active_aim(s.table.0, rd(m + 0x18)?, &s.presets)?;
    let cam = m + LIVE + match rd(m + 0x10)? { 0 => 0, 1 => LIVE_STRIDE, _ => return None };
    let mut now = [0u8; LIVE_STRIDE];
    if !crate::iat::copy(cam, &mut now) { return None; }
    // a part counts only with a class that keeps the copy: CCameraCollisionPlayer; the four CCameraInput classes
    let part = |o: usize, classes: &[u32], len: usize| ptr(cam + o).filter(|&p| rd(p).is_some_and(|v| classes.contains(&v)) && readable(p, len));
    Some((which, cam, part(LIVE_COLLISION, &[0x00eb_8354], 0x5c), part(LIVE_INPUT, &[0x00eb_81b4, 0x00eb_81c8, 0x00eb_81dc, 0x00eb_81f0], 8)))
}

/// JC2FX's console is open: letters are text now, not keys.
static TYPING: AtomicBool = AtomicBool::new(false);
#[no_mangle]
pub extern "C" fn jc2mod_set_typing(on: u32) { TYPING.store(on != 0, Ordering::Relaxed); }

pub fn game_in_front() -> bool {
    if TYPING.load(Ordering::Relaxed) { return false; }
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid); pid == windows_sys::Win32::System::Threading::GetCurrentProcessId() }
}

/// Once per frame (JC2FX's present).
pub fn frame(dt: f32) {
    if !ON.load(Ordering::Relaxed) { return; }
    let Some((aim, weapon)) = player() else { return };
    let Ok(mut s) = ST.try_lock() else { return };
    settings(&mut s, dt); if let Some(w) = weapon { s.weapon = w; }
    let Some(t) = live_table() else { return };
    if t != s.table {                                                  // first time, or the game loaded its cameras again
        let mut b = vec![0u8; t.1 - t.0];
        if !crate::iat::copy(t.0, &mut b) { return; }
        s.table = t; s.presets = find_in(t.0, &b);
        if s.logged < 40 {
            s.logged += 1;
            crate::log!("Aim: {} camera presets, {} of the 2 aim cameras among them{}", b.len() / STRIDE, s.presets.iter().filter(|&&a| a != 0).count(),
                        if s.presets == [0; 2] { " - the per-weapon aim stays off (another mod's camera_settings.bin in the dropzone?)" } else { "" });
        }
    }
    if s.presets == [0; 2] { return; }
    let g = sight::of(&s.guns, s.weapon);
    let down = |i: usize| { let k = KEYS[i].load(Ordering::Relaxed); k != 0 && unsafe { crate::safemode::key_state(k as i32) } < 0 };
    let now = [down(0), down(1)];
    if aim == 1 && game_in_front() {
        for i in 0..2 {
            if now[i] && !s.keys[i] {
                if i == 0 { s.sight = !s.sight } else { s.left = !s.left }
                if s.logged < 60 { s.logged += 1; crate::log!("Aim: key - {}, {} shoulder", if s.sight { "sight view" } else { "shoulder view" }, if s.left { "left" } else { "right" }); }
            }
        }
    }
    s.keys = now;
    // the next aim starts the way the last one was left; the sights come up and go down in the gun's own time
    let to = if aim == 1 && s.sight { 1.0 } else { 0.0 }; let by = dt.clamp(0.0, 0.1) / g.n[sight::TIME]; s.up = if aim != 1 { 0.0 } else { s.up + (to - s.up).clamp(-by, by) };
    let side = if s.left { -1.0 } else { 1.0 }; let ease = s.up * s.up * (3.0 - 2.0 * s.up);
    let shoulder = [g.n[sight::SIDE] * side, g.n[sight::HEIGHT], g.n[sight::BACK], 0.0, g.n[sight::VIEW]]; let goal = shoulder;
    let k = if aim == 1 { 1.0 - (-dt.clamp(0.0, 0.1) / SMOOTH).exp() } else { 1.0 };      // not aiming: ready for the next aim
    for i in 0..5 { s.cur[i] += (goal[i] - s.cur[i]) * k; }
    rest(&s.presets, &shoulder);                                      // what the next aim starts with
    let mut cur = s.cur; cur[4] += (g.n[sight::SIGHT] - cur[4]) * ease; let mouse = g.n[sight::SPEED] + (g.n[sight::SIGHT_SPEED] - g.n[sight::SPEED]) * ease;
    let shown = if aim == 1 { live(&s) } else { None };
    if let Some((i, cam, collision, input)) = shown {
        if s.shown < 3 {                                              // what the game itself made of the preset
            s.shown += 1;
            let f = |o: usize| f32::from_bits(rd(cam + o).unwrap_or(0));
            crate::log!("Aim: live camera: view {:.1} deg, {:.2} m back, {:.2} m to the side; collision part {}, input part {}", f(0x70).to_degrees(), f(0x18), f(0x10),
                        if collision.is_some() { "found" } else { "NOT found" }, if input.is_some() { "found" } else { "NOT found" });
        }
        write_live(cam, collision, input, &view(i, &cur), mouse, &mut put);
    }
    if aim != s.aimed {
        s.aimed = aim;
        if s.logged < 60 { s.logged += 1; crate::log!("Aim: state {aim}, weapon type {} ({}), view {:.0} deg, camera {:.2} m back", s.weapon, g.name, cur[4], cur[2]); }
    }
}

/// Right after the game has worked out its camera (sim.rs): from the shoulder to the sights.
pub fn camera(dt: f32) { down_the_sights(dt); let t = tube().unwrap_or_default(); if let Ok(mut o) = TUBE.lock() { *o = t; } }
static TUBE: Mutex<crate::gear::Jc2Tube> = Mutex::new(crate::gear::Jc2Tube { on: 0, from: [0.0; 3], to: [0.0; 3], thick: 0.0 });
/// The silencer on the gun in his hand, seen from this frame's camera.
fn tube() -> Option<crate::gear::Jc2Tube> {
    let kind = crate::hush::fitted()?; let w = held(hero()?.1).filter(|w| !w.1 && rd(w.0 + 4) == Some(0x00e3_830c))?.0; if super::player::kind_of(w) != Some(kind.gun) { return None; }
    let cam = matrix(ptr(ptr(0x0119_19f4)? + 0x10)? + 0x264).filter(sight::sound)?; crate::gear::tube(&cam, &matrix(w + 0x54).filter(sight::sound)?, kind)
}
/// For JC2FX, which draws it.
#[no_mangle]
pub unsafe extern "C" fn jc2mod_get_silencer(out: *mut crate::gear::Jc2Tube) -> u32 { if out.is_null() { return 0; } let Ok(t) = TUBE.lock() else { return 0 }; *out = *t; t.on }
fn down_the_sights(dt: f32) {
    if !ON.load(Ordering::Relaxed) { return; } let Ok(mut s) = ST.try_lock() else { return }; let s = &mut *s;
    let Some((player, person)) = hero() else { return }; let last = rd(person + 0xa08).unwrap_or(0); let fired = last != s.shot && s.shot != 0; s.shot = last;
    if s.up <= 0.0 || rd(player + 0x300) != Some(1) { s.hands = Hands::NEW; s.how = 9; return; }
    let g = sight::of(&s.guns, s.weapon); if fired { s.hands.shot(g.n[sight::KICK], if last & 4 != 0 { 1.0 } else { -1.0 }); }
    let calm = match super::player::stance(person, false) { crate::stealth::Stance::Prone => 0.3, crate::stealth::Stance::Crouch => 0.55, _ => 1.0 }; s.tilt = s.hands.step(g.n[sight::SWAY] * calm, dt);
    let Some(cam) = ptr(0x0119_19f4).and_then(|m| ptr(m + 0x10)) else { return }; let Some(now) = matrix(cam + 0x264).filter(sight::sound) else { return };
    let weapon = held(person).filter(|w| !w.1 && rd(w.0 + 4) == Some(0x00e3_830c)); let aimed = weapon.and_then(|w| Some((w.0, sight::eye(&now, &matrix(w.0 + 0x54)?, &g, s.tilt)?)));
    let (eye, how) = match aimed {
        Some((_, (e, _))) => (e, 1),
        None => { let Some(h) = crate::sim::head(person) else { return }; let o = |k: usize| h[k] + now[8 + k] * -0.17 + now[4 + k] * 0.03 + now[k] * 0.03; ([o(0), o(1), o(2)], 0) }
    };
    // his eye is never far from his head: anything else is a number gone wrong
    let at = [person + 0x18c, person + 0x190, person + 0x194].map(|a| f32::from_bits(rd(a).unwrap_or(0))); if (0..3).any(|k| (eye[k] - at[k]).abs() > 3.0) { return; }
    if let Some((w, (_, m))) = aimed { if s.up > 0.35 { crate::sim::set_item(w, &m); } }
    let m = sight::blend(&now, eye, s.up); for o in [0x24usize, 0x264] { for (i, v) in m[12..15].iter().enumerate() { put(cam + o + 48 + i * 4, *v); } }
    put(cam + 0x624, NEAR); crate::iat::poke(cam + 4, 1u8);
    if s.how != how && s.logged < 60 { s.how = how; s.logged += 1; crate::log!("Aim: {} - the eye {}", g.name, if how == 1 { "is behind the gun's sights" } else { "is Rico's own (no sights on this gun, one in each hand, or it points elsewhere)" }); }
}
fn matrix(at: usize) -> Option<M4> { let mut m = [0f32; 16]; for (i, v) in m.iter_mut().enumerate() { *v = f32::from_bits(rd(at + i * 4)?); } Some(m) }

pub fn install(cfg: &Config) {
    if !cfg.flag("Aim", true) { crate::log!("Aim: off in JC2Mod.ini"); return; }
    // own signatures: aim state store, inventory read, weapon settings read, preset sensitivity load
    let sig: [(usize, &[u8]); 10] = [(0x0082_531d, &[0x89, 0x86, 0x00, 0x03, 0x00, 0x00]), (0x0063_1be0, &[0x8b, 0x89, 0x84, 0x04, 0x00, 0x00]),
                                    (0x0065_3d90, &[0x8b, 0x81, 0x24, 0x02, 0x00, 0x00]), (0x0080_8321, &[0x8d, 0x97, 0xe4, 0x00, 0x00, 0x00]),
                                    // the camera manager's pointer, the array inside it, the size of one preset
                                    (0x0053_ee14, &[0xa1, 0xf8, 0x00, 0x19, 0x01]), (0x007d_451a, &[0x8b, 0x46, 0x44, 0x83, 0xc6, 0x3c]), (0x0071_b40d, &[0x81, 0xc7, 0x78, 0x01, 0x00, 0x00]),
                                    // the live cameras: where they start, their position and their field of view
                                    (0x0054_8f9b, &[0x8d, 0x8c, 0x30, 0x8c, 0x01, 0x00, 0x00]), (0x0083_8806, &[0xd9, 0x86, 0x84, 0x00, 0x00, 0x00, 0xd9, 0x5b, 0x10]),
                                    (0x0067_c353, &[0xf3, 0x0f, 0x10, 0x84, 0x30, 0xfc, 0x01, 0x00, 0x00])];
    let good = sig.iter().all(|(a, b)| readable(*a, b.len()) && unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } == *b);
    if !good { crate::log!("Aim: the aiming code is not where this build's map says - off"); return; }
    if !crate::sim::install_camera() { crate::log!("Aim: the camera is not where this build's map says - no view down the sights"); }
    CHAR_MGR.store(0x0118_fb24, Ordering::Relaxed);
    CAM_MGR.store(0x0119_00f8, Ordering::Relaxed);
    KEYS[0].store(cfg.float("AimSightKey", 86.0) as u32, Ordering::Relaxed);
    KEYS[1].store(cfg.float("AimShoulderKey", 66.0) as u32, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    crate::log!("Aim: on (every gun its own numbers: JC2Mod_guns.ini; while aiming: key {} = down the sights, key {} = other shoulder)", KEYS[0].load(Ordering::Relaxed), KEYS[1].load(Ordering::Relaxed));
}
/// Starts without looking at the game's code (tests).
#[cfg(test)] pub fn start_for_test() { CHAR_MGR.store(0x0118_fb24, Ordering::Relaxed); CAM_MGR.store(0x0119_00f8, Ordering::Relaxed); KEYS[0].store(86, Ordering::Relaxed); KEYS[1].store(66, Ordering::Relaxed); ON.store(true, Ordering::Relaxed); let _ = std::fs::remove_file(file()); let mut s = ST.lock().unwrap_or_else(|p| p.into_inner()); s.guns.clear(); s.weapon = 0; s.table = (0, 0); s.sight = false; s.left = false; s.up = 0.0; s.look = 0.0; s.logged = 0; }

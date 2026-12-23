//! Aim: a tighter over-the-shoulder aim with its own setup per weapon, a first-person sight view and a shoulder swap.
//!
//! JC2 aims every hand weapon through one camera preset (26, "Shoulder cam"; 67 on a vehicle's roof): the camera stays
//! 3 m behind Rico and only zooms in 2x. Here the camera moves in over the shoulder instead, with a mild zoom that
//! depends on the weapon, and one key goes on to a first-person view down the weapon. The aim sensitivity follows the
//! zoom, so the same hand movement covers the same distance on screen at every step.
//!
//! What it uses, from the disassembly (Steam 2026-12 layout):
//!   player    = *(*g_CCharacterManager + 0x3570); +0x300 aim state (0 none, 1 shoulder, 2/3 scope), +0x48 CCharacter
//!   weapons   = *(character + 0x484); the one in hand is picked like 0x7b6f20 does; *(weapon + 0x224) = its settings,
//!               which start with the weapon type of weapons.bin
//!   preset    : +0 id, +0x30 look-at point, +0x3c the same against a wall, +0x84 position, +0x90 the same against a
//!               wall, +0xc0 vertical field of view, +0xe4 aim sensitivity (loader 0x808070)
//!   presets   = the array in *g_CCameraControlManager: +0x40 begin, +0x44 end, 0x178 bytes each (filled by 0x7d44b0).
//!               Looked up again every frame, so nothing is ever written to memory the game has given back. (Up to
//!               1.2.2 the presets were searched for in all of the game's memory and their addresses kept.)
//! The game keeps toggling the aim itself; only the numbers in the two presets are written, which is ordinary data.
//! Scoped weapons (the sniper) keep the game's scope.
use crate::config::Config;
use crate::aimtable::{find_in, table, PRESETS, STRIDE};
use crate::iat::readable;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

/// Field of view (degrees, vertical) over the shoulder and down the sight, and how far behind Rico the camera sits (m).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Profile { name: &'static str, aim: f32, sight: f32, back: f32 }

fn profile(weapon_type: u32) -> Profile {
    let (name, aim, sight, back) = match weapon_type {
        2 => ("pistol", 31.0, 25.0, 1.35),
        4 => ("revolver", 30.0, 24.0, 1.35),
        6 => ("sawed-off shotgun", 33.0, 29.0, 1.45),
        5 => ("submachine gun", 31.0, 26.0, 1.40),
        13 => ("shotgun", 32.0, 28.0, 1.45),
        11 => ("assault rifle", 27.0, 19.0, 1.40),
        28 | 131 => ("machine gun", 28.0, 21.0, 1.60),
        14 => ("sniper rifle", 24.0, 16.0, 1.45),
        16 | 66 => ("rocket launcher", 29.0, 21.0, 1.70),
        17 => ("grenade launcher", 31.0, 26.0, 1.50),
        26 => ("minigun", 33.0, 29.0, 1.95),
        _ => ("other", 30.0, 25.0, 1.50),
    };
    Profile { name, aim, sight, back }
}

const HIP_FOV: f32 = 40.0;      // the on-foot camera
const SHOULDER_X: f32 = 0.46;
const EYE_X: f32 = 0.07;        // the right eye, over the weapon
const SMOOTH: f32 = 0.07;       // seconds: how quickly the view moves between shoulder, sight and the other shoulder

struct State {
    table: (usize, usize),              // the preset array the addresses below belong to (begin, end)
    presets: [usize; 2],                // address of each of PRESETS, 0 = not there
    cur: [f32; 5],                      // x, height above the preset's own, back, ahead of the look-at point, field of view
    sight: bool, left: bool, keys: [bool; 2], weapon: u32, aimed: u32, logged: u32,
}
static ON: AtomicBool = AtomicBool::new(false);
static ST: Mutex<State> = Mutex::new(State { table: (0, 0), presets: [0; 2], cur: [SHOULDER_X, 0.05, 1.5, 0.0, 30.0], sight: false, left: false, keys: [false; 2], weapon: 0, aimed: 0, logged: 0 });
static KEYS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static CHAR_MGR: AtomicU32 = AtomicU32::new(0);
static CAM_MGR: AtomicU32 = AtomicU32::new(0);

fn rd(a: usize) -> Option<u32> { if a & 3 != 0 { None } else { crate::iat::get(a) } }
fn ptr(a: usize) -> Option<usize> { rd(a).map(|v| v as usize).filter(|&v| v >= 0x10000) }

/// (aim state, weapon type) of the player, when there is one.
fn player() -> Option<(u32, Option<u32>)> {
    let player = ptr(ptr(CHAR_MGR.load(Ordering::Relaxed) as usize)? + 0x3570)?;
    let state = rd(player + 0x300)?;
    let weapon = (|| {
        let inv = ptr(ptr(player + 0x48)? + 0x484)?;
        let (st, has) = (rd(inv + 0x64)?, |o: usize| rd(inv + o).unwrap_or(0) != 0);
        let slot = if has(0x4c) && st == 3 { 2 } else if has(0x44) && (st == 4 || st == 2) { 1 } else if has(0x3c) && st == 1 { 0 } else if has(0x5c) && st == 5 { 4 } else { return None };
        rd(ptr(ptr(inv + slot * 8 + 0x3c)? + 0x224)?)
    })();
    Some((state, weapon))
}

fn live_table() -> Option<(usize, usize)> {
    let m = ptr(CAM_MGR.load(Ordering::Relaxed) as usize)?;
    table(rd(m + 0x40)?, rd(m + 0x44)?)
}
fn sensitivity(fov: f32) -> f32 { (fov.to_radians() * 0.5).tan() / (HIP_FOV.to_radians() * 0.5).tan() }

fn write(at: usize, idx: usize, c: &[f32; 5], sight: bool) -> bool {
    let p = &PRESETS[idx];
    let mut now = [0u8; 0xe8];
    if !crate::iat::copy(at, &mut now) || now[..4] != p.0.to_le_bytes() { return false; }         // the preset is gone (level reload)
    let y = p.1[1] + c[1];
    let look = [c[0], y, -c[3]];
    let pos = [c[0], y, c[2]];
    // pushed against a wall, the camera comes in over the head side of the shoulder
    let (wl, wp) = if sight { (look, pos) } else { ([c[0] * 0.4, y + 0.08, 0.0], [c[0] * 0.4, y + 0.08, c[2]]) };
    unsafe {
        for (o, v) in [(0x30, look), (0x3c, wl), (0x84, pos), (0x90, wp)] { for k in 0..3 { core::ptr::write_volatile((at + o + k * 4) as *mut f32, v[k]); } }
        core::ptr::write_volatile((at + 0xc0) as *mut f32, c[4]);
        core::ptr::write_volatile((at + 0xe4) as *mut f32, sensitivity(c[4]));
    }
    true
}

fn game_in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid); pid == windows_sys::Win32::System::Threading::GetCurrentProcessId() }
}

/// Once per frame (JC2FX's present).
pub fn frame(dt: f32) {
    if !ON.load(Ordering::Relaxed) { return; }
    let Some((aim, weapon)) = player() else { return };
    let Ok(mut s) = ST.try_lock() else { return };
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
    if let Some(w) = weapon { s.weapon = w; }
    let p = profile(s.weapon);
    let down = |i: usize| { let k = KEYS[i].load(Ordering::Relaxed); k != 0 && unsafe { crate::safemode::key_state(k as i32) } < 0 };
    let now = [down(0), down(1)];
    if aim == 1 && game_in_front() {
        if now[0] && !s.keys[0] { s.sight = !s.sight; }
        if now[1] && !s.keys[1] { s.left = !s.left; }
    }
    s.keys = now;
    if aim != 1 { s.sight = false; }                                  // every aim starts over the shoulder
    let side = if s.left { -1.0 } else { 1.0 };
    let goal = if s.sight { [EYE_X * side, 0.09, -0.20, 0.32, p.sight] } else { [SHOULDER_X * side, 0.05, p.back, 0.0, p.aim] };
    let k = if aim == 1 { 1.0 - (-dt.clamp(0.0, 0.1) / SMOOTH).exp() } else { 1.0 };      // not aiming: ready for the next aim
    for i in 0..5 { s.cur[i] += (goal[i] - s.cur[i]) * k; }
    let (cur, sight) = (s.cur, s.sight);
    for (i, at) in s.presets.into_iter().enumerate() { if at != 0 { write(at, i, &cur, sight); } }
    if aim != s.aimed {
        s.aimed = aim;
        if s.logged < 40 { s.logged += 1; crate::log!("Aim: state {aim}, weapon type {} ({}), view {:.0} deg, camera {:.2} m back", s.weapon, p.name, cur[4], cur[2]); }
    }
}

pub fn install(cfg: &Config) {
    if !cfg.flag("Aim", true) { crate::log!("Aim: off in JC2Mod.ini"); return; }
    // own signatures: aim state store, inventory read, weapon settings read, preset sensitivity load
    let sig: [(usize, &[u8]); 7] = [(0x0082_531d, &[0x89, 0x86, 0x00, 0x03, 0x00, 0x00]), (0x0063_1be0, &[0x8b, 0x89, 0x84, 0x04, 0x00, 0x00]),
                                    (0x0065_3d90, &[0x8b, 0x81, 0x24, 0x02, 0x00, 0x00]), (0x0080_8321, &[0x8d, 0x97, 0xe4, 0x00, 0x00, 0x00]),
                                    // the camera manager's pointer, the array inside it, the size of one preset
                                    (0x0053_ee14, &[0xa1, 0xf8, 0x00, 0x19, 0x01]), (0x007d_451a, &[0x8b, 0x46, 0x44, 0x83, 0xc6, 0x3c]), (0x0071_b40d, &[0x81, 0xc7, 0x78, 0x01, 0x00, 0x00])];
    let good = sig.iter().all(|(a, b)| readable(*a, b.len()) && unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } == *b);
    if !good { crate::log!("Aim: the aiming code is not where this build's map says - off"); return; }
    CHAR_MGR.store(0x0118_fb24, Ordering::Relaxed);
    CAM_MGR.store(0x0119_00f8, Ordering::Relaxed);
    KEYS[0].store(cfg.float("AimSightKey", 86.0) as u32, Ordering::Relaxed);
    KEYS[1].store(cfg.float("AimShoulderKey", 66.0) as u32, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    crate::log!("Aim: on (per-weapon shoulder aim; while aiming: key {} = first-person sight, key {} = other shoulder)", KEYS[0].load(Ordering::Relaxed), KEYS[1].load(Ordering::Relaxed));
}

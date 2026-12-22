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
//! The game keeps toggling the aim itself; only the numbers in the two presets are written, which is ordinary data.
//! Scoped weapons (the sniper) keep the game's scope.
use crate::config::Config;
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

/// The game's own values, used to recognise the presets in memory: id, look-at point, position, sensitivity.
const PRESETS: [(u32, [f32; 3], [f32; 3], f32); 2] = [
    (26, [0.55, 1.55, 0.0], [0.55, 1.55, 3.0], 0.5),
    (67, [0.55, 1.25, 0.0], [0.55, 1.25, 2.5], 0.5),
];
const HIP_FOV: f32 = 40.0;      // the on-foot camera
const SHOULDER_X: f32 = 0.46;
const EYE_X: f32 = 0.07;        // the right eye, over the weapon
const SMOOTH: f32 = 0.07;       // seconds: how quickly the view moves between shoulder, sight and the other shoulder

struct State {
    presets: Vec<(usize, usize)>,       // (address, index into PRESETS)
    cur: [f32; 5],                      // x, height above the preset's own, back, ahead of the look-at point, field of view
    sight: bool, left: bool, keys: [bool; 2], weapon: u32, aimed: u32, logged: u32, scans: u32,
}
static ON: AtomicBool = AtomicBool::new(false);
static SCAN: AtomicU32 = AtomicU32::new(0);       // 0 not started, 1 running, 2 done
static FOUND: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
static ST: Mutex<State> = Mutex::new(State { presets: Vec::new(), cur: [SHOULDER_X, 0.05, 1.5, 0.0, 30.0], sight: false, left: false, keys: [false; 2], weapon: 0, aimed: 0, logged: 0, scans: 0 });
static KEYS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static CHAR_MGR: AtomicU32 = AtomicU32::new(0);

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

fn same(b: &[u8], o: usize, v: &[f32]) -> bool { v.iter().enumerate().all(|(i, x)| { let p = o + i * 4; (f32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) - x).abs() < 1e-4 }) }

fn find_presets() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST); }     // never in the way of the game's threads
    let t0 = std::time::Instant::now();
    let mut bytes = 0u64;
    crate::log!("Aim: looking for the game's aim cameras in memory");
    let mut out = Vec::new();
    super::sceneprobe::each_private_block(0xe8, |base, b| {
        bytes += b.len() as u64;
        for o in (0..b.len().saturating_sub(0xe7)).step_by(4) {
            if b[o + 1] != 0 || b[o + 2] != 0 || b[o + 3] != 0 { continue; }
            for (i, p) in PRESETS.iter().enumerate() {
                if b[o] as u32 == p.0 && same(b, o + 0x30, &p.1) && same(b, o + 0x84, &p.2) && same(b, o + 0xe4, &[p.3]) { out.push((base + o, i)); }
            }
        }
    });
    out.sort_unstable(); out.dedup();
    crate::log!("Aim: {} copies of the game's aim cameras found ({} MB searched in {:.1} s){}", out.len(), bytes >> 20, t0.elapsed().as_secs_f32(),
                if out.is_empty() { " - the per-weapon aim stays off (another mod's camera_settings.bin in the dropzone?)" } else { "" });
    *FOUND.lock().unwrap_or_else(|p| p.into_inner()) = out;
    SCAN.store(2, Ordering::Release);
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
    match SCAN.load(Ordering::Acquire) {
        0 => { SCAN.store(1, Ordering::Release); std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(5)); find_presets(); }); return; }
        1 => return,
        2 => { s.presets = std::mem::take(&mut *FOUND.lock().unwrap_or_else(|p| p.into_inner())); SCAN.store(3, Ordering::Release); if s.presets.is_empty() { ON.store(false, Ordering::Relaxed); return; } }
        _ => {}
    }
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
    let mut lost = false;
    for &(at, i) in &s.presets { lost |= !write(at, i, &cur, sight); }
    if lost {                                                          // a level reload; look again, but not for ever
        s.presets.clear(); s.scans += 1;
        if s.scans < 8 { SCAN.store(0, Ordering::Release); } else { ON.store(false, Ordering::Relaxed); crate::log!("Aim: the aim cameras keep moving in memory - off until the next start"); }
    }
    if aim != s.aimed {
        s.aimed = aim;
        if s.logged < 40 { s.logged += 1; crate::log!("Aim: state {aim}, weapon type {} ({}), view {:.0} deg, camera {:.2} m back", s.weapon, p.name, cur[4], cur[2]); }
    }
}

pub fn install(cfg: &Config) {
    if !cfg.flag("Aim", true) { crate::log!("Aim: off in JC2Mod.ini"); return; }
    // own signatures: aim state store, inventory read, weapon settings read, preset sensitivity load
    let sig: [(usize, &[u8]); 4] = [(0x0082_531d, &[0x89, 0x86, 0x00, 0x03, 0x00, 0x00]), (0x0063_1be0, &[0x8b, 0x89, 0x84, 0x04, 0x00, 0x00]),
                                    (0x0065_3d90, &[0x8b, 0x81, 0x24, 0x02, 0x00, 0x00]), (0x0080_8321, &[0x8d, 0x97, 0xe4, 0x00, 0x00, 0x00])];
    let good = sig.iter().all(|(a, b)| readable(*a, b.len()) && unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } == *b);
    if !good { crate::log!("Aim: the aiming code is not where this build's map says - off"); return; }
    CHAR_MGR.store(0x0118_fb24, Ordering::Relaxed);
    KEYS[0].store(cfg.float("AimSightKey", 86.0) as u32, Ordering::Relaxed);
    KEYS[1].store(cfg.float("AimShoulderKey", 66.0) as u32, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    crate::log!("Aim: on (per-weapon shoulder aim; while aiming: key {} = first-person sight, key {} = other shoulder)", KEYS[0].load(Ordering::Relaxed), KEYS[1].load(Ordering::Relaxed));
}

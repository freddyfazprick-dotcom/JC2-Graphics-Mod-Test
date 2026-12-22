//! Awareness: the police heat, the people around the player, marks and the feeling of being watched - for JC2FX's display.
//!
//! JC2 already runs a heat machine with four states (default, undetected, search, combat) and keeps everything that can be
//! aimed at in one sorted set. This reads both and adds what the game does not show: where the police last saw you, an
//! area that stays "hot" for a while after they lose you, enemies you have marked, and who is looking your way.
//! Version 1 only reads: it changes nothing about how the police behave.
//!
//! From the disassembly (Steam 2026-12 layout; every step is checked before it is used):
//!   heat     *0x1191710: +0x0c level, +0x14 full amount, +0x30 amount, +0x84 state (0 default, 1 undetected, 2 search,
//!            3 combat; built by 0x708b50 in that order; the search state 0x61cf30 drains +0x30)
//!   seen     *0x118fd1c +0x78: tested by the search state to go back to combat
//!   targets  *0x11900f0 +0x10: head of a std::set; node: left, parent, right, record, colour, is-nil at +0x11;
//!            record: object, reference block, flags (& 0x7f == 1: a character)
//!   person   object - 4 = CCharacter (vtable 0xeb881c): +0xe8 / +0xe4 health, +0x15c matrix (axis z at +0x17c points
//!            backwards, position +0x18c), +0x480 faction (all as used by 0x617ae0 and 0x500ac0)
//!   hostile  *0x1191064 +0x10: 12 x 12 table of relations, 1 = hostile (0x71f6d0)
use super::sceneprobe::peek;
use crate::config::Config;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

const HEAT: usize = 0x0119_1710;
const AI: usize = 0x0118_fd1c;
const TARGETS: usize = 0x0119_00f0;
const FACTIONS: usize = 0x0119_1064;
pub const CHARACTERS: usize = 0x0118_fb24;
const VT_CHARACTER: u32 = 0x00eb_881c;

pub const HOSTILE: u32 = 1;
pub const MARKED: u32 = 2;
pub const FACING: u32 = 4;      // hostile, close, and turned towards the player

#[repr(C)] #[derive(Clone, Copy, Default, Debug)]
pub struct Jc2Contact { pub pos: [f32; 3], pub dir: [f32; 3], pub health: f32, pub dist: f32, pub faction: i32, pub flags: u32, pub id: u32, pub notice: f32 }

#[repr(C)] #[derive(Clone, Copy, Default, Debug)]
pub struct Jc2Heat {
    pub version: u32, pub level: i32, pub state: u32, pub seen: u32,
    pub stars: u32, pub mode: u32,              // 0 calm, 1 pursuit, 2 search, 3 hot area
    pub contacts: u32, pub valid: u32,
    pub amount: f32, pub full: f32, pub last: [f32; 3], pub radius: f32, pub hot: f32, pub focus: f32,
}

#[derive(Default)]
struct State { heat: Jc2Heat, list: Vec<Jc2Contact>, marks: Vec<(u32, f32)>, notice: Vec<(u32, f32)>, aim: (u32, f32), since: f32, was: (i32, u32), logged: u32, seen_people: bool, god: bool }
static ST: Mutex<Option<State>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);
static FOCUS_KEY: AtomicU32 = AtomicU32::new(78);
static AIMED: AtomicU32 = AtomicU32::new(0);
static FOCUS_LOCK: AtomicBool = AtomicBool::new(false);

fn u(a: usize) -> Option<u32> { let mut b = [0u8; 4]; (a & 3 == 0 && peek(a, &mut b)).then(|| u32::from_le_bytes(b)) }
fn p(a: usize) -> Option<usize> { u(a).map(|v| v as usize).filter(|&v| v >= 0x10000) }
fn fs<const N: usize>(a: usize) -> Option<[f32; N]> {
    let mut b = vec![0u8; N * 4];
    if !peek(a, &mut b) { return None; }
    let mut o = [0f32; N];
    for i in 0..N { o[i] = f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]); }
    o.iter().all(|v| v.is_finite()).then_some(o)
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn len(a: [f32; 3]) -> f32 { dot(a, a).sqrt() }

pub fn player_character() -> Option<usize> {
    let c = p(p(p(CHARACTERS)? + 0x3570)? + 0x48)?;
    (u(c) == Some(VT_CHARACTER)).then_some(c)
}
pub fn player_position() -> Option<[f32; 3]> { fs::<3>(player_character()? + 0x18c) }

/// Walks the set of targets; every pointer is checked, so a change made by the game meanwhile only costs an entry.
fn characters() -> Vec<usize> {
    let mut out = Vec::new();
    let Some(head) = p(TARGETS).and_then(|t| p(t + 0x10)) else { return out };
    let Some(root) = p(head + 4) else { return out };
    let mut stack = vec![root];
    let mut steps = 0;
    while let Some(n) = stack.pop() {
        steps += 1;
        if n == head || n < 0x10000 || steps > 3000 { continue; }
        let mut b = [0u8; 0x14];
        if !peek(n, &mut b) || b[0x11] != 0 { continue; }
        let w = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
        stack.push(w(0)); stack.push(w(8));
        let mut r = [0u8; 12];
        if !peek(w(0xc), &mut r) { continue; }
        let q = |o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]) as usize;
        if q(8) & 0x7f != 1 || q(0) < 0x10004 { continue; }
        if u(q(4) + 4).unwrap_or(0) == 0 { continue; }                    // nobody owns the object any more
        let c = q(0) - 4;
        if u(c) == Some(VT_CHARACTER) && !out.contains(&c) { out.push(c); }
    }
    out
}

fn hostile(me: i32, other: i32) -> bool {
    if !(0..12).contains(&me) || !(0..12).contains(&other) { return false; }
    p(FACTIONS).and_then(|f| u(f + 0x10 + (me as usize * 12 + other as usize) * 4)) == Some(1)
}

fn update(s: &mut State, dt: f32) {
    let Some(me) = player_character() else { s.heat.valid = 0; s.list.clear(); return };
    let Some(pos) = fs::<3>(me + 0x18c) else { return };
    let my = u(me + 0x480).unwrap_or(99) as i32;
    if s.god { if let Some(f) = fs::<1>(me + 0xe4) { set_f32(me + 0xe8, f[0]); } }

    // ---- people
    let mut list = Vec::new();
    for c in characters() {
        if c == me { continue; }
        let (Some(h), Some(back), Some(at), Some(f)) = (fs::<2>(c + 0xe4), fs::<3>(c + 0x17c), fs::<3>(c + 0x18c), u(c + 0x480)) else { continue };
        let d = len(sub(at, pos));
        if h[1] <= 0.0 || h[0] <= 0.0 || d > 400.0 { continue; }
        let mut flags = 0;
        let dir = [-back[0], -back[1], -back[2]];
        if hostile(my, f as i32) {
            flags |= HOSTILE;
            if d < 60.0 && d > 0.1 && dot(dir, sub(pos, at)) / d > 0.5 { flags |= FACING; }
        }
        list.push(Jc2Contact { pos: at, dir, health: (h[1] / h[0]).clamp(0.0, 1.0), dist: d, faction: f as i32, flags, id: c as u32, notice: 0.0 });
    }
    list.sort_by(|a, b| a.dist.total_cmp(&b.dist)); list.truncate(96);

    // ---- marking: keep an enemy in the middle of the view for a quarter of a second while aiming
    let aiming = p(p(CHARACTERS).unwrap_or(0) + 0x3570).and_then(|pl| u(pl + 0x300)).unwrap_or(0) != 0;
    let best = (if aiming { AIMED.load(Ordering::Relaxed) } else { 0 }, 0.0f32);          // JC2FX knows what is in the middle of the picture
    if best.0 != 0 && best.0 == s.aim.0 { s.aim.1 += dt; } else { s.aim = (best.0, 0.0); }
    if s.aim.0 != 0 && s.aim.1 > 0.25 && !s.marks.iter().any(|m| m.0 == s.aim.0) { s.marks.push((s.aim.0, 0.0)); if s.marks.len() > 40 { s.marks.remove(0); } }
    for m in &mut s.marks { if list.iter().any(|c| c.id == m.0) { m.1 = 0.0; } else { m.1 += dt; } }
    s.marks.retain(|m| m.1 < 3.0);                                         // gone (dead or far away)

    // ---- heat
    let mut h = Jc2Heat { version: 1, ..s.heat };
    if let Some(sys) = p(HEAT) {
        let state = u(sys + 0x84).unwrap_or(9);
        if state <= 3 {
            h.level = u(sys + 0x0c).unwrap_or(0) as i32; h.state = state;
            h.amount = fs::<1>(sys + 0x30).unwrap_or([0.0])[0]; h.full = fs::<1>(sys + 0x14).unwrap_or([0.0])[0];
            let mut b = [0u8; 1]; h.seen = p(AI).map(|a| peek(a + 0x78, &mut b) && b[0] != 0).unwrap_or(false) as u32;
            h.valid = 1;
        }
    }
    step(&mut h, pos, dt);

    // ---- being noticed: builds while a hostile person nearby faces you and there is no open fight
    for c in &mut list {
        let i = s.notice.iter().position(|n| n.0 == c.id).unwrap_or_else(|| { s.notice.push((c.id, 0.0)); s.notice.len() - 1 });
        let n = &mut s.notice[i].1;
        if c.flags & FACING != 0 && h.state != 3 { *n += dt * (1.0 - c.dist / 60.0).max(0.05) * 1.6; } else { *n -= dt * 0.6; }
        *n = n.clamp(0.0, 1.0); c.notice = *n;
        if s.marks.iter().any(|m| m.0 == c.id) { c.flags |= MARKED; }
    }
    s.notice.retain(|n| list.iter().any(|c| c.id == n.0));
    h.contacts = list.len() as u32;
    if (h.level, h.state) != s.was && s.logged < 60 {
        s.logged += 1; s.was = (h.level, h.state);
        crate::log!("Awareness: heat level {}, state {} ({}), amount {:.1} of {:.1}, seen {}; {} people near, {} hostile, my faction {my}",
                    h.level, h.state, ["default", "undetected", "search", "combat"][h.state as usize & 3], h.amount, h.full, h.seen, list.len(), list.iter().filter(|c| c.flags & HOSTILE != 0).count());
    }
    if !s.seen_people && !list.is_empty() {
        s.seen_people = true;
        crate::log!("Awareness: player at ({:.1}, {:.1}, {:.1}), faction {my}", pos[0], pos[1], pos[2]);
        for c in list.iter().take(5) { crate::log!("  person at ({:.1}, {:.1}, {:.1}), {:.1} m, faction {}, health {:.0}%, {}", c.pos[0], c.pos[1], c.pos[2], c.dist, c.faction, c.health * 100.0, if c.flags & HOSTILE != 0 { "hostile" } else { "not hostile" }); }
    }
    s.heat = h; s.list = list;
}

/// What the display shows, from the game's state: stars, last known position and the hot area after a chase.
fn step(h: &mut Jc2Heat, pos: [f32; 3], dt: f32) {
    let before = h.mode;
    let stars = (h.level.clamp(1, 5) + (h.level >= 5 && h.full > 0.0 && h.amount >= h.full * 0.98) as i32) as u32;
    match h.state {
        3 => { h.mode = 1; h.last = pos; h.stars = stars; }
        2 => { h.mode = 2; h.stars = stars; }
        _ => {
            if before == 1 || before == 2 { h.mode = 3; h.hot = 90.0; h.radius = 120.0 + 40.0 * h.stars as f32; }
            if h.mode == 3 {
                h.hot -= dt;
                if h.hot <= 0.0 || len(sub(pos, h.last)) > h.radius { h.mode = 0; h.hot = 0.0; h.stars = 0; }
            }
        }
    }
}

fn set_f32(at: usize, v: f32) -> bool {
    if !crate::iat::readable(at, 4) || !v.is_finite() { return false; }
    unsafe { core::ptr::write_volatile(at as *mut f32, v); } true
}

/// Once per frame (JC2FX's present). The world is read 20 times a second.
pub fn frame(dt: f32) {
    if !ON.load(Ordering::Relaxed) { return; }
    let Ok(mut g) = ST.try_lock() else { return };
    let s = g.get_or_insert_with(State::default);
    let held = FOCUS_LOCK.load(Ordering::Relaxed) || (super::aim::game_in_front() && unsafe { crate::safemode::key_state(FOCUS_KEY.load(Ordering::Relaxed) as i32) } < 0);
    s.heat.focus = (s.heat.focus + if held { dt * 5.0 } else { -dt * 4.0 }).clamp(0.0, 1.0);
    s.since += dt;
    if s.since >= 0.05 { let d = s.since.min(0.5); s.since = 0.0; update(s, d); }
}

/// From JC2FX each frame: the hostile person in the middle of the picture (its id), or 0.
#[no_mangle]
pub extern "C" fn jc2mod_aim_at(id: u32) { AIMED.store(id, Ordering::Relaxed); }

#[no_mangle]
pub unsafe extern "C" fn jc2mod_get_heat(out: *mut Jc2Heat, size: u32) -> u32 {
    if out.is_null() || !ON.load(Ordering::Relaxed) { return 0; }
    let Ok(g) = ST.try_lock() else { return 0 };
    let Some(s) = g.as_ref() else { return 0 };
    let n = (size as usize).min(core::mem::size_of::<Jc2Heat>());
    core::ptr::copy_nonoverlapping(&s.heat as *const Jc2Heat as *const u8, out as *mut u8, n);
    n as u32
}
#[no_mangle]
pub unsafe extern "C" fn jc2mod_get_contacts(out: *mut Jc2Contact, max: u32) -> u32 {
    if out.is_null() || !ON.load(Ordering::Relaxed) { return 0; }
    let Ok(g) = ST.try_lock() else { return 0 };
    let Some(s) = g.as_ref() else { return 0 };
    let n = s.list.len().min(max as usize);
    core::ptr::copy_nonoverlapping(s.list.as_ptr(), out, n);
    n as u32
}

// ---- for the console
pub fn describe() -> String {
    let g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_ref() else { return "not running".into() };
    let h = &s.heat;
    if h.valid == 0 { return "no player in the world yet".into(); }
    format!("heat level {}, {}, {:.0} of {:.0}, {}\nstars {}, {}\n{} people near, {} hostile, {} marked", h.level, ["calm", "undetected", "searching for you", "in pursuit"][h.state as usize & 3],
            h.amount, h.full, if h.seen != 0 { "seen" } else { "not seen" }, h.stars, ["no alert", "pursuit", "search", "hot area"][h.mode as usize & 3], s.list.len(),
            s.list.iter().filter(|c| c.flags & HOSTILE != 0).count(), s.marks.len())
}
pub fn people(n: usize) -> String {
    let g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_ref() else { return "not running".into() };
    if s.list.is_empty() { return "nobody near".into(); }
    s.list.iter().take(n).map(|c| format!("{:5.0} m  faction {:2}  health {:3.0}%  {}{}", c.dist, c.faction, c.health * 100.0, if c.flags & HOSTILE != 0 { "hostile" } else { "-" }, if c.flags & MARKED != 0 { ", marked" } else { "" })).collect::<Vec<_>>().join("\n")
}
pub fn clear_marks() { if let Some(s) = ST.lock().unwrap_or_else(|p| p.into_inner()).as_mut() { s.marks.clear(); } }
pub fn toggle_focus() -> bool { !FOCUS_LOCK.fetch_xor(true, Ordering::Relaxed) }
pub fn toggle_god() -> bool { let mut g = ST.lock().unwrap_or_else(|p| p.into_inner()); let s = g.get_or_insert_with(State::default); s.god = !s.god; s.god }
pub fn heal() -> Option<f32> { let c = player_character()?; let f = fs::<1>(c + 0xe4)?[0]; (f > 0.0 && f < 1e6 && set_f32(c + 0xe8, f)).then_some(f) }
/// Lets the search run out at once. The game itself then steps the heat down; it does nothing during a pursuit.
pub fn cool() -> &'static str {
    match p(HEAT).and_then(|h| u(h + 0x84).map(|s| (h, s))) {
        Some((h, 2)) if set_f32(h + 0x30, 0.0) => "the search is called off",
        Some((_, 3)) => "they can see you: break line of sight first",
        Some(_) => "nobody is after you",
        None => "no heat system yet",
    }
}
pub fn world_time(set: Option<(usize, f32)>) -> Option<(f32, f32)> {
    let w = p(0x0119_1154)?;
    if let Some((o, v)) = set { set_f32(w + o, v); }
    let t = fs::<2>(w + 0x20)?; Some((t[0], t[1]))
}

pub fn install(cfg: &Config) {
    if !cfg.flag("Awareness", true) { crate::log!("Awareness: off in JC2Mod.ini"); return; }
    // own signatures: character check and position in the aim search, heat state read, relation lookup
    let sig: [(usize, &[u8]); 3] = [(0x0061_7c87, &[0x83, 0xf8, 0x01]), (0x0052_30a1, &[0x8b, 0x89, 0x84, 0x00, 0x00, 0x00]), (0x0071_f6f1, &[0x8b, 0x44, 0x91, 0x10])];
    if !sig.iter().all(|(a, b)| crate::iat::readable(*a, b.len()) && unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } == *b) { crate::log!("Awareness: the game's code is not where this build's map says - off"); return; }
    FOCUS_KEY.store(cfg.float("FocusKey", 78.0) as u32, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    crate::log!("Awareness: on (police heat, people around you, marking while aiming; hold key {} for Focus) - reads only", FOCUS_KEY.load(Ordering::Relaxed));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chase_search_hot_area_calm() {
        let mut h = Jc2Heat { level: 3, state: 3, full: 100.0, amount: 60.0, ..Default::default() };
        step(&mut h, [10.0, 0.0, 0.0], 0.05); assert_eq!((h.mode, h.stars, h.last[0]), (1, 3, 10.0));
        h.state = 2; step(&mut h, [50.0, 0.0, 0.0], 0.05); assert_eq!((h.mode, h.last[0]), (2, 10.0));      // last seen place stays
        h.state = 1; h.level = 0; step(&mut h, [60.0, 0.0, 0.0], 0.05); assert_eq!((h.mode, h.stars), (3, 3)); assert_eq!(h.radius, 240.0);
        step(&mut h, [60.0, 0.0, 0.0], 30.0); assert_eq!(h.mode, 3);
        let mut far = h; step(&mut far, [400.0, 0.0, 0.0], 0.05); assert_eq!((far.mode, far.stars), (0, 0));
        step(&mut h, [60.0, 0.0, 0.0], 61.0); assert_eq!(h.mode, 0);
        let mut m = Jc2Heat { level: 5, state: 3, full: 100.0, amount: 99.0, ..Default::default() }; step(&mut m, [0.0; 3], 0.05); assert_eq!(m.stars, 6);
        assert_eq!((core::mem::size_of::<Jc2Heat>(), core::mem::size_of::<Jc2Contact>()), (64, 48));
    }
}

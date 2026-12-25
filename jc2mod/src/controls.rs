//! Keys that mean what they mean in Metal Gear Solid V on the PC, while Rico is on his feet.
//!
//! The game turns keys into named actions and keeps one record per action. Once per frame its input manager brings all
//! of them up to date (0x9853d0, method 2 of the object at *0x118fb64 +4). That object lives on the heap, so it can be
//! given a copy of its method table with this entry led through here; right after the update, and before anyone looks,
//! an action whose key this mod uses for something else is made to rest, and an action the mod wants is pressed.
//!
//!   action map  +0x10 a list of records for every action; the map is what the controllers get as their input device
//!   record      +0: bits 0-11 how far it is pressed, 24-26 state (1 rests, 2 just pressed, 3 held, 4 let go);
//!               +4 seconds in that state; +0x10 the next record of the same action
//!
//! `Keys` decides, from key states alone; the rest carries it out.
use crate::mem::{p, u};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// The game's numbers for its actions (the names at 0x1071de8, in this order).
pub mod act { pub const SHOULDER_CAM: usize = 0x09; pub const FIRE_LEFT: usize = 0x0c; pub const THROW: usize = 0x0f; pub const FIRE_RIGHT: usize = 0x0d; pub const WALK: usize = 0x22; pub const JUMP: usize = 0x23; pub const CROUCH: usize = 0x24; pub const KICK: usize = 0x7c; pub const EVADE: usize = 0x81; }

/// The keys, by what they do. The numbers are Windows key codes; 0 = none.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key { Cqc, Talk, Prone, Menu, Use, Stance, Dive, Throw, Walk, Fist, Menu2, Aim, Grenade, Silence }
pub const KEYS: [(Key, &str, u32); 14] = [(Key::Cqc, "CqcKey", 88), (Key::Talk, "TalkKey", 81), (Key::Prone, "ProneKey", 90), (Key::Menu, "MenuKey", 9), (Key::Use, "UseKey", 69), (Key::Stance, "StanceKey", 67),
    (Key::Dive, "DiveKey", 32), (Key::Throw, "ThrowKey", 72), (Key::Walk, "WalkKey", 18), (Key::Fist, "CqcMouseKey", 1), (Key::Menu2, "MenuKey2", 45),
    (Key::Aim, "AimMouseKey", 2), (Key::Grenade, "GrenadeKey", 4), (Key::Silence, "SilencerKey", 74)];
const N: usize = KEYS.len();
static CODES: [AtomicU32; N] = [const { AtomicU32::new(0) }; N];
pub fn set(k: Key, code: u32) { CODES[k as usize].store(code, Ordering::Relaxed); }
pub fn code(k: Key) -> u32 { CODES[k as usize].load(Ordering::Relaxed) }
pub fn down(k: Key) -> bool { let c = code(k); c != 0 && unsafe { crate::safemode::key_state(c as i32) } < 0 }
pub fn name(k: Key) -> String {
    match code(k) { 0 => "-".into(), 1 => "LMB".into(), 2 => "RMB".into(), 4 => "MMB".into(), 5 => "Mouse 4".into(), 6 => "Mouse 5".into(), 9 => "Tab".into(), 17 => "Ctrl".into(), 18 => "Alt".into(), 32 => "Space".into(), 45 => "Ins".into(),
        c @ (48..=57 | 65..=90) => (c as u8 as char).to_string(), c @ 112..=123 => format!("F{}", c - 111), c => format!("key {c}") }
}

/// How Rico stands to the keys right now; ops.rs says so on every tick.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Now { pub foot: bool, pub low: bool, pub prone: bool, pub moving: bool, pub aiming: bool, pub both: bool, pub busy: bool, pub foe: bool, pub ask: bool, pub moves: bool, pub edge: bool, pub hangs: bool }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd { Stance, Lie, Dive, Roll(bool), Climb }
/// Holding the stance key this long lies down.
pub const LONG: f32 = 0.30;
/// A tap on the dive key dives, holding it this long jumps.
pub const JUMP_AFTER: f32 = 0.17;

#[derive(Default, Debug)]
pub struct Keys { was: [bool; N], time: [f32; N], mine: [bool; N], done: [bool; N], pub out: Vec<Cmd>, evade: bool, aims: bool, wait: f32, wanted: bool }
/// What becomes of an action in this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do { Rest(usize), Press(usize) }
impl Keys {
    /// `down`: the keys; `side`: the way the player steers, -1 left, 1 right.
    pub fn step(&mut self, now: &Now, down: [bool; N], side: f32, dt: f32) -> Vec<Do> {
        let mut out = vec![]; let k = |k: Key| k as usize; if self.evade { self.evade = false; out.push(Do::Press(act::EVADE)); }
        // whose key it is, is settled when it goes down and stays so until it is let go
        let claim = |i: usize| match KEYS[i].0 {
            Key::Stance => now.moves, Key::Dive => now.moves && !now.busy && (now.prone || now.low || now.moving || now.edge || now.hangs), Key::Fist => now.busy || now.hangs || now.foe && !now.aiming, Key::Talk => now.busy || now.ask, Key::Menu => true, Key::Aim => !now.busy && !now.hangs, _ => false };
        for i in 0..N {
            let (d, was) = (down[i], self.was[i]); self.was[i] = d;
            if d && !was { self.time[i] = 0.0; self.done[i] = false; self.mine[i] = now.foot && claim(i); if KEYS[i].0 == Key::Dive && self.mine[i] && (now.hangs || now.edge && !now.prone && !now.aiming) { self.done[i] = true; self.out.push(Cmd::Climb); } } else if d { self.time[i] += dt; }
            if d || !was || !self.mine[i] || self.done[i] { continue; }
            match KEYS[i].0 {
                Key::Stance if now.foot => self.out.push(Cmd::Stance),
                Key::Dive if now.foot => if now.prone { self.out.push(if side.abs() > 0.3 { Cmd::Roll(side < 0.0) } else { Cmd::Stance }) } else if now.aiming { self.evade = true; } else if now.moving || now.low { self.out.push(Cmd::Dive) },
                _ => {}
            }
        }
        let s = k(Key::Stance); if down[s] && self.mine[s] && !self.done[s] && self.time[s] >= LONG && now.foot { self.done[s] = true; self.out.push(Cmd::Lie); }
        let j = k(Key::Dive); if down[j] && self.mine[j] && !self.done[j] && !now.prone && self.time[j] >= JUMP_AFTER { self.mine[j] = false; self.done[j] = true; }        // the game sees it go down now
        // held, he aims; the game's own action is a switch, so it is pressed until the aim is as the button says
        let a = k(Key::Aim); let held = now.foot && down[a] && self.mine[a]; if held && now.prone && !self.wanted { self.out.push(Cmd::Stance); }
        if held != self.wanted { self.wanted = held; self.wait = self.wait.min(0.05); } self.wait -= dt;
        if self.wait <= 0.0 { if held && !now.aiming && !now.prone || !held && self.aims && now.aiming && now.foot { self.aims = true; self.wait = 0.35; out.push(Do::Press(act::SHOULDER_CAM)); } else if !held && !now.aiming { self.aims = false; } } if held && now.aiming { self.aims = true; }
        if now.foot && down[k(Key::Grenade)] && !now.busy && !now.prone { out.push(Do::Press(act::THROW)); }
        let l = k(Key::Fist); if now.foot && now.both && down[l] && !self.mine[l] { out.push(Do::Press(act::FIRE_LEFT)); }                                // a gun in each hand: both fire
        for (key, a) in [(Key::Aim, act::FIRE_LEFT), (Key::Aim, act::THROW), (Key::Stance, act::SHOULDER_CAM), (Key::Dive, act::JUMP), (Key::Fist, act::FIRE_RIGHT), (Key::Talk, act::KICK), (Key::Menu, act::EVADE)] { if self.mine[k(key)] { out.push(Do::Rest(a)); } }
        for i in 0..N { if !down[i] { self.mine[i] = false; } }
        if now.foot && down[k(Key::Walk)] { out.push(Do::Press(act::WALK)); }
        out
    }
    pub fn fist(&self) -> bool { let i = Key::Fist as usize; self.was[i] && self.mine[i] }
}

struct State { keys: Keys, now: Now, map: usize, age: u32, crouch: bool, pressing: u8, at: Option<std::time::Instant> }
static ST: Mutex<State> = Mutex::new(State { keys: Keys { was: [false; N], time: [0.0; N], mine: [false; N], done: [false; N], out: Vec::new(), evade: false, aims: false, wait: 0.0, wanted: false }, now: Now { foot: false, low: false, prone: false, moving: false, aiming: false, both: false, busy: false, foe: false, ask: false, moves: false, edge: false, hangs: false }, map: 0, age: 99, crouch: false, pressing: 0, at: None });
/// From ops.rs, once per tick on foot: the action map, how he stands, and whether he is to stay crouched. Gives what the
/// keys have asked for since, and whether the mouse strikes.
pub fn meet(map: usize, now: Now, crouch: bool) -> (Vec<Cmd>, bool) { let mut s = ST.lock().unwrap_or_else(|p| p.into_inner()); s.map = map; s.now = now; s.crouch = crouch; s.age = 0; (std::mem::take(&mut s.keys.out), s.keys.fist()) }

/// The records of an action.
fn records(map: usize, action: usize) -> Vec<usize> {
    let (Some(b), Some(e)) = (p(map + 0x10), p(map + 0x14)) else { return vec![] }; if e < b || action >= (e - b) / 4 || (e - b) / 4 > 2000 { return vec![]; }
    let mut out = vec![]; let mut at = p(b + action * 4); while let Some(r) = at { if out.len() >= 8 || u(r + 0x10).is_none() { break; } out.push(r); at = p(r + 0x10); } out
}
fn write(r: usize, state: u32, value: u32) { if let Some(w) = u(r) { crate::iat::poke(r, w & !0x0700_0fff | state << 24 | value); if state == 1 { crate::iat::poke(r + 4, 0.0f32); } } }
fn value(r: usize) -> u32 { u(r).unwrap_or(0) & 0xfff }
/// Which way the player steers: right and ahead, -1 to 1.
pub fn steer(map: usize) -> [f32; 2] { let k = |a: usize| records(map, a).iter().map(|r| value(*r)).max().unwrap_or(0) as f32 / 4095.0; [k(0x21) - k(0x20), k(0x1e) - k(0x1f)] }
/// After the game's update. `dt`: seconds since the last one.
pub fn frame(dt: f32, front: bool, down: impl Fn(Key) -> bool) {
    let Ok(mut s) = ST.try_lock() else { return }; let s = &mut *s; s.age = s.age.saturating_add(1); if s.age > 20 { s.now = Now::default(); s.crouch = false; s.map = 0; s.keys.out.clear(); }
    let alt_tab = front && down(Key::Menu) && code(Key::Menu) == 9 && unsafe { crate::safemode::key_state(18) } < 0;
    // the mod's menu takes the keys; an aim that is up when it opens stays up, to be adjusted there
    let menu = crate::mods::ops::jc2mod_ui_open() != 0; let aims = s.keys.wanted;
    let keys = std::array::from_fn(|i| if menu { aims && KEYS[i].0 == Key::Aim } else { front && !alt_tab && down(KEYS[i].0) });
    let [side, _] = steer(s.map);
    let todo = s.keys.step(&s.now, keys, side, dt); if s.map == 0 { return; }
    let mut wanted = vec![];
    for d in todo { match d { Do::Rest(a) => for r in records(s.map, a) { if u(r).is_some_and(|w| w >> 24 & 7 != 1 || w & 0xfff != 0) { write(r, 1, 0); } }, Do::Press(a) => wanted.push(a) } }
    if s.crouch { wanted.push(act::CROUCH); }
    // the game sees each of them go down once and then stay down: its own update has just called them let go
    let mut now = 0; for (bit, a) in [act::WALK, act::CROUCH, act::EVADE, act::SHOULDER_CAM, act::THROW, act::FIRE_LEFT].into_iter().enumerate() { if wanted.contains(&a) { now |= 1 << bit; if let Some(&r) = records(s.map, a).first() { write(r, if s.pressing & 1 << bit != 0 { 3 } else { 2 }, 0xfff); } } } s.pressing = now;
}
/// Right after the game has brought its records up to date (sim.rs).
pub fn updated() {
    let dt = { let Ok(mut s) = ST.try_lock() else { return }; let t = std::time::Instant::now(); let d = s.at.map_or(0.0, |a| (t - a).as_secs_f32()); s.at = Some(t); d };
    frame(dt.min(0.1), crate::mods::aim::game_in_front(), down);
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1.0 / 60.0;
    struct T { k: Keys, now: Now, side: f32 }
    impl T {
        fn new() -> T { T { k: Keys::default(), now: Now { foot: true, moves: true, ..Now::default() }, side: 0.0 } }
        fn run(&mut self, keys: &[Key], secs: f32) -> Vec<Do> { let mut d = [false; N]; for k in keys { d[*k as usize] = true; } let mut o = vec![]; for _ in 0..(secs / DT).round() as i32 { o.extend(self.k.step(&self.now, d, self.side, DT)); } o }
        fn take(&mut self) -> Vec<Cmd> { std::mem::take(&mut self.k.out) }
        /// Taps a key; true if the action never got through.
        fn tap(&mut self, k: Key, secs: f32, a: usize) -> bool { let n = (secs / DT).round() as usize; let o = self.run(&[k], secs); let hidden = o.iter().filter(|d| **d == Do::Rest(a)).count() >= n; self.run(&[], DT * 3.0); hidden }
    }
    #[test] fn one_key_for_the_stance() {
        let mut t = T::new(); assert!(t.tap(Key::Stance, 0.1, act::SHOULDER_CAM)); assert_eq!(t.take(), [Cmd::Stance]); assert!(t.tap(Key::Stance, 0.6, act::SHOULDER_CAM)); assert_eq!(t.take(), [Cmd::Lie], "holding it lies down, once");
        t.now.moves = false; assert!(!t.tap(Key::Stance, 0.1, act::SHOULDER_CAM)); assert_eq!(t.take(), [], "movement switched off: the game keeps its key"); t.now = Now::default(); assert!(!t.tap(Key::Stance, 0.6, act::SHOULDER_CAM)); assert_eq!(t.take(), []);
    }
    #[test] fn space_dives_or_jumps() {
        let mut t = T::new(); assert!(!t.tap(Key::Dive, 0.1, act::JUMP)); assert_eq!(t.take(), [], "standing still it is the game's jump"); t.now.moving = true; assert!(t.tap(Key::Dive, 0.1, act::JUMP)); assert_eq!(t.take(), [Cmd::Dive]);
        let o = t.run(&[Key::Dive], 0.5); let n = o.iter().filter(|d| **d == Do::Rest(act::JUMP)).count(); assert!((9..=11).contains(&n), "held: hidden for {n} frames, then he jumps"); t.run(&[], 0.05); assert_eq!(t.take(), []);
        t.now.aiming = true; t.run(&[Key::Dive], 0.1); let o = t.run(&[], 0.1); assert_eq!(o.iter().filter(|d| **d == Do::Press(act::EVADE)).count(), 1); assert_eq!(t.take(), []);
        t.now = Now { prone: true, ..T::new().now }; t.side = -1.0; assert!(t.tap(Key::Dive, 0.1, act::JUMP)); t.side = 1.0; t.tap(Key::Dive, 0.1, act::JUMP); t.side = 0.0; t.tap(Key::Dive, 0.1, act::JUMP); assert_eq!(t.take(), [Cmd::Roll(true), Cmd::Roll(false), Cmd::Stance]);
    }
    #[test] fn in_the_air_everything_is_the_games() { let mut t = T::new(); t.now.foot = false; t.now.moving = true; for (k, a) in [(Key::Dive, act::JUMP), (Key::Stance, act::SHOULDER_CAM), (Key::Fist, act::FIRE_RIGHT), (Key::Talk, act::KICK)] { assert!(!t.tap(k, 0.1, a)); assert!(!t.tap(k, 0.6, a)); } assert_eq!(t.take(), []); }
    #[test] fn the_mouse_strikes_only_close_up() {
        let mut t = T::new(); assert!(!t.tap(Key::Fist, 0.2, act::FIRE_RIGHT)); t.now.foe = true; t.run(&[Key::Fist], 0.05); assert!(t.k.fist()); t.now.foe = false; assert!(t.run(&[Key::Fist], 0.2).iter().filter(|d| **d == Do::Rest(act::FIRE_RIGHT)).count() == 12, "one press never turns into shots"); assert!(t.k.fist()); t.run(&[], 0.05); assert!(!t.k.fist());
        t.now = Now { foe: true, aiming: true, ..t.now }; t.run(&[Key::Fist], 0.1); assert!(!t.k.fist(), "aiming he shoots"); t.run(&[], 0.1); t.now.foe = false; t.run(&[Key::Fist], 0.1); t.now = Now { foe: true, ..T::new().now }; assert!(!t.run(&[Key::Fist], 0.2).contains(&Do::Rest(act::FIRE_RIGHT)), "a burst is not cut off");
    }
    /// The game's side of the aim: every press switches it, seen one frame later.
    fn aim(t: &mut T, keys: &[Key], secs: f32) -> usize { let mut n = 0; for _ in 0..(secs / DT).round() as i32 { let o = t.run(keys, DT); if o.contains(&Do::Press(act::SHOULDER_CAM)) { n += 1; t.now.aiming = !t.now.aiming; } } n }
    #[test] fn holding_the_right_button_aims() {
        let mut t = T::new(); assert_eq!(aim(&mut t, &[Key::Aim], 2.0), 1); assert!(t.now.aiming); assert_eq!(aim(&mut t, &[], 2.0), 1); assert!(!t.now.aiming);
        for n in 1..12 { aim(&mut t, &[Key::Aim], n as f32 * DT); aim(&mut t, &[], 0.6); assert!(!t.now.aiming, "a tap of {n} frames ends without an aim"); }
        let o = t.run(&[Key::Aim], 0.1); assert!(o.contains(&Do::Rest(act::FIRE_LEFT)) && o.contains(&Do::Rest(act::THROW)), "no grenade by accident"); t.run(&[], 1.0);
        t.now.prone = true; aim(&mut t, &[Key::Aim], 0.5); assert!(!t.now.aiming); assert_eq!(t.take(), [Cmd::Stance], "lying he gets up first"); t.now.prone = false; aim(&mut t, &[Key::Aim], 0.5); assert!(t.now.aiming, "and then aims"); aim(&mut t, &[], 1.0); assert!(!t.now.aiming);
        t.now.aiming = true; assert_eq!(aim(&mut t, &[], 1.0), 0, "an aim that is not from this button stays"); t.now = Now { busy: true, ..T::new().now }; assert_eq!(aim(&mut t, &[Key::Aim], 1.0), 0);
        let mut t = T::new(); assert!(t.run(&[Key::Grenade], 0.1).contains(&Do::Press(act::THROW))); t.now.both = true; assert!(t.run(&[Key::Fist], 0.1).contains(&Do::Press(act::FIRE_LEFT))); t.now.foot = false; assert!(t.run(&[Key::Aim, Key::Grenade, Key::Fist], 0.5).is_empty(), "not on foot: the game's own");
    }
    #[test] fn walking_slowly() { let mut t = T::new(); assert!(t.run(&[Key::Walk], 0.1).contains(&Do::Press(act::WALK))); assert!(t.run(&[], 0.1).is_empty()); }
}

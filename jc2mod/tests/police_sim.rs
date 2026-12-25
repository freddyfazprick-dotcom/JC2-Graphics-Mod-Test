//! mods/police.rs against a small stand-in for the game: the same memory layout, with the search routine written after
//! the disassembly (0x5d5e60 and its steps 0x5e2320, 0x8539c0, 0x669f60), the heat states after 0x519390, 0x8439f0,
//! 0x61cf30 and 0x6ffad0, and what a man notices after 0x6e8140, 0x7af8b0 and 0x71f5a0. Run: rustc --edition 2021 --test tests/police_sim.rs -o sim && ./sim --test-threads=1
#![allow(dead_code)]
#[path = "../src/tactics.rs"] mod tactics;
#[path = "../src/stealth.rs"] mod stealth;
#[path = "../src/mem.rs"] mod mem;
#[path = "../src/names.rs"] mod names;
#[path = "../src/mods/player.rs"] mod player;
mod lights { #[derive(Clone, Copy, Default)] pub struct Jc2Light { pub pos: [f32; 3], pub range: f32, pub color: [f32; 3], pub intensity: f32 } pub const MAX: usize = 4; pub fn read(_: &mut [Jc2Light]) -> usize { 0 } }
#[macro_export] macro_rules! log { ($($a:tt)*) => { crate::LOG.lock().unwrap().push(format!($($a)*)) } }
static LOG: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
mod config { pub struct Config; impl Config { pub fn flag(&self, _: &str, d: bool) -> bool { d } pub fn float(&self, _: &str, d: f32) -> f32 { d } } }
mod safemode { pub static DOWN: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new()); pub unsafe fn key_state(k: i32) -> i16 { if DOWN.lock().unwrap().contains(&k) { -1 } else { 0 } } }
mod iat {
    use std::{collections::HashMap, sync::{LazyLock, Mutex}};
    pub static MEM: LazyLock<Mutex<HashMap<usize, [u8; 4096]>>> = LazyLock::new(Default::default);
    pub fn map(a: usize, n: usize) { let mut m = MEM.lock().unwrap(); for p in a >> 12..=(a + n - 1) >> 12 { m.entry(p).or_insert([0; 4096]); } }
    pub fn copy(a: usize, out: &mut [u8]) -> bool { let m = MEM.lock().unwrap(); for (i, o) in out.iter_mut().enumerate() { let Some(p) = m.get(&((a + i) >> 12)) else { return false }; *o = p[(a + i) & 4095]; } true }
    pub fn get<T: Copy>(a: usize) -> Option<T> { let mut v = core::mem::MaybeUninit::<T>::uninit(); copy(a, unsafe { core::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, core::mem::size_of::<T>()) }).then(|| unsafe { v.assume_init() }) }
    pub fn poke<T: Copy>(a: usize, v: T) -> bool {
        let b = unsafe { core::slice::from_raw_parts(&v as *const T as *const u8, core::mem::size_of::<T>()) };
        let mut m = MEM.lock().unwrap(); if !(0..b.len()).all(|i| m.contains_key(&((a + i) >> 12))) { return false; }
        for (i, x) in b.iter().enumerate() { m.get_mut(&((a + i) >> 12)).unwrap()[(a + i) & 4095] = *x; } true
    }
    pub fn readable(a: usize, n: usize) -> bool { let m = MEM.lock().unwrap(); (a >> 12..=(a + n.max(1) - 1) >> 12).all(|p| m.contains_key(&p)) }
}
mod aim { pub fn both() -> bool { false } pub fn gun() -> Option<crate::sight::Gun> { Some(crate::sight::of(&crate::sight::defaults(), 11)) } pub fn change(_: usize, _: f32) {} pub fn reset() {} pub fn game_in_front() -> bool { !crate::safemode::DOWN.lock().unwrap().is_empty() } }
#[path = "../src/actor.rs"] mod actor;
#[path = "../src/adrenaline.rs"] mod adrenaline;
#[path = "../src/base.rs"] mod base;
#[path = "../src/climb.rs"] mod climb;
#[path = "../src/cqc.rs"] mod cqc;
#[path = "../src/dice.rs"] mod dice;
#[path = "../src/events.rs"] mod events;
#[path = "../src/fame.rs"] mod fame;
#[path = "../src/gear.rs"] mod gear;
#[path = "../src/hush.rs"] mod hush;
#[path = "../src/menu.rs"] mod menu;
#[path = "../src/nemesis.rs"] mod nemesis;
#[path = "../src/places.rs"] mod places;
#[path = "../src/plants.rs"] mod plants;
#[path = "../src/save.rs"] mod save;
#[path = "../src/ui.rs"] mod ui;
#[path = "../src/controls.rs"] mod controls;
#[path = "../src/sight.rs"] mod sight;
#[path = "../src/aimtable.rs"] mod aimtable;
#[path = "../src/mods/aim.rs"] mod aimreal;
#[path = "aim_tests.rs"] mod aim_tests;
#[path = "../src/mods/moves.rs"] mod moves;
#[path = "../src/mods/ops.rs"] mod ops;
#[path = "ops_tests.rs"] mod ops_tests;
mod mods { pub(crate) use crate::{aim, moves, ops, player, police}; }
mod sim { pub static TICKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); pub fn install() -> bool { true } pub fn install_input() -> bool { true } pub fn install_camera() -> bool { true } pub fn attach() {}
    pub fn head(person: usize) -> Option<[f32; 3]> { let p: [f32; 3] = crate::iat::get(person + 0x18c)?; Some([p[0], p[1] + 1.6, p[2]]) }
    pub fn set_item(w: usize, m: &[f32; 16]) { assert!(crate::sight::sound(m)); assert!(crate::iat::poke(w + 0x54, *m)); } }
fn module_dir() -> std::path::PathBuf { let d = std::env::temp_dir().join(format!("jc2mod_test_{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); d }
/// What the game's own functions do to its memory.
mod native {
    use super::iat::{get, poke};
    pub static OWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);        // the mod's own animations are installed
    pub static NAMES: [&str; 49] = ["S_UPRIGHT_IDLE", "S_JM_JAB", "S_JM_CROSS", "S_JM_ELBOW", "S_CLOSE_COMBAT_KICK", "S_JM_GRAB", "S_JM_HOLD", "S_JM_CHOKE", "S_JM_THROW", "S_JM_SLAM", "S_HITREACT_STUMBLE_BACKWARD", "S_HITREACT_STUMBLE_FORWARD", "S_HITREACT_STUMBLE_HEAD",
        "S_HITREACT_STUMBLE_SHAKE", "S_JM_HELD", "S_JM_HELD_WALK", "S_JM_TALK", "S_JM_CHOKED", "S_JM_THROWN", "S_JM_HANDS_UP", "S_DEAD", "S_HITREACT_GET_UP_BLENDIN", "S_HITREACT_GET_UP", "S_CROUCH_WALK", "S_CROUCH_STRAFE", "S_JM_PRONE_DOWN", "S_JM_PRONE", "S_JM_CRAWL", "S_JM_PRONE_UP", "S_UPRIGHT_BASIC_NAVIGATION", "S_JM_HOLD_WALK", "S_JM_DIVE", "S_JM_ROLL_LEFT", "S_JM_ROLL_RIGHT", "S_JM_CARRY", "S_JM_CARRY_WALK", "S_JM_CARRIED", "S_CROUCH", "S_EVADE", "S_JM_VAULT", "S_JM_MOUNT", "S_JM_CLIMB", "S_JM_REACH", "S_JM_HANG", "S_JM_HANG_LEFT", "S_JM_HANG_RIGHT", "S_JM_PULL", "S_FALL", "S_LADDER_IDLE"];
    pub fn state_name(person: usize) -> &'static str { let s = crate::player::state(person).unwrap_or(0); NAMES.iter().find(|n| crate::names::hash(n) == s).copied().unwrap_or("?") }
    fn set(person: usize, id: u32) { let r = get::<u32>(person + 0x48c).unwrap() as usize; if r == 0 { return; } let m = get::<u32>(r + 0x30).unwrap() as usize; let run = get::<u32>(m + 0xc).unwrap() as usize; assert!(poke(run + 0xc, id)); }
    pub fn force(person: usize, id: u32) { if let Some(n) = NAMES.iter().find(|n| crate::names::hash(n) == id) { if n.starts_with("S_JM") && !OWN.load(std::sync::atomic::Ordering::Relaxed) { return; } set(person, id); } }
    pub fn send(person: usize, id: u32) { let h = crate::names::hash; if id == h("ACT_JM_RELEASE") { set(person, h("S_UPRIGHT_IDLE")); } if id == h("ACT_JM_RISE") { set(person, h("S_JM_PRONE_UP")); } if id == h("ACT_JM_STAND") { set(person, h("S_UPRIGHT_BASIC_NAVIGATION")); } }
    /// 0x6e0100 at its end puts the state machine back to its first state.
    pub fn teleport(person: usize, m: &[f32; 16]) { shift(person, m); set(person, crate::names::hash("S_UPRIGHT_IDLE")); }
    /// What stands in the world, for rays.
    pub static WORLD: std::sync::Mutex<Vec<([f32; 3], [f32; 3])>> = std::sync::Mutex::new(Vec::new());
    pub fn ray(from: [f32; 3], dir: [f32; 3], far: f32, _: usize) -> Option<crate::climb::Hit> { crate::climb::boxes(&WORLD.lock().unwrap(), from, dir, far) }
    pub fn shift(person: usize, m: &[f32; 16]) { assert!(m.iter().all(|v| v.is_finite())); assert!(poke(person + 0x15c, *m)); }
    pub fn put_away(person: usize) { let i = get::<u32>(person + 0x484).unwrap() as usize; if i != 0 { poke(i + 0x64, 0u32); } }
    pub fn pressed(_: usize, _: usize) -> bool { false }
    pub fn settlement_name(_: usize) -> Option<String> { Some("Pekan Test".into()) }
    pub fn known_build() -> bool { true }
}
#[path = "../src/mods/police.rs"] mod police;
use iat::{get, map, poke};
use tactics::{flat, sub, V3};

fn wu(a: usize, v: usize) { assert!(poke(a, v as u32)); }
fn wf(a: usize, v: f32) { assert!(poke(a, v)); }
fn ru(a: usize) -> usize { get::<u32>(a).unwrap() as usize }
fn rf(a: usize) -> f32 { get::<f32>(a).unwrap() }
fn wv(a: usize, v: V3) { assert!(poke(a, v)); }
fn rv(a: usize) -> V3 { get::<V3>(a).unwrap() }

struct Game { next: usize, seed: u32, men: Vec<(usize, usize, usize, usize)>, me: usize, sys: usize, ai: usize, clock: usize, world: usize, wall: bool, ms: f32, head: usize }
impl Game {
    fn new_object(&mut self, class: usize, n: usize) -> usize { let a = self.next; self.next += (n + 0x3f) & !0x1f; map(a, n); for i in (0..n).step_by(4) { wu(a + i, 0); } wu(a, class); a }
    fn rand(&mut self) -> f32 { self.seed = self.seed.wrapping_mul(214013).wrapping_add(2531011); ((self.seed >> 16) & 0x7fff) as f32 / 32768.0 }
    fn start(men: usize) -> Game {
        iat::MEM.lock().unwrap().clear(); native::WORLD.lock().unwrap().clear(); LOG.lock().unwrap().clear();
        map(0x118f000, 0x9000);
        let mut g = Game { next: 0x1000_0000, seed: 1, men: vec![], me: 0, sys: 0, ai: 0, clock: 0, world: 0, wall: false, ms: 5000.0, head: 0 };
        let person = |g: &mut Game, at: V3, faction| { let c = g.new_object(0xeb881c, 0x800); wf(c + 0xe4, 100.0); wf(c + 0xe8, 100.0); wf(c + 0x184, 1.0); wv(c + 0x18c, at); wu(c + 0x480, faction); c };
        g.me = person(&mut g, [0.0, 10.0, 0.0], 1);
        let mgr = g.new_object(0, 0x3600); wu(0x118fb24, mgr); let pl = g.new_object(1, 0x400); wu(mgr + 0x3570, pl); wu(pl + 0x48, g.me);
        // factions: 2 is hostile to 1, both ways
        let fh = g.new_object(1, 0x300); wu(0x1191064, fh); wu(fh + 0x10 + (12 + 2) * 4, 1);
        g.ai = g.new_object(1, 0x100); wu(0x118fd1c, g.ai);
        let head = g.new_object(0, 0x20); wu(head, head); wu(head + 4, head); wu(head + 8, head); wu(head + 0x10, 0x0100_0100);
        let ts = g.new_object(1, 0x20); wu(0x11900f0, ts); wu(ts + 0x10, head);
        g.head = head;
        // clock and time of day (noon)
        g.clock = g.new_object(1, 0x80); wu(0x118fd24, g.clock); wf(g.clock + 0x14, 60.0); wf(g.clock + 0x24, 1.0);
        g.world = g.new_object(1, 0x40); wu(0x1191154, g.world); wf(g.world + 0x20, 12.0);
        // the player's state machine
        let rules = g.new_object(1, 0x80); let machine = g.new_object(1, 0x20); let run = g.new_object(1, 0x20); wu(g.me + 0x48c, rules); wu(rules + 0x30, machine); wu(machine + 0xc, run);
        for (i, a) in [0x1196838, 0x119711c, 0x1196658, 0x119672c, 0x119697c, 0x1196570].into_iter().enumerate() { wu(a, 100 + i); } wu(run + 0xc, 7);
        // heat machine with its four states
        g.sys = g.new_object(0xebd720, 0x400); wu(0x1191710, g.sys); wf(g.sys + 0x14, 100.0);
        for (i, class) in [0xebdf8c, 0xebe17c, 0xebe198, 0xebe1b4].into_iter().enumerate() { let o = g.new_object(class, 0x40); wu(o + 4, g.sys + 0x84); wu(g.sys + 0x88 + i * 4, o); }
        wf(g.state(1) + 8, 2.0); wf(g.state(2) + 0xc, 1.25); wf(g.state(3) + 0x1c, 20.0); wf(g.state(3) + 0x20, 30.0);
        // one team
        let tm = g.new_object(0xebb9d4, 0x20); wu(0x1190db8, tm); let team = g.new_object(0xebb804, 0x40);
        let vec_of = |g: &mut Game, at: usize, items: &[usize]| { let v = g.new_object(0, items.len() * 8 + 8); for (i, x) in items.iter().enumerate() { wu(v + i * 8, *x); } wu(at, v); wu(at + 4, v + items.len() * 8); };
        vec_of(&mut g, tm + 8, &[team]);
        let mut agents = vec![];
        for i in 0..men {
            let at = [20.0 + 3.0 * i as f32, 10.0, -6.0]; let c = person(&mut g, at, 2);
            let a = g.new_object(0xebb4d4, 0x80); let pa = g.new_object(0xf0a328, 0x100); let planner = g.new_object(1, 0x120); let act = g.new_object(0xec515c, 0x400);
            wu(a + 0x3c, c); wu(a + 0x44, pa); wu(pa + 0x3c, planner); wu(planner + 0xa4, pa);
            let plan = g.new_object(0, 0x60); wu(plan + 0x30 + 4, act); wu(planner + 0xc4, plan); wu(planner + 0xc8, plan + 0x60);
            wu(act + 0x88, pa); for k in 0..4 { wf(act + 0xb8 + k * 20, 1.0); }
            let (s, co) = (if i % 2 == 0 { 3.4f32 } else { -3.4 }).sin_cos(); for (k, v) in [(0, co), (2, -s), (8, s), (10, co)] { wf(act + 0xb8 + k * 4, v); }
            wu(act + 0xa0, 2);
            let sense = g.new_object(0xec606c, 0x220); wf(sense + 0x40, 150.0 * 150.0); wf(sense + 0x44, 2500.0); wf(sense + 0x48, 0.3); wf(sense + 0xd8, 0.4); wf(sense + 0x4c, 144.0); wf(sense + 0x50, 400.0);
            let senses = g.new_object(1, 0x20); wu(pa + 0x40, senses); vec_of(&mut g, senses + 4, &[1, sense][1..]);
            let sys = g.new_object(0xec4664, 0x90); let var = g.new_object(0xec0d3c, 0x40); wu(sys + 0x20, var); wu(var + 0xc, g.me + 4); vec_of(&mut g, pa + 0x48, &[sys]);
            agents.push(a); g.men.push((c, act, var, sense));
        }
        vec_of(&mut g, team + 0xc, &agents);
        // a weapon in his hand
        let inv = g.new_object(0xeba66c, 0x100); wu(inv + 0x64, 1); wu(g.me + 0x484, inv);
        g
    }
    fn state(&self, i: usize) -> usize { ru(self.sys + 0x88 + i * 4) }
    fn heat(&self, state: usize, zones: usize, amount: f32) { wu(self.sys + 0x84, state); wu(self.sys + 0xc, zones); wf(self.sys + 0x30, amount); }
    /// A restricted zone at noon with `men` police who know nothing.
    fn base(men: usize) -> Game {
        let g = Game::start(men); g.heat(1, 1, 0.0);
        for (i, m) in g.men.iter().enumerate() { wu(m.0 + 0x480, 0); wu(m.2 + 0xc, 0); wu(m.1, 1); wu(m.2 + 0x24, 4); wv(m.0 + 0x18c, [200.0 + 20.0 * i as f32, 10.0, 0.0]); g.face(i, [-1.0, 0.0, 0.0]); }
        let fh = ru(0x1191064); wu(fh + 0x10 + 12 * 4, 1); g
    }
    fn face(&self, i: usize, d: V3) { wv(self.men[i].0 + 0x17c, [-d[0], -d[1], -d[2]]); }
    fn stance(&self, id: usize) { wu(ru(ru(ru(self.me + 0x48c) + 0x30) + 0xc) + 0xc, id); }
    fn at(&self, i: usize, v: V3) { wv(self.men[i].0 + 0x18c, v); }
    /// Somebody who is no soldier, in the game's set of targets.
    fn extra(&mut self, c: usize) { let n = self.new_object(self.head, 0x20); wu(n + 4, self.head); wu(n + 8, self.head); let b = self.new_object(1, 0x20); wu(b + 4, 1); let v = self.new_object(c + 4, 0x20); wu(v + 4, b); wu(v + 8, 1); wu(n + 0xc, v); wu(self.head + 4, n); }
    fn sees_me(&self, i: usize) -> bool { ru(self.men[i].2 + 0xc) == self.me + 4 && ru(self.men[i].2 + 0x24) == 0 }
    /// One frame of the men's senses, the alarm and the clock; `v`: the player's movement.
    fn live(&mut self, v: V3) {
        let dt = DT * rf(self.clock + 0x24); self.ms += dt * 1000.0; wu(self.clock + 0x44, self.ms as usize);
        let me = rv(self.me + 0x18c); let me = [me[0] + v[0] * dt, me[1] + v[1] * dt, me[2] + v[2] * dt]; wv(self.me + 0x18c, me);
        let threat = rf(self.sys + 0x30) > 0.0 || ru(self.sys + 0xc) as i32 > 0;
        let loud = ru(self.me + 0xa08) != 0 && (self.ms as usize) < ru(self.me + 0xa08) + 2000;
        for &(c, _, var, sense) in &self.men {
            if rf(c + 0xe8) <= 0.0 { wu(var + 0x24, 4); continue; }
            wf(sense + 0xd8, rf(sense + 0xd8) - dt); if rf(sense + 0xd8) > 0.0 { continue; }
            wf(sense + 0xd8, 1.0);
            let back = rv(c + 0x17c); let w = sub(me, rv(c + 0x18c)); let d2 = w[0] * w[0] + w[2] * w[2]; let len = (d2 + w[1] * w[1]).sqrt();
            let ahead = -(back[0] * w[0] + back[1] * w[1] + back[2] * w[2]) / len; let knew = ru(var + 0xc) == self.me + 4 && ru(var + 0x24) < 4;
            let ear = rf(sense + if loud { 0x50 } else { 0x4c });
            let sensed = d2 < rf(sense + 0x40) && w[1] * w[1] < rf(sense + 0x44) && (knew || ahead > rf(sense + 0x48)) || len * len < ear;
            if sensed && threat && !self.wall { wu(var + 0xc, self.me + 4); wu(var + 0x24, 0); } else if knew { wu(var + 0x24, 1); }
        }
        let seen = (0..self.men.len()).any(|i| self.sees_me(i)); assert!(poke(self.ai + 0x78, seen as u8));
        let c = self.state(3);
        match ru(self.sys + 0x84) {
            3 if seen => { wf(c + 0x10, 20.0); wf(c + 0x14, rf(c + 0x1c)); }
            3 => { for o in [0x10, 0x14] { wf(c + o, rf(c + o) - dt); } if rf(c + 0x10) <= 0.0 && rf(c + 0x14) <= 0.0 { wu(self.sys + 0x84, 2); } }
            _ if seen => { wu(self.sys + 0x84, 3); wf(self.sys + 0x30, rf(self.sys + 0x30).max(10.0)); }
            2 => { let a = (rf(self.sys + 0x30) - rf(self.state(2) + 0xc) * dt).max(0.0); wf(self.sys + 0x30, a); if a == 0.0 { wu(self.sys + 0x84, 1); } }
            _ => {}
        }
        police::frame(DT);
    }
    /// Seconds until one of them sees the player, at most `most`.
    fn until_seen(&mut self, v: V3, most: f32) -> Option<f32> { for i in 0..(most / DT) as usize { if (0..self.men.len()).any(|k| self.sees_me(k)) { return Some(i as f32 * DT); } self.live(v); } None }
    fn info(&self) -> police::Jc2Heat { let mut h = police::Jc2Heat::default(); assert_eq!(unsafe { police::jc2mod_get_heat(&mut h, 124) }, 124); h }
    fn people(&self) -> Vec<police::Jc2Contact> { let mut l = [police::Jc2Contact::default(); 96]; let n = unsafe { police::jc2mod_get_contacts(l.as_mut_ptr(), 96) }; l[..n as usize].to_vec() }
    fn sees(&self, yes: bool) { assert!(poke(self.ai + 0x78, yes as u8)); for m in &self.men { wu(m.2 + 0x24, if yes { 0 } else { 1 }); } }
    /// One tick of the men: the game's own search.
    fn men(&mut self, dt: f32) {
        for i in 0..self.men.len() {
            let (c, a, _, _) = self.men[i];
            wv(a + 0x240, rv(self.me + 0x18c));                                             // 0x6c77e0: the real position
            match ru(a + 0xa0) {
                2 => { let r = 4.0 + 16.0 * self.rand(); wv(a + 0xf8, [(self.rand() * 2.0 - 1.0) * r, 0.0, (self.rand() * 2.0 - 1.0) * r]); wu(a + 0xa0, 3); }
                3 => {
                    let (o, m) = (rv(a + 0xf8), get::<[f32; 16]>(a + 0xb8).unwrap()); let mut v = [0.0; 3];
                    for k in 0..3 { v[k] = (o[0] * m[k] + o[1] * m[4 + k] + o[2] * m[8 + k] + m[12 + k]) * 0.8; }
                    wv(a + 0xf8, v); let t = rv(a + 0x240); wv(a + 0x24c, [v[0] + t[0], v[1] + t[1], v[2] + t[2]]); wu(a + 0x9c, ru(a + 0x9c) + 1); wu(a + 0xa0, 6);
                }
                6 => {
                    let (at, to) = (rv(c + 0x18c), rv(a + 0x24c)); let w = sub(to, at); let d = flat(w); let step = 3.0 * dt;
                    if d < 1.0 { wu(a + 0xa0, if ru(a + 0x9c) < 10 { 2 } else { 8 }); } else { wv(c + 0x18c, [at[0] + w[0] / d * step.min(d), at[1] + w[1] / d * step.min(d), at[2] + w[2] / d * step.min(d)]); }
                }
                _ => {}
            }
        }
    }
}
const DT: f32 = 1.0 / 60.0;
/// A chase along +x, seen for 5 s, then the player hides 180 m to the side. Returns, over the search, each spot the men were sent to.
fn chase(tactics: bool) -> (Game, Vec<V3>) {
    let mut g = Game::start(6); police::start_for_test(tactics, false);
    g.heat(3, 0, 80.0); g.sees(true);
    for i in 0..300 { wv(g.me + 0x18c, [i as f32 * 0.1, 10.0, 0.0]); police::frame(DT); }
    let last = rv(g.me + 0x18c); g.sees(false);
    for _ in 0..12 { police::frame(DT); }                                                   // the men are read eight times a second
    wv(g.me + 0x18c, [0.0, 10.0, 180.0]);
    for _ in 0..120 { police::frame(DT); }
    g.heat(2, 0, 80.0); let mut spots = vec![];
    for _ in 0..60 * 60 {
        let was: Vec<usize> = g.men.iter().map(|m| ru(m.1 + 0xa0)).collect();
        g.men(DT); police::frame(DT);
        for (m, w) in g.men.iter().zip(was) { if w == 3 && ru(m.1 + 0xa0) == 6 { spots.push(sub(rv(m.1 + 0x24c), last)); } }
    }
    (g, spots)
}

#[test] fn the_search_starts_from_what_they_saw() {
    let (_, own) = chase(false); let near_player = own.iter().filter(|s| (s[2] - 180.0).abs() < 30.0).count();
    assert_eq!(near_player, own.len(), "the stand-in should cheat like the game does");
    let (g, spots) = chase(true); let far = spots.iter().map(|s| flat(*s)).fold(0.0, f32::max);
    assert!(spots.len() > 20, "{} spots", spots.len()); assert!(far < 160.0, "{far}");
    assert_eq!(spots.iter().filter(|s| flat(sub(**s, [-29.9, 0.0, 180.0])) < 20.0).count(), 0, "nobody knows where he is");
    // they cover the ground: count the 15 m squares visited by the men
    let cells = |v: &[V3]| v.iter().map(|s| ((s[0] / 15.0).floor() as i32, (s[2] / 15.0).floor() as i32)).collect::<std::collections::HashSet<_>>().len();
    assert!(cells(&spots) > 15, "{} squares", cells(&spots));
    assert!(g.men.iter().all(|m| ru(m.1 + 0xa0) != 8), "nobody gives up while the search lasts");
    println!("spots {} squares {} (game's own: {} spots, {} squares), farthest {far:.0} m", spots.len(), cells(&spots), own.len(), cells(&own));
    for l in LOG.lock().unwrap().iter() { println!("  {l}"); }
}
#[test] fn heat_and_senses_follow_the_alarm() {
    let (g, _) = chase(true); let sense = g.men[0].3;
    let mut h = police::Jc2Heat::default(); assert_eq!(unsafe { police::jc2mod_get_heat(&mut h, 92) }, 92);
    assert_eq!((h.mode, h.stars, h.seeing, h.version), (2, 4, 0, 3)); assert_eq!(h.searching, 6);
    assert!((rf(sense + 0x40).sqrt() - 150.0 * tactics::sight(tactics::Phase::Search, 1.0, false)).abs() < 0.5 || (rf(sense + 0x40).sqrt() - 157.5).abs() < 0.5, "{}", rf(sense + 0x40).sqrt());
    let drain = rf(g.state(2) + 0xc); assert!(drain > 1.25 && drain < 5.0, "outside the area: {drain}");
    wv(g.me + 0x18c, [30.0, 10.0, 0.0]); for _ in 0..30 { police::frame(DT); } assert!(rf(g.state(2) + 0xc) < 1.25, "inside the area");
    // lost: the police stay alert, and the undetected state is held open
    g.heat(1, 0, 0.0); wf(g.state(1) + 8, 0.5); for _ in 0..30 { police::frame(DT); }
    unsafe { police::jc2mod_get_heat(&mut h, 92) }; assert_eq!((h.mode, h.stars), (3, 4)); assert_eq!(rf(g.state(1) + 8), 2.0);
    // seen again: the old heat is back, once
    g.heat(3, 0, 5.0); g.sees(true); police::frame(DT); assert_eq!(rf(g.sys + 0x30), 56.0); wf(g.sys + 0x30, 57.0); police::frame(DT); assert_eq!(rf(g.sys + 0x30), 57.0);
    // switched off: the game's own values are back; and on again
    let before = [sense + 0x40, sense + 0x4c, g.state(3) + 0x1c]; assert!(before.iter().any(|&a| ![22500.0, 144.0, 20.0].contains(&rf(a))));
    police::toggle_tactics(); police::frame(DT); assert_eq!([rf(before[0]), rf(before[1]), rf(before[2]), rf(g.state(3) + 0x20), rf(g.state(2) + 0xc)], [22500.0, 144.0, 20.0, 30.0, 1.25]);
    police::toggle_tactics();
    // far away: everything as the game had it, except the calm eyes
    g.heat(0, 0, 0.0); g.sees(false); for _ in 0..30 { police::frame(DT); } wv(g.me + 0x18c, [900.0, 10.0, 0.0]); for _ in 0..30 { police::frame(DT); }
    unsafe { police::jc2mod_get_heat(&mut h, 92) }; assert_eq!((h.mode, h.stars), (0, 0));
}
#[test] fn an_advance_is_split_and_a_removed_man_is_skipped() {
    let g = Game::start(6); police::start_for_test(true, false); g.heat(3, 0, 60.0); g.sees(true);
    for m in &g.men { wu(m.1, 0xec192c); wf(m.1 + 0x9c, 0.1); }
    for _ in 0..30 { police::frame(DT); }
    let c: Vec<f32> = g.men.iter().map(|m| rf(m.1 + 0x9c)).collect(); assert_eq!(c.iter().filter(|&&v| v < 0.1).count(), 3, "{c:?}"); assert!(c.iter().any(|&v| v > 0.5));
    // the game frees things in the middle of it all
    for (i, m) in g.men.iter().enumerate() { match i { 0 => { iat::MEM.lock().unwrap().remove(&(m.1 >> 12)); } 1 => wu(m.0, 0), 2 => wu(m.1, 0xdead), 3 => wu(m.2, 0), _ => {} } }
    for _ in 0..60 { police::frame(DT); }
    let mut list = [police::Jc2Contact::default(); 96]; let n = unsafe { police::jc2mod_get_contacts(list.as_mut_ptr(), 96) }; assert!((3..=5).contains(&n), "{n}");
    wu(0x118fb24, 0); police::frame(DT); let mut h = police::Jc2Heat::default(); unsafe { police::jc2mod_get_heat(&mut h, 92) }; assert_eq!(h.valid, 0);
}

const STAND: usize = 7; const CROUCH: usize = 100;
#[test] fn stars_come_from_the_amount_and_not_from_the_zones() {
    let g = Game::start(2); police::start_for_test(true, true); g.sees(true);
    for (zones, amount, stars) in [(0, 15.0, 1), (0, 55.0, 3), (3, 15.0, 1), (0, 100.0, 6)] { g.heat(3, zones, amount); police::frame(DT); let h = g.info(); assert_eq!((h.stars, h.zone), (stars, zones as u32), "{amount}"); }
}
#[test] fn sneaking_up_from_behind_works_and_running_does_not() {
    let go = |stealth: bool, stance: usize, speed: f32| { let mut g = Game::base(1); police::start_for_test(true, stealth); g.at(0, [30.0, 10.0, 0.0]); g.face(0, [1.0, 0.0, 0.0]); g.stance(stance); for _ in 0..30 { g.live([0.0; 3]); }
        let t = g.until_seen([speed, 0.0, 0.0], 28.0 / speed); (t, 30.0 - rv(g.me + 0x18c)[0], g) };
    assert!(go(false, CROUCH, 2.0).0.is_some(), "the game's own man hears you at 12 m");
    let (t, left, g) = go(true, CROUCH, 2.0); assert_eq!(t, None); assert!(left < 2.5, "{left}"); assert_eq!(g.info().mode, 0);
    let (_, _, g) = go(true, STAND, 6.0); assert!(g.people()[0].notice > 0.5, "he hears steps: {}", g.people()[0].notice);
}
#[test] fn noticing_takes_time_in_the_open() {
    let see = |stance: usize, d: f32, hour: f32| { let mut g = Game::base(1); police::start_for_test(true, true); wf(g.world + 0x20, hour); g.at(0, [d, 10.0, 0.0]); g.stance(stance); g.until_seen([0.0; 3], 30.0) };
    let (near, far, low, night) = (see(STAND, 10.0, 12.0).unwrap(), see(STAND, 50.0, 12.0).unwrap(), see(CROUCH, 50.0, 12.0), see(CROUCH, 50.0, 0.0));
    println!("standing 10 m {near:.1} s, 50 m {far:.1} s; crouched 50 m {low:?}, at night {night:?}");
    assert!((0.3..1.2).contains(&near), "{near}"); assert!(far > near + 0.7, "{far}"); assert!(low.is_none_or(|l| l > far)); assert_eq!(night, None);
}
#[test] fn empty_hands_at_the_gate_earn_a_warning_first() {
    let mut g = Game::base(1); police::start_for_test(true, true); g.at(0, [15.0, 10.0, 0.0]); wu(ru(g.me + 0x484) + 0x64, 0); let mut told = false; let mut t = 0.0;
    loop { g.live([0.0; 3]); t += DT; let r = police::report().unwrap(); told |= r.gate == stealth::Warning::Told; if r.gate == stealth::Warning::Over { break; } assert!(!g.sees_me(0) && t < 60.0, "{t}"); }
    assert!(told && t > 12.0, "{t}"); assert!(g.until_seen([0.0; 3], 3.0).is_some());
    let mut g = Game::base(1); police::start_for_test(true, true); g.at(0, [15.0, 10.0, 0.0]); wu(ru(g.me + 0x484) + 0x64, 0); assert_eq!(g.until_seen([0.0; 3], 6.0), None); wu(ru(g.me + 0x484) + 0x64, 1); assert!(g.until_seen([0.0; 3], 3.0).is_some(), "a drawn gun ends it");
}
#[test] fn the_unconscious_see_nothing_and_are_found() {
    let mut g = Game::base(2); police::start_for_test(true, true); g.at(0, [10.0, 10.0, 0.0]); g.at(1, [200.0, 10.0, 0.0]); g.face(1, [1.0, 0.0, 0.0]);
    let out = police::Orders { asleep: vec![g.men[0].0], recognised: 1.0, hunted: 1.0, ..police::Orders::default() }; police::order(out);
    assert_eq!(g.until_seen([0.0; 3], 8.0), None); assert!(!g.people().iter().any(|c| c.id == g.men[0].0 as u32)); assert!(police::report().unwrap().found.is_empty());
    g.at(1, [18.0, 10.0, 0.0]); g.face(1, [-1.0, 0.0, 0.0]); g.stance(CROUCH); let mut found = vec![]; for _ in 0..30 { g.live([0.0; 3]); found.extend(police::report().unwrap().found); } assert_eq!(found, [g.men[0].0]); assert_ne!(g.info().mode, 0);
    police::order(police::Orders { recognised: 1.0, hunted: 1.0, ..police::Orders::default() });
}
#[test] fn a_wall_hides_you_until_you_step_out() {
    let mut g = Game::base(1); police::start_for_test(true, true); g.at(0, [12.0, 10.0, 0.0]); g.wall = true;
    assert_eq!(g.until_seen([0.0; 3], 30.0), None); assert!(g.people()[0].notice < 0.5); g.wall = false; let t = g.until_seen([0.0; 3], 10.0).unwrap(); assert!(t < 3.5, "{t}");
}
#[test] fn a_shot_is_heard_and_a_hit_felt() {
    let mut g = Game::base(2); police::start_for_test(true, true); g.at(0, [15.0, 10.0, 0.0]); g.at(1, [90.0, 10.0, 0.0]); for i in 0..2 { g.face(i, [1.0, 0.0, 0.0]); } g.stance(CROUCH);
    assert_eq!(g.until_seen([0.0; 3], 5.0), None); wu(g.me + 0xa08, g.ms as usize); assert!(g.until_seen([0.0; 3], 3.0).is_some()); assert!(!g.sees_me(1));
    for _ in 0..30 { g.live([0.0; 3]); } assert_eq!(rf(g.clock + 0x24), 1.0, "no slow motion after a shot");
    let mut g = Game::base(1); police::start_for_test(true, true); g.at(0, [40.0, 10.0, 0.0]); g.face(0, [1.0, 0.0, 0.0]); g.stance(CROUCH); assert_eq!(g.until_seen([0.0; 3], 3.0), None);
    wf(g.men[0].0 + 0xe8, 60.0); for _ in 0..12 { g.live([0.0; 3]); } assert!(rf(g.men[0].3 + 0x40) > 40.0 * 40.0, "he looks round");
}
#[test] fn silencing_the_only_witness_stops_the_alarm() {
    let run = |others_know: bool, kill: bool| {
        let mut g = Game::base(2); police::start_for_test(true, true); g.at(0, [15.0, 10.0, 0.0]); g.at(1, [300.0, 10.0, 0.0]);
        g.until_seen([0.0; 3], 10.0).unwrap(); g.live([0.0; 3]); assert_eq!(g.info().mode, 1); let mut slow = rf(g.clock + 0x24);
        for _ in 0..12 { g.live([0.0; 3]); slow = slow.min(rf(g.clock + 0x24)); } assert!(slow < 0.3 && g.info().reflex > 0.8, "{slow}");
        assert!(g.people().iter().any(|c| c.flags & police::F_SPOTTER != 0));
        if others_know { wu(g.men[1].2 + 0xc, g.me + 4); wu(g.men[1].2 + 0x24, 1); for _ in 0..12 { g.live([0.0; 3]); } }
        if kill { wf(g.men[0].0 + 0xe8, 0.0); } let mut last = slow;
        for i in 0..240 { g.live([0.0; 3]); let v = rf(g.clock + 0x24); assert!((0.27..=1.0).contains(&v)); if i > 20 { assert!(v >= last - 1e-6); } last = v; }
        assert_eq!(last, 1.0); (g.info().mode, ru(g.sys + 0x84), rf(g.sys + 0x30))
    };
    assert_eq!(run(false, true), (0, 1, 0.0)); assert_eq!(run(true, true).0, 1); assert_eq!(run(false, false).0, 1);
}
#[test] fn the_time_never_stays_slow() {
    let start = || { let mut g = Game::base(1); police::start_for_test(true, true); g.at(0, [15.0, 10.0, 0.0]); g.until_seen([0.0; 3], 10.0).unwrap(); for _ in 0..3 { g.live([0.0; 3]); } assert!(rf(g.clock + 0x24) < 0.3); g };
    let g = start(); wu(0x118fb24, 0); for _ in 0..60 { police::frame(DT); } assert_eq!(rf(g.clock + 0x24), 1.0);           // a loading screen
    let g = start(); police::toggle_stealth(); for _ in 0..200 { police::frame(DT); } assert_eq!(rf(g.clock + 0x24), 1.0); police::toggle_stealth();
    let g = start(); wf(g.clock + 0x24, 0.1); for _ in 0..200 { police::frame(DT); } assert_eq!(rf(g.clock + 0x24), 0.1);   // the game over writes its own
}
#[test] fn everyone_gets_his_own_eyes_back() {
    let own = |g: &Game, i: usize| [0x40, 0x4c, 0x50].map(|o| rf(g.men[i].3 + o)) == [22500.0, 144.0, 400.0];
    let mut g = Game::base(2); police::start_for_test(true, true); for i in 0..2 { g.face(i, [1.0, 0.0, 0.0]); } for _ in 0..30 { g.live([0.0; 3]); }
    assert_eq!(rf(g.men[0].3 + 0x40), 1.0); assert_eq!(g.people().len(), 2);
    for _ in 0..4 { g.at(0, [900.0, 10.0, 0.0]); for _ in 0..30 { g.live([0.0; 3]); } assert!(own(&g, 0), "out of range"); g.at(0, [200.0, 10.0, 0.0]); for _ in 0..30 { g.live([0.0; 3]); } }
    // with a gang near, he has other enemies than you
    let gang = g.men[1].0; wu(gang + 0x480, 5); wu(ru(0x1191064) + 0x10 + 5 * 4, 1); for _ in 0..30 { g.live([0.0; 3]); } assert!(rf(g.men[0].3 + 0x40) > 100.0 * 100.0);
    wu(gang + 0x480, 0); for _ in 0..30 { g.live([0.0; 3]); } assert_eq!(rf(g.men[0].3 + 0x40), 1.0);
    police::toggle_stealth(); for _ in 0..30 { g.live([0.0; 3]); } assert!((rf(g.men[0].3 + 0x40).sqrt() - 105.0).abs() < 0.1, "the tactics' own scale");
    police::toggle_tactics(); police::frame(DT); assert!(own(&g, 0) && own(&g, 1)); police::toggle_tactics(); police::toggle_stealth();
    for _ in 0..30 { g.live([0.0; 3]); } wu(0x118fb24, 0); police::frame(DT); assert!(own(&g, 0) && own(&g, 1), "no player");
}
#[test] fn a_body_puts_them_on_guard() {
    let mut g = Game::base(2); police::start_for_test(true, true); g.at(0, [60.0, 10.0, 0.0]); g.at(1, [70.0, 10.0, 0.0]); g.face(1, [1.0, 0.0, 0.0]); wf(g.men[0].0 + 0xe8, 0.0);
    for _ in 0..60 { g.live([0.0; 3]); } assert_eq!(g.info().mode, 0); g.face(1, [-1.0, 0.0, 0.0]); g.stance(CROUCH); for _ in 0..12 { g.live([0.0; 3]); }
    assert_eq!(g.info().mode, 3); assert_eq!(rf(g.sys + 0x30), 0.0); for _ in 0..61 * 60 { wv(g.men[1].0 + 0x17c, [-1.0, 0.0, 0.0]); g.live([0.0; 3]); } assert_eq!(g.info().mode, 0, "once per body");
}

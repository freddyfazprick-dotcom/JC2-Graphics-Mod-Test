//! mods/police.rs against a small stand-in for the game: the same memory layout, with the search routine written after
//! the disassembly (0x5d5e60 and its steps 0x5e2320, 0x8539c0, 0x669f60), the heat states after 0x519390, 0x61cf30 and
//! 0x6ffad0. Run: rustc --edition 2021 --test tests/police_sim.rs -o sim && ./sim --test-threads=1
#![allow(dead_code)]
#[path = "../src/tactics.rs"] mod tactics;
#[macro_export] macro_rules! log { ($($a:tt)*) => { crate::LOG.lock().unwrap().push(format!($($a)*)) } }
static LOG: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
mod config { pub struct Config; impl Config { pub fn flag(&self, _: &str, d: bool) -> bool { d } pub fn float(&self, _: &str, d: f32) -> f32 { d } } }
mod safemode { pub unsafe fn key_state(_: i32) -> i16 { 0 } }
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
    pub fn readable(_: usize, _: usize) -> bool { false }
}
mod aim { pub fn game_in_front() -> bool { false } }
#[path = "../src/mods/police.rs"] mod police;
use iat::{get, map, poke};
use tactics::{flat, sub, V3};

fn wu(a: usize, v: usize) { assert!(poke(a, v as u32)); }
fn wf(a: usize, v: f32) { assert!(poke(a, v)); }
fn ru(a: usize) -> usize { get::<u32>(a).unwrap() as usize }
fn rf(a: usize) -> f32 { get::<f32>(a).unwrap() }
fn wv(a: usize, v: V3) { assert!(poke(a, v)); }
fn rv(a: usize) -> V3 { get::<V3>(a).unwrap() }

struct Game { next: usize, seed: u32, men: Vec<(usize, usize, usize, usize)>, me: usize, sys: usize, ai: usize, vehicle: usize }
impl Game {
    fn new_object(&mut self, class: usize, n: usize) -> usize { let a = self.next; self.next += (n + 0x3f) & !0x1f; map(a, n); for i in (0..n).step_by(4) { wu(a + i, 0); } wu(a, class); a }
    fn rand(&mut self) -> f32 { self.seed = self.seed.wrapping_mul(214013).wrapping_add(2531011); ((self.seed >> 16) & 0x7fff) as f32 / 32768.0 }
    fn start(men: usize) -> Game {
        iat::MEM.lock().unwrap().clear(); LOG.lock().unwrap().clear();
        map(0x118f000, 0x3000);
        let mut g = Game { next: 0x1000_0000, seed: 1, men: vec![], me: 0, sys: 0, ai: 0, vehicle: 0 };
        let person = |g: &mut Game, at: V3, faction| { let c = g.new_object(0xeb881c, 0x800); wf(c + 0xe4, 100.0); wf(c + 0xe8, 100.0); wf(c + 0x184, 1.0); wv(c + 0x18c, at); wu(c + 0x480, faction); c };
        g.me = person(&mut g, [0.0, 10.0, 0.0], 1);
        let mgr = g.new_object(0, 0x3600); wu(0x118fb24, mgr); let pl = g.new_object(1, 0x400); wu(mgr + 0x3570, pl); wu(pl + 0x48, g.me);
        // factions: 2 is hostile to 1, both ways
        let fh = g.new_object(1, 0x300); wu(0x1191064, fh); wu(fh + 0x10 + (12 + 2) * 4, 1);
        g.ai = g.new_object(1, 0x100); wu(0x118fd1c, g.ai);
        let head = g.new_object(0, 0x20); wu(head, head); wu(head + 4, head); wu(head + 8, head); wu(head + 0x10, 0x0100_0100);
        let ts = g.new_object(1, 0x20); wu(0x11900f0, ts); wu(ts + 0x10, head);
        // heat machine with its four states
        g.sys = g.new_object(0xebd720, 0x400); wu(0x1191710, g.sys); wu(g.sys + 0xc, 0); wf(g.sys + 0x14, 100.0);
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
            let sense = g.new_object(0xec606c, 0x220); wf(sense + 0x40, 150.0 * 150.0); wf(sense + 0x4c, 144.0); wf(sense + 0x50, 400.0);
            let senses = g.new_object(1, 0x20); wu(pa + 0x40, senses); vec_of(&mut g, senses + 4, &[1, sense][1..]);
            let sys = g.new_object(0xec4664, 0x90); let var = g.new_object(0xec0d3c, 0x40); wu(sys + 0x20, var); wu(var + 0xc, g.me + 4); vec_of(&mut g, pa + 0x48, &[sys]);
            agents.push(a); g.men.push((c, act, var, sense));
        }
        vec_of(&mut g, team + 0xc, &agents);
        g
    }
    fn state(&self, i: usize) -> usize { ru(self.sys + 0x88 + i * 4) }
    fn heat(&self, state: usize, level: usize, amount: f32) { wu(self.sys + 0x84, state); wu(self.sys + 0xc, level); wf(self.sys + 0x30, amount); }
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
    let mut g = Game::start(6); police::start_for_test(tactics);
    g.heat(3, 4, 80.0); g.sees(true);
    for i in 0..300 { wv(g.me + 0x18c, [i as f32 * 0.1, 10.0, 0.0]); police::frame(DT); }
    let last = rv(g.me + 0x18c); g.sees(false);
    for _ in 0..12 { police::frame(DT); }                                                   // the men are read eight times a second
    wv(g.me + 0x18c, [0.0, 10.0, 180.0]);
    for _ in 0..120 { police::frame(DT); }
    g.heat(2, 4, 80.0); let mut spots = vec![];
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
    assert_eq!((h.mode, h.stars, h.seeing, h.version), (2, 4, 0, 2)); assert_eq!(h.searching, 6);
    assert!((rf(sense + 0x40).sqrt() - 150.0 * tactics::sight(tactics::Phase::Search, 1.0, false)).abs() < 0.5 || (rf(sense + 0x40).sqrt() - 157.5).abs() < 0.5, "{}", rf(sense + 0x40).sqrt());
    let drain = rf(g.state(2) + 0xc); assert!(drain > 1.25 && drain < 5.0, "outside the area: {drain}");
    wv(g.me + 0x18c, [30.0, 10.0, 0.0]); for _ in 0..30 { police::frame(DT); } assert!(rf(g.state(2) + 0xc) < 1.25, "inside the area");
    // lost: the police stay alert, and the undetected state is held open
    g.heat(1, 0, 0.0); wf(g.state(1) + 8, 0.5); for _ in 0..30 { police::frame(DT); }
    unsafe { police::jc2mod_get_heat(&mut h, 92) }; assert_eq!((h.mode, h.stars), (3, 4)); assert_eq!(rf(g.state(1) + 8), 2.0);
    // seen again: the old heat is back, once
    g.heat(3, 1, 5.0); g.sees(true); police::frame(DT); assert_eq!(rf(g.sys + 0x30), 56.0); wf(g.sys + 0x30, 57.0); police::frame(DT); assert_eq!(rf(g.sys + 0x30), 57.0);
    // switched off: the game's own values are back; and on again
    let before = [sense + 0x40, sense + 0x4c, g.state(3) + 0x1c]; assert!(before.iter().any(|&a| ![22500.0, 144.0, 20.0].contains(&rf(a))));
    police::toggle_tactics(); police::frame(DT); assert_eq!([rf(before[0]), rf(before[1]), rf(before[2]), rf(g.state(3) + 0x20), rf(g.state(2) + 0xc)], [22500.0, 144.0, 20.0, 30.0, 1.25]);
    police::toggle_tactics();
    // far away: everything as the game had it, except the calm eyes
    g.heat(0, 0, 0.0); g.sees(false); for _ in 0..30 { police::frame(DT); } wv(g.me + 0x18c, [900.0, 10.0, 0.0]); for _ in 0..30 { police::frame(DT); }
    unsafe { police::jc2mod_get_heat(&mut h, 92) }; assert_eq!((h.mode, h.stars), (0, 0));
}
#[test] fn an_advance_is_split_and_a_removed_man_is_skipped() {
    let g = Game::start(6); police::start_for_test(true); g.heat(3, 3, 60.0); g.sees(true);
    for m in &g.men { wu(m.1, 0xec192c); wf(m.1 + 0x9c, 0.1); }
    for _ in 0..30 { police::frame(DT); }
    let c: Vec<f32> = g.men.iter().map(|m| rf(m.1 + 0x9c)).collect(); assert_eq!(c.iter().filter(|&&v| v < 0.1).count(), 3, "{c:?}"); assert!(c.iter().any(|&v| v > 0.5));
    // the game frees things in the middle of it all
    for (i, m) in g.men.iter().enumerate() { match i { 0 => { iat::MEM.lock().unwrap().remove(&(m.1 >> 12)); } 1 => wu(m.0, 0), 2 => wu(m.1, 0xdead), 3 => wu(m.2, 0), _ => {} } }
    for _ in 0..60 { police::frame(DT); }
    let mut list = [police::Jc2Contact::default(); 96]; let n = unsafe { police::jc2mod_get_contacts(list.as_mut_ptr(), 96) }; assert!((3..=5).contains(&n), "{n}");
    wu(0x118fb24, 0); police::frame(DT); let mut h = police::Jc2Heat::default(); unsafe { police::jc2mod_get_heat(&mut h, 92) }; assert_eq!(h.valid, 0);
}

//! mods/ops.rs as a whole: a guard is taken from behind, talks, sleeps, is sent home; a death makes a nemesis; a base
//! falls; the menu is walked through. The game is the stand-in of police_sim.rs.
use super::*;
use crate::native::state_name;
use std::sync::atomic::Ordering;

const X: i32 = 88; const Q: i32 = 81; const E: i32 = 69; const Z: i32 = 90; const C: i32 = 67; const SPACE: i32 = 32; const LMB: i32 = 1; const H: i32 = 72; const MENU: i32 = 45;
fn keys(k: &[i32]) { *safemode::DOWN.lock().unwrap() = k.iter().copied().chain([255]).collect(); }                  // 255: anything, so that the window counts as in front
fn machine(g: &mut Game, who: usize) { let rules = g.new_object(1, 0x80); let m = g.new_object(1, 0x20); let run = g.new_object(1, 0x20); wu(who + 0x48c, rules); wu(rules + 0x30, m); wu(m + 0xc, run); wu(run + 0xc, names::hash("S_UPRIGHT_IDLE") as usize); }
fn icon(g: &mut Game, class: usize, kind: usize, id: usize, at: V3) -> usize { let t = g.new_object(1, 0x20); let i = g.new_object(class, 0x80); wu(i + 8, t); wv(i + 0x10, at); wu(i + 0x1c, id); wu(i + 0x24, kind); wu(i + 0x54, 0); i }
/// `men` guards on their post, Rico 0.9 m behind the first, two bases and a crate on the map.
fn start(men: usize) -> (Game, Vec<usize>) {
    let mut g = Game::base(men); native::OWN.store(true, Ordering::Relaxed); police::start_for_test(true, true); ops::start_for_test(); keys(&[]);
    for i in 0..men { let c = g.men[i].0; machine(&mut g, c); let inv = g.new_object(0xeba66c, 0x100); wu(inv + 0x64, 1); wu(c + 0x484, inv); wu(c + 0x480, 0); }
    let me = g.me; machine(&mut g, me); g.at(0, [0.0, 10.0, -0.9]); g.face(0, [0.0, 0.0, -1.0]);
    let table = g.new_object(1, 0x40); wu(0x1190498, table); wu(table + 0x14, 1); let rows = g.new_object(1, 0x40); wu(table + 0x18, rows);
    let icons = vec![icon(&mut g, 0xeb9064, 24, 11, [400.0, 10.0, 0.0]), icon(&mut g, 0xeb9064, 25, 12, [40.0, 10.0, 0.0]), icon(&mut g, 0xeb8dd8, 9, 13, [90.0, 10.0, 0.0]), icon(&mut g, 0xeb9088, 32, 14, [900.0, 10.0, 0.0])];
    let h = g.new_object(1, 0x80); wu(0x1190c6c, h); let v = g.new_object(1, 0x40); for (i, x) in icons.iter().enumerate() { wu(v + i * 4, *x); } wu(h + 0x28, v); wu(h + 0x2c, v + icons.len() * 4);
    (g, icons)
}
fn run(g: &mut Game, s: f32) { for _ in 0..(s / DT) as usize { g.live([0.0; 3]); if rf(g.me + 0xe8) >= 0.0 { ops::tick(g.me, 0); } ops::frame(DT); } }
/// Writes what is on the screen for JC2FX's overlay_test, if JC2MOD_UI_OUT names a folder.
fn picture(name: &str) { if let Ok(d) = std::env::var("JC2MOD_UI_OUT") { let l = ops::shown(); let b = unsafe { std::slice::from_raw_parts(l.as_ptr() as *const u8, l.len() * 156) }; std::fs::write(format!("{d}/{name}.ui"), b).unwrap(); } }
fn press(g: &mut Game, k: i32) { keys(&[k]); run(g, 0.1); keys(&[]); run(g, 0.05); }

#[test] fn taken_from_behind_questioned_and_sent_home() {
    let (mut g, _) = start(3); run(&mut g, 0.4); let man = g.men[0].0; assert_eq!(state_name(man), "S_UPRIGHT_IDLE");
    assert!(ops::shown().iter().any(|d| d.kind == ui::LABEL && String::from_utf8_lossy(&d.text).contains("grab")), "the hint");
    keys(&[X]); run(&mut g, 0.4); keys(&[]); run(&mut g, 0.6);
    assert_eq!(ops::with(|o| o.holds()), Some(man as u32)); assert_eq!((state_name(g.me), state_name(man)), ("S_JM_HOLD", "S_JM_HELD")); assert_eq!(ru(ru(man + 0x484) + 0x64), 0, "his gun is gone");
    assert!((flat(sub(rv(man + 0x18c), rv(g.me + 0x18c))) - cqc::HELD_AT).abs() < 0.05, "in his arms"); assert!(!g.sees_me(1), "nobody saw it");
    press(&mut g, Q); assert_eq!(state_name(man), "S_JM_TALK"); run(&mut g, 1.8); let told = ops::with(|o| o.told()); assert!(!told.is_empty()); assert_eq!(state_name(man), "S_JM_HELD"); println!("he said: {told}"); picture("hold");
    keys(&[X]); run(&mut g, 0.5); keys(&[]); assert_eq!((state_name(g.me), state_name(man)), ("S_JM_CHOKE", "S_JM_CHOKED")); run(&mut g, 2.6);
    assert_eq!((state_name(g.me), state_name(man)), ("S_UPRIGHT_IDLE", "S_DEAD")); assert!(rf(man + 0xe8) > 0.0, "asleep, not dead"); assert_eq!(ops::with(|o| (o.down(), o.fame.points > 0.0)), (1, true));
    // no Mother Base yet: nothing happens; with one he goes there
    keys(&[E]); run(&mut g, 3.0); keys(&[]); run(&mut g, 0.1); assert_eq!(ops::with(|o| o.down()), 1);
    ops::with(|o| { o.choose(menu::Act::Found(14, 1)); assert_eq!(o.base.staff.len(), 0); });
    keys(&[E]); run(&mut g, 2.6); keys(&[]); run(&mut g, 0.1); assert_eq!(ops::with(|o| (o.down(), o.base.staff.len())), (0, 1)); assert!(flat(sub(rv(man + 0x18c), rv(g.me + 0x18c))) > 1000.0);
}
#[test] fn sleepers_wake_up_and_blows_knock_out() {
    let (mut g, _) = start(1); run(&mut g, 0.5); let man = g.men[0].0;
    for _ in 0..4 { press(&mut g, X); run(&mut g, 0.45); if ops::with(|o| o.down()) == 1 { break; } let at = rv(g.me + 0x18c); wv(man + 0x18c, [at[0], at[1], at[2] - 1.0]); } assert_eq!(ops::with(|o| o.down()), 1, "{}", state_name(man)); assert_eq!(state_name(man), "S_DEAD");
    native::force(man, names::hash("S_UPRIGHT_IDLE")); run(&mut g, 1.0); assert_eq!(state_name(man), "S_DEAD", "he stays down");
    run(&mut g, 95.0); assert_eq!(ops::with(|o| o.down()), 0); assert_eq!(state_name(man), "S_HITREACT_GET_UP_BLENDIN");
}
#[test] fn let_go_while_walking_with_him() {
    let (mut g, _) = start(2); run(&mut g, 0.4); let man = g.men[0].0; keys(&[X]); run(&mut g, 0.4); keys(&[]); run(&mut g, 0.6); assert_eq!(state_name(g.me), "S_JM_HOLD");
    native::force(g.me, names::hash("S_JM_HOLD_WALK")); run(&mut g, 0.5); assert_eq!((state_name(g.me), ops::with(|o| o.holds())), ("S_JM_HOLD_WALK", Some(man as u32)), "the game walks him, the hold stays");
    press(&mut g, Z); assert_eq!((state_name(g.me), ops::with(|o| o.holds())), ("S_UPRIGHT_IDLE", None));
}
#[test] fn without_the_loose_files_the_games_own_animations_do() {
    let (mut g, _) = start(1); native::OWN.store(false, Ordering::Relaxed); run(&mut g, 0.5); let man = g.men[0].0;
    press(&mut g, X); run(&mut g, 0.1); assert_eq!(state_name(g.me), "S_CLOSE_COMBAT_KICK"); run(&mut g, 1.0);
    let at = rv(g.me + 0x18c); wv(man + 0x18c, [at[0], at[1], at[2] - 0.9]); keys(&[X]); run(&mut g, 1.0); keys(&[]); assert_eq!(state_name(man), "S_HITREACT_STUMBLE_SHAKE"); assert_eq!(ops::with(|o| o.holds()), Some(man as u32));
    press(&mut g, Z); assert_eq!(ops::with(|o| o.holds()), None, "let go"); run(&mut g, 1.5); let s = state_name(g.me); press(&mut g, Z); assert_eq!(state_name(g.me), s, "no prone without the files");
}
#[test] fn lying_down_and_up_again() {
    let (mut g, _) = start(1); g.at(0, [80.0, 10.0, 0.0]); run(&mut g, 0.5); press(&mut g, Z); assert_eq!(state_name(g.me), "S_JM_PRONE_DOWN");
    native::force(g.me, names::hash("S_JM_PRONE")); run(&mut g, 0.2); assert_eq!(player::stance(g.me, false), stealth::Stance::Prone); press(&mut g, Z); assert_eq!(state_name(g.me), "S_JM_PRONE_UP");
    native::force(g.me, names::hash("S_CROUCH_WALK")); run(&mut g, 0.1); assert_eq!(state_name(g.me), "S_UPRIGHT_BASIC_NAVIGATION", "stands up when the key is not held");
}
#[test] fn adrenaline_saves_him_sometimes() {
    let (mut g, _) = start(1); g.at(0, [80.0, 10.0, 0.0]); run(&mut g, 0.2); let mut n = 0;
    for _ in 0..40 { wf(g.me + 0xe8, 100.0); run(&mut g, 0.2); wf(g.me + 0xe8, 15.0); run(&mut g, 0.1); if ops::with(|o| o.rushes()) { n += 1; assert!(rf(g.me + 0xe8) >= 50.0); wf(g.me + 0xe8, 40.0); run(&mut g, 0.05); assert!(rf(g.me + 0xe8) > 47.0, "{}", rf(g.me + 0xe8)); run(&mut g, 62.0); assert!(!ops::with(|o| o.rushes())); run(&mut g, 121.0); } }
    println!("{n} of 40"); assert!((5..30).contains(&n));
}
#[test] fn a_kill_counts_even_if_the_list_drops_him_first() {
    let (mut g, _) = start(1); g.at(0, [12.0, 10.0, 0.0]); run(&mut g, 0.5); let id = g.men[0].0; let before = ops::with(|o| o.fame.points);
    for i in 0..30 { wf(id + 0xe8, 100.0); run(&mut g, 0.4 + 0.017 * i as f32); let n = ops::with(|o| o.fame.points); wu(g.me + 0xa08, g.ms as usize); wf(id + 0xe8, 0.0); run(&mut g, 0.3); assert!(ops::with(|o| o.fame.points) > n, "kill {i}"); }
    assert!(ops::with(|o| o.fame.points) > before);
}
#[test] fn who_kills_you_comes_back() {
    let (mut g, _) = start(4); run(&mut g, 0.3); g.heat(3, 1, 80.0); for i in 0..4 { g.at(i, [6.0 + 9.0 * i as f32, 10.0, 4.0]); wu(g.men[i].2 + 0xc, g.me + 4); wu(g.men[i].2 + 0x24, 0); } run(&mut g, 1.0);
    wf(g.me + 0xe8, 0.0); run(&mut g, 0.3); assert_eq!(ops::with(|o| o.foes.living()), 1); let name = ops::with(|o| o.foes.all[0].name.clone()); println!("{name}");
    wf(g.me + 0xe8, 100.0); let mut there = false; for _ in 0..400 { wf(g.me + 0xe8, 100.0); run(&mut g, 2.0); if ops::with(|o| o.foes.here.is_some()) { there = true; break; } } assert!(there, "he turns up");
    let id = ops::with(|o| o.foes.here.unwrap().0) as usize; assert!(rf(id + 0xe4) > 100.0, "tougher than before"); run(&mut g, 0.5); assert!(ops::shown().iter().any(|d| String::from_utf8_lossy(&d.text).contains(&name)), "his card"); wf(g.me + 0xe8, 60.0); ops::text("adrenaline"); run(&mut g, 0.6); picture("fight"); press(&mut g, MENU); press(&mut g, E); press(&mut g, E); picture("menu_nemeses"); press(&mut g, MENU);
    // Rico shoots him
    wu(g.me + 0xa08, g.ms as usize); wf(id + 0xe8, 20.0); run(&mut g, 0.1); wf(id + 0xe8, 0.0); run(&mut g, 0.2); assert_eq!(ops::with(|o| o.foes.living()), 0);
    // and the file remembers
    let s = std::fs::read_to_string(module_dir().join("JC2Mod_save.txt")).unwrap(); assert!(s.contains(&name.split(' ').last().unwrap().trim_matches('"').to_string()), "{s}");
}
#[test] fn a_conquered_base_and_cargo() {
    let (mut g, icons) = start(1); g.at(0, [80.0, 10.0, 0.0]); run(&mut g, 2.0); assert!(ops::with(|o| o.taken.is_empty() && o.places.all.len() == 4));
    wu(icons[0] + 0x30, 0x10); run(&mut g, 1.0); assert!(ops::with(|o| o.taken.contains(&11))); assert!(ops::with(|o| o.told()).contains("Pekan Test is yours"));
    ops::with(|o| { let flags = o.places.find(13).unwrap().flags; o.tips.push(ops::Tip { place: 13, flags, near: 0.0 }); }); run(&mut g, 0.5); assert!(ops::shown().iter().any(|d| d.kind == ui::MARK && d.text.starts_with(b"Cargo")));
    wv(g.me + 0x18c, [90.0, 10.0, 1.0]); run(&mut g, 2.6); assert!(ops::with(|o| o.tips.is_empty())); assert!(ops::with(|o| o.told()).contains("Cargo secured"));
}
#[test] fn the_menu() {
    let (mut g, icons) = start(1); wu(icons[0] + 0x30, 0x10); run(&mut g, 2.0); press(&mut g, MENU); assert_eq!(ops::jc2mod_ui_open(), 1);
    let ok = |l: &[ui::Jc2Draw]| { assert!(!l.is_empty() && l.len() < 400, "{}", l.len()); for d in l { if d.anchor == ui::MIDDLE { assert!(d.x >= -640.0 && d.x + d.w <= 640.0, "{d:?}"); } assert!(d.y >= 0.0 && d.y < 1080.0); assert!(!d.text.contains(&b'?') || d.kind != ui::TEXT, "{}", String::from_utf8_lossy(&d.text)); } };
    ok(&ops::shown()); picture("menu_rico"); press(&mut g, E); assert!(ops::shown().iter().any(|d| String::from_utf8_lossy(&d.text).contains("PEKAN") || String::from_utf8_lossy(&d.text).contains("Pekan"))); press(&mut g, 13); assert_eq!(ops::with(|o| o.base.place), Some(11));
    ops::with(|o| { for _ in 0..4 { o.base.join(&mut o.dice); } for v in &mut o.base.goods { *v = 5000.0; } }); for _ in 0..30 { press(&mut g, 0x28); ok(&ops::shown()); press(&mut g, 13); } assert!(ops::with(|o| o.base.level.iter().sum::<u32>()) > 0, "something was built"); for _ in 0..40 { press(&mut g, 0x26); } picture("menu_base");
    // the picture's settings, as JC2FX hands them over
    static mut SUN: f32 = 1.0; let v = [Vary { name: c"sun".as_ptr(), value: &raw mut SUN, lo: 0.0, hi: 2.0, what: c"sunlight".as_ptr(), key: std::ptr::null() }]; assert_eq!(std::mem::size_of::<Vary>(), std::mem::size_of::<menu::Var>()); unsafe { ops::jc2mod_set_vars(v.as_ptr() as *const menu::Var, 1, None); }
    for i in 0..5 { press(&mut g, E); run(&mut g, 0.1); ok(&ops::shown()); picture(&format!("menu_{i}")); } press(&mut g, 0x27); let s = unsafe { SUN }; assert!(s > 1.0 && s < 1.2, "{s}");
    press(&mut g, E); press(&mut g, 13); assert!(!ops::on(ops::Part::Cqc)); press(&mut g, 13); assert!(ops::on(ops::Part::Cqc)); press(&mut g, 27); assert_eq!(ops::jc2mod_ui_open(), 0);
}
#[repr(C)] struct Vary { name: *const core::ffi::c_char, value: *mut f32, lo: f32, hi: f32, what: *const core::ffi::c_char, key: *const core::ffi::c_char }

/// One tick the way the game does it (0x6aa540): the movement mode starts at 0, the controller makes it 2 while the game
/// counts him as crouching (0x7ab1bf), the mod runs, then 0x707720 moves him: mode 0 by the animation and the push,
/// mode 2 by the push alone.
const GAME_CROUCH: [&str; 4] = ["S_CROUCH", "S_CROUCH_WALK", "S_DOWN_TO_CROUCH", "S_UP_FROM_CROUCH"];
fn step_on_foot(g: &mut Game, animation: f32, other: Option<u32>, push: V3) {
    let me = g.me; wu(me + 0xa74, 0); wv(me + 0x2b0, push); if GAME_CROUCH.contains(&state_name(me)) { wu(me + 0xa74, 2); } if let Some(m) = other { wu(me + 0xa74, m as usize); }
    g.live([0.0; 3]); ops::tick(me, 0);
    let mode = ru(me + 0xa74); let p = rv(me + 0x2b0); let (x, z) = (rv(me + 0x15c), rv(me + 0x17c)); let p = [p[0] * x[0] + p[2] * z[0], 0.0, p[0] * x[2] + p[2] * z[2]]; let v = match mode { 0 => [p[0] - z[0] * animation, 0.0, p[2] - z[2] * animation], 2 => [p[0], 0.0, p[2]], _ => [0.0; 3] };
    if ru(me + 0x590) & 0x100 != 0 { return; } let at = rv(me + 0x18c); wv(me + 0x18c, [at[0] + v[0] * DT, at[1], at[2] + v[2] * DT]);
}
fn stick(g: &mut Game) -> usize { let i = g.new_object(1, 0x600); wu(g.me + 0xa34, i); poke(i + 0x33b, 1u8); wf(i + 0x6c, 1.0); i }
fn goes(g: &mut Game, state: &str, animation: f32, other: Option<u32>, push: V3) -> f32 {
    native::force(g.me, names::hash(state)); assert_eq!(state_name(g.me), state); let from = rv(g.me + 0x18c); for _ in 0..60 { step_on_foot(g, animation, other, push); } flat(sub(rv(g.me + 0x18c), from)) / (60.0 * DT)
}
#[test] fn every_own_movement_covers_ground() {
    let (mut g, _) = start(1); g.at(0, [80.0, 10.0, 0.0]); run(&mut g, 0.3); stick(&mut g);
    for s in ["S_CROUCH_WALK", "S_CROUCH_STRAFE", "S_JM_CRAWL", "S_JM_PRONE_DOWN", "S_JM_PRONE_UP", "S_JM_HOLD_WALK", "S_JM_JAB", "S_JM_CROSS", "S_JM_ELBOW", "S_JM_THROW", "S_JM_SLAM", "S_JM_DIVE", "S_JM_ROLL_LEFT", "S_JM_ROLL_RIGHT", "S_JM_CARRY_WALK"] {
        for other in [None, Some(2)] { let v = goes(&mut g, s, 1.5, other, [0.0; 3]); assert!((v - 1.5).abs() < 0.1, "{s} {other:?}: {v} m/s"); }
    }
    for s in ["S_JM_DIVE", "S_JM_CRAWL"] { assert_eq!(goes(&mut g, s, 1.5, Some(3), [0.0; 3]), 0.0, "a ragdoll is left alone"); }
    assert_eq!(goes(&mut g, "S_CROUCH", 1.5, None, [0.0; 3]), 0.0, "the game's own states are left alone");
    let v = goes(&mut g, "S_CROUCH_STRAFE", 1.5, Some(2), [0.0, 0.0, -2.0]); assert!((v - 2.0).abs() < 0.1, "where the game itself pushes him the animation is not added: {v}");
}
#[test] fn he_moves_even_if_the_animation_does_not() {
    let (mut g, _) = start(1); g.at(0, [80.0, 10.0, 0.0]); run(&mut g, 0.3); let i = stick(&mut g); let v = goes(&mut g, "S_CROUCH_WALK", 0.0, None, [0.0; 3]); assert!(v > 0.6 && v < 1.6, "{v}"); assert!(LOG.lock().unwrap().iter().any(|l| l.contains("Movement:") && l.contains("stands still")));
    wf(i + 0x6c, 0.0); let v = goes(&mut g, "S_CROUCH_WALK", 0.0, None, [0.0; 3]); assert_eq!(v, 0.0, "not without the stick");
}
/// The game's input: an action map with one record per action, brought up to date as 0x9854a0 does it.
struct Input { map: usize, rec: Vec<usize>, seen: Vec<(usize, u32)> }
const BOUND: [(usize, i32); 12] = [(0x1e, 87), (0x1f, 83), (0x0c, 2), (0x0f, 2), (0x09, C), (0x0d, LMB), (0x23, SPACE), (0x24, 17), (0x7c, Q), (0x81, 9), (0x20, 65), (0x21, 68)];
impl Input {
    fn new(g: &mut Game) -> Input { let v = g.new_object(0, 0x90 * 4); let rec: Vec<usize> = (0..0x90).map(|i| { let r = g.new_object(0x0100_0000, 0x20); wu(v + i * 4, r); r }).collect(); let map = g.new_object(1, 0x40); wu(map + 0x10, v); wu(map + 0x14, v + 0x90 * 4); wu(map + 0x20, 1); Input { map, rec, seen: vec![] } }
    /// Frames of the game's update, then the mod's, then a tick; gives what the game sees pressed, with the state.
    fn run(&mut self, g: &mut Game, k: &[i32], secs: f32) -> Vec<(usize, u32)> {
        keys(k); let mut seen = vec![];
        for _ in 0..(secs / DT).round() as usize {
            for (i, r) in self.rec.iter().enumerate() { let on = BOUND.iter().any(|b| b.0 == i && k.contains(&b.1)); let s = match (ru(*r) as u32 >> 24 & 7, on) { (1 | 4, true) => 2, (2 | 3, true) => 3, (2 | 3, false) => 4, _ => 1u32 }; poke(*r, s << 24 | if on { 0xfff } else { 0 }); }
            controls::frame(DT, true, controls::down); for (i, r) in self.rec.iter().enumerate() { let s = ru(*r) as u32 >> 24 & 7; if s == 2 || s == 3 { seen.push((i, s)); } }
            g.live([0.0; 3]); ops::tick(g.me, self.map); ops::frame(DT);
        }
        seen
    }
}
fn alone() -> (Game, Input, usize) { let (mut g, _) = start(1); g.at(0, [80.0, 10.0, 0.0]); run(&mut g, 0.4); let s = stick(&mut g); poke(s + 0x33b, 0u8); wf(s + 0x6c, 0.0); let mut i = Input::new(&mut g); i.run(&mut g, &[], 0.1); (g, i, s) }
#[test] fn the_stance_key() {
    let (mut g, mut i, _) = alone(); let me = g.me; let seen = i.run(&mut g, &[C], 0.1); assert!(!seen.iter().any(|s| s.0 == 9), "the shoulder camera stays: {seen:?}");
    let seen = i.run(&mut g, &[], 0.3); assert_eq!(seen.first(), Some(&(0x24, 2)), "crouch goes down once"); assert!(seen.len() > 10 && seen[1..].iter().all(|s| *s == (0x24, 3)), "and stays down");
    native::force(me, names::hash("S_CROUCH_WALK")); i.run(&mut g, &[], 0.3); assert_eq!(state_name(me), "S_CROUCH_WALK", "he goes on crouched"); i.run(&mut g, &[C], 0.1); i.run(&mut g, &[], 0.1); assert_eq!(state_name(me), "S_UPRIGHT_BASIC_NAVIGATION", "a second tap: up"); assert!(i.run(&mut g, &[], 0.2).is_empty());
    i.run(&mut g, &[C], 0.4); assert_eq!(state_name(me), "S_JM_PRONE_DOWN", "held: down"); i.run(&mut g, &[C], 0.4); assert_eq!(state_name(me), "S_JM_PRONE_DOWN"); native::force(me, names::hash("S_JM_PRONE")); i.run(&mut g, &[], 0.1);
    i.run(&mut g, &[C], 0.1); i.run(&mut g, &[], 0.1); assert_eq!(state_name(me), "S_JM_PRONE_UP"); assert!(i.run(&mut g, &[], 0.1).contains(&(0x24, 3)), "to a crouch");
    // away from his feet everything is the game's again
    keys(&[C]); let mut n = 0; for _ in 0..40 { let r = i.rec[9]; poke(r, 0x0300_0fffu32); controls::frame(DT, true, controls::down); n += (ru(r) as u32 == 0x0300_0fff) as u32; } assert!(n >= 18, "{n}"); 
}
#[test] fn the_menu_keeps_the_aim_and_takes_the_keys() {
    let (mut g, mut i, _) = alone(); let me = g.me; let player = ru(ru(0x118fb24) + 0x3570); map(player + 0x300, 4); wu(player + 0x300, 0);
    let aim = |i: &mut Input, g: &mut Game, k: &[i32], secs: f32| { for _ in 0..(secs / DT).round() as usize { if i.run(g, k, DT).contains(&(9, 2)) { wu(player + 0x300, 1 - ru(player + 0x300)); } } };
    aim(&mut i, &mut g, &[2], 0.5); assert_eq!(ru(player + 0x300), 1); aim(&mut i, &mut g, &[2, 45], 0.1); assert_eq!(ops::jc2mod_ui_open(), 1); aim(&mut i, &mut g, &[], 1.0); assert_eq!(ru(player + 0x300), 1, "the button is let go, the aim stays");
    let was = state_name(me); aim(&mut i, &mut g, &[C], 0.5); aim(&mut i, &mut g, &[SPACE], 0.1); aim(&mut i, &mut g, &[], 0.2); assert_eq!(state_name(me), was); aim(&mut i, &mut g, &[45], 0.1); assert_eq!(ops::jc2mod_ui_open(), 0); aim(&mut i, &mut g, &[], 1.0); assert_eq!(ru(player + 0x300), 0, "closed: the button counts again");
}
#[test] fn crouch_as_a_switch_in_the_games_options() {
    let (mut g, mut i, s) = alone(); let o = g.new_object(1, 0x200); wu(0x1196074, o); wu(o + 0x8c + 0x28 * 4, 1); wu(0x1196838, names::hash("S_CROUCH") as usize); i.run(&mut g, &[C], 0.1); i.run(&mut g, &[], 0.1); assert_eq!(get::<u8>(s + 0x33b), Some(1)); native::force(g.me, names::hash("S_CROUCH")); i.run(&mut g, &[C], 0.1); i.run(&mut g, &[], 0.1); assert_eq!(get::<u8>(s + 0x33b), Some(0)); wu(0x1196074, 0);
}
#[test] fn diving() {
    let (mut g, mut i, s) = alone(); let me = g.me; assert_eq!(i.run(&mut g, &[SPACE], 0.1)[0], (0x23, 2), "standing still he jumps at once"); i.run(&mut g, &[], 0.1); wf(s + 0x6c, 1.0); i.run(&mut g, &[], 0.05);
    let seen = i.run(&mut g, &[SPACE], 0.1); assert!(seen.is_empty(), "{seen:?}"); i.run(&mut g, &[], 0.05); assert_eq!(state_name(me), "S_JM_DIVE"); assert_eq!(player::stance(me, false), stealth::Stance::Prone);
    native::force(me, names::hash("S_JM_PRONE")); i.run(&mut g, &[65], 0.1); i.run(&mut g, &[65, SPACE], 0.1); i.run(&mut g, &[65], 0.1); assert_eq!(state_name(me), "S_JM_ROLL_LEFT"); native::force(me, names::hash("S_JM_PRONE")); i.run(&mut g, &[], 0.1); i.run(&mut g, &[68, SPACE], 0.1); i.run(&mut g, &[68], 0.1); assert_eq!(state_name(me), "S_JM_ROLL_RIGHT");
    native::force(me, names::hash("S_UPRIGHT_BASIC_NAVIGATION")); i.run(&mut g, &[], 0.1); let seen = i.run(&mut g, &[SPACE], 0.4); assert_eq!(seen[0], (0x23, 2), "held: a jump"); assert!((12..16).contains(&seen.len()), "{}", seen.len());
    // into a guard
    native::force(me, names::hash("S_JM_PRONE")); i.run(&mut g, &[], 0.1); let at = rv(me + 0x18c); g.at(0, [at[0], at[1], at[2] - 0.8]); i.run(&mut g, &[], 0.6); native::force(me, names::hash("S_JM_DIVE")); i.run(&mut g, &[], 0.1); assert_eq!(ops::with(|o| o.down()), 1); assert_eq!(state_name(g.men[0].0), "S_DEAD");
}
#[test] fn the_mouse_in_close_combat() {
    let (mut g, _) = start(1); run(&mut g, 0.4); let mut i = Input::new(&mut g); i.run(&mut g, &[], 0.1); let man = g.men[0].0; let seen = i.run(&mut g, &[LMB], 0.4); assert!(!seen.iter().any(|s| s.0 == 0x0d), "no shot"); let seen = i.run(&mut g, &[], 0.6); assert!(seen.is_empty()); assert_eq!(ops::with(|o| o.holds()), Some(man as u32));
    i.run(&mut g, &[Q], 0.1); assert_eq!(state_name(man), "S_JM_TALK"); i.run(&mut g, &[], 2.0); i.run(&mut g, &[C], 0.1); i.run(&mut g, &[], 0.1); assert_eq!((ops::with(|o| o.holds()), state_name(g.me)), (None, "S_UPRIGHT_IDLE"), "the stance key lets go"); g.at(0, [50.0, 10.0, 0.0]); i.run(&mut g, &[], 1.0); assert_eq!(i.run(&mut g, &[LMB], 0.1)[0], (0x0d, 2), "far from anyone he shoots");
}
#[test] fn carrying_a_sleeping_man() {
    let (mut g, _) = start(1); run(&mut g, 0.4); let mut i = Input::new(&mut g); let man = g.men[0].0; let me = g.me; stick(&mut g); keys(&[X]); run(&mut g, 0.4); keys(&[]); run(&mut g, 0.6); keys(&[X]); run(&mut g, 0.5); keys(&[]); run(&mut g, 2.6); assert_eq!(ops::with(|o| o.down()), 1);
    let near = |g: &Game| flat(sub(rv(man + 0x18c), rv(g.me + 0x18c))); i.run(&mut g, &[Q], 0.1); i.run(&mut g, &[], 0.1); assert_eq!((ops::with(|o| o.carries()), state_name(me), state_name(man)), (Some(man as u32), "S_JM_CARRY", "S_JM_CARRIED"));
    native::force(me, names::hash("S_JM_CARRY_WALK")); for _ in 0..60 { let p = rv(me + 0x18c); wv(me + 0x18c, [p[0] + 0.02, p[1], p[2]]); i.run(&mut g, &[], DT); assert!(near(&g) < 0.5); } i.run(&mut g, &[], 60.0); assert_eq!(state_name(man), "S_JM_CARRIED", "he does not wake up on the shoulder");
    i.run(&mut g, &[Q], 0.1); i.run(&mut g, &[], 0.1); assert_eq!((ops::with(|o| (o.carries(), o.down())), state_name(me), state_name(man)), ((None, 1), "S_UPRIGHT_IDLE", "S_DEAD")); assert!((0.6..0.9).contains(&near(&g)), "{}", near(&g));
    i.run(&mut g, &[], 1.0); i.run(&mut g, &[Q], 0.1); i.run(&mut g, &[], 0.7); native::force(me, names::hash("S_EVADE")); i.run(&mut g, &[], 0.1); assert_eq!((ops::with(|o| o.carries()), state_name(man)), (None, "S_DEAD"), "anything else drops him");
}
#[test] fn a_thrown_magazine() {
    let (mut g, _) = start(2); g.at(0, [25.0, 10.0, -4.0]); g.face(0, [1.0, 0.0, 0.0]); g.at(1, [60.0, 10.0, -60.0]); g.face(1, [1.0, 0.0, 0.0]); run(&mut g, 0.5); wv(g.me + 0x17c, [-1.0, 0.0, 0.0]); run(&mut g, 0.1); let looks = |g: &Game, i: usize| -rv(g.men[i].0 + 0x17c)[0];
    keys(&[H]); run(&mut g, 0.1); keys(&[]); run(&mut g, 0.3); assert!(looks(&g, 0) > 0.99, "not before it lands"); run(&mut g, 2.5); assert!(looks(&g, 0) < -0.5, "he looks where it fell: {}", looks(&g, 0)); assert!(looks(&g, 1) > 0.99, "too far to hear");
}
/// A block in the world whose near face stands `d` metres in front of him (he looks along -z), `h` high and `deep` deep, on the ground he stands on.
fn block(g: &Game, d: f32, h: f32, deep: f32) { let p = rv(g.me + 0x18c); let mut w = native::WORLD.lock().unwrap(); w.push(([p[0] - 60.0, p[1] - 20.0, p[2] - 60.0], [p[0] + 60.0, p[1], p[2] + 60.0])); w.push(([p[0] - 5.0, p[1], p[2] - d - deep], [p[0] + 5.0, p[1] + h, p[2] - d])); }
fn body_free(me: usize) -> bool { ru(me + 0x590) & 0x100 == 0 }
#[test] fn over_a_wall_and_onto_one() {
    for (h, deep, state, up) in [(1.0, 0.3, "S_JM_VAULT", 0.0), (1.0, 4.0, "S_JM_MOUNT", 1.0), (1.8, 4.0, "S_JM_CLIMB", 1.8)] {
        let (mut g, mut i, _) = alone(); let me = g.me; let p = rv(me + 0x18c); wv(me + 0x17c, [0.0, 0.0, 1.0]); block(&g, 0.7, h, deep); i.run(&mut g, &[], 0.2);
        let seen = i.run(&mut g, &[SPACE], 0.05); assert!(!seen.iter().any(|s| s.0 == 0x23), "the game does not jump as well: {seen:?}"); assert_eq!(state_name(me), state); assert!(!body_free(me)); assert_eq!(player::stance(me, false), stealth::Stance::Hang);
        let seen = i.run(&mut g, &[], 1.4); assert!(seen.is_empty(), "{seen:?}"); assert!(body_free(me)); assert_eq!(state_name(me), "S_UPRIGHT_IDLE"); let q = rv(me + 0x18c); assert!((q[1] - p[1] - up).abs() < 0.05 && q[2] < p[2] - 0.9, "{state}: {q:?}");
    }
    // nothing there, or lying down: space is what it was
    let (mut g, mut i, _) = alone(); assert_eq!(i.run(&mut g, &[SPACE], 0.1)[0], (0x23, 2)); assert!(body_free(g.me)); let _ = &mut g;
}
#[test] fn hanging_from_an_edge() {
    let (mut g, mut i, s) = alone(); let me = g.me; let p = rv(me + 0x18c); wv(me + 0x17c, [0.0, 0.0, 1.0]); block(&g, 0.7, 2.6, 4.0); i.run(&mut g, &[], 0.2); i.run(&mut g, &[SPACE], 0.05); assert_eq!(state_name(me), "S_JM_REACH"); i.run(&mut g, &[], 0.6); assert_eq!(state_name(me), "S_JM_HANG");
    let q = rv(me + 0x18c); assert!((q[1] - (p[1] + 2.6 - climb::HANG)).abs() < 0.02); wf(s + 0x6c, 1.0); i.run(&mut g, &[68], 1.0); assert_eq!(state_name(me), "S_JM_HANG_RIGHT"); let r = rv(me + 0x18c); assert!((r[0] - q[0]).abs() > 0.5, "{q:?} {r:?}"); assert!(r[0] > q[0], "to his right: he looks along -z");
    i.run(&mut g, &[], 0.2); assert_eq!(state_name(me), "S_JM_HANG"); assert_eq!(i.run(&mut g, &[LMB], 0.3).iter().filter(|s| s.0 == 0x0d).count(), 0, "both hands are on the edge"); i.run(&mut g, &[C], 0.05); i.run(&mut g, &[], 0.1); assert!(body_free(me)); assert_eq!(state_name(me), "S_UPRIGHT_IDLE");
    // up; and hit while he hangs: the game has him at once
    wv(me + 0x18c, p); i.run(&mut g, &[], 1.2); i.run(&mut g, &[SPACE], 0.05); i.run(&mut g, &[], 0.7); i.run(&mut g, &[SPACE], 0.05); assert_eq!(state_name(me), "S_JM_PULL"); i.run(&mut g, &[], 1.4); assert!((rv(me + 0x18c)[1] - p[1] - 2.6).abs() < 0.05 && body_free(me));
    wv(me + 0x18c, p); i.run(&mut g, &[], 1.2); i.run(&mut g, &[SPACE], 0.05); i.run(&mut g, &[], 0.7); assert!(!body_free(me)); native::force(me, names::hash("S_FALL")); i.run(&mut g, &[], 0.05); assert!(body_free(me)); assert_eq!(state_name(me), "S_FALL");
}
#[test] fn he_catches_an_edge() {
    let (mut g, mut i, s) = alone(); let me = g.me; let p = rv(me + 0x18c); wv(me + 0x17c, [0.0, 0.0, 1.0]); block(&g, 0.4, 6.0, 4.0); wf(s + 0x6c, 1.0); let fall = |g: &mut Game, i: &mut Input, k: &[i32]| { native::force(me, names::hash("S_FALL")); let mut y = 7.0f32; while y > 0.0 && state_name(me) == "S_FALL" { wv(me + 0x18c, [p[0], p[1] + y, p[2]]); i.run(g, k, DT); y -= 0.08; } y };
    assert!(fall(&mut g, &mut i, &[]) <= 0.0, "not unless he wants to"); let y = fall(&mut g, &mut i, &[87]); assert!(y > 3.0, "{y}"); assert_eq!(state_name(me), "S_JM_REACH"); i.run(&mut g, &[], 0.8); assert_eq!(state_name(me), "S_JM_HANG");
}
#[test] fn moved_gently_everyone_keeps_his_movement() {
    let (g, _) = start(1); let (me, man) = (g.me, g.men[0].0); native::force(me, names::hash("S_CROUCH_WALK")); native::force(man, names::hash("S_JM_HELD")); let a = actor::Actor::of(man as u32).unwrap(); let b = actor::Actor::of(me as u32).unwrap(); let at = a.pos().unwrap();
    a.place(at, [1.0, 0.0, 0.0], true); a.turn_to([0.0, 0.0, 0.0]); b.turn_to([0.0, 0.0, 0.0]); assert_eq!((state_name(man), state_name(me)), ("S_JM_HELD", "S_CROUCH_WALK")); a.place(at, [1.0, 0.0, 0.0], false); assert_eq!(state_name(man), "S_UPRIGHT_IDLE", "a real teleport starts him afresh, as in the game");
}
#[test] fn on_a_ladder_the_keys_are_the_games() { let (mut g, mut i, _) = alone(); native::force(g.me, names::hash("S_LADDER_IDLE")); i.run(&mut g, &[], 0.2); assert_eq!(i.run(&mut g, &[SPACE], 0.1)[0], (0x23, 2)); assert_eq!(state_name(g.me), "S_LADDER_IDLE"); }

// ---- the living world and his bag (mods/life.rs)
const J: i32 = 74;
/// A gun of that kind in his hands.
fn arm(g: &mut Game, kind: usize) { let inv = ru(g.me + 0x484); let w = g.new_object(0xe3830c, 0x300); let set = g.new_object(1, 0x40); wu(set, kind); wu(w + 0x224, set); wu(inv + 0x4c, w); wu(inv + 0x64, 3); }
fn hidden_text() -> String { police::hidden() }
#[test] fn a_silenced_shot_is_not_heard() {
    let shoot = |on: bool| { let (mut g, _) = start(3); for i in 0..3 { g.at(i, [2.0 * i as f32, 10.0, -14.0]); g.face(i, [0.0, 0.0, -1.0]); } arm(&mut g, 11); run(&mut g, 0.5); if on { press(&mut g, J); assert!(ops::shown().iter().any(|d| d.text.starts_with(b"SILENCER  70"))); picture("silencer"); }
        for _ in 0..4 { wu(g.me + 0xa08, g.ms as usize); run(&mut g, 0.3); } (ops::with(|o| o.life.gear.left(2).1), (0..3).filter(|&i| g.sees_me(i)).count(), hidden_text()) };
    let (n, seen, t) = shoot(true); assert_eq!((n, seen), (66.0, 0), "{t}"); assert!(t.contains("silencer 19 m"), "{t}"); let (_, seen, t) = shoot(false); assert!(seen > 0, "a loud one is: {t}");
    let (mut g, _) = start(1); arm(&mut g, 13); run(&mut g, 0.3); press(&mut g, J); assert!(ops::with(|o| o.told()).contains("takes no silencer"));
}
/// The game's grid of plants with one bush at `at`.
fn bush(g: &mut Game, at: V3, solid: bool) {
    map(0x1382000, 0x100); map(0x108b000, 0x1000); map(0x13c1000, 0x1000); poke(0x108b8fb, 7u8); wu(0x13c16f8, 1); let grid = g.new_object(0, 49 * 0x1a78); wu(0x1382034, grid); let sq = grid + 24 * 0x1a78; wu(sq + 0x1988, 1);
    let shape = g.new_object(1, 0x40); for (i, v) in [-3.06f32, -0.26, -2.68, 2.79, 2.54, 2.67].iter().enumerate() { wf(shape + 4 + 4 * i, *v); } let m = g.new_object(1, 0x100); wv(m + 0x34 + 12, at); wf(m + 0x58 + 36, 1.0); wu(m + 0xc4, shape); poke(sq + 8 + 0xe, if solid { 3u8 } else { 0xff }); wu(sq + 8 + 0x10, m);
}
#[test] fn in_a_bush_they_do_not_find_him() {
    let look = |plant: Option<bool>| { let (mut g, _) = start(2); for i in 0..2 { g.at(i, [3.0 * i as f32, 10.0, 16.0]); g.face(i, [0.0, 0.0, -1.0]); } let me = rv(g.me + 0x18c); if let Some(solid) = plant { bush(&mut g, me, solid); } g.stance(100); run(&mut g, 6.0); ((0..2).any(|i| g.sees_me(i)), hidden_text()) };
    let (seen, t) = look(Some(false)); assert!(!seen && t.contains("1 bushes near") && !t.contains("in a bush 0%"), "{t}"); assert!(look(None).0, "in the open"); assert!(look(Some(true)).0, "a trunk is no bush");
}
#[test] fn through_a_wall_nobody_sees() {
    let (mut g, _) = start(2); for i in 0..2 { g.at(i, [2.0 * i as f32, 10.0, 12.0]); g.face(i, [0.0, 0.0, -1.0]); } let p = rv(g.me + 0x18c); native::WORLD.lock().unwrap().push(([p[0] - 20.0, p[1] - 1.0, p[2] + 5.0], [p[0] + 20.0, p[1] + 4.0, p[2] + 5.5]));
    run(&mut g, 4.0); assert_eq!(ops::with(|o| o.life.walls()), 2); assert!(ops::with(|o| o.told().len()) < 400); let t = hidden_text(); assert!(t.contains("2 men with a wall") && t.contains("noticed most: 0%"), "{t}");
}
#[test] fn an_officer_and_a_post_that_does_not_answer() {
    let (mut g, _) = start(5); for i in 0..5 { g.at(i, [30.0 + 4.0 * i as f32, 10.0, 0.0]); g.face(i, [1.0, 0.0, 0.0]); } run(&mut g, 1.0); let (who, known) = ops::with(|o| o.life.officer()).expect("one of five"); assert!(!known); police::mark(who); run(&mut g, 0.6); assert!(ops::with(|o| o.life.officer()).unwrap().1); assert!(ops::shown().iter().any(|d| d.kind == ui::MARK && d.text.starts_with(b"Officer")));
    let man = g.men.iter().position(|m| m.0 == who as usize).unwrap(); let at = rv(g.me + 0x18c); g.at(man, [at[0], at[1], at[2] - 1.0]); g.face(man, [0.0, 0.0, -1.0]); wv(g.me + 0x17c, [0.0, 0.0, 1.0]);
    keys(&[X]); run(&mut g, 0.4); keys(&[]); run(&mut g, 1.0); assert!(ops::with(|o| o.told()).contains("Documents"), "{}", ops::with(|o| o.told())); assert!(ops::with(|o| !o.tips.is_empty() && o.life.gear.spare == 5));
    // he answers for his post while he is held, and is missed once he lies there
    ops::with(|o| o.life.soon()); run(&mut g, 13.0); assert!(ops::with(|o| o.told()).contains("All quiet"), "{}", ops::with(|o| o.told())); keys(&[X]); run(&mut g, 0.5); keys(&[]); run(&mut g, 2.8); assert_eq!(ops::with(|o| o.down()), 1);
    ops::with(|o| o.life.soon()); run(&mut g, 13.0); assert!(ops::with(|o| o.told()).contains("not answering"), "{}", ops::with(|o| o.told())); run(&mut g, 0.2); assert_eq!(police::report().unwrap().heat.mode, 3, "they are on their guard"); picture("radio");
}
#[test] fn people_talk_and_time_passes() {
    let (mut g, _) = start(1); g.at(0, [60.0, 10.0, 0.0]); let c = { let c = g.new_object(0xeb881c, 0x800); wf(c + 0xe4, 100.0); wf(c + 0xe8, 100.0); wf(c + 0x184, 1.0); wu(c + 0x480, 5); c }; machine(&mut g, c); let at = rv(g.me + 0x18c); wv(c + 0x18c, [at[0], at[1], at[2] - 1.5]); g.extra(c); wu(ru(g.me + 0x484) + 0x64, 0);
    run(&mut g, 0.5); assert!(ops::shown().iter().any(|d| String::from_utf8_lossy(&d.text).contains("] talk"))); press(&mut g, Q); let t = ops::with(|o| o.told()); assert!(!t.is_empty()); println!("{t}"); run(&mut g, 0.3); assert!(!ops::shown().iter().any(|d| String::from_utf8_lossy(&d.text).contains("] talk")), "once is enough");
    ops::with(|o| o.choose(menu::Act::Wait(3))); assert!(ops::with(|o| o.told()).contains("Not here")); g.heat(0, 0, 0.0); run(&mut g, 0.5); ops::with(|o| o.choose(menu::Act::Wait(3))); assert_eq!(rf(g.world + 0x20), 23.5);
    ops::with(|o| { o.base.found(12, 1); o.base.level = [3; 5]; o.base.goods = [3000.0; 4]; for i in 0..8 { o.choose(menu::Act::Research(i)); } for _ in 0..6 { o.base.join(&mut o.dice); } o.base.raid = Some((60.0, 0.0)); }); wf(g.me + 0xe8, 60.0); run(&mut g, 0.5); assert!(ops::shown().iter().any(|d| d.text.starts_with(b"Mother Base is under attack"))); picture("raid");
    run(&mut g, 46.0); assert!(ops::with(|o| o.base.raid.is_none() && o.life.news() == 1), "held, and on the radio soon"); assert!(rf(g.me + 0xe8) > 90.0, "his wounds have closed"); assert!(ops::with(|o| o.life.gear.spare) > 4);
    wf(g.me + 0xe8, 60.0); run(&mut g, 0.05); assert!(rf(g.me + 0xe8) > 69.0, "the vest took a part");
}

//! mods/ops.rs as a whole: a guard is taken from behind, talks, sleeps, is sent home; a death makes a nemesis; a base
//! falls; the menu is walked through. The game is the stand-in of police_sim.rs.
use super::*;
use crate::native::state_name;
use std::sync::atomic::Ordering;

const X: i32 = 88; const T: i32 = 84; const Z: i32 = 90; const MENU: i32 = 45;
fn keys(k: &[i32]) { *safemode::DOWN.lock().unwrap() = k.iter().copied().chain([1]).collect(); }                  // 1: anything, so that the window counts as in front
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
    press(&mut g, T); assert_eq!(state_name(man), "S_JM_TALK"); run(&mut g, 1.8); let told = ops::with(|o| o.told()); assert!(!told.is_empty()); assert_eq!(state_name(man), "S_JM_HELD"); println!("he said: {told}"); picture("hold");
    keys(&[X]); run(&mut g, 0.5); keys(&[]); assert_eq!((state_name(g.me), state_name(man)), ("S_JM_CHOKE", "S_JM_CHOKED")); run(&mut g, 2.6);
    assert_eq!((state_name(g.me), state_name(man)), ("S_UPRIGHT_IDLE", "S_DEAD")); assert!(rf(man + 0xe8) > 0.0, "asleep, not dead"); assert_eq!(ops::with(|o| (o.down(), o.fame.points > 0.0)), (1, true));
    // no Mother Base yet: nothing happens; with one he goes there
    keys(&[T]); run(&mut g, 3.0); keys(&[]); run(&mut g, 0.1); assert_eq!(ops::with(|o| o.down()), 1);
    ops::with(|o| { o.choose(menu::Act::Found(14, 1)); assert_eq!(o.base.staff.len(), 0); });
    keys(&[T]); run(&mut g, 2.6); keys(&[]); run(&mut g, 0.1); assert_eq!(ops::with(|o| (o.down(), o.base.staff.len())), (0, 1)); assert!(flat(sub(rv(man + 0x18c), rv(g.me + 0x18c))) > 1000.0);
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
#[test] fn who_kills_you_comes_back() {
    let (mut g, _) = start(4); run(&mut g, 0.3); g.heat(3, 1, 80.0); for i in 0..4 { g.at(i, [6.0 + 9.0 * i as f32, 10.0, 4.0]); wu(g.men[i].2 + 0xc, g.me + 4); wu(g.men[i].2 + 0x24, 0); } run(&mut g, 1.0);
    wf(g.me + 0xe8, 0.0); run(&mut g, 0.3); assert_eq!(ops::with(|o| o.foes.living()), 1); let name = ops::with(|o| o.foes.all[0].full_name()); println!("{name}");
    wf(g.me + 0xe8, 100.0); let mut there = false; for _ in 0..400 { wf(g.me + 0xe8, 100.0); run(&mut g, 2.0); if ops::with(|o| o.foes.here.is_some()) { there = true; break; } } assert!(there, "he turns up");
    let id = ops::with(|o| o.foes.here.unwrap().0) as usize; assert!(rf(id + 0xe4) > 100.0, "tougher than before"); run(&mut g, 0.5); assert!(ops::shown().iter().any(|d| String::from_utf8_lossy(&d.text).contains(&name)), "his card"); wf(g.me + 0xe8, 60.0); ops::text("adrenaline"); run(&mut g, 0.6); picture("fight"); press(&mut g, MENU); press(&mut g, 9); press(&mut g, 9); picture("menu_nemeses"); press(&mut g, MENU);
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
    ok(&ops::shown()); picture("menu_rico"); press(&mut g, 9); assert!(ops::shown().iter().any(|d| String::from_utf8_lossy(&d.text).contains("PEKAN") || String::from_utf8_lossy(&d.text).contains("Pekan"))); press(&mut g, 13); assert_eq!(ops::with(|o| o.base.place), Some(11));
    ops::with(|o| { for _ in 0..4 { o.base.join(&mut o.dice); } for v in &mut o.base.goods { *v = 5000.0; } }); for _ in 0..30 { press(&mut g, 0x28); ok(&ops::shown()); press(&mut g, 13); } assert!(ops::with(|o| o.base.level.iter().sum::<u32>()) > 0, "something was built"); for _ in 0..40 { press(&mut g, 0x26); } picture("menu_base");
    // the picture's settings, as JC2FX hands them over
    static mut SUN: f32 = 1.0; let v = [Vary { name: c"sun".as_ptr(), value: &raw mut SUN, lo: 0.0, hi: 2.0, what: c"sunlight".as_ptr(), key: std::ptr::null() }]; assert_eq!(std::mem::size_of::<Vary>(), std::mem::size_of::<menu::Var>()); unsafe { ops::jc2mod_set_vars(v.as_ptr() as *const menu::Var, 1, None); }
    for i in 0..3 { press(&mut g, 9); run(&mut g, 0.1); ok(&ops::shown()); picture(&format!("menu_{i}")); } press(&mut g, 0x27); let s = unsafe { SUN }; assert!(s > 1.0 && s < 1.2, "{s}");
    press(&mut g, 9); press(&mut g, 13); assert!(!ops::on(ops::Part::Cqc)); press(&mut g, 13); assert!(ops::on(ops::Part::Cqc)); press(&mut g, 27); assert_eq!(ops::jc2mod_ui_open(), 0);
}
#[repr(C)] struct Vary { name: *const core::ffi::c_char, value: *mut f32, lo: f32, hi: f32, what: *const core::ffi::c_char, key: *const core::ffi::c_char }

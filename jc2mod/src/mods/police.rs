//! Police: the heat system and the men behind it. Decisions are in tactics.rs, this file reads and writes the game.
//!
//! Only data is written, never code, and every object is identified by its class before anything in it is used, so a man
//! the game has just removed only costs a skipped step.
//!
//! From the disassembly (Steam 2026-12 layout):
//!   heat      *0x1191710: +0x0c level, +0x14 full amount, +0x2c paused, +0x30 amount, +0x84 state (0 default,
//!             1 undetected, 2 search, 3 combat), +0x88.. the four state objects (each: +4 back to +0x84)
//!             undetected +8 time left; search +0xc heat lost per second (0x61cf30); combat +0x1c seconds without a
//!             sighting before the search starts, +0x20 how far from the last sighting that holds (0x519390)
//!   seen      *0x118fd1c +0x78
//!   targets   *0x11900f0 +0x10: head of a std::set; node: left, parent, right, record, colour, is-nil at +0x11;
//!             record: object, reference block, flags (& 0x7f == 1: a character)
//!   teams     *0x1190db8: +8/+0xc teams; team +0xc/+0x10 agents; agent +0x38 gone, +0x3c person, +0x44 planning agent
//!             (vectors of shared pointers: 8 bytes each)
//!   planning  +0x3c planner, +0x40 senses (+4/+8), +0x48/+0x4c systems
//!   planner   +0xa4 back to the planning agent, +0xc4/+0xc8 the plan (0x30 each), its last step's +4 = the action
//!             that runs now (0x484220)
//!   sees      target system +0x20 -> target +8: +4 object, +0x1c status (0 = he sees it)
//!   search    CAction_UnhideEnemy: +0xa0 step. Step 2 picks a random offset (+0xf8); step 3 (0x8539c0) turns it with
//!             the matrix at +0xb8, times 0.8, onto the target's REAL position (+0x240); step 4 looks for the ground.
//!             The offset is replaced between steps 2 and 3, so the game still finds ground and path itself.
//!   advance   CAction_AggressiveAdvance +0x9c: 0 = to the weapon's longest range, 1 = to its shortest (0x7d65d0)
//!   sight     CCharacterSense, squared metres: +0x40 sight, +0x4c / +0x50 hearing (0x6e8140, 0x53fd10)
//!   person    CCharacter: +0xe8 / +0xe4 health, +0x15c matrix (axis z at +0x17c points backwards, position +0x18c),
//!             +0x2e0 seat (weak), +0x480 faction; seat +0x14 vehicle (weak)
//!   hostile   *0x1191064 +0x10: 12 x 12 table of relations, 1 = hostile (0x71f6d0)
use crate::config::Config;
use crate::iat::{copy, get, poke};
use crate::tactics::{self as tac, dot, sub, Known, Now, Phase, Roster, Scaled, V3};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

const HEAT: usize = 0x0119_1710;
const AI: usize = 0x0118_fd1c;
const TARGETS: usize = 0x0119_00f0;
const TEAMS: usize = 0x0119_0db8;
const FACTIONS: usize = 0x0119_1064;
const CHARACTERS: usize = 0x0118_fb24;
const WORLD_TIME: usize = 0x0119_1154;

const CHARACTER: u32 = 0x00eb_881c;
const TEAM_MANAGER: u32 = 0x00eb_b9d4;
const TEAM: u32 = 0x00eb_b804;
const AGENT: u32 = 0x00eb_b4d4;
const PLANNING_AGENT: u32 = 0x00f0_a328;
const TARGET_SYSTEM: u32 = 0x00ec_4664;
const TARGET_VALUE: u32 = 0x00ec_0d3c;
const SENSE: u32 = 0x00ec_606c;
const SEARCHING: u32 = 0x00ec_515c;
const ADVANCING: u32 = 0x00ec_192c;
const UNDETECTED_STATE: u32 = 0x00eb_e17c;
const SEARCH_STATE: u32 = 0x00eb_e198;
const COMBAT_STATE: u32 = 0x00eb_e1b4;
const OFFSET_SCALE: f32 = 0.8;          // 0xe2d60c

const ROSTER_EVERY: f32 = 0.125;
const REACH: f32 = 400.0;               // people further away than this are left alone
const SEARCH_REACH: f32 = 260.0;

pub const F_HOSTILE: u32 = 1;
pub const F_MARKED: u32 = 2;
pub const F_FACING: u32 = 4;            // hostile, close, and turned towards the player
pub const F_SEES: u32 = 8;              // the game says this one sees the player
pub const F_SEARCHING: u32 = 16;

/// Shared with JC2FX (overlay.h `OvContact`, `OvHeat`): only ever append fields.
#[repr(C)] #[derive(Clone, Copy, Default, Debug)]
pub struct Jc2Contact { pub pos: V3, pub dir: V3, pub health: f32, pub dist: f32, pub faction: i32, pub flags: u32, pub id: u32, pub notice: f32 }
#[repr(C)] #[derive(Clone, Copy, Default, Debug)]
pub struct Jc2Heat {
    pub version: u32, pub level: i32, pub state: u32, pub seen: u32,
    pub stars: u32, pub mode: u32,              // tactics::Phase: 0 calm, 1 pursuit, 2 search, 3 hot area
    pub contacts: u32, pub valid: u32,
    pub amount: f32, pub full: f32, pub last: V3, pub radius: f32, pub hot: f32, pub focus: f32,
    pub seeing: u32, pub searching: u32, pub disguised: u32, pub since: f32, pub pos: V3,
}

/// One of the AI's men near the player.
#[derive(Clone, Copy)]
struct Man { person: usize, agent: usize, planner: usize, sense: usize, sees: bool, hunts: bool, pos: V3 }

#[derive(Default)]
struct State {
    known: Known, heat: Jc2Heat, list: Vec<Jc2Contact>, men: Vec<Man>, roster: Roster,
    senses: HashMap<usize, [Scaled; 3]>, pace: HashMap<usize, Scaled>,
    marks: Vec<(u32, f32)>, notice: Vec<(u32, f32)>, aim: (u32, f32), since: f32,
    was: (Phase, u32, u32), cost: (u32, f32, f32), logged: u32, seen_people: bool, seen_men: bool, sent: u32, sent_logged: u32, lost: bool, god: bool,
}
static ST: Mutex<Option<State>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);
static TACTICS: AtomicBool = AtomicBool::new(false);
static FOCUS_KEY: AtomicU32 = AtomicU32::new(0);
static AIMED: AtomicU32 = AtomicU32::new(0);
static FOCUS_LOCK: AtomicBool = AtomicBool::new(false);

fn u(a: usize) -> Option<u32> { if a & 3 != 0 { None } else { get(a) } }
fn p(a: usize) -> Option<usize> { u(a).map(|v| v as usize).filter(|&v| v >= 0x10000 && v & 3 == 0) }
fn f(a: usize) -> Option<f32> { get::<f32>(a).filter(|v| v.is_finite()) }
fn v3(a: usize) -> Option<V3> { get::<V3>(a).filter(|v| v.iter().all(|x| x.is_finite() && x.abs() < 1.0e6)) }
fn is(a: usize, class: u32) -> bool { u(a) == Some(class) }
/// The object of a weak pointer, if it still exists.
fn weak(a: usize) -> Option<usize> { let block = p(a + 4)?; if (1..100_000).contains(&u(block + 4)?) { p(a) } else { None } }
/// A vector of shared pointers whose begin and end are at `a` and `a + 4`.
fn shared(a: usize, most: usize) -> Vec<usize> {
    let Some([b, e]) = get::<[u32; 2]>(a) else { return vec![] };
    let (b, e) = (b as usize, e as usize);
    if b < 0x10000 || b & 3 != 0 || e < b || (e - b) % 8 != 0 || (e - b) / 8 > most { return vec![]; }
    let mut bytes = vec![0u8; e - b];
    if !copy(b, &mut bytes) { return vec![]; }
    bytes.chunks_exact(8).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize).filter(|&v| v >= 0x10000 && v & 3 == 0).collect()
}

fn player() -> Option<usize> { p(p(CHARACTERS)? + 0x3570).filter(|&c| u(c).is_some()) }
fn player_character() -> Option<usize> { p(player()? + 0x48).filter(|&c| is(c, CHARACTER)) }
pub fn player_position() -> Option<V3> { v3(player_character()? + 0x18c) }
fn ride(person: usize) -> usize { weak(person + 0x2e0).and_then(|seat| weak(seat + 0x14)).unwrap_or(0) }

/// Walks the set of targets; every pointer is checked, so a change made by the game meanwhile only costs an entry.
fn characters() -> Vec<usize> {
    let mut out = Vec::new();
    let Some(head) = p(TARGETS).and_then(|t| p(t + 0x10)) else { return out };
    let Some(root) = p(head + 4) else { return out };
    let mut stack = vec![root]; let mut steps = 0;
    while let Some(n) = stack.pop() {
        steps += 1;
        if n == head || n < 0x10000 || steps > 3000 { continue; }
        let mut b = [0u8; 0x14];
        if !copy(n, &mut b) || b[0x11] != 0 { continue; }
        let w = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
        stack.push(w(0)); stack.push(w(8));
        let Some([object, block, flags]) = get::<[u32; 3]>(w(0xc)) else { continue };
        if flags & 0x7f != 1 || object < 0x10004 || u(block as usize + 4).unwrap_or(0) == 0 { continue; }
        let c = object as usize - 4;
        if is(c, CHARACTER) && !out.contains(&c) { out.push(c); }
    }
    out
}
fn hostile(me: i32, other: i32) -> bool {
    (0..12).contains(&me) && (0..12).contains(&other) && p(FACTIONS).and_then(|t| u(t + 0x10 + (me as usize * 12 + other as usize) * 4)) == Some(1)
}

/// Everyone the AI runs near `pos`, with what each of them is doing. (teams, agents) are counted for the log.
fn men(me: usize, pos: V3, count: &mut (usize, usize)) -> Vec<Man> {
    let mut out = Vec::new();
    let Some(teams) = p(TEAMS).filter(|&m| is(m, TEAM_MANAGER)) else { return out };
    for team in shared(teams + 8, 256) {
        if !is(team, TEAM) { continue; }
        count.0 += 1;
        for a in shared(team + 0xc, 64) {
            if !is(a, AGENT) || get::<u8>(a + 0x38) != Some(0) { continue; }
            count.1 += 1;
            let (Some(person), Some(agent)) = (p(a + 0x3c), p(a + 0x44)) else { continue };
            if person == me || !is(person, CHARACTER) || !is(agent, PLANNING_AGENT) { continue; }
            let Some(at) = v3(person + 0x18c) else { continue };
            if tac::flat(sub(at, pos)) > REACH { continue; }
            let Some(planner) = p(agent + 0x3c).filter(|&x| u(x + 0xa4) == Some(agent as u32)) else { continue };
            let sense = p(agent + 0x40).and_then(|s| shared(s + 4, 64).into_iter().find(|&s| is(s, SENSE))).unwrap_or(0);
            let target = shared(agent + 0x48, 32).into_iter().find(|&s| is(s, TARGET_SYSTEM)).and_then(|s| p(s + 0x20)).filter(|&v| is(v, TARGET_VALUE));
            let (object, status) = target.map(|t| (u(t + 0xc).unwrap_or(0) as usize, u(t + 0x24).unwrap_or(4))).unwrap_or((0, 4));
            let hunts = status < 4 && (object == me || object == me + 4);
            out.push(Man { person, agent, planner, sense, sees: hunts && status == 0, hunts, pos: at });
            if out.len() >= 96 { return out; }
        }
    }
    out
}
/// The action a man carries out right now: (class, address).
fn action(m: &Man) -> Option<(u32, usize)> {
    let w = get::<[u32; 10]>(m.planner + 0xa4)?;                           // +0xa4 .. +0xcc
    let (begin, end) = (w[8] as usize, w[9] as usize);
    if w[0] as usize != m.agent || begin < 0x10000 || end < begin + 0x30 || (end - begin) % 0x30 != 0 { return None; }
    let a = p(end - 0x30 + 4)?; let class = u(a)?;
    matches!(class, SEARCHING | ADVANCING).then_some(())?;
    (u(a + 0x88) == Some(m.agent as u32)).then_some((class, a))
}

/// Sends the men who are looking for you to their own places. Runs every frame: the step it waits for lasts one.
fn steer(s: &mut State) {
    if s.known.phase == Phase::Calm { return; }
    let count = s.roster.men.len() as u32;
    for i in 0..s.men.len() {
        let m = s.men[i];
        if !m.hunts || s.roster.place(m.person).is_none() { continue; }
        let Some((SEARCHING, a)) = action(&m) else { continue };
        if u(a + 0xa0) != Some(3) { continue; }
        let (Some(matrix), Some(target), Some(tries), Some(from)) = (get::<[f32; 16]>(a + 0xb8), v3(a + 0x240), u(a + 0x9c), v3(m.person + 0x18c)) else { continue };
        if tries > 1000 { continue; }
        let Some((slot, leg)) = s.roster.next_leg(m.person) else { continue };
        let goal = tac::search_point(&s.known, slot, count, leg, from);
        let Some(o) = tac::offset_for(goal, target, &matrix, OFFSET_SCALE) else { continue };
        if u(a + 0xa0) != Some(3) || !is(a, SEARCHING) { continue; }                        // still the same step
        if !(0..3).all(|k| poke(a + 0xf8 + k * 4, o[k])) { continue; }
        if tries > 4 && s.known.phase == Phase::Search { poke(a + 0x9c, 1u32); }             // the game gives up after ten; not while the search lasts
        s.sent += 1;
        if s.sent_logged < 12 {
            s.sent_logged += 1;
            crate::log!("Police: man {slot} of {count}, leg {leg}: to {:.0} m from where you were last seen, {:.0} m from him ({:.0} s ago, area {:.0} m)",
                        tac::flat(sub(goal, s.known.last)), tac::flat(sub(goal, from)), s.known.since, s.known.radius);
        }
    }
}
/// Puts back what the tactics changed, where the object still exists.
fn undo(s: &mut State) {
    for (sense, v) in s.senses.drain() {
        if !is(sense, SENSE) { continue; }
        for (o, k) in [0x40, 0x4c, 0x50].into_iter().zip(v) { if f(sense + o) == Some(k.wrote) { poke(sense + o, k.own); } }
    }
    for (at, k) in s.pace.drain() { if f(at) == Some(k.wrote) { poke(at, k.own); } }
}
/// Slower changes: who takes which place, how close they come, how far they see.
fn direct(s: &mut State, my: i32) {
    let me = s.known.last;
    let mut near: Vec<(f32, usize)> = s.men.iter().filter(|m| m.hunts && ride(m.person) == 0).map(|m| (tac::flat(sub(m.pos, me)), m.person)).filter(|m| m.0 < SEARCH_REACH).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let here: Vec<usize> = near.iter().map(|m| m.1).take(12).collect();
    s.roster.keep(&here);
    let lost = s.known.phase != Phase::Calm && s.known.since > 1.0;
    if lost && !s.lost { s.roster.restart(); }
    s.lost = lost;
    let dark = p(WORLD_TIME).and_then(|w| f(w + 0x20)).filter(|h| (0.0..=24.0).contains(h)).map(tac::darkness).unwrap_or(0.0);
    let (see, hear) = (tac::sight(s.known.phase, dark, s.known.disguised), tac::hearing(s.known.phase));
    let mut kept = HashMap::new();
    for m in &s.men {
        if !u(m.person + 0x480).is_some_and(|x| hostile(my, x as i32)) { continue; }
        if m.sense != 0 && is(m.sense, SENSE) {
            const AT: [usize; 3] = [0x40, 0x4c, 0x50];
            if let [Some(a), Some(b), Some(c)] = AT.map(|o| f(m.sense + o)) {
                let mut v = s.senses.get(&m.sense).copied().unwrap_or([a, b, c].map(Scaled::new));
                for (k, now) in [a, b, c].into_iter().enumerate() {
                    if !(1.0..=250_000.0).contains(&now) { continue; }                     // 1 m .. 500 m, squared
                    let r = if k == 0 { see } else { hear };
                    if let Some(n) = v[k].set(now, |own| (own * r * r).clamp(1.0, 62_500.0)) { poke(m.sense + AT[k], n); }
                }
                kept.insert(m.sense, v);
            }
        }
        if s.known.phase == Phase::Pursuit { if let (Some(slot), Some((ADVANCING, a))) = (s.roster.place(m.person), action(m)) {
            let c = tac::close_in(slot, s.known.stars);
            if f(a + 0x9c).is_some_and(|now| (0.0..=1.0).contains(&now) && (now - c).abs() > 1e-3) { poke(a + 0x9c, c); }
        } }
    }
    s.senses = kept;
}
/// The heat machine: reads it, and paces it by what the police know.
fn heat(s: &mut State, person: usize, pos: V3, dt: f32) {
    let Some(sys) = p(HEAT) else { s.heat.valid = 0; return };
    let Some(state) = u(sys + 0x84).filter(|&x| x <= 3) else { s.heat.valid = 0; return };
    let now = Now {
        state, level: u(sys + 0xc).unwrap_or(0) as i32, amount: f(sys + 0x30).unwrap_or(0.0), full: f(sys + 0x14).unwrap_or(0.0),
        seen: p(AI).and_then(|a| get::<u8>(a + 0x78)).unwrap_or(0) != 0 || s.men.iter().any(|m| m.sees), pos, ride: ride(person),
    };
    let back = tac::update(&mut s.known, &now, dt);
    if TACTICS.load(Ordering::Relaxed) {
        let paused = get::<u8>(sys + 0x2c) != Some(0);
        if let (Some(v), false) = (back, paused) {
            if v <= now.full && poke(sys + 0x30, v) { crate::log!("Police: seen again in the hot area - heat back to {v:.0}"); }
        }
        let object = |i: usize, class: u32| p(sys + 0x88 + i * 4).filter(|&o| is(o, class) && u(o + 4) == Some((sys + 0x84) as u32));
        let mut scale = |at: usize, by: f32, most: f32| if let Some(v) = f(at).filter(|v| *v > 0.0 && *v < 1000.0) {
            if let Some(n) = s.pace.entry(at).or_insert(Scaled::new(v)).set(v, |own| (own * by).min(most)) { poke(at, n); }
        };
        match state {
            1 if s.known.phase == Phase::Hot => if let Some(o) = object(1, UNDETECTED_STATE) { if f(o + 8).is_some_and(|v| (0.0..2.0).contains(&v)) { poke(o + 8, 2.0f32); } },
            2 => if let Some(o) = object(2, SEARCH_STATE) { scale(o + 0xc, tac::cooling(&s.known, pos), 20.0); },
            3 => if let Some(o) = object(3, COMBAT_STATE) {
                let (time, reach) = tac::persistence(s.known.stars);                       // against the game's 20 s and 30 m
                scale(o + 0x1c, time / 20.0, 60.0); scale(o + 0x20, reach / 30.0, 150.0);
            },
            _ => {}
        }
    }
    let k = &s.known;
    s.heat = Jc2Heat {
        version: 2, level: now.level, state, seen: now.seen as u32, stars: if k.phase == Phase::Calm { 0 } else { k.stars }, mode: k.phase as u32, contacts: s.list.len() as u32, valid: 1,
        amount: now.amount, full: now.full, last: k.last, radius: k.radius, hot: k.hot, focus: s.heat.focus,
        seeing: s.men.iter().filter(|m| m.sees).count() as u32, searching: s.heat.searching, disguised: k.disguised as u32, since: k.since, pos,
    };
    let is_now = (k.phase, s.heat.stars, state);
    if is_now != s.was && s.logged < 80 {
        s.logged += 1; s.was = is_now;
        crate::log!("Police: {:?}, {} star(s) - game: level {}, state {state}, amount {:.1} of {:.1}; {} men near, {} after you, {} see you, {} sent searching so far{}",
                    k.phase, s.heat.stars, now.level, now.amount, now.full, s.men.len(), s.men.iter().filter(|m| m.hunts).count(), s.heat.seeing, s.sent, if k.disguised { "; you changed vehicles" } else { "" });
    }
}

/// People around the player for the display, eight times a second.
fn look(s: &mut State, me: usize, pos: V3, dt: f32) {
    let my = u(me + 0x480).unwrap_or(99) as i32;
    if s.god { if let Some(full) = f(me + 0xe4) { poke(me + 0xe8, full); } }
    let mut count = (0, 0);
    s.men = men(me, pos, &mut count);
    if TACTICS.load(Ordering::Relaxed) { direct(s, my); }
    let mut all = characters();
    for m in &s.men { if !all.contains(&m.person) { all.push(m.person); } }
    let mut list = Vec::new(); let mut searching = 0;
    for c in all {
        if c == me { continue; }
        let (Some([full, health]), Some(back), Some(at), Some(faction)) = (get::<[f32; 2]>(c + 0xe4), v3(c + 0x17c), v3(c + 0x18c), u(c + 0x480)) else { continue };
        let way = sub(pos, at); let d = dot(way, way).sqrt();
        if !(health > 0.0 && full > 0.0 && d <= REACH) { continue; }
        let dir = [-back[0], -back[1], -back[2]]; let mut flags = 0;
        if hostile(my, faction as i32) {
            flags |= F_HOSTILE;
            if d < 60.0 && d > 0.1 && dot(dir, way) / d > 0.5 { flags |= F_FACING; }
        }
        if let Some(m) = s.men.iter().find(|m| m.person == c) {
            if m.sees { flags |= F_SEES; }
            if m.hunts && !m.sees && matches!(action(m), Some((SEARCHING, _))) { flags |= F_SEARCHING; searching += 1; }
        }
        list.push(Jc2Contact { pos: at, dir, health: (health / full).clamp(0.0, 1.0), dist: d, faction: faction as i32, flags, id: c as u32, notice: 0.0 });
    }
    list.sort_by(|a, b| a.dist.total_cmp(&b.dist)); list.truncate(96);
    s.heat.searching = searching;

    // marking: keep an enemy in the middle of the view for a quarter of a second while aiming (JC2FX knows who that is)
    let aiming = player().and_then(|pl| u(pl + 0x300)).unwrap_or(0) != 0;
    let best = if aiming { AIMED.load(Ordering::Relaxed) } else { 0 };
    if best != 0 && best == s.aim.0 { s.aim.1 += dt; } else { s.aim = (best, 0.0); }
    if s.aim.0 != 0 && s.aim.1 > 0.25 && !s.marks.iter().any(|m| m.0 == s.aim.0) { s.marks.push((s.aim.0, 0.0)); if s.marks.len() > 40 { s.marks.remove(0); } }
    for m in &mut s.marks { if list.iter().any(|c| c.id == m.0) { m.1 = 0.0; } else { m.1 += dt; } }
    s.marks.retain(|m| m.1 < 3.0);                                         // gone (dead or far away)

    // being noticed: at once for one who sees you, slowly while one nearby is turned your way
    for c in &mut list {
        let i = s.notice.iter().position(|n| n.0 == c.id).unwrap_or_else(|| { s.notice.push((c.id, 0.0)); s.notice.len() - 1 });
        let n = &mut s.notice[i].1;
        if c.flags & F_SEES != 0 { *n += dt * 4.0; } else if c.flags & F_FACING != 0 { *n = (*n + dt * (1.0 - c.dist / 60.0).max(0.05) * 0.8).min(n.max(0.7)); } else { *n -= dt * 0.6; }
        *n = n.clamp(0.0, 1.0); c.notice = *n;
        if s.marks.iter().any(|m| m.0 == c.id) { c.flags |= F_MARKED; }
    }
    s.notice.retain(|n| list.iter().any(|c| c.id == n.0));
    if !s.seen_people && !list.is_empty() {
        s.seen_people = true;
        crate::log!("Police: player at ({:.1}, {:.1}, {:.1}), faction {my}, {} people near", pos[0], pos[1], pos[2], list.len());
        for c in list.iter().take(5) { crate::log!("  person at ({:.1}, {:.1}, {:.1}), {:.1} m, faction {}, health {:.0}%, {}", c.pos[0], c.pos[1], c.pos[2], c.dist, c.faction, c.health * 100.0, if c.flags & F_HOSTILE != 0 { "hostile" } else { "not hostile" }); }
    }
    if !s.seen_men && count.1 > 0 {
        s.seen_men = true;
        let senses = s.men.iter().filter(|m| m.sense != 0).count();
        crate::log!("Police: the AI runs {} team(s), {} men; {} near you, {} of them with eyes{}", count.0, count.1, s.men.len(), senses,
                    s.men.iter().find(|m| m.sense != 0).and_then(|m| f(m.sense + 0x40)).map(|v| format!(" (sight {:.0} m now)", v.max(0.0).sqrt())).unwrap_or_default());
    }
    s.list = list;
}

/// Once per frame (JC2FX's present).
pub fn frame(dt: f32) {
    if !ON.load(Ordering::Relaxed) { return; }
    let Ok(mut g) = ST.try_lock() else { return };
    let s = g.get_or_insert_with(State::default);
    let dt = dt.clamp(0.0, 0.25);
    let held = FOCUS_LOCK.load(Ordering::Relaxed) || (super::aim::game_in_front() && FOCUS_KEY.load(Ordering::Relaxed) != 0 && unsafe { crate::safemode::key_state(FOCUS_KEY.load(Ordering::Relaxed) as i32) } < 0);
    s.heat.focus = (s.heat.focus + if held { dt * 5.0 } else { -dt * 4.0 }).clamp(0.0, 1.0);
    let Some((me, pos)) = player_character().and_then(|c| Some((c, v3(c + 0x18c)?))) else { s.heat.valid = 0; s.list.clear(); s.men.clear(); s.senses.clear(); return };
    s.since += dt;
    if s.since >= ROSTER_EVERY { 
        let d = s.since; s.since = 0.0;
        let t = std::time::Instant::now(); look(s, me, pos, d);
        if !s.men.is_empty() && s.cost.0 < 400 {                         // about a minute with people around: what it costs, once
            let ms = t.elapsed().as_secs_f32() * 1000.0; s.cost = (s.cost.0 + 1, s.cost.1 + ms, s.cost.2.max(ms));
            if s.cost.0 == 400 { crate::log!("Police: reading the AI takes {:.2} ms, at most {:.2} ms, eight times a second", s.cost.1 / 400.0, s.cost.2); }
        }
    }
    heat(s, me, pos, dt);
    if !TACTICS.load(Ordering::Relaxed) { undo(s); } else if s.heat.valid != 0 { steer(s); }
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
    format!("{}, {} star(s), heat {:.0} of {:.0} (level {})\nlast seen {:.0} s ago, search area {:.0} m{}\n{} people near, {} hostile, {} see you, {} searching, {} marked; {} sent searching so far",
            ["no alert", "in pursuit", "searching for you", "hot area"][h.mode as usize & 3], h.stars, h.amount, h.full, h.level, h.since, h.radius, if h.disguised != 0 { ", they do not know this vehicle" } else { "" },
            s.list.len(), s.list.iter().filter(|c| c.flags & F_HOSTILE != 0).count(), h.seeing, h.searching, s.marks.len(), s.sent)
}
pub fn people(n: usize) -> String {
    let g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_ref() else { return "not running".into() };
    if s.list.is_empty() { return "nobody near".into(); }
    s.list.iter().take(n).map(|c| {
        let mut w = vec![if c.flags & F_HOSTILE != 0 { "hostile" } else { "-" }];
        for (bit, name) in [(F_SEES, "sees you"), (F_SEARCHING, "searching"), (F_MARKED, "marked")] { if c.flags & bit != 0 { w.push(name); } }
        format!("{:5.0} m  faction {:2}  health {:3.0}%  {}", c.dist, c.faction, c.health * 100.0, w.join(", "))
    }).collect::<Vec<_>>().join("\n")
}
pub fn clear_marks() { if let Some(s) = ST.lock().unwrap_or_else(|p| p.into_inner()).as_mut() { s.marks.clear(); } }
pub fn toggle_focus() -> bool { !FOCUS_LOCK.fetch_xor(true, Ordering::Relaxed) }
pub fn toggle_tactics() -> bool { !TACTICS.fetch_xor(true, Ordering::Relaxed) }
pub fn toggle_god() -> bool { let mut g = ST.lock().unwrap_or_else(|p| p.into_inner()); let s = g.get_or_insert_with(State::default); s.god = !s.god; s.god }
pub fn heal() -> Option<f32> { let c = player_character()?; let full = f(c + 0xe4)?; (full > 0.0 && full < 1e6 && poke(c + 0xe8, full)).then_some(full) }
/// Lets the search run out at once. The game itself then steps the heat down; it does nothing during a pursuit.
pub fn cool() -> &'static str {
    match p(HEAT).and_then(|h| u(h + 0x84).map(|s| (h, s))) {
        Some((h, 2)) if poke(h + 0x30, 0.0f32) => "the search is called off",
        Some((_, 3)) => "they can see you: break line of sight first",
        Some(_) => "nobody is after you",
        None => "no heat system yet",
    }
}
pub fn world_time(set: Option<(usize, f32)>) -> Option<(f32, f32)> {
    let w = p(WORLD_TIME)?;
    if let Some((o, v)) = set { poke(w + o, v); }
    let t = get::<[f32; 2]>(w + 0x20)?; Some((t[0], t[1]))
}

pub fn install(cfg: &Config) {
    if !cfg.flag("Police", true) { crate::log!("Police: off in JC2Mod.ini"); return; }
    let holds = |sig: &[(usize, &[u8])]| sig.iter().all(|(a, b)| crate::iat::readable(*a, b.len()) && unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } == *b);
    // reading: character check in the aim search, heat state, relation lookup, seat
    if !holds(&[(0x0061_7c87, &[0x83, 0xf8, 0x01]), (0x0052_30a1, &[0x8b, 0x89, 0x84, 0x00, 0x00, 0x00]), (0x0071_f6f1, &[0x8b, 0x44, 0x91, 0x10]), (0x0069_62eb, &[0x8b, 0x87, 0xe4, 0x02, 0x00, 0x00])]) {
        crate::log!("Police: the game's code is not where this build's map says - off"); return;
    }
    // steering: plan, planner's owner, planner and senses of an agent, the search spot, tries, range of an advance, sight, the three heat states
    let steers = holds(&[(0x0048_d165, &[0x8d, 0xb7, 0xbc, 0x00, 0x00, 0x00]), (0x0048_4221, &[0x8b, 0xec, 0x51, 0x8b, 0x41, 0x08]), (0x0048_9374, &[0x8b, 0x96, 0xa4, 0x00, 0x00, 0x00]),
                         (0x0047_28dd, &[0x8b, 0x4e, 0x3c]), (0x0047_28d0, &[0x8b, 0x4e, 0x40]), (0x0085_3a8f, &[0xf3, 0x0f, 0x58, 0x87, 0x40, 0x02, 0x00, 0x00]),
                         (0x005d_6055, &[0x83, 0x86, 0x9c, 0x00, 0x00, 0x00, 0x01]), (0x007d_6685, &[0xf3, 0x0f, 0x59, 0xb6, 0x9c, 0x00, 0x00, 0x00]), (0x006e_819a, &[0xf3, 0x0f, 0x10, 0x57, 0x40]),
                         (0x006f_fb15, &[0xf3, 0x0f, 0x10, 0x42, 0x08]), (0x0061_cf4e, &[0xf3, 0x0f, 0x10, 0x56, 0x0c]), (0x0051_93d1, &[0xd9, 0x46, 0x20])]);
    TACTICS.store(steers && cfg.flag("PoliceTactics", true), Ordering::Relaxed);
    FOCUS_KEY.store(cfg.float("FocusKey", 78.0) as u32, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    crate::log!("Police: on, tactics {} (coordinated search, hot area, alert levels); hold key {} for Focus", if TACTICS.load(Ordering::Relaxed) { "on" } else if steers { "off in JC2Mod.ini" } else { "off: the AI code is not where this build's map says" }, FOCUS_KEY.load(Ordering::Relaxed));
}

/// For tests/police_sim.rs, which has no game code to check signatures in.
#[cfg(test)]
pub fn start_for_test(tactics: bool) { *ST.lock().unwrap() = None; ON.store(true, Ordering::Relaxed); TACTICS.store(tactics, Ordering::Relaxed); }
const _: () = assert!(core::mem::size_of::<Jc2Heat>() == 92 && core::mem::size_of::<Jc2Contact>() == 48);

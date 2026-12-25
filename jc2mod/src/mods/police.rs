//! Police: the heat system and the men behind it. Decisions are in tactics.rs and stealth.rs, this file reads and writes
//! the game.
//!
//! Only data is written, never code, and every object is identified by its class before anything in it is used, so a man
//! the game has just removed only costs a skipped step.
//!
//! From the disassembly (Steam 2026-12 layout):
//!   heat      *0x1191710: +0x0c how many restricted zones you are in (0x7cb4f8), +0x14 full amount, +0x2c 11 factions of
//!             8 bytes: +0 paused, +4 amount (0x74b580); the police are 0. +0x84 state (0 default, 1 undetected, 2 search,
//!             3 combat), +0x88.. the four state objects (each: +4 back to +0x84). There is no stored level.
//!             undetected +8 time left; search +0xc heat lost per second (0x61cf30); combat +0x10 / +0x14 time left until
//!             the search (0x8439f0), +0x1c its start value, +0x20 how far from the last sighting that holds (0x519390)
//!   attacks   someone attacks you when he sees you if his faction has heat on you, or if he is police and you are in a
//!             restricted zone (0x71f5a0)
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
//!   sight     CCharacterSense, squared metres: +0x40 sight, +0x44 height, +0x4c / +0x50 hearing (0x6e8140, 0x53fd10);
//!             +0x48 cosine of half his field of view (0x7e9150); +0xd8 seconds to his next look (0x7af8b0). All of them
//!             bound what he can notice at all, so a man with 1 m of each notices nobody
//!   person    CCharacter: +0xe8 / +0xe4 health, +0x15c matrix (axis z at +0x17c points backwards, position +0x18c),
//!             +0x2e0 seat (weak), +0x480 faction; seat +0x14 vehicle (weak)
//!   hostile   *0x1191064 +0x10: 12 x 12 table of relations, 1 = hostile (0x71f6d0)
use crate::config::Config;
use crate::iat::{copy, get, poke};
use crate::mem::{f, holds, is, p, shared, u, v3, weak};
use crate::plants::{self, Plant};
use crate::stealth::{self, Gate, Notice, Reflex, Stance, View, Warning, You};
use crate::tactics::{self as tac, dot, sub, Known, Now, Phase, Roster, Scaled, V3};
use super::player as body;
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

pub const F_HOSTILE: u32 = 1;           // his faction is an enemy of yours
pub const F_MARKED: u32 = 2;
pub const F_FACING: u32 = 4;            // a threat, close, and turned towards the player
pub const F_SEES: u32 = 8;              // the game says this one sees the player
pub const F_SEARCHING: u32 = 16;
pub const F_THREAT: u32 = 32;           // attacks when he sees you
pub const F_SPOTTER: u32 = 64;          // the one who has just found you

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
    // version 3
    pub zone: u32, pub stealth: u32, pub stance: u32,     // stealth::Stance
    pub visible: f32, pub noise: f32, pub lit: f32,       // 0-1; the noise in metres
    pub reflex: f32, pub threats: u32,                    // 0-1: slow motion left
}

/// One of the AI's men near the player.
#[derive(Clone, Copy)]
struct Man { person: usize, agent: usize, planner: usize, sense: usize, sees: bool, hunts: bool, pos: V3 }
/// Everyone near the player, the dead too.
#[derive(Clone, Copy)]
struct Person { id: usize, pos: V3, dir: V3, health: f32, dist: f32, faction: i32 }
/// The one who found the player, and for how long he has known.
#[derive(Clone, Copy)]
struct Spotter { who: usize, time: f32 }

#[derive(Default)]
struct State {
    known: Known, heat: Jc2Heat, list: Vec<Jc2Contact>, men: Vec<Man>, roster: Roster,
    senses: HashMap<usize, [Scaled; 3]>, pace: HashMap<usize, Scaled>,
    marks: Vec<(u32, f32)>, notice: HashMap<usize, Notice>, aim: (u32, f32), since: f32,
    you: You, was_at: Option<V3>, reflex: Reflex, spot: Option<Spotter>, begin: bool, fresh: f32, before: Phase, quiet: f32, health: HashMap<usize, f32>, bodies: Vec<usize>, found: u32,
    was: (Phase, u32, u32), cost: (u32, f32, f32), logged: u32, seen_people: bool, seen_men: bool, sent: u32, sent_logged: u32, lost: bool, god: bool,
    orders: Orders, gate: Gate, gate_was: Warning, found_now: Vec<usize>,
}
static ST: Mutex<Option<State>> = Mutex::new(None);

/// What the rest of the mod tells the men's senses (mods/ops.rs).
#[derive(Default, Clone, Debug)]
pub struct Orders {
    pub asleep: Vec<usize>,             // lying on the ground, unconscious: for the others that is a body
    pub blind: Vec<usize>,              // held, reeling or with their hands up
    pub sharp: Vec<(usize, f32)>,       // who sees better than others (a nemesis)
    pub recognised: f32, pub hunted: f32, pub known: u32,       // the player's fame: speed, endurance, rank (0 = none told yet)
    pub walls: Vec<usize>,              // who has something solid between himself and the player
    pub plants: Vec<Plant>,             // the bushes near
    pub hush: f32, pub soft: f32, pub camo: f32, pub rain: f32,         // stealth::You's fields of these names
}
static ORDERS: Mutex<Orders> = Mutex::new(Orders { asleep: vec![], blind: vec![], sharp: vec![], recognised: 1.0, hunted: 1.0, known: 0, walls: vec![], plants: vec![], hush: 0.0, soft: 0.0, camo: 0.0, rain: 0.0 });
fn orders() -> Orders { ORDERS.lock().unwrap_or_else(|p| p.into_inner()).clone() }
pub fn order(o: Orders) { *ORDERS.lock().unwrap_or_else(|p| p.into_inner()) = o; }
/// What the rest of the mod needs to know, copied out.
#[derive(Default, Clone, Debug)]
pub struct Report { pub list: Vec<Jc2Contact>, pub heat: Jc2Heat, pub gate: Warning, pub gate_left: f32, pub found: Vec<usize> }
pub fn report() -> Option<Report> {
    let mut g = ST.try_lock().ok()?; let s = g.as_mut()?;
    Some(Report { list: s.list.clone(), heat: s.heat, gate: s.gate.stage, gate_left: s.gate.left, found: std::mem::take(&mut s.found_now) })
}
/// Marks a person for the display, as aiming at him does.
pub fn mark(id: u32) { if let Ok(mut g) = ST.lock() { if let Some(s) = g.as_mut() { if !s.marks.iter().any(|m| m.0 == id) { s.marks.push((id, 0.0)); if s.marks.len() > 40 { s.marks.remove(0); } } } } }
/// Something is wrong at that place (a post does not answer): they are on their guard there. Only out of the calm.
pub fn alarm(at: V3, seconds: f32) -> bool {
    let mut g = ST.lock().unwrap_or_else(|p| p.into_inner()); let Some(s) = g.as_mut().filter(|s| s.known.phase == Phase::Calm) else { return false };
    s.known = Known { phase: Phase::Hot, stars: 1, last: at, hot: seconds, radius: 120.0, ..Known::default() }; true
}
static ON: AtomicBool = AtomicBool::new(false);
static TACTICS: AtomicBool = AtomicBool::new(false);
static STEALTH: AtomicBool = AtomicBool::new(false);
static REFLEX: AtomicBool = AtomicBool::new(false);
static FOCUS_KEY: AtomicU32 = AtomicU32::new(0);
static AIMED: AtomicU32 = AtomicU32::new(0);
static FOCUS_LOCK: AtomicBool = AtomicBool::new(false);

fn player() -> Option<usize> { p(p(CHARACTERS)? + 0x3570).filter(|&c| u(c).is_some()) }
pub fn player_character() -> Option<usize> { p(player()? + 0x48).filter(|&c| is(c, CHARACTER)) }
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
/// The factions' relations, read once per look.
struct Relations([u32; 144]);
impl Relations {
    fn read() -> Relations { Relations(p(FACTIONS).and_then(|t| get(t + 0x10)).unwrap_or([0; 144])) }
    fn hostile(&self, a: i32, b: i32) -> bool { (0..12).contains(&a) && (0..12).contains(&b) && self.0[a as usize * 12 + b as usize] == 1 }
}
/// The game's rule for who attacks the player on sight.
struct Threats { heat: [(u32, f32); 11], zone: bool }
impl Threats {
    fn read() -> Threats {
        let Some(sys) = p(HEAT) else { return Threats { heat: [(1, 0.0); 11], zone: false } };
        Threats { heat: get(sys + 0x2c).unwrap_or([(1, 0.0); 11]), zone: zones(sys) > 0 }
    }
    fn on_sight(&self, faction: i32) -> bool { (0..11).contains(&faction) && self.heat[faction as usize].1 > 0.0 || faction == 0 && self.zone && self.heat[0].0 & 0xff == 0 }
}
fn zones(sys: usize) -> i32 { u(sys + 0xc).map(|v| v as i32).filter(|v| (0..1000).contains(v)).unwrap_or(0) }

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
/// Squared metres: a man who is held is closer than one metre and must not notice who holds him.
const NOTHING: f32 = 0.01;
const EYES: [usize; 3] = [0x40, 0x4c, 0x50];
/// Gives a man his own eyes and ears back, if he still exists.
fn restore(sense: usize, v: [Scaled; 3]) {
    if !is(sense, SENSE) { return; }
    for (o, k) in EYES.into_iter().zip(v) { if f(sense + o) == Some(k.wrote) { poke(sense + o, k.own); } }
}
/// Puts back what was changed and is switched off now.
fn undo(s: &mut State, senses: bool, pace: bool) {
    if senses { for (sense, v) in s.senses.drain() { restore(sense, v); } s.notice.clear(); }
    if pace { for (at, k) in s.pace.drain() { if f(at) == Some(k.wrote) { poke(at, k.own); } } }
}
/// Slower changes: who takes which place, how close they come.
fn direct(s: &mut State) {
    let me = s.known.last;
    let mut near: Vec<(f32, usize)> = s.men.iter().filter(|m| m.hunts && ride(m.person) == 0).map(|m| (tac::flat(sub(m.pos, me)), m.person)).filter(|m| m.0 < SEARCH_REACH).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let here: Vec<usize> = near.iter().map(|m| m.1).take(12).collect();
    s.roster.keep(&here);
    let lost = s.known.phase != Phase::Calm && s.known.since > 1.0;
    if lost && !s.lost { s.roster.restart(); }
    s.lost = lost;
    if s.known.phase == Phase::Pursuit { for m in &s.men {
        let (Some(slot), Some((ADVANCING, a))) = (s.roster.place(m.person), action(m)) else { continue };
        let c = tac::close_in(slot, s.known.stars);
        if f(a + 0x9c).is_some_and(|now| (0.0..=1.0).contains(&now) && (now - c).abs() > 1e-3) { poke(a + 0x9c, c); }
    } }
}
/// What each man can see and hear, and what he has noticed so far.
fn senses(s: &mut State, my: i32, pos: V3, people: &[Person], enemies: &Relations, threats: &Threats, dt: f32) {
    let (tactics, sneak) = (TACTICS.load(Ordering::Relaxed), STEALTH.load(Ordering::Relaxed));
    let phase = s.known.phase; let you = s.you;
    let night = if tactics { you.dark } else { 0.0 };
    let (see, hear) = if tactics { (tac::sight(phase, night, you.disguised), tac::hearing(phase)) } else { (1.0, 1.0) };
    let mut kept = HashMap::new(); let mut noticed = HashMap::new();
    for m in &s.men {
        let Some(who) = people.iter().find(|x| x.id == m.person) else { continue };
        if !enemies.hostile(my, who.faction) || m.sense == 0 || !is(m.sense, SENSE) { continue; }
        let [Some(a), Some(b), Some(c)] = EYES.map(|o| f(m.sense + o)) else { continue };
        let mut v = s.senses.get(&m.sense).copied().unwrap_or([a, b, c].map(Scaled::new));
        let own = [0, 1, 2].map(|k| if [a, b, c][k] == v[k].wrote { v[k].own } else { [a, b, c][k] }.max(0.0).sqrt());
        let (mut see, mut shut, mut none) = (see, false, false);
        if sneak {
            let mut n = s.notice.get(&m.person).copied().unwrap_or_default();
            let blind = s.orders.blind.contains(&m.person) || s.orders.asleep.contains(&m.person);
            let way = sub(pos, who.pos); let hit = s.health.get(&m.person).is_some_and(|h| who.health < h - 0.01);
            if blind { n = Notice::default(); shut = true; none = true; }
            else if m.sees || m.hunts || phase == Phase::Pursuit { if m.sees || threats.on_sight(who.faction) { n.knows(); } }
            else {
                let view = View { dist: who.dist.max(0.1), rise: way[1], ahead: dot(who.dir, way) / who.dist.max(0.1), range: own[0], loud: own[2].clamp(10.0, 150.0),
                                  edge: f(m.sense + 0x48).unwrap_or(0.0).clamp(-0.5, 0.95), tall: f(m.sense + 0x44).unwrap_or(2500.0).clamp(1.0, 1.0e4).sqrt(),
                                  wall: s.orders.walls.contains(&m.person), leaves: if you.stance == Stance::Ride { 0.0 } else { plants::between(&s.orders.plants, [who.pos[0], who.pos[1] + 1.6, who.pos[2]], [pos[0], pos[1] + tall(you.stance) * 0.7, pos[2]]) } };
                let what = if !threats.on_sight(who.faction) { (0.0, 0.0) } else if hit { (99.0, 1.0) } else {
                    let (r, sure) = stealth::rate(&you, &view, phase); let k = s.orders.recognised * s.orders.sharp.iter().find(|x| x.0 == m.person).map_or(1.0, |x| x.1);
                    (r * k, if s.gate.holds() { sure.min(0.5) } else { sure })
                };
                // his other enemies matter as much: a man with one of them near keeps his eyes
                let busy = people.iter().any(|x| x.id != who.id && x.health > 0.0 && enemies.hostile(who.faction, x.faction) && { let d = sub(x.pos, who.pos); dot(d, d) < 150.0 * 150.0 });
                let open = n.step(what, phase, dt);
                shut = !open && !busy;
                if open { see = see.max(who.dist * 1.2 / own[0].max(1.0)); poke(m.sense + 0xd8, 0.0f32); }      // he looks now, not in a second
            }
            if m.hunts && !blind && phase == Phase::Search { see *= you.visibility().clamp(0.35, 1.2); }
            noticed.insert(m.person, n);
        }
        for (k, now) in [a, b, c].into_iter().enumerate() {
            if !(NOTHING..=250_000.0).contains(&now) { continue; }                          // up to 500 m, squared
            let r = if k == 0 { see } else { hear };
            if let Some(n) = v[k].set(now, |own| if none { NOTHING } else if shut { 1.0 } else { (own * r * r).clamp(1.0, 62_500.0) }) { poke(m.sense + EYES[k], n); }
        }
        kept.insert(m.sense, v);
    }
    for (sense, v) in &s.senses { if !kept.contains_key(sense) { restore(*sense, *v); } }
    s.senses = kept; s.notice = noticed;
}
/// A guard who comes across a body puts the others on their guard.
fn bodies(s: &mut State, people: &[Person], enemies: &Relations, my: i32) {
    s.bodies.retain(|b| people.iter().any(|x| x.id == *b && x.health <= 0.0));
    if s.known.phase != Phase::Calm { return; }
    for d in people.iter().filter(|d| d.health <= 0.0 && enemies.hostile(my, d.faction)) {
        if s.bodies.contains(&d.id) { continue; }
        let finder = s.men.iter().filter_map(|m| people.iter().find(|x| x.id == m.person)).find(|x| {
            let w = sub(d.pos, x.pos); let l = dot(w, w).sqrt();
            x.health > 0.0 && x.faction == d.faction && l < 22.0 && w[1].abs() < 3.0 && (l < 2.0 || dot(x.dir, w) / l > 0.5)
        });
        if let Some(x) = finder {
            s.bodies.push(d.id); s.found += 1; s.found_now.push(d.id);
            s.known = Known { phase: Phase::Hot, stars: 1, last: d.pos, hot: 60.0, radius: 120.0, ..Known::default() };
            if s.found <= 10 { crate::log!("Stealth: a body was found, {:.0} m from you - they are on their guard for 60 s", x.dist); }
            return;
        }
    }
}
/// The heat machine: reads it, and paces it by what the police know.
fn heat(s: &mut State, person: usize, pos: V3, dt: f32) {
    let Some(sys) = p(HEAT) else { s.heat.valid = 0; return };
    let Some(mut state) = u(sys + 0x84).filter(|&x| x <= 3) else { s.heat.valid = 0; return };
    let paused = get::<u8>(sys + 0x2c) != Some(0);
    let object = |i: usize, class: u32| p(sys + 0x88 + i * 4).filter(|&o| is(o, class) && u(o + 4) == Some((sys + 0x84) as u32));
    let mut amount = f(sys + 0x30).unwrap_or(0.0);
    let seen = if s.quiet > 0.0 { s.men.iter().any(|m| m.sees && alive(m.person) && !s.orders.asleep.contains(&m.person) && !s.orders.blind.contains(&m.person)) } else { p(AI).and_then(|a| get::<u8>(a + 0x78)).unwrap_or(0) != 0 || s.men.iter().any(|m| m.sees) };
    if s.quiet > 0.0 {
        // the only one who knew is dead: the alarm he raised runs out at once
        s.quiet = if seen || paused { 0.0 } else { s.quiet - dt };
        if s.quiet > 0.0 && state >= 2 {
            if amount > 0.0 && poke(sys + 0x30, 0.0f32) { amount = 0.0; }
            if let Some(o) = object(3, COMBAT_STATE).filter(|_| state == 3) { poke(o + 0x10, 0.0f32); poke(o + 0x14, 0.0f32); }
            state = 0;
        }
    }
    let now = Now { state, amount, full: f(sys + 0x14).unwrap_or(0.0), seen, pos, ride: ride(person) };
    let before = s.known.phase;
    let back = tac::update(&mut s.known, &now, dt);
    if STEALTH.load(Ordering::Relaxed) { spotted(s, before, seen, dt); }
    if TACTICS.load(Ordering::Relaxed) {
        if let (Some(v), false) = (back, paused) {
            if v <= now.full && poke(sys + 0x30, v) { crate::log!("Police: seen again in the hot area - heat back to {v:.0}"); }
        }
        let mut scale = |at: usize, by: f32, most: f32| if let Some(v) = f(at).filter(|v| *v > 0.0 && *v < 1000.0) {
            if let Some(n) = s.pace.entry(at).or_insert(Scaled::new(v)).set(v, |own| (own * by).min(most)) { poke(at, n); }
        };
        match state {
            1 if s.known.phase == Phase::Hot => if let Some(o) = object(1, UNDETECTED_STATE) { if f(o + 8).is_some_and(|v| (0.0..2.0).contains(&v)) { poke(o + 8, 2.0f32); } },
            2 => if let Some(o) = object(2, SEARCH_STATE) { scale(o + 0xc, tac::cooling(&s.known, pos) / s.orders.hunted.max(1.0), 20.0); },
            3 => if let Some(o) = object(3, COMBAT_STATE) {
                let (time, reach) = tac::persistence(s.known.stars);                       // against the game's 20 s and 30 m
                scale(o + 0x1c, time / 20.0 * s.orders.hunted.max(1.0), 60.0); scale(o + 0x20, reach / 30.0, 150.0);
            },
            _ => {}
        }
    }
    let k = &s.known;
    s.heat = Jc2Heat {
        version: 3, level: tac::level(now.amount, now.full) as i32, state, seen: now.seen as u32, stars: if k.phase == Phase::Calm { 0 } else { k.stars }, mode: k.phase as u32, contacts: s.list.len() as u32, valid: 1,
        amount: now.amount, full: now.full, last: k.last, radius: k.radius, hot: k.hot, focus: s.heat.focus,
        seeing: s.men.iter().filter(|m| m.sees).count() as u32, searching: s.heat.searching, disguised: k.disguised as u32, since: k.since, pos,
        zone: zones(sys) as u32, stealth: STEALTH.load(Ordering::Relaxed) as u32, stance: s.you.stance as u32, visible: s.you.shown(k.phase), noise: s.you.noise(60.0), lit: s.you.lit,
        reflex: if s.reflex.active() { s.reflex.left / stealth::REFLEX } else { 0.0 }, threats: s.heat.threats,
    };
    let is_now = (k.phase, s.heat.stars, state);
    if is_now != s.was && s.logged < 80 {
        s.logged += 1; s.was = is_now;
        crate::log!("Police: {:?}, {} star(s) - game: state {state}, amount {:.1} of {:.1}, {} restricted zone(s); {} men near, {} after you, {} see you, {} sent searching so far{}",
                    k.phase, s.heat.stars, now.amount, now.full, s.heat.zone, s.men.len(), s.men.iter().filter(|m| m.hunts).count(), s.heat.seeing, s.sent, if k.disguised { "; you changed vehicles" } else { "" });
    }
}

/// How high he stands up from the ground.
fn tall(s: Stance) -> f32 { match s { Stance::Prone | Stance::Dive | Stance::Swim => 0.45, Stance::Crouch | Stance::Cover => 1.1, _ => 1.8 } }
fn alive(person: usize) -> bool { is(person, CHARACTER) && f(person + 0xe8).is_some_and(|h| h > 0.0) }
/// The moment they find you, and what becomes of the one who did.
fn spotted(s: &mut State, before: Phase, seen: bool, dt: f32) {
    let sneaking = !(s.you.shot && s.you.hush <= 0.0) && !matches!(s.you.stance, Stance::Ride | Stance::Air);
    // the game's flag is a little ahead of the list of men: read that again at once, and wait a moment for the one who sees
    if s.known.phase == Phase::Pursuit && before != Phase::Pursuit && before != Phase::Search && seen && sneaking && s.spot.is_none() { s.fresh = 0.3; s.since = ROSTER_EVERY; s.before = before; }
    else { s.fresh -= dt; }
    if s.fresh > 0.0 && s.known.phase == Phase::Pursuit {
        let from = s.known.last; let d = |m: &Man| { let w = sub(m.pos, from); dot(w, w).sqrt() };
        if let Some(m) = s.men.iter().filter(|m| m.sees && d(m) < 80.0).min_by(|a, b| d(a).total_cmp(&d(b))) {
            crate::log!("Stealth: spotted from {:.0} m ({:?}, {:.1} m/s, visibility {:.0}%)", d(m), s.you.stance, s.you.speed, s.you.shown(s.before) * 100.0);
            s.fresh = 0.0; s.spot = Some(Spotter { who: m.person, time: 0.0 }); s.begin = REFLEX.load(Ordering::Relaxed);
        }
    }
    let Some(mut k) = s.spot else { return };
    k.time += dt; s.spot = (k.time < 3.5 && s.known.phase == Phase::Pursuit).then_some(k);
    if s.spot.is_some() && (!alive(k.who) || s.orders.asleep.contains(&k.who) || s.orders.blind.contains(&k.who)) {
        s.spot = None; s.reflex.stop();
        if s.men.iter().any(|m| m.person != k.who && (m.sees || m.hunts)) { return; }
        crate::log!("Stealth: silenced {:.1} s after he saw you, nobody else knows - no alarm", k.time);
        s.quiet = 2.5; s.known = Known::default();
    }
}

/// People around the player for the display, eight times a second.
fn look(s: &mut State, me: usize, pos: V3, dt: f32) {
    let my = u(me + 0x480).unwrap_or(99) as i32;
    if s.god { if let Some(full) = f(me + 0xe4) { poke(me + 0xe8, full); } }
    s.orders = orders();
    let mut count = (0, 0);
    s.men = men(me, pos, &mut count);
    let mut all = characters();
    for m in &s.men { if !all.contains(&m.person) { all.push(m.person); } }
    let people: Vec<Person> = all.into_iter().filter(|&c| c != me).filter_map(|c| {
        let ([full, health], back, at, faction) = (get::<[f32; 2]>(c + 0xe4)?, v3(c + 0x17c)?, v3(c + 0x18c)?, u(c + 0x480)?);
        let way = sub(pos, at); let dist = dot(way, way).sqrt();
        (full > 0.0 && dist <= REACH && health.is_finite()).then_some(Person { id: c, pos: at, dir: [-back[0], -back[1], -back[2]], health: if s.orders.asleep.contains(&c) { 0.0 } else { (health / full).clamp(0.0, 1.0) }, dist, faction: faction as i32 })
    }).collect();
    let (enemies, threats) = (Relations::read(), Threats::read());
    let dark = p(WORLD_TIME).and_then(|w| f(w + 0x20)).filter(|h| (0.0..=24.0).contains(h)).map(tac::darkness).unwrap_or(0.0);
    let gone = s.was_at.map(|w| tac::flat(sub(pos, w)) / dt.max(0.02)).filter(|v| *v < 150.0).unwrap_or(0.0); s.was_at = Some(pos);
    s.you = You { stance: body::stance(me, ride(me) != 0), speed: s.you.speed + (gone - s.you.speed) * 0.6, shot: body::shot_lately(me), dark, lit: if dark > 0.05 { body::lit(pos) } else { 0.0 }, disguised: s.known.disguised, plain: false,
                  hush: s.orders.hush, leaves: 0.0, soft: s.orders.soft, camo: s.orders.camo, rain: s.orders.rain };
    if s.you.stance != Stance::Ride { s.you.leaves = plants::cover(&s.orders.plants, pos, tall(s.you.stance)); }
    let armed = p(me + 0x484).and_then(|i| u(i + 0x64)).unwrap_or(0) != 0; let zone = threats.zone;
    s.you.plain = !armed && !zone && !s.you.shot && s.you.stance == Stance::Stand && s.you.speed < 2.6 && s.orders.known < 6;
    let nearest = people.iter().filter(|x| x.health > 0.0 && threats.on_sight(x.faction) && dot(x.dir, sub(pos, x.pos)) > 0.0).map(|x| x.dist).fold(f32::MAX, f32::min);
    if s.gate.step(zone, s.known.phase, armed, &s.you, pos, nearest, s.orders.known, dt) != s.gate_was { s.gate_was = s.gate.stage; if s.logged < 80 { s.logged += 1; crate::log!("Stealth: at the edge of a restricted area - {:?}", s.gate.stage); } }
    let (tactics, sneak) = (TACTICS.load(Ordering::Relaxed), STEALTH.load(Ordering::Relaxed));
    if tactics { direct(s); }
    if sneak { bodies(s, &people, &enemies, my); }
    if tactics || sneak { senses(s, my, pos, &people, &enemies, &threats, dt); }
    s.health = people.iter().map(|x| (x.id, x.health)).collect();
    let mut list = Vec::new(); let (mut searching, mut near) = (0, 0);
    for x in &people {
        if x.health <= 0.0 { continue; }
        let mut flags = 0; let ahead = dot(x.dir, sub(pos, x.pos)) / x.dist.max(0.1);
        if enemies.hostile(my, x.faction) { flags |= F_HOSTILE; }
        if threats.on_sight(x.faction) { flags |= F_HOSTILE | F_THREAT; near += 1; if x.dist < 60.0 && ahead > 0.5 { flags |= F_FACING; } }
        if let Some(m) = s.men.iter().find(|m| m.person == x.id) {
            if m.sees { flags |= F_SEES; }
            if m.hunts && !m.sees && matches!(action(m), Some((SEARCHING, _))) { flags |= F_SEARCHING; searching += 1; }
        }
        if s.spot.is_some_and(|k| k.who == x.id) { flags |= F_SPOTTER; }
        if s.marks.iter().any(|m| m.0 == x.id as u32) { flags |= F_MARKED; }
        let notice = if flags & F_SEES != 0 { 1.0 } else if flags & F_THREAT != 0 { s.notice.get(&x.id).map_or(0.0, |n| n.shown()) } else { 0.0 };
        list.push(Jc2Contact { pos: x.pos, dir: x.dir, health: x.health, dist: x.dist, faction: x.faction, flags, id: x.id as u32, notice });
    }
    s.heat.threats = near;
    list.sort_by(|a, b| a.dist.total_cmp(&b.dist)); list.truncate(96);
    s.heat.searching = searching;

    // marking: keep an enemy in the middle of the view for a quarter of a second while aiming (JC2FX knows who that is)
    let aiming = aiming();
    let best = if aiming { AIMED.load(Ordering::Relaxed) } else { 0 };
    if best != 0 && best == s.aim.0 { s.aim.1 += dt; } else { s.aim = (best, 0.0); }
    if s.aim.0 != 0 && s.aim.1 > 0.25 && !s.marks.iter().any(|m| m.0 == s.aim.0) { s.marks.push((s.aim.0, 0.0)); if s.marks.len() > 40 { s.marks.remove(0); } }
    for m in &mut s.marks { if list.iter().any(|c| c.id == m.0) { m.1 = 0.0; } else { m.1 += dt; } }
    s.marks.retain(|m| m.1 < 3.0);                                         // gone (dead or far away)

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
    if s.begin || s.reflex.active() {                                      // also while there is no player: the time must not stay slow
        match body::time_scale() {
            Some(now) => if let Some(v) = s.reflex.step(s.begin, now, dt) { body::set_time_scale(v); },
            None => s.reflex = Reflex::default(),
        }
        s.begin = false;
    } else { s.reflex.step(false, 1.0, dt); }
    let Some((me, pos)) = player_character().and_then(|c| Some((c, v3(c + 0x18c)?))) else {
        undo(s, true, false); s.reflex.stop(); (s.heat.valid, s.was_at, s.spot, s.quiet) = (0, None, None, 0.0); s.list.clear(); s.men.clear(); return;
    };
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
    let (tactics, sneak) = (TACTICS.load(Ordering::Relaxed), STEALTH.load(Ordering::Relaxed));
    if !tactics || !sneak { undo(s, !tactics && !sneak, !tactics); }
    if tactics && s.heat.valid != 0 { steer(s); }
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
    format!("{}, {} star(s), heat {:.0} of {:.0} (level {}){}\nlast seen {:.0} s ago, search area {:.0} m{}\n{} people near, {} hostile, {} see you, {} searching, {} marked; {} sent searching so far",
            ["no alert", "in pursuit", "searching for you", "hot area"][h.mode as usize & 3], h.stars, h.amount, h.full, h.level, if h.zone > 0 { ", in a restricted zone" } else { "" }, h.since, h.radius, if h.disguised != 0 { ", they do not know this vehicle" } else { "" },
            s.list.len(), s.list.iter().filter(|c| c.flags & F_HOSTILE != 0).count(), h.seeing, h.searching, s.marks.len(), s.sent)
}
pub fn people(n: usize) -> String {
    let g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_ref() else { return "not running".into() };
    if s.list.is_empty() { return "nobody near".into(); }
    s.list.iter().take(n).map(|c| {
        let mut w = vec![if c.flags & F_HOSTILE != 0 { "hostile" } else { "-" }];
        for (bit, name) in [(F_THREAT, "attacks on sight"), (F_SEES, "sees you"), (F_SEARCHING, "searching"), (F_MARKED, "marked")] { if c.flags & bit != 0 { w.push(name); } }
        format!("{:5.0} m  faction {:2}  health {:3.0}%  noticed {:3.0}%  {}", c.dist, c.faction, c.health * 100.0, c.notice * 100.0, w.join(", "))
    }).collect::<Vec<_>>().join("\n")
}
pub fn clear_marks() { if let Some(s) = ST.lock().unwrap_or_else(|p| p.into_inner()).as_mut() { s.marks.clear(); } }
pub fn toggle_focus() -> bool { !FOCUS_LOCK.fetch_xor(true, Ordering::Relaxed) }
pub fn toggle_tactics() -> bool { !TACTICS.fetch_xor(true, Ordering::Relaxed) }
pub fn toggle_stealth() -> bool { !STEALTH.fetch_xor(true, Ordering::Relaxed) }
pub fn toggle_reflex() -> bool { !REFLEX.fetch_xor(true, Ordering::Relaxed) }
/// How well you are hidden right now.
pub fn hidden() -> String {
    let g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_ref().filter(|s| s.heat.valid != 0) else { return "no player in the world yet".into() };
    let most = s.list.iter().filter(|c| c.flags & F_THREAT != 0).map(|c| c.notice).fold(0.0, f32::max);
    format!("{:?}, {:.1} m/s: visibility {:.0}%, heard up to {:.0} m{}\n{}, {} people near would attack you on sight; the one who has noticed most: {:.0}%\nin a bush {:.0}%, {} bushes near, {} men with a wall between, silencer {}, rain {}", s.you.stance, s.you.speed, s.heat.visible * 100.0, s.heat.noise,
            if s.you.dark > 0.05 { format!(", night {:.0}%, lamplight {:.0}%", s.you.dark * 100.0, s.you.lit * 100.0) } else { String::new() },
            if s.heat.zone > 0 { "restricted zone" } else { "no restricted zone" }, s.heat.threats, most * 100.0, s.you.leaves * 100.0, s.orders.plants.len(), s.orders.walls.len(), if s.you.hush > 0.0 { format!("{:.0} m", s.you.hush) } else { "off".into() }, if s.you.rain > 0.0 { "yes" } else { "no" })
}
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
/// Nobody looks for him any more (a bribe).
pub fn forget() { if let Some(s) = ST.lock().unwrap_or_else(|p| p.into_inner()).as_mut() { if s.known.phase != Phase::Pursuit { s.known = Known::default(); } } }
pub fn world_time(set: Option<(usize, f32)>) -> Option<(f32, f32)> {
    let w = p(WORLD_TIME)?;
    if let Some((o, v)) = set { poke(w + o, v); }
    let t = get::<[f32; 2]>(w + 0x20)?; Some((t[0], t[1]))
}

pub fn install(cfg: &Config) {
    if !cfg.flag("Police", true) { crate::log!("Police: off in JC2Mod.ini"); return; }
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
    // stealth: field of view, hearing, next look, threat rule, zone count, combat timer, and what player.rs reads
    let sneaks = steers && body::known_build() && holds(&[(0x007e_9156, &[0xf3, 0x0f, 0x10, 0x88, 0x7c, 0x01, 0x00, 0x00]), (0x007a_f8b9, &[0xf3, 0x0f, 0x10, 0x86, 0xd8, 0x00, 0x00, 0x00]), (0x0055_afb6, &[0xf3, 0x0f, 0x11, 0x46, 0x44]),
                         (0x0074_b586, &[0x8d, 0x44, 0xc1, 0x2c]), (0x0071_f60b, &[0x39, 0x41, 0x0c]), (0x007c_b4f8, &[0x83, 0x40, 0x0c, 0x01]), (0x0084_3a4e, &[0x0f, 0x2f, 0x4e, 0x10])]);
    STEALTH.store(sneaks && cfg.flag("Stealth", true), Ordering::Relaxed);
    REFLEX.store(sneaks && cfg.flag("Reflex", true), Ordering::Relaxed);
    FOCUS_KEY.store(cfg.float("FocusKey", 78.0) as u32, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    crate::log!("Police: on, tactics {} (coordinated search, hot area, alert levels); hold key {} for Focus", if TACTICS.load(Ordering::Relaxed) { "on" } else if steers { "off in JC2Mod.ini" } else { "off: the AI code is not where this build's map says" }, FOCUS_KEY.load(Ordering::Relaxed));
    crate::log!("Stealth: {}", if STEALTH.load(Ordering::Relaxed) { if REFLEX.load(Ordering::Relaxed) { "on (guards need time to notice you; slow motion when spotted)" } else { "on (guards need time to notice you), slow motion off" } } else if sneaks { "off in JC2Mod.ini" } else { "off: the AI code is not where this build's map says" });
}

/// For tests/police_sim.rs, which has no game code to check signatures in.
#[cfg(test)]
pub fn start_for_test(tactics: bool, stealth: bool) { *ST.lock().unwrap() = None; ON.store(true, Ordering::Relaxed); TACTICS.store(tactics, Ordering::Relaxed); STEALTH.store(stealth, Ordering::Relaxed); REFLEX.store(stealth, Ordering::Relaxed); }
const _: () = assert!(core::mem::size_of::<Jc2Heat>() == 124 && core::mem::size_of::<Jc2Contact>() == 48);
pub fn on() -> bool { ON.load(Ordering::Relaxed) }
/// The hostile person in the middle of the picture while you aim, or 0.
pub fn aiming() -> bool { player().and_then(|pl| u(pl + 0x300)).unwrap_or(0) != 0 }
pub fn aimed() -> u32 { if aiming() { AIMED.load(Ordering::Relaxed) } else { 0 } }
pub fn states() -> [bool; 3] { [TACTICS.load(Ordering::Relaxed), STEALTH.load(Ordering::Relaxed), REFLEX.load(Ordering::Relaxed)] }

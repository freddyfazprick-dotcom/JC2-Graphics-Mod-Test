//! Everything Rico can do with people and places: close combat, hold-ups, interrogation, extraction, Mother Base,
//! nemeses, fame, the adrenaline burst, and the way he moves. The rules are in cqc.rs, base.rs, nemesis.rs, fame.rs and
//! adrenaline.rs; this file applies them to the game.
//!
//! `tick` runs on the game's simulation thread (sim.rs) while Rico is on foot; `frame` runs once per picture and only
//! reads and draws.
use crate::actor::Actor;
use crate::adrenaline::{self, Rush};
use crate::base::{Base, Job};
use crate::climb::Kind as ClimbKind;
use crate::config::Config;
use crate::controls::{self, Cmd, Key};
use crate::cqc::{Cqc, Do, Foe, In, Pose};
use crate::dice::Dice;
use crate::events::Event;
use crate::fame::Fame;
use crate::menu::{Act, Menu, Var};
use crate::names::hash;
use crate::nemesis::{Foes, Grudge, FEARLESS, FIGHTER, LEADER, TRAITS};
use crate::places::{Kind, Places};
use crate::save::Save;
use crate::stealth::{Stance, Warning};
use crate::tactics::{dot, flat, sub, Phase, V3};
use crate::ui::{self, Canvas, Jc2Draw, AMBER, BLUE, DIM, GREEN, LEFT, MIDDLE, PANEL, RED, RIGHT, WHITE};
use super::moves::{self, Moves, HOLD_WALK};
use super::player as body;
use super::police::{self, Report, F_HOSTILE, F_SEES, F_THREAT};
use std::collections::{HashMap, HashSet};
#[path = "life.rs"] pub mod life;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

const fn state_of(p: Pose) -> (u32, u32) {                                  // (this mod's own animation, the game's nearest one)
    match p {
        Pose::Rest => (hash("S_UPRIGHT_IDLE"), hash("S_UPRIGHT_IDLE")),
        Pose::Jab => (hash("S_JM_JAB"), hash("S_CLOSE_COMBAT_KICK")), Pose::Cross => (hash("S_JM_CROSS"), hash("S_CLOSE_COMBAT_KICK")), Pose::Elbow => (hash("S_JM_ELBOW"), hash("S_CLOSE_COMBAT_KICK")),
        Pose::Kick => (hash("S_CLOSE_COMBAT_KICK"), hash("S_CLOSE_COMBAT_KICK")), Pose::Grab => (hash("S_JM_GRAB"), 0), Pose::Hold => (hash("S_JM_HOLD"), 0), Pose::Choke => (hash("S_JM_CHOKE"), 0),
        Pose::Throw => (hash("S_JM_THROW"), hash("S_CLOSE_COMBAT_KICK")), Pose::Slam => (hash("S_JM_SLAM"), hash("S_CLOSE_COMBAT_KICK")),
        Pose::Stagger => (hash("S_HITREACT_STUMBLE_BACKWARD"), hash("S_HITREACT_STUMBLE_BACKWARD")), Pose::Stun => (hash("S_HITREACT_STUMBLE_HEAD"), hash("S_HITREACT_STUMBLE_BACKWARD")),
        Pose::Held => (hash("S_JM_HELD"), hash("S_HITREACT_STUMBLE_SHAKE")), Pose::HeldWalk => (hash("S_JM_HELD_WALK"), hash("S_HITREACT_STUMBLE_SHAKE")), Pose::Talk => (hash("S_JM_TALK"), hash("S_HITREACT_STUMBLE_SHAKE")),
        Pose::Choked => (hash("S_JM_CHOKED"), hash("S_HITREACT_STUMBLE_SHAKE")), Pose::Thrown => (hash("S_JM_THROWN"), hash("S_HITREACT_STUMBLE_FORWARD")), Pose::HandsUp => (hash("S_JM_HANDS_UP"), hash("S_HITREACT_STUMBLE_SHAKE")),
        Pose::Out => (hash("S_DEAD"), hash("S_DEAD")), Pose::Up => (hash("S_HITREACT_GET_UP_BLENDIN"), hash("S_HITREACT_GET_UP")),
    }
}
const DEAD: u32 = hash("S_DEAD"); const CARRIED: u32 = hash("S_JM_CARRIED"); const RELEASE: u32 = hash("ACT_JM_RELEASE");
/// How far the thrown magazine lands, and how far off they hear it.
const THROW: f32 = 14.0; const RATTLE: f32 = 17.0;

/// What can be switched off, in JC2Mod.ini and in the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part { Cqc, Movement, Adrenaline, Fame, Nemesis, Base, Prompts, Silencers, World }
pub const PARTS: [(Part, &str, &str); 9] = [(Part::Cqc, "Cqc", "Close combat"), (Part::Movement, "Movement", "Crouch-walk, prone, diving"), (Part::Adrenaline, "Adrenaline", "Adrenaline burst"), (Part::Fame, "Fame", "Fame"),
    (Part::Nemesis, "Nemesis", "Nemeses"), (Part::Base, "MotherBase", "Mother Base"), (Part::Prompts, "Prompts", "Key hints on screen"), (Part::Silencers, "Silencers", "Silencers"), (Part::World, "LivingWorld", "Living world: radio, officers, locals")];
static PARTS_ON: AtomicU32 = AtomicU32::new(0);
pub fn on(p: Part) -> bool { PARTS_ON.load(Ordering::Relaxed) & 1 << p as u32 != 0 }
pub fn switch(p: Part) { PARTS_ON.fetch_xor(1 << p as u32, Ordering::Relaxed); }
static ON: AtomicBool = AtomicBool::new(false);
static MENU_OPEN: AtomicBool = AtomicBool::new(false);

/// A guard who heard something: where, how long until he hears it, how long he looks there.
struct Look { who: u32, at: V3, wait: f32, left: f32 }
struct Down { left: f32, check: f32, faction: i32, told: bool, nemesis: bool }
/// A line that somebody says or the mod reports.
struct Line { who: String, text: String, left: f32 }
/// Something you were told about.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tip { pub place: u32, pub flags: u32, pub near: f32 }

#[derive(Default)]
pub struct Ops {
    cqc: Cqc, rush: Rush, pub fame: Fame, pub foes: Foes, pub base: Base, pub places: Places, pub dice: Dice, pub tips: Vec<Tip>, pub taken: HashSet<u32>,
    seen: Report, down: HashMap<u32, Down>, blind: HashSet<u32>, health: HashMap<u32, f32>, wounded: HashMap<u32, i32>, armour: HashMap<u32, f32>, missing: HashMap<u32, f32>,
    said: Vec<Line>, news: Vec<(String, f32)>, card: Option<(usize, f32, &'static str)>,
    pub life: life::Life, moves: Moves, carry: Option<(u32, f32)>, looks: Vec<Look>, thrown: f32, dived: bool,
    last_ms: u32, phase: u32, alive: bool, keys: [bool; 6], use_for: f32, me: V3, dir: V3, stance: Stance, armed: bool,
    slow: f32, rounds: u32, cleared: (u32, f32, u32), dirty: bool, since_save: f32, checked: bool, blow: f32, clock: f32,
}
static OPS: Mutex<Option<Ops>> = Mutex::new(None);
static MENU: Mutex<Option<Menu>> = Mutex::new(None);
static DRAW: Mutex<Vec<Jc2Draw>> = Mutex::new(Vec::new());

fn file() -> std::path::PathBuf { crate::module_dir().join("JC2Mod_save.txt") }
/// The keys this file asks for on every tick.
const TICK_KEYS: [Key; 6] = [Key::Cqc, Key::Talk, Key::Prone, Key::Use, Key::Throw, Key::Silence];

impl Ops {
    fn load() -> Ops {
        let s = Save::load(&file());
        let mut o = Ops { fame: Fame { points: s.num("fame").max(0.0), quiet: s.num("quiet").max(0.0), loud: s.num("loud").max(0.0) }, foes: Foes::load(&s), base: Base::load(&s), ..Ops::default() };
        o.load_life(&s); o.taken = s.rows("taken").iter().filter_map(|r| r.first()?.parse().ok()).collect();
        o.tips = s.rows("tip").iter().filter_map(|r| Some(Tip { place: r.first()?.parse().ok()?, flags: r.get(1)?.parse().ok()?, near: 0.0 })).take(12).collect();
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() ^ d.as_secs() as u32).unwrap_or(1); o.dice = Dice(t | 1);
        crate::log!("Core: fame {:.0} ({}), {} nemeses, {}", o.fame.points, o.fame.title(), o.foes.living(), if o.base.place.is_some() { format!("Mother Base with {} people", o.base.staff.len()) } else { "no Mother Base".into() });
        o
    }
    fn store(&mut self) {
        let mut s = Save::default(); s.put("fame", self.fame.points); s.put("quiet", self.fame.quiet); s.put("loud", self.fame.loud); self.foes.store(&mut s); self.base.store(&mut s); self.store_life(&mut s);
        for t in &self.taken { s.row("taken", &[t]); } for t in &self.tips { s.row("tip", &[&t.place, &t.flags]); }
        self.dirty = false; self.since_save = 0.0;
        if let Err(e) = s.store(&file()) { crate::log!("Core: could not save ({e})"); }
    }
    fn say(&mut self, who: &str, text: impl Into<String>) { let text = text.into(); let left = 2.5 + text.len() as f32 * 0.05; self.said.retain(|l| l.who != who); self.said.push(Line { who: who.into(), text, left }); if self.said.len() > 3 { self.said.remove(0); } }
    fn tell(&mut self, text: impl Into<String>) { let t = text.into(); crate::log!("News: {t}"); self.news.push((t, 7.0)); if self.news.len() > 6 { self.news.remove(0); } }
    fn hear(&mut self, e: Event) {
        self.dirty = true;
        if on(Part::Fame) && self.fame.hear(&e) { let t = format!("Panau knows you as: {}", self.fame.title()); self.tell(t); self.since_save = 99.0; }
        if on(Part::Base) { for n in self.base.hear(&e) { self.tell(n); } }
        self.broadcast(&e);
        match e {
            Event::Cargo { .. } => { let n = self.life.gear.found(2); if n > 0 { self.tell(format!("{n} silencers were in it")); } }
            Event::KnockedOut { .. } | Event::Killed { .. } => self.cleared.2 += 1,
            Event::BaseTaken { place } => { self.taken.insert(place); let n = self.places.called(place); self.tell(format!("{n} is yours")); self.since_save = 99.0; }
            _ => {}
        }
    }
    fn pose(&mut self, a: Actor, p: Pose) -> bool {
        let (own, game) = state_of(p); if a.force(own) { return true; }
        if !self.checked && own != game { self.checked = true; crate::log!("CQC: this mod's own animations are not in the game - its loose files (dropzone) are missing or another mod replaces them; using the game's nearest ones"); }
        game != 0 && a.force(game)
    }
    fn grit(&self, id: u32, full: f32) -> f32 { self.foes.of(id).map_or(1.0, |n| n.grit()) * if full > 250.0 { 1.4 } else { 1.0 } }

    /// The men close enough to touch or to aim at, with where they are right now.
    fn around(&self) -> Vec<Foe> {
        self.seen.list.iter().filter(|c| c.dist < 16.0).filter_map(|c| {
            let a = Actor::of(c.id)?; let (at, dir) = (a.pos()?, a.facing()?); let way = sub(at, self.me); let dist = flat(way); if a.rides() || !(a.health() > 0.0) { return None; }
            let k = dist.max(0.05); let n = self.foes.of(c.id);
            Some(Foe { id: c.id, faction: c.faction, dist, rise: way[1], ahead: (way[0] * self.dir[0] + way[2] * self.dir[2]) / k, side: -(way[0] * dir[0] + way[2] * dir[2]) / k, knows: c.flags & F_SEES != 0 || self.phase == Phase::Pursuit as u32 && c.flags & F_THREAT != 0,
                       grit: self.grit(c.id, a.full()), fighter: n.is_some_and(|n| n.has(FIGHTER)), fearless: n.is_some_and(|n| n.has(FEARLESS)) || self.leader(c.faction), down: false })
        }).filter(|f| self.seen.list.iter().any(|c| c.id == f.id && c.flags & (F_HOSTILE | F_THREAT) != 0) || f.dist < 2.5).collect()
    }
    /// A leader near keeps his men brave.
    fn leader(&self, faction: i32) -> bool { self.foes.here.and_then(|h| self.foes.all.get(h.1)).is_some_and(|n| n.has(LEADER) && n.faction == faction) }

    fn act(&mut self, me: Actor, d: Do) {
        match d {
            Do::Me(Pose::Rest) => {                                                 // only out of the hold: anything else he does by now goes on
                let holds = |s: u32| s == state_of(Pose::Hold).0 || s == HOLD_WALK;
                if holds(me.state()) || me.state() == state_of(Pose::Choke).0 { me.send(RELEASE); if holds(me.state()) { me.force(state_of(Pose::Rest).0); } }
            }
            Do::Me(p) => { if matches!(p, Pose::Grab | Pose::Hold) && me.armed() { me.disarm(); } self.pose(me, p); if matches!(p, Pose::Jab | Pose::Cross | Pose::Elbow | Pose::Kick) { self.blow = 0.6; } }
            Do::Him(id, p) => if let Some(a) = Actor::of(id) { if p == Pose::Rest { a.send(RELEASE); } self.pose(a, p); },
            Do::Face(id) => if let Some(at) = Actor::of(id).and_then(|a| a.pos()) { if flat(sub(at, self.me)) > 0.2 { me.turn_to(at); self.dir = me.facing().unwrap_or(self.dir); } },
            Do::Stick(id, k) => if let Some(a) = Actor::of(id) { let at = [self.me[0] + self.dir[0] * k, self.me[1], self.me[2] + self.dir[2] * k]; let off = a.off(at, self.dir); if off > 0.03 { a.place(at, self.dir, off < 2.0); } },
            Do::Ready(id) => if let Some(a) = Actor::of(id) { a.disarm(); self.blind.insert(id); },
            Do::Free(id) => { if !self.down.contains_key(&id) { self.blind.remove(&id); } }
            Do::Down(id, t) => { let n = self.foes.of(id).is_some(); let f = Actor::of(id).map(|a| a.faction()).unwrap_or(-1); self.blind.remove(&id); self.down.insert(id, Down { left: if n { t * 0.4 } else { t }, check: 0.5, faction: f, told: false, nemesis: n }); }
            Do::Ask(id) => self.ask(id),
            Do::Tell(e) => { if let Event::Surrendered { .. } = e { let l = *self.dice.pick(&["Don't shoot! Don't shoot!", "Okay... okay. You win.", "I give up!"]).unwrap(); self.say("Soldier", l); } self.hear(e); }
        }
    }
    /// What a prisoner has to say.
    fn ask(&mut self, id: u32) {
        let Some(a) = Actor::of(id) else { return }; let faction = a.faction(); let nemesis = self.foes.of(id).cloned();
        if let Some(n) = nemesis.filter(|n| n.has(FEARLESS)) { let l = n.line(&mut self.dice); self.say(&n.full_name(), l); return; }
        if self.down.get(&id).is_some_and(|d| d.told) || self.wounded.get(&id) == Some(&-99) { self.say("Soldier", "That's everything I know, I swear!"); return; }
        if !self.dice.chance((self.fame.fear() + 0.15).min(0.97)) { let l = *self.dice.pick(&["Go to hell!", "I'm not telling you anything!", "Do what you want. I won't talk."]).unwrap(); self.say("Soldier", l); self.hear(Event::Talked { who: id, faction, told: false }); return; }
        self.wounded.insert(id, -99);
        let intel = self.base.power(3); let more = 1 + self.dice.chance(0.3 + 0.5 * intel) as usize; let mut told = 0; let from = self.dice.below(4);
        for k in 0..4 { if told >= more { break; } told += match (from + k) % 4 {
            0 => { let (tips, taken) = (&self.tips, &self.taken); let p = self.places.nearest(self.me, |p| matches!(p.kind, Kind::Base | Kind::Airfield | Kind::Port) && !p.complete && !taken.contains(&p.id) && !tips.iter().any(|t| t.place == p.id)).filter(|p| p.0 > 150.0 && p.0 < 6000.0).map(|(d, p)| (d, p.id, p.kind, p.flags));
                if let Some((d, id, kind, flags)) = p { self.places.name(id); let n = self.places.called(id); self.tip(id, flags); self.say("Soldier", format!("There's a {}... {n}, about {:.1} kilometres from here.", kind.word(), d / 1000.0)); 1 } else { 0 } }
            1 => { let tips = &self.tips; let p = self.places.nearest(self.me, |p| p.kind == Kind::Crate && !p.complete && !tips.iter().any(|t| t.place == p.id)).filter(|p| p.0 > 30.0 && p.0 < 5000.0).map(|(d, p)| (d, p.id, p.flags));
                if let Some((d, id, flags)) = p { self.tip(id, flags); self.say("Soldier", format!("Supplies! They dropped cargo, {:.0} metres from here. Take it, just let me go.", (d / 10.0).round() * 10.0)); 1 } else { 0 } }
            2 => { let l: Vec<u32> = self.seen.list.iter().filter(|c| c.id != id && c.faction == faction && c.dist < 180.0).map(|c| c.id).collect(); if l.is_empty() { 0 } else { for i in &l { police::mark(*i); } self.say("Soldier", format!("There are {} more of us around here. I'll show you where.", l.len())); 1 } }
            _ => { let l: Vec<usize> = (0..self.foes.all.len()).filter(|&i| self.foes.all[i].alive && self.foes.all[i].faction == faction).collect();
                if let Some(&i) = self.dice.pick(&l) { let n = &mut self.foes.all[i]; n.rest = n.rest.min(30.0); let (name, t) = (n.full_name(), TRAITS.iter().filter(|t| n.has(t.0)).map(|t| t.1.to_lowercase()).collect::<Vec<_>>().join(", ")); self.say("Soldier", format!("{name} is asking about you. They say he's got: {t}. He's close.")); 1 } else { 0 } }
        }; }
        if told == 0 { self.say("Soldier", "I'm just a guard! I don't know anything!"); }
        self.hear(Event::Talked { who: id, faction, told: told > 0 }); if let Some(d) = self.down.get_mut(&id) { d.told = true; }
    }
    fn tip(&mut self, place: u32, flags: u32) { self.tips.push(Tip { place, flags, near: 0.0 }); if self.tips.len() > 12 { self.tips.remove(0); } self.dirty = true; }

    /// The unconscious: they stay down, wake up, or are carried off to Mother Base.
    fn sleepers(&mut self, me: Actor, dt: f32, use_key: bool) {
        for id in std::mem::take(&mut self.seen.found) { if let Some(d) = self.down.get_mut(&(id as u32)) { d.left = d.left.min(5.0); } }      // his friends shake him awake
        let mut wake = vec![]; let mut lost = vec![];
        for (id, d) in &mut self.down {
            let Some(a) = Actor::of(*id).filter(|a| a.health() > 0.0) else { lost.push(*id); continue };
            if self.carry.is_some_and(|c| c.0 == *id) { continue; } d.left -= dt; d.check -= dt; if d.left <= 0.0 { wake.push(*id); } else if d.check <= 0.0 { d.check = 0.7; if a.state() != DEAD { a.force(DEAD); } }
        }
        for id in lost { self.down.remove(&id); self.blind.remove(&id); }
        for id in wake {
            let Some(d) = self.down.remove(&id) else { continue }; if let Some(a) = Actor::of(id) { self.pose(a, Pose::Up); }
            if on(Part::Nemesis) && !d.nemesis && d.faction >= 0 { let p = if d.told { 0.35 } else { 0.18 } + 0.03 * self.fame.rank() as f32; if self.dice.chance(p) { self.grudge(id, d.faction, if d.told { Grudge::MadeToTalk } else { Grudge::Humiliated }); } }
            else if d.nemesis { self.grudge(id, d.faction, Grudge::Humiliated); }
        }
        // extraction
        let near = if self.cqc.busy() { None } else { self.sleeper() };
        let need = 2.2 - 1.4 * self.base.power(2);
        match near { Some((id, _)) if use_key && on(Part::Base) && self.base.place.is_some() => {
            self.use_for += dt / body::time_scale().unwrap_or(1.0).clamp(0.05, 1.0);
            if self.use_for >= need {
                self.use_for = -1.0;
                match self.base.join(&mut self.dice) {
                    Some(l) => { if self.carry.take().is_some() { me.send(RELEASE); } let f = self.down.remove(&id).map_or(-1, |d| d.faction); if self.foes.here.is_some_and(|h| h.0 == id) { if let Some(i) = self.foes.gone(true) { let n = self.foes.all[i].full_name(); self.hear(Event::NemesisBeaten { rank: self.foes.all[i].level }); self.tell(format!("{n} works for you now")); } }
                        if let Some(a) = Actor::of(id) { a.place([self.me[0] + 2600.0, -60.0, self.me[2]], [0.0, 0.0, 1.0], false); }                  // far away, where the game removes people
                        self.hear(Event::Extracted { who: id, faction: f }); self.tell(l); }
                    None => self.tell("Mother Base has no free bed: build, or let someone go"),
                }
            }
        } _ => { self.use_for = 0.0; } }
        let _ = me;
    }
    fn grudge(&mut self, id: u32, faction: i32, why: Grudge) {
        if !on(Part::Nemesis) { return; }
        if let Some(i) = self.foes.wrong(id, faction, why, &mut self.dice) { let n = &self.foes.all[i]; crate::log!("Nemesis: {} ({}), level {}, {:?}", n.full_name(), n.title(), n.level, why); let t = format!("{} will remember this", n.full_name()); self.tell(t); self.dirty = true; self.since_save = 99.0; }
    }

    /// Who lost health, who died, and what the adrenaline adds.
    fn wounds(&mut self, me: Actor, dt: f32) {
        let mine = body::shot_lately(me.0) || self.blow > 0.0; self.blow -= dt;
        let quiet = self.phase == Phase::Calm as u32 || self.phase == Phase::Hot as u32; let mut dead = vec![];
        for c in self.seen.list.iter().filter(|c| c.dist < 220.0 && c.flags & (F_HOSTILE | F_THREAT) != 0) {
            let Some(a) = Actor::of(c.id) else { continue }; let mut h = a.health(); let was = self.health.get(&c.id).copied().unwrap_or(h);
            if h < was - 0.5 && mine {
                if h > 0.0 { self.wounded.entry(c.id).or_insert(c.faction); }
                if self.rush.active() { if let Some(v) = adrenaline::doubled(was, h) { if a.set_health(v) { h = v; } } }
            }
            if h <= 0.0 && was > 0.0 && (mine || self.wounded.contains_key(&c.id)) { dead.push((c.id, c.faction)); }
            self.health.insert(c.id, h);
        }
        // the game takes the dead off the list at once, often before anybody looked
        for (&id, _) in self.health.iter().filter(|(id, was)| **was > 0.0 && (mine || self.wounded.contains_key(*id)) && !self.seen.list.iter().any(|c| c.id == **id)) {
            if let Some(a) = Actor::of(id).filter(|a| a.health() <= 0.0) { dead.push((id, a.faction())); }
        }
        for (id, _) in &dead { self.health.insert(*id, 0.0); }
        for (id, faction) in dead {
            if let Some(p) = Actor::of(id).and_then(|a| a.pos()) { self.life.fallen.push((p, 0.0)); }
            self.hear(Event::Killed { who: id, faction, quiet }); self.wounded.remove(&id); self.down.remove(&id);
            if self.foes.here.is_some_and(|h| h.0 == id) { if let Some(i) = self.foes.gone(true) { let (n, rank) = (self.foes.all[i].full_name(), self.foes.all[i].level); self.hear(Event::NemesisBeaten { rank }); self.tell(format!("{n} is dead")); self.since_save = 99.0; } }
        }
    }
    /// Four times a second: everything that does not need to be exact.
    fn slowly(&mut self, me: Actor, dt: f32) {
        let ids: HashSet<u32> = self.seen.list.iter().map(|c| c.id).collect();
        // men who got away from you, hurt
        let gone: Vec<(u32, i32)> = self.wounded.iter().filter(|(id, f)| !ids.contains(id) && **f >= 0).map(|(a, b)| (*a, *b)).collect();
        for (id, f) in gone { self.wounded.remove(&id); if self.dice.chance(0.12 + 0.03 * self.fame.rank() as f32) { self.grudge(id, f, Grudge::LeftForDead); } }
        self.health.retain(|id, _| ids.contains(id)); self.wounded.retain(|id, f| ids.contains(id) || *f >= 0);
        // soldiers near, stronger against a famous butcher
        let men: Vec<(u32, i32)> = self.seen.list.iter().filter(|c| c.flags & (F_HOSTILE | F_THREAT) != 0 && c.dist < 160.0 && c.dist > 8.0 && !self.down.contains_key(&c.id)).map(|c| (c.id, c.faction)).collect();
        let k = if on(Part::Fame) { self.fame.armour() } else { 1.0 };
        if k > 1.02 { for (id, _) in &men { if let Some(a) = Actor::of(*id) { let full = a.full(); if full > 0.0 && self.armour.get(id) != Some(&full) && self.foes.here.is_none_or(|h| h.0 != *id) { let h = a.health(); if h > 0.0 && a.set_full(full * k) { a.set_health(h * k); self.armour.insert(*id, full * k); self.health.insert(*id, h * k); } } } } if self.armour.len() > 600 { self.armour.clear(); } }
        // nemeses
        if on(Part::Nemesis) {
            if let Some((id, i)) = self.foes.here {
                let there = ids.contains(&id) && Actor::of(id).is_some(); let t = self.missing.entry(id).or_insert(0.0); *t = if there { 0.0 } else { *t + dt };
                if *t > 4.0 { self.missing.clear(); self.foes.gone(false); if let Some(n) = self.foes.all.get(i) { crate::log!("Nemesis: {} is gone, for now", n.full_name()); } }
            } else if let Some((id, i)) = self.foes.appear(&men, self.phase == Phase::Pursuit as u32, dt, &mut self.dice) {
                let n = self.foes.all[i].clone(); if let Some(a) = Actor::of(id) { let (f, h) = (a.full(), a.health()); a.set_full(f * n.health()); a.set_health(h * n.health()); self.armour.insert(id, f * n.health()); self.health.insert(id, h * n.health()); }
                let l = n.line(&mut self.dice); self.card = Some((i, 7.0, l)); police::mark(id); self.dirty = true; crate::log!("Nemesis: {} turns up, level {}", n.full_name(), n.level);
            }
        }
        // places: conquered by the game's rules, or cleared of soldiers
        if self.places.rounds != self.rounds {
            let first = self.rounds == 0; self.rounds = self.places.rounds; let new: Vec<u32> = self.places.all.iter().filter(|p| p.complete && p.kind != Kind::Crate && !self.taken.contains(&p.id)).map(|p| p.id).collect();
            for id in new { if first || self.taken.is_empty() && self.rounds < 3 { self.taken.insert(id); } else { self.places.name(id); self.hear(Event::BaseTaken { place: id }); } }
        }
        let taken = &self.taken; let tips = &self.tips; let nameless = self.places.all.iter().find(|p| p.name.is_none() && p.row != 0 && (p.complete || taken.contains(&p.id) || tips.iter().any(|t| t.place == p.id))).map(|p| p.id); if let Some(id) = nameless { self.places.name(id); }
        let here = self.places.nearest(self.me, |p| !matches!(p.kind, Kind::Crate | Kind::Stronghold)).filter(|p| p.0 < 220.0).map(|p| p.1.id);
        match here { Some(id) if !self.taken.contains(&id) && self.seen.heat.zone > 0 => {
            if self.cleared.0 != id { self.cleared = (id, 0.0, 0); }
            let left = self.seen.list.iter().any(|c| c.flags & F_THREAT != 0 && c.dist < 150.0 && !self.blind.contains(&c.id));
            self.cleared.1 = if left || self.cleared.2 < 6 { 0.0 } else { self.cleared.1 + dt }; if self.cleared.1 > 20.0 { self.cleared = (0, 0.0, 0); self.places.name(id); self.hear(Event::BaseTaken { place: id }); }
        } _ => if here.is_none() { self.cleared = (0, 0.0, 0); } }
        // cargo you were told about
        let mut got = vec![]; let me_at = self.me;
        for t in &mut self.tips { let Some(p) = self.places.find(t.place) else { if t.near > 0.0 { got.push(t.place); } continue }; if p.kind != Kind::Crate { continue; } let d = sub(p.pos, me_at); let l = dot(d, d).sqrt();
            if l < 12.0 && p.flags != t.flags { got.push(t.place); } else if l < 3.5 { t.near += dt; if t.near > 2.0 { got.push(t.place); } } else if l > 30.0 { t.near = 0.0; } }
        for id in got { self.tips.retain(|t| t.place != id); self.hear(Event::Cargo { place: id }); let base = self.base.place.is_some(); self.tell(if base { "Cargo secured, on its way to Mother Base" } else { "Cargo secured" }); }
        let taken = &self.taken; self.tips.retain(|t| !taken.contains(&t.place));
        // Mother Base
        if on(Part::Base) && self.base.place.is_some() {
            let (places, taken) = (&self.places, &self.taken);
            let pick = |crates: bool, d: &mut Dice| { let l: Vec<u32> = places.all.iter().filter(|p| if crates { p.kind == Kind::Crate && !p.complete } else { matches!(p.kind, Kind::Base | Kind::Airfield | Kind::Port) && !taken.contains(&p.id) }).filter(|p| flat(sub(p.pos, me_at)) < 6000.0).map(|p| p.id).collect(); d.pick(&l).copied() };
            let news = self.base.step(dt, &pick, &mut self.dice); for n in news { self.dirty = true; self.tell(n); }
            let names: Vec<u32> = self.base.jobs.iter().filter_map(|j| if let Job::Take(p) = j.job { Some(p) } else { None }).collect(); for n in names { self.places.name(n); }
            let r = 25.0 + 60.0 * self.base.power(3); if self.base.power(3) > 0.1 { let l: Vec<u32> = self.seen.list.iter().filter(|c| c.flags & F_THREAT != 0 && c.dist < r).map(|c| c.id).collect(); for id in l { police::mark(id); } }
        }
        self.live(dt);
        let _ = me; self.since_save += dt; if self.dirty && self.since_save > 60.0 { self.store(); }
    }
    /// Picking a sleeping man up, walking with him and putting him down.
    fn carrying(&mut self, me: Actor, pick: bool, drop: bool, dt: f32) {
        if let Some((id, t)) = self.carry {
            let him = Actor::of(id).filter(|a| a.health() > 0.0); let t = t + dt; self.carry = Some((id, t));
            let walks = matches!(me.state(), moves::CARRY | moves::CARRY_WALK);
            if him.is_none() || drop || pick || !walks && t > 0.3 {
                self.carry = None; if walks { me.send(RELEASE); if matches!(me.state(), moves::CARRY | moves::CARRY_WALK) { me.force(state_of(Pose::Rest).0); } }
                if let Some(a) = him { a.place(self.ahead(0.75), self.dir, false); a.force(DEAD); } return;
            }
            let a = him.unwrap(); let at = self.ahead(crate::cqc::HELD_AT); if a.off(at, self.dir) > 0.02 { a.place(at, self.dir, true); } if a.state() != CARRIED { a.force(CARRIED); }
            return;
        }
        if !pick || self.cqc.busy() { return; } let Some((id, _)) = self.sleeper() else { return };
        me.disarm(); if !me.force(moves::CARRY) { self.tell("Carrying needs the files of the dropzone folder"); return; }
        if let Some(a) = Actor::of(id) { a.place(self.ahead(crate::cqc::HELD_AT), self.dir, false); a.force(CARRIED); } self.carry = Some((id, 0.0));
    }
    fn ahead(&self, k: f32) -> V3 { [self.me[0] + self.dir[0] * k, self.me[1], self.me[2] + self.dir[2] * k] }
    /// The unconscious man at his feet: (who, how far).
    fn sleeper(&self) -> Option<(u32, f32)> { self.down.keys().filter_map(|id| Some((*id, Actor::of(*id)?.pos()?))).map(|(id, p)| (id, flat(sub(p, self.me)), p[1] - self.me[1])).filter(|n| n.1 < 2.2 && n.2.abs() < 2.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| (n.0, n.1)) }
    /// An empty magazine clatters ahead of him: whoever hears it turns that way.
    fn noise(&mut self, throw: bool, dt: f32) {
        self.thrown -= dt;
        if throw && self.thrown <= 0.0 {
            self.thrown = 1.5; let at = self.ahead(THROW * self.toss()); let far = RATTLE * self.toss(); let mut men: Vec<(f32, u32)> = self.seen.list.iter().filter(|c| c.flags & (F_HOSTILE | F_THREAT) != 0 && c.flags & F_SEES == 0 && !self.down.contains_key(&c.id) && !self.blind.contains(&c.id)).map(|c| (flat(sub(c.pos, at)), c.id)).filter(|m| m.0 < far).collect();
            men.sort_by(|a, b| a.0.total_cmp(&b.0)); if self.phase == Phase::Pursuit as u32 { men.clear(); }
            for (k, (d, who)) in men.into_iter().enumerate() { self.looks.retain(|l| l.who != who); self.looks.push(Look { who, at, wait: 0.7 + 0.02 * d + 0.15 * k as f32, left: 5.0 }); }
        }
        let mut heard = false;
        for l in &mut self.looks {
            if l.wait > 0.0 { l.wait -= dt; heard |= l.wait <= 0.0; continue; } l.left -= dt;
            let Some(a) = Actor::of(l.who).filter(|a| a.health() > 0.0 && !a.rides()) else { l.left = 0.0; continue }; let (Some(p), Some(d)) = (a.pos(), a.facing()) else { continue };
            if self.seen.list.iter().any(|c| c.id == l.who && c.flags & F_SEES != 0) { l.left = 0.0; continue; }
            let w = sub(l.at, p); let far = flat(w); if far < 0.5 { continue; } let w = [w[0] / far, 0.0, w[2] / far]; if dot(d, w) > 0.995 { continue; }
            let (side, turn) = ((d[0] * w[2] - d[2] * w[0]).signum(), dot(d, w).clamp(-1.0, 1.0).acos().min(3.5 * dt)); let (s, c) = (turn * side).sin_cos(); a.place(p, [d[0] * c - d[2] * s, 0.0, d[0] * s + d[2] * c], true);
        }
        self.looks.retain(|l| l.left > 0.0); if heard && !self.said.iter().any(|l| l.who == "Soldier") { let l = *self.dice.pick(&["Huh? What was that?", "Did you hear something?", "Who's there?"]).unwrap(); self.say("Soldier", l); }
    }
    fn orders(&self) { let sharp = self.foes.here.and_then(|h| self.foes.all.get(h.1).map(|n| vec![(h.0 as usize, n.sight())])).unwrap_or_default(); let f = on(Part::Fame);
        let mut o = police::Orders { asleep: self.down.keys().map(|k| *k as usize).collect(), blind: self.blind.iter().map(|k| *k as usize).collect(), sharp, recognised: if f { self.fame.recognised() } else { 1.0 }, hunted: if f { self.fame.hunted() } else { 1.0 }, known: if f { self.fame.rank() as u32 } else { 0 }, ..police::Orders::default() }; self.cover(&mut o); police::order(o); }

    fn tick(&mut self, me: Actor, input: usize) {
        let Some(ms) = body::game_ms() else { return }; let dt = ms.wrapping_sub(std::mem::replace(&mut self.last_ms, ms)) as f32 / 1000.0; if !(dt > 0.0) || dt > 1.0 { return; } let dt = dt.min(0.1);
        let (Some(pos), Some(dir)) = (me.pos(), me.facing()) else { return };
        let way = sub(pos, self.me); let moved = flat(way) / dt; let way = [way[0] / dt, 0.0, way[2] / dt]; self.me = pos; self.dir = dir; self.clock += dt;
        if let Some(r) = police::report() { let found = std::mem::take(&mut self.seen.found); self.seen = r; self.seen.found.extend(found); }
        self.armed = me.armed(); let rides = me.rides(); self.stance = body::stance(me.0, rides); let full = me.full(); let health = me.health(); let alive = health > 0.0;
        if self.alive && !alive { self.died(); } self.alive = alive;
        let phase = self.seen.heat.mode; if phase != self.phase { let was = std::mem::replace(&mut self.phase, phase);
            if phase == Phase::Pursuit as u32 && was == Phase::Calm as u32 { self.hear(Event::Spotted); } if phase == Phase::Hot as u32 && was != Phase::Calm as u32 { self.hear(Event::Escaped); if self.dice.chance(0.12 + 0.02 * self.fame.rank() as f32) { if let Some((id, f)) = self.seen.list.iter().find(|c| c.flags & F_THREAT != 0).map(|c| (c.id, c.faction)) { self.grudge(id, f, Grudge::LostHim); } } } }
        let front = super::aim::game_in_front() && !MENU_OPEN.load(Ordering::Relaxed); let now = TICK_KEYS.map(|k| front && controls::down(k)); let edge = |o: &Ops, i: usize| now[i] && !o.keys[i];
        let climbs = self.moves.climbs(); let ground = alive && !rides && !climbs && matches!(self.stance, Stance::Stand | Stance::Crouch) && body::grounded(me.0); let mut foes = self.around(); for f in &mut foes { f.down = self.down.contains_key(&f.id); }
        // the keys that share a meaning with the game's own
        let busy = self.cqc.busy() || self.carry.is_some(); let gave = foes.iter().filter(|f| self.cqc.gave_up(f.id) && f.dist < 4.0).min_by(|a, b| a.dist.total_cmp(&b.dist)).map(|f| f.id);
        let foe = on(Part::Cqc) && ground && foes.iter().any(|f| !f.down && f.dist < 1.7 && f.rise.abs() < 1.2 && f.ahead > 0.35 && self.seen.list.iter().any(|c| c.id == f.id && c.flags & (F_HOSTILE | F_THREAT) != 0));
        let (mut cmds, fist) = controls::meet(input, controls::Now { foot: alive && !rides && front && (ground || climbs || self.stance == Stance::Prone), low: self.stance == Stance::Crouch, prone: self.stance == Stance::Prone, moving: moves::stick(me) > 0.3, aiming: police::aiming(), both: super::aim::both(), busy, foe,
            ask: gave.is_some() || self.sleeper().is_some() || self.neighbour().is_some(), moves: on(Part::Movement), edge: ground && !police::aiming() && self.moves.edge().is_some(), hangs: climbs }, self.moves.low());
        // one key, one meaning: with someone in his arms the stance keys let go
        if edge(self, 2) && on(Part::Movement) { cmds.push(Cmd::Lie); } let let_go = busy && cmds.iter().any(|c| matches!(c, Cmd::Stance | Cmd::Lie)); if busy { cmds.clear(); }
        if alive && on(Part::Adrenaline) { let (h, began) = self.rush.step(health, full, 0.25 * self.base.power(4), dt, &mut self.dice); if let Some(h) = h { me.set_health(h.min(full)); } if began { self.rushed(); } }
        self.carry_on(me, edge(self, 5) && alive, health, full, dt); self.wounds(me, dt);
        // close combat
        let aimed = if self.armed && self.phase != Phase::Pursuit as u32 { police::aimed() } else { 0 };
        if on(Part::Cqc) || self.cqc.busy() {
            let real = dt / body::time_scale().unwrap_or(1.0).clamp(0.05, 1.0); let i = In { dt, real, key: now[0] || fist, ask: now[1], let_go, able: ground && on(Part::Cqc) && self.carry.is_none(), speed: moved.min(8.0), aimed, power: 1.0 + 0.5 * self.base.power(1), fear: self.fame.fear() };
            for d in self.cqc.step(&i, &foes, &mut self.dice) { self.act(me, d); }
        }
        // someone who gave up can be asked without holding him; a sleeping man is picked up with the same key
        let mut pick = edge(self, 1) && !self.cqc.busy(); if let (true, Some(id), None) = (pick, gave, self.carry) { self.ask(id); pick = false; }
        if pick && self.sleeper().is_none() { if let Some((id, f)) = self.neighbour() { self.chat(me, id, f); pick = false; } }
        if on(Part::Cqc) || self.carry.is_some() { let strike = (now[0] || fist) && self.carry.is_some_and(|c| c.1 > 0.5); self.carrying(me, pick && (ground || self.carry.is_some()), let_go || strike || !alive, dt); }
        if on(Part::Movement) && alive && !rides { for c in cmds { if self.moves.obey(me, c, self.stance) { self.tell("Lying down, diving and climbing need the files of the dropzone folder"); } } self.moves.tick(me, input, moved, way, dt); self.tackle(me, &foes); } else { self.moves.stop(me); }
        self.noise(edge(self, 4) && ground, dt);
        self.sleepers(me, dt, now[3]);
        self.keys = now;
        self.places.step(24); self.slow += dt; if self.slow >= 0.25 { let d = self.slow; self.slow = 0.0; self.slowly(me, d); }
        self.orders();
    }
    /// He dives into someone: that man goes down.
    fn tackle(&mut self, me: Actor, foes: &[Foe]) {
        if me.state() != moves::DIVE { self.dived = false; return; } if self.dived || !on(Part::Cqc) { return; }
        let Some(f) = foes.iter().find(|f| !f.down && f.dist < 1.0 && f.rise.abs() < 1.2 && f.ahead > 0.5 && self.seen.list.iter().any(|c| c.id == f.id && c.flags & (F_HOSTILE | F_THREAT) != 0)) else { return };
        self.dived = true; for d in [Do::Ready(f.id), Do::Him(f.id, Pose::Out), Do::Down(f.id, 40.0), Do::Tell(Event::KnockedOut { who: f.id, faction: f.faction, quiet: false })] { self.act(me, d); }
    }
    fn rushed(&mut self) { self.hear(Event::Rush); let s = self.rush.whole; self.tell(format!("ADRENALINE - {s:.0} seconds")); }
    fn died(&mut self) {
        let killer = self.seen.list.iter().filter(|c| c.flags & F_SEES != 0).min_by(|a, b| a.dist.total_cmp(&b.dist)).map(|c| (c.id, c.faction)).filter(|k| Actor::of(k.0).is_some());
        let killer = self.foes.here.and_then(|h| self.seen.list.iter().find(|c| c.id == h.0 && c.dist < 80.0 && c.flags & F_THREAT != 0)).map(|c| (c.id, c.faction)).or(killer);
        self.hear(Event::Died); if let Some((id, f)) = killer { self.grudge(id, f, Grudge::KilledYou); } self.foes.gone(false); for d in self.cqc.stop() { if let Do::Free(id) = d { self.blind.remove(&id); } }
    }

    // ---- what is on the screen
    fn draw(&self, c: &mut Canvas) {
        if self.seen.heat.valid == 0 { return; }
        let k = controls::name; let (x, q, e, c_) = (if controls::code(Key::Fist) != 0 { k(Key::Fist) } else { k(Key::Cqc) }, k(Key::Talk), k(Key::Use), k(Key::Stance)); let hints = on(Part::Prompts);
        // hints at the bottom, one line
        let home = self.base.place.is_some() && on(Part::Base);
        let hint = if self.cqc.held().is_some() { if self.cqc.holding() { format!("[{q}] interrogate   [{x}] throw   hold [{x}] choke   [{c_}] let go") } else { String::new() } } else if self.carry.is_some() { format!("[{q}] put down{}", if home { format!("   hold [{e}] send to Mother Base") } else { String::new() }) } else {
            let gave = self.seen.list.iter().any(|m| self.cqc.gave_up(m.id) && m.dist < 4.0);
            let foe = self.seen.list.iter().filter(|m| m.flags & (F_HOSTILE | F_THREAT) != 0 && m.dist < 1.9).min_by(|a, b| a.dist.total_cmp(&b.dist)).filter(|m| { let w = sub(m.pos, self.me); w[0] * self.dir[0] + w[2] * self.dir[2] > 0.0 });
            if self.sleeper().is_some() { format!("[{q}] pick up{}", if home { format!("   hold [{e}] send to Mother Base") } else { String::new() }) } else if gave { format!("[{q}] interrogate   hold [{x}] grab") } else if self.neighbour().is_some() { format!("[{q}] talk") } else if foe.is_some() && on(Part::Cqc) { format!("[{x}] strike   hold [{x}] grab") }
            else if self.moves.hangs() { format!("[{}] or forward: climb up   [{c_}] let go", k(Key::Dive)) } else if let Some(e) = self.moves.edge() { format!("[{}] {}", k(Key::Dive), match e { ClimbKind::Vault => "vault", ClimbKind::Mount | ClimbKind::Climb => "climb", ClimbKind::Hang => "jump up to the edge" }) }
            else if self.stance == Stance::Prone { format!("[{c_}] get up   [{}] + left / right: roll", k(Key::Dive)) } else { String::new() } };
        if hints && !hint.is_empty() { c.label(MIDDLE, 0.0, 905.0, 20.0, WHITE, &hint); }
        if self.use_for > 0.05 { c.bar(MIDDLE, -110.0, 935.0, 220.0, 6.0, self.use_for / (2.2 - 1.4 * self.base.power(2)), GREEN); }
        // what is said
        let mut y = 860.0; for l in self.said.iter().rev() { let lines = ui::wrap(&l.text, 70); let a = (l.left * 2.0).min(1.0); for s in lines.iter().rev() { c.label(MIDDLE, 0.0, y, 22.0, ui::fade(WHITE, a), s); y -= 27.0; } c.label(MIDDLE, 0.0, y, 16.0, ui::fade(AMBER, a), &l.who); y -= 30.0; }
        // the gate
        match self.seen.gate { Warning::Told | Warning::Last => { let last = self.seen.gate == Warning::Last; c.label(MIDDLE, 0.0, 212.0, 24.0, if last { RED } else { AMBER }, if last { "\"Last warning. Turn around!\"" } else { "\"Restricted area. Turn around.\"" }); c.bar(MIDDLE, -120.0, 246.0, 240.0, 5.0, self.seen.gate_left / if last { 6.0 } else { 9.0 }, if last { RED } else { AMBER }); } _ => {} }
        // the rush
        if self.rush.active() { let beat = 0.75 + 0.25 * (self.clock * 9.0).sin().abs(); c.label(MIDDLE, 0.0, 962.0, 22.0, ui::fade(RED, beat), "ADRENALINE"); c.bar(MIDDLE, -170.0, 994.0, 340.0, 8.0, self.rush.left / self.rush.whole.max(1.0), ui::fade(RED, beat)); }
        // news
        let mut y = 330.0; for (t, left) in &self.news { let a = left.min(1.0); let w = 26.0 + t.chars().count() as f32 * 9.45; c.rect(RIGHT, -w - 24.0, y, w, 30.0, ui::fade(PANEL, a)); c.rect(RIGHT, -w - 24.0, y, 3.0, 30.0, ui::fade(BLUE, a)); c.text(RIGHT, -w - 10.0, y + 5.0, 17.0, ui::fade(WHITE, a), t); y += 36.0; }
        self.draw_life(c);
        // a nemesis introduces himself
        if let Some((i, left, line)) = self.card { if let Some(n) = self.foes.all.get(i) {
            let a = left.min(1.0).min((7.0 - left) * 2.5).max(0.0); c.rect(LEFT, 0.0, 420.0, 640.0, 150.0, ui::fade(PANEL, a)); c.rect(LEFT, 0.0, 420.0, 6.0, 150.0, ui::fade(RED, a)); c.text(LEFT, 40.0, 434.0, 34.0, ui::fade(WHITE, a), &n.full_name()); c.text(LEFT, 40.0, 474.0, 20.0, ui::fade(RED, a), n.title());
            c.text(LEFT, 40.0, 502.0, 18.0, ui::fade(DIM, a), &format!("\"{line}\"")); let t: Vec<&str> = TRAITS.iter().filter(|t| n.has(t.0)).map(|t| t.1).collect(); c.text(LEFT, 40.0, 534.0, 17.0, ui::fade(AMBER, a), &t.join("  -  ")); } }
        if let Some((id, i)) = self.foes.here { if let (Some(m), Some(n)) = (self.seen.list.iter().find(|m| m.id == id && m.dist < 120.0), self.foes.all.get(i)) { c.mark([m.pos[0], m.pos[1] + 2.25, m.pos[2]], RED, &n.full_name()); } }
        // places
        for t in &self.tips { if let Some(p) = self.places.find(t.place) { let d = flat(sub(p.pos, self.me)); if d < 4000.0 { c.mark([p.pos[0], p.pos[1] + 2.0, p.pos[2]], if p.kind == Kind::Crate { GREEN } else { AMBER }, if p.kind == Kind::Crate { "Cargo" } else { p.name.as_deref().unwrap_or("Base") }); } } }
        for j in self.base.jobs.iter().filter(|j| j.taken) { if let Job::Take(p) | Job::Cargo(p) = j.job { if self.tips.iter().any(|t| t.place == p) { continue; } if let Some(p) = self.places.find(p) { c.mark([p.pos[0], p.pos[1] + 2.0, p.pos[2]], BLUE, if p.kind == Kind::Crate { "Job: cargo" } else { "Job: take it" }); } } }
        if let Some(p) = self.base.place.and_then(|p| self.places.find(p)) { let d = flat(sub(p.pos, self.me)); if d > 60.0 && d < 2500.0 { c.mark([p.pos[0], p.pos[1] + 6.0, p.pos[2]], BLUE, "Mother Base"); } }
    }
    fn fade(&mut self, dt: f32) { for l in &mut self.said { l.left -= dt; } self.said.retain(|l| l.left > 0.0); for n in &mut self.news { n.1 -= dt; } self.news.retain(|n| n.1 > 0.0); if let Some(c) = self.card.as_mut() { c.1 -= dt; if c.1 <= 0.0 { self.card = None; } } }

    /// Something chosen in the menu.
    pub fn choose(&mut self, a: Act) {
        match a {
            Act::Switch(p) => switch(p), Act::Stealth => { police::toggle_stealth(); } Act::Tactics => { police::toggle_tactics(); } Act::Reflex => { police::toggle_reflex(); }
            Act::Found(place, gang) => { self.base.found(place, gang); let n = self.places.called(place); self.tell(format!("Mother Base: {n}, held by the {}", self.base.gang_name())); }
            Act::Build(u) => if self.base.build(u) { self.tell(format!("{} is now level {}", crate::base::UNITS[u].0, self.base.level[u])); }, Act::Send(k) => { if self.base.send(k) { self.tell(format!("A team leaves: {}", crate::base::SORTIES[k].0)); } }
            Act::Take(i) => { if let Some(j) = self.base.jobs.get_mut(i) { j.taken = !j.taken; } } Act::Move(i) => { self.base.move_on(i); } Act::Dismiss(i) => { if i < self.base.staff.len() { self.base.staff.remove(i); } }
            Act::Research(i) => if self.base.research(i) { self.life.gear.tough = self.base.knows(crate::base::Know::Hard); self.tell(format!("Research done: {}", crate::base::RESEARCH[i].0)); }, Act::Wait(i) => self.wait(i), Act::Pay => self.pay(),
            Act::Forget(i) => { if i < self.tips.len() { self.tips.remove(i); } } Act::None | Act::Var(..) | Act::Gun(..) | Act::GunBack | Act::Run(_) => return,
        }
        self.dirty = true; self.since_save = 99.0;
    }
    pub fn here(&self) -> Option<V3> { (self.me != [0.0; 3]).then_some(self.me) }
    pub fn rush_text(&self) -> String { if self.rush.active() { format!("running, {:.0} s left", self.rush.left) } else { format!("below {:.0}% health", adrenaline::LOW * 100.0) } }
}

/// Starts afresh without looking at the game's code (tests).
#[cfg(test)] pub fn start_for_test() { ON.store(true, Ordering::Relaxed); PARTS_ON.store(511, Ordering::Relaxed); for (k, _, c) in controls::KEYS { controls::set(k, c); } let _ = std::fs::remove_file(file()); *OPS.lock().unwrap_or_else(|p| p.into_inner()) = None; *MENU.lock().unwrap_or_else(|p| p.into_inner()) = None; MENU_OPEN.store(false, Ordering::Relaxed); }
#[cfg(test)] pub fn with<R>(f: impl FnOnce(&mut Ops) -> R) -> R { f(OPS.lock().unwrap().as_mut().expect("running")) }
#[cfg(test)] pub fn shown() -> Vec<Jc2Draw> { DRAW.lock().unwrap().clone() }
#[cfg(test)] impl Ops { pub fn down(&self) -> usize { self.down.len() } pub fn holds(&self) -> Option<u32> { self.cqc.held() } pub fn carries(&self) -> Option<u32> { self.carry.map(|c| c.0) } pub fn rushes(&self) -> bool { self.rush.active() } pub fn told(&self) -> String { self.said.iter().map(|l| l.text.clone()).chain(self.news.iter().map(|n| n.0.clone())).collect::<Vec<_>>().join(" | ") } }

/// Rico's controller has just run (simulation thread).
pub fn tick(person: usize, input: usize) {
    if !ON.load(Ordering::Relaxed) || police::player_character() != Some(person) { return; }
    let Ok(mut g) = OPS.try_lock() else { return };
    g.get_or_insert_with(Ops::load).tick(Actor(person), input);
}
/// Once per picture: the menu's keys and what is shown.
pub fn frame(dt: f32) {
    if !ON.load(Ordering::Relaxed) { return; }
    static CLOCK: Mutex<f32> = Mutex::new(9.0);
    if let Ok(mut c) = CLOCK.lock() { *c += dt; if *c > 1.0 { *c = 0.0; crate::sim::attach(); } }
    let (Ok(mut g), Ok(mut m)) = (OPS.try_lock(), MENU.lock()) else { return }; let menu = m.get_or_insert_with(Menu::default);
    let front = super::aim::game_in_front(); let alt = unsafe { crate::safemode::key_state(18) } < 0;
    let down = |k: u32| front && unsafe { crate::safemode::key_state(k as i32) } < 0; let toggle = front && (controls::down(Key::Menu) && !alt || controls::down(Key::Menu2));
    let mut empty = Ops::default(); let live = g.is_some(); let ops = g.as_mut().unwrap_or(&mut empty);
    if let Some(a) = menu.keys([toggle, down(0x26), down(0x28), down(0x25), down(0x27), down(0x0d), down(0x1b), down(0x51), down(0x45)], dt, ops) { if live { ops.choose(a); } else { match a { Act::Switch(_) | Act::Stealth | Act::Tactics | Act::Reflex => ops.choose(a), _ => {} } } }
    MENU_OPEN.store(menu.open, Ordering::Relaxed);
    let mut c = Canvas::default(); if live { ops.fade(dt.clamp(0.0, 0.2)); if !menu.open { ops.draw(&mut c); } }
    menu.draw(&mut c, ops);
    if let Ok(mut d) = DRAW.lock() { *d = c.list; }
}
/// The shapes to draw this frame.
#[no_mangle]
pub unsafe extern "C" fn jc2mod_get_ui(out: *mut Jc2Draw, max: u32) -> u32 {
    if out.is_null() { return 0; } let Ok(d) = DRAW.lock() else { return 0 }; let n = d.len().min(max as usize); core::ptr::copy_nonoverlapping(d.as_ptr(), out, n); n as u32
}
/// 1 while the menu is open: JC2FX then keeps the keys from the game.
#[no_mangle]
pub extern "C" fn jc2mod_ui_open() -> u32 { MENU_OPEN.load(Ordering::Relaxed) as u32 }
/// JC2FX's settings for the menu, and its console for the commands there.
#[no_mangle]
pub unsafe extern "C" fn jc2mod_set_vars(vars: *const Var, n: u32, run: Option<unsafe extern "C" fn(*const core::ffi::c_char)>) {
    if vars.is_null() || n > 64 { return; }
    if let Ok(mut m) = MENU.lock() { m.get_or_insert_with(Menu::default).connect(std::slice::from_raw_parts(vars, n as usize), run); }
}

// ---- for the console
pub fn text(what: &str) -> String {
    let mut g = OPS.lock().unwrap_or_else(|p| p.into_inner()); let Some(o) = g.as_mut() else { return format!("not running yet ({} ticks; it starts when Rico stands on his feet)", crate::sim::TICKS.load(Ordering::Relaxed)) };
    match what {
        "fame" => format!("{} ({:.0} points, {:.0}% to the next rank), known as {}\nrecognised {:.2}x as fast, hunted {:.2}x as long, soldiers {:.2}x as tough, {:.0}% give up", o.fame.title(), o.fame.points, o.fame.progress() * 100.0, o.fame.known_as(), o.fame.recognised(), o.fame.hunted(), o.fame.armour(), o.fame.fear() * 100.0),
        "nemesis" => if o.foes.all.is_empty() { "nobody holds a grudge yet".into() } else { o.foes.all.iter().map(|n| format!("{:28} {:26} level {}  met {}x{}", n.full_name(), n.title(), n.level, n.met, if n.alive { "" } else { "  dead" })).collect::<Vec<_>>().join("\n") },
        "base" => match o.base.place { None => "no Mother Base yet: take a base or stronghold, then open the menu".into(), Some(p) => format!("{} ({}), {} of {} people, {}", o.places.called(p), o.base.gang_name(), o.base.staff.len(), o.base.room(), Base::list(&o.base.goods)) },
        "adrenaline" => { match police::player_character().map(Actor) { Some(a) if a.health() > 0.0 => { let h = o.rush.start(a.health(), a.full(), &mut o.dice); a.set_health(h); o.rushed(); "go!".into() } _ => "no player".into() } }
        "gear" => format!("in his hands: gun {}, silencer {}; {} spare; guns {:?}; {} shots turned down so far\nhour {:.1}, rain {}, {} plants near", o.life.gun, o.life.gear.heard(o.life.gun).map_or("off".into(), |m| format!("on, heard {m:.0} m")), o.life.gear.spare, o.life.guns, crate::hush::hushed(), o.life.hour, if crate::hush::rains() { "yes" } else { "no" }, o.life.plants.near(o.me, 60.0, 999).len()),
        "places" => format!("{} places known, {} taken, {} tips; {} ticks", o.places.all.len(), o.taken.len(), o.tips.len(), crate::sim::TICKS.load(Ordering::Relaxed)),
        _ => String::new(),
    }
}
pub fn install(cfg: &Config) {
    if !cfg.flag("Core", true) { crate::log!("Core: off in JC2Mod.ini"); return; }
    if !police::on() || !body::known_build() || !crate::native::known_build() || !crate::sim::install() { crate::log!("Core: the game's code is not where this build's map says (or Police=0) - close combat, Mother Base, nemeses and the menu are off"); return; }
    let mut bits = 0; for (p, key, _) in PARTS { if cfg.flag(key, true) { bits |= 1 << p as u32; } } PARTS_ON.store(bits, Ordering::Relaxed);
    for (k, ini, d) in controls::KEYS { controls::set(k, cfg.float(ini, d as f32) as u32); }
    if !crate::sim::install_input() { crate::log!("Controls: the game's input is not where this build's map says - the shared keys also do what the game does with them"); }
    if !crate::plants::known_build() { life::BUSHES.store(false, Ordering::Relaxed); crate::log!("Stealth: the plants are not where this build's map says - no hiding in bushes"); }
    if !crate::hush::install() { crate::log!("Silencer: the game's sound functions were not found - silenced shots stay loud for you, not for the guards"); }
    ON.store(true, Ordering::Relaxed);
    crate::log!("Core: ready ({}); keys: {}", PARTS.iter().filter(|p| on(p.0)).map(|p| p.1).collect::<Vec<_>>().join(", "), controls::KEYS.iter().map(|k| format!("{} [{}]", k.1.replace("Key", ""), controls::name(k.0))).collect::<Vec<_>>().join(" "));
}

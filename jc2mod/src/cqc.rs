//! Close quarters combat: blows, grabs, holds, hold-ups. This part decides; mods/ops.rs moves the people.
//!
//! One key does it all. A tap strikes, three taps make a row that a kick ends. Holding it grabs whoever is in front of
//! you: from behind he is yours, from the front he goes to the floor. While you hold a man, a tap throws him and
//! holding the key chokes him; the other key makes him talk. Men who are put to sleep wake up again.
use crate::dice::Dice;
use crate::events::Event;
use std::collections::HashMap;

/// How a body moves; mods/ops.rs knows the game's name for each.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Pose { Rest, Jab, Cross, Elbow, Kick, Grab, Hold, Choke, Throw, Slam, Stagger, Stun, Held, HeldWalk, Talk, Choked, Thrown, HandsUp, Out, Up }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Me(Pose), Him(u32, Pose), Face(u32),
    Stick(u32, f32),                    // keep him this far in front of you, facing the same way
    Ready(u32), Free(u32),              // take his weapon and close his eyes; give him back to the game
    Down(u32, f32), Ask(u32), Tell(Event),
}
/// Someone near. `side`: 1 = he looks at you, -1 = you are behind him; `ahead`: 1 = he is where you look.
#[derive(Clone, Copy, Debug)]
pub struct Foe { pub id: u32, pub faction: i32, pub dist: f32, pub rise: f32, pub ahead: f32, pub side: f32, pub knows: bool, pub grit: f32, pub fighter: bool, pub fearless: bool, pub down: bool }
/// `real`: how long the tick took for whoever holds the key; the game's own time is slower in slow motion.
#[derive(Clone, Copy, Default, Debug)]
pub struct In { pub dt: f32, pub real: f32, pub key: bool, pub ask: bool, pub let_go: bool, pub able: bool, pub speed: f32, pub aimed: u32, pub power: f32, pub fear: f32 }

const HOLD_KEY: f32 = 0.22;
const REACH: f32 = 1.75;
const GRAB_REACH: f32 = 1.6;
/// length, moment of the hit, stamina it costs, how long he reels
const BLOWS: [(Pose, f32, f32, f32, f32); 4] = [(Pose::Jab, 0.50, 0.16, 0.24, 0.7), (Pose::Cross, 0.57, 0.22, 0.30, 0.8), (Pose::Elbow, 0.60, 0.27, 0.40, 1.0), (Pose::Kick, 0.75, 0.25, 0.70, 1.6)];
pub const HELD_AT: f32 = 0.42;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Phase { #[default] Free, Blow { n: usize, t: f32, hit: bool }, Grab { who: u32, t: f32, front: bool }, Hold { who: u32, t: f32, walks: bool }, Ask { who: u32, t: f32 }, Choke { who: u32, t: f32 }, Throw { who: u32, t: f32, slam: bool } }
#[derive(Clone, Copy, Debug)]
struct Tired { left: f32, age: f32 }

#[derive(Default, Debug)]
pub struct Cqc { phase: Phase, row: usize, pause: f32, press: f32, was: bool, was_ask: bool, tired: HashMap<u32, Tired>, reels: HashMap<u32, f32>, gives_up: HashMap<u32, f32>, aim: (u32, f32), refused: HashMap<u32, f32>, tapped: bool }
impl Cqc {
    /// The man in your hands.
    pub fn held(&self) -> Option<u32> { match self.phase { Phase::Hold { who, .. } | Phase::Ask { who, .. } | Phase::Choke { who, .. } | Phase::Throw { who, .. } | Phase::Grab { who, .. } => Some(who), _ => None } }
    pub fn holding(&self) -> bool { matches!(self.phase, Phase::Hold { .. }) }
    pub fn busy(&self) -> bool { self.phase != Phase::Free }
    pub fn gave_up(&self, who: u32) -> bool { self.gives_up.contains_key(&who) }
    /// Everybody goes his own way at once (death, a vehicle, a cutscene).
    pub fn stop(&mut self) -> Vec<Do> {
        let mut out: Vec<Do> = self.held().into_iter().chain(self.gives_up.drain().map(|g| g.0)).flat_map(|w| [Do::Him(w, Pose::Rest), Do::Free(w)]).collect(); out.dedup();
        for (w, _) in self.reels.drain() { out.push(Do::Free(w)); } self.phase = Phase::Free; self.row = 0; out
    }
    fn hurt(&mut self, f: &Foe, by: f32, quiet: bool, out: &mut Vec<Do>) -> bool {
        let t = self.tired.entry(f.id).or_insert(Tired { left: f.grit, age: 0.0 }); t.left -= by; t.age = 0.0;
        if t.left > 0.0 { return false; }
        self.floor(f, quiet, 90.0, true, out); true
    }
    fn floor(&mut self, f: &Foe, quiet: bool, time: f32, pose: bool, out: &mut Vec<Do>) {
        self.tired.remove(&f.id); self.reels.remove(&f.id); self.gives_up.remove(&f.id);
        out.push(Do::Ready(f.id)); if pose { out.push(Do::Him(f.id, Pose::Out)); } out.push(Do::Down(f.id, time)); out.push(Do::Tell(Event::KnockedOut { who: f.id, faction: f.faction, quiet }));
    }
    pub fn step(&mut self, i: &In, foes: &[Foe], d: &mut Dice) -> Vec<Do> {
        let mut out = vec![]; let dt = i.dt; let find = |id: u32| foes.iter().find(|f| f.id == id).copied();
        let (down, up) = (i.key && !self.was, !i.key && self.was); self.was = i.key; let ask = i.ask && !self.was_ask; self.was_ask = i.ask;
        if down { self.press = 0.0; self.tapped = true; } if i.key { self.press += i.real; }
        let tap = up && self.tapped && self.press < HOLD_KEY; let long = i.key && self.tapped && self.press >= HOLD_KEY; if long || up { self.tapped = false; }
        self.tired.retain(|_, t| { t.age += dt; t.age < 12.0 }); self.refused.retain(|_, t| { *t -= dt; *t > 0.0 });
        self.reels.retain(|w, t| { *t -= dt; if *t <= 0.0 { out.push(Do::Free(*w)); } *t > 0.0 });
        let over: Vec<u32> = self.gives_up.iter_mut().filter_map(|(w, t)| { *t -= dt; (*t <= 0.0 || find(*w).is_none()).then_some(*w) }).collect();
        for w in over { self.gives_up.remove(&w); out.push(Do::Him(w, Pose::Rest)); out.push(Do::Free(w)); }
        if !i.able && self.phase != Phase::Free { out.extend(self.stop()); return out; }
        if let Some(w) = self.held() { if find(w).is_none() { self.phase = Phase::Free; out.push(Do::Free(w)); out.push(Do::Me(Pose::Rest)); return out; } }
        self.pause -= dt; if self.pause <= 0.0 { self.row = 0; }
        // nearest one in front of you, standing
        let near = |reach: f32| foes.iter().filter(|f| !f.down && f.dist < reach && f.rise.abs() < 1.2 && f.ahead > 0.35).min_by(|a, b| (a.dist - a.ahead).total_cmp(&(b.dist - b.ahead))).copied();
        match self.phase {
            Phase::Free if i.able => {
                self.hold_up(i, foes, d, &mut out);
                if long {
                    if let Some(f) = near(GRAB_REACH) {
                        let front = f.side > 0.1 && !self.gave_up(f.id) && !self.reels.contains_key(&f.id); out.push(Do::Face(f.id));
                        if front && f.fighter { out.push(Do::Me(Pose::Grab)); self.pause = 0.8; }                                  // he slaps the hands away
                        else { self.gives_up.remove(&f.id); self.reels.remove(&f.id); out.push(Do::Ready(f.id)); out.push(Do::Me(if front { Pose::Slam } else { Pose::Grab })); self.phase = if front { Phase::Throw { who: f.id, t: 0.0, slam: true } } else { Phase::Grab { who: f.id, t: 0.0, front } }; }
                    }
                } else if tap {
                    let f = near(REACH + 0.5); let n = self.row.min(3); self.row = (self.row + 1) % 4; self.pause = 9.0;
                    if let Some(f) = f { out.push(Do::Face(f.id)); } out.push(Do::Me(BLOWS[n].0)); self.phase = Phase::Blow { n, t: 0.0, hit: false };
                }
            }
            Phase::Blow { n, mut t, mut hit } => {
                t += dt; let b = BLOWS[n];
                if !hit && t >= b.2 {
                    hit = true;
                    if let Some(f) = near(REACH) {
                        let k = if f.knows { 1.0 } else { 1.8 }; out.push(Do::Tell(Event::Struck { who: f.id }));
                        if !self.hurt(&f, b.3 * i.power.max(0.1) * k, !f.knows, &mut out) { out.push(Do::Ready(f.id)); out.push(Do::Him(f.id, if n == 3 { Pose::Stun } else { Pose::Stagger })); self.reels.insert(f.id, b.4); }
                    } else { self.row = 0; }
                }
                self.phase = Phase::Blow { n, t, hit };
                if t >= b.1 { self.phase = Phase::Free; self.pause = 0.45; }
                else if tap && hit { self.phase = Phase::Free; self.tapped = true; self.press = 0.0; self.was = true; self.pause = 0.45; }          // the next one follows at once
            }
            Phase::Grab { who, mut t, front } => {
                t += dt; self.phase = Phase::Grab { who, t, front };
                if t >= 0.20 { out.push(Do::Stick(who, HELD_AT)); }
                if t >= 0.40 { let f = find(who).unwrap(); out.push(Do::Me(Pose::Hold)); out.push(Do::Him(who, Pose::Held)); out.push(Do::Tell(Event::Grabbed { who, faction: f.faction })); self.phase = Phase::Hold { who, t: 0.0, walks: false }; }
            }
            Phase::Hold { who, mut t, mut walks } => {
                t += dt; let f = find(who).unwrap(); out.push(Do::Stick(who, HELD_AT));
                let w = i.speed > 0.35; if w != walks { walks = w; out.push(Do::Him(who, if w { Pose::HeldWalk } else { Pose::Held })); }
                self.phase = Phase::Hold { who, t, walks };
                if i.let_go { self.phase = Phase::Free; out.extend([Do::Me(Pose::Rest), Do::Him(who, Pose::Stagger)]); self.reels.insert(who, 1.0); }
                else if f.grit >= 2.0 && t > 9.0 { self.phase = Phase::Free; out.extend([Do::Me(Pose::Rest), Do::Him(who, Pose::Rest), Do::Free(who)]); }      // too strong to be kept
                else if ask { out.push(Do::Him(who, Pose::Talk)); self.phase = Phase::Ask { who, t: 0.0 }; }
                else if long { out.extend([Do::Me(Pose::Choke), Do::Him(who, Pose::Choked)]); self.phase = Phase::Choke { who, t: 0.0 }; }
                else if tap { out.extend([Do::Me(Pose::Throw), Do::Him(who, Pose::Thrown)]); self.phase = Phase::Throw { who, t: 0.0, slam: false }; }
            }
            Phase::Ask { who, mut t } => {
                t += dt; out.push(Do::Stick(who, HELD_AT)); self.phase = Phase::Ask { who, t };
                if t >= 1.6 { out.push(Do::Ask(who)); out.push(Do::Him(who, Pose::Held)); self.phase = Phase::Hold { who, t: 0.0, walks: false }; }
            }
            Phase::Choke { who, mut t } => {
                t += dt; self.phase = Phase::Choke { who, t }; if t < 1.8 { out.push(Do::Stick(who, HELD_AT)); }
                if t >= 2.2 { let f = find(who).unwrap(); self.floor(&f, true, 180.0, true, &mut out); }
                if t >= 2.2 { self.phase = Phase::Free; out.push(Do::Me(Pose::Rest)); }
            }
            Phase::Throw { who, mut t, slam } => {
                let was = t; t += dt; self.phase = Phase::Throw { who, t, slam };
                let land = if slam { 0.45 } else { 0.62 };
                if slam && was < 0.20 && t >= 0.20 { out.push(Do::Him(who, Pose::Thrown)); }
                if was < land && t >= land { let f = find(who).unwrap(); let quiet = !f.knows; self.floor(&f, quiet, 60.0, true, &mut out); }
                if t >= 0.85 { self.phase = Phase::Free; }
            }
            _ => {}
        }
        out
    }
    /// A gun at his back, or anywhere he did not expect one.
    fn hold_up(&mut self, i: &In, foes: &[Foe], d: &mut Dice, out: &mut Vec<Do>) {
        if i.aimed != 0 && i.aimed == self.aim.0 { self.aim.1 += i.dt; } else { self.aim = (i.aimed, 0.0); }
        let Some(f) = foes.iter().find(|f| f.id == i.aimed && !f.down && !f.knows && f.dist < 9.0 && f.rise.abs() < 2.5).copied() else { return };
        if self.aim.1 < 0.5 || self.gave_up(f.id) || self.refused.contains_key(&f.id) { return; }
        if !f.fearless && d.chance(i.fear * if f.side < 0.0 { 1.0 } else { 0.6 }) { self.gives_up.insert(f.id, 60.0); out.extend([Do::Ready(f.id), Do::Him(f.id, Pose::HandsUp), Do::Tell(Event::Surrendered { who: f.id, faction: f.faction })]); }
        else { self.refused.insert(f.id, 20.0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn foe(id: u32, side: f32) -> Foe { Foe { id, faction: 0, dist: 1.2, rise: 0.0, ahead: 1.0, side, knows: false, grit: 1.0, fighter: false, fearless: false, down: false } }
    fn base() -> In { In { dt: 1.0 / 60.0, real: 1.0 / 60.0, able: true, power: 1.0, fear: 1.0, ..In::default() } }
    struct T { c: Cqc, d: Dice, log: Vec<Do> }
    impl T {
        fn new() -> T { T { c: Cqc::default(), d: Dice(1), log: vec![] } }
        fn run(&mut self, i: In, f: &[Foe], secs: f32) -> Vec<Do> { let mut o = vec![]; for _ in 0..(secs * 60.0).round() as i32 { o.extend(self.c.step(&i, f, &mut self.d)); } self.log.extend(o.iter().copied()); o }
        fn tap(&mut self, f: &[Foe]) -> Vec<Do> { let mut o = self.run(In { key: true, ..base() }, f, 0.1); o.extend(self.run(base(), f, 0.02)); o }
    }
    #[test] fn blows_put_him_down() {
        let mut t = T::new(); let mut f = [foe(5, 1.0)]; f[0].knows = true; let mut n = 0;
        while !t.log.iter().any(|x| matches!(x, Do::Down(5, _))) { t.tap(&f); t.run(base(), &f, 0.75); n += 1; assert!(n < 12); }
        assert_eq!(n, 4, "a full row for a man who is ready"); let blows: Vec<_> = t.log.iter().filter_map(|x| if let Do::Me(p) = x { Some(*p) } else { None }).collect(); assert_eq!(blows, [Pose::Jab, Pose::Cross, Pose::Elbow, Pose::Kick]);
        assert!(t.log.contains(&Do::Him(5, Pose::Stagger)) && t.log.contains(&Do::Tell(Event::KnockedOut { who: 5, faction: 0, quiet: false })));
        let mut t = T::new(); let o = { t.tap(&[]); t.run(base(), &[], 1.0) }; assert!(!o.iter().any(|x| matches!(x, Do::Him(..) | Do::Down(..)))); assert!(!t.c.busy());
    }
    #[test] fn everyone_reeling_is_given_back() {
        let mut t = T::new(); let f = [foe(5, 1.0)]; let g = [Foe { grit: 9.0, ..f[0] }]; for _ in 0..3 { t.tap(&g); t.run(base(), &g, 0.8); } t.run(base(), &g, 3.0);
        let (r, fr) = (t.log.iter().filter(|x| matches!(x, Do::Ready(_))).count(), t.log.iter().filter(|x| matches!(x, Do::Free(_))).count()); assert!(r >= 3 && fr >= 1); assert!(matches!(t.log.iter().rev().find(|x| matches!(x, Do::Ready(_) | Do::Free(_))), Some(Do::Free(5))));
    }
    #[test] fn from_behind_he_is_held() {
        let f = [foe(7, -0.9)]; let mut t = T::new(); let o = t.run(In { key: true, ..base() }, &f, 0.9); assert!(o.contains(&Do::Me(Pose::Grab)) && o.contains(&Do::Me(Pose::Hold)) && o.contains(&Do::Him(7, Pose::Held))); assert_eq!(t.c.held(), Some(7));
        assert!(!o.iter().any(|x| matches!(x, Do::Me(Pose::Choke))), "the same press does not choke him"); t.run(base(), &f, 1.0);
        let o = t.run(In { ask: true, ..base() }, &f, 3.0); assert_eq!(o.iter().filter(|x| matches!(x, Do::Ask(7))).count(), 1);
        let o = t.run(In { speed: 1.0, ..base() }, &f, 0.5); assert_eq!(o.iter().filter(|x| matches!(x, Do::Him(7, _))).count(), 1);
        let o = t.run(In { key: true, ..base() }, &f, 3.0); assert!(o.contains(&Do::Me(Pose::Choke))); assert_eq!(o.iter().filter(|x| matches!(x, Do::Down(7, _))).count(), 1); assert!(o.contains(&Do::Tell(Event::KnockedOut { who: 7, faction: 0, quiet: true }))); assert_eq!(t.c.held(), None); assert_eq!(o.last(), Some(&Do::Me(Pose::Rest)));
    }
    #[test] fn front_goes_to_the_floor_unless_he_can_fight() {
        let f = [foe(7, 0.9)]; let mut t = T::new(); let o = t.run(In { key: true, ..base() }, &f, 1.5); assert!(o.contains(&Do::Me(Pose::Slam)) && o.contains(&Do::Him(7, Pose::Thrown))); assert_eq!(o.iter().filter(|x| matches!(x, Do::Down(7, _))).count(), 1); assert!(!t.c.busy());
        let f = [Foe { fighter: true, ..f[0] }]; let mut t = T::new(); let o = t.run(In { key: true, ..base() }, &f, 1.5); assert!(!o.iter().any(|x| matches!(x, Do::Down(..) | Do::Ready(_)))); assert_eq!(t.c.held(), None);
    }
    #[test] fn throw_let_go_and_losing_him() {
        let f = [foe(7, -0.9)]; let mut t = T::new(); t.run(In { key: true, ..base() }, &f, 0.9); t.run(base(), &f, 0.2); let o = t.tap(&f); assert!(o.contains(&Do::Me(Pose::Throw))); let o = t.run(base(), &f, 1.0); assert!(o.iter().any(|x| matches!(x, Do::Down(7, _))) && !t.c.busy());
        let mut t = T::new(); t.run(In { key: true, ..base() }, &f, 0.9); t.run(base(), &f, 0.2); let mut o = t.run(In { let_go: true, ..base() }, &f, 0.02); o.extend(t.run(base(), &f, 2.0)); assert!(o.contains(&Do::Free(7)) && !o.iter().any(|x| matches!(x, Do::Down(..))));
        let mut t = T::new(); t.run(In { key: true, ..base() }, &f, 0.9); let o = t.run(base(), &[], 0.1); assert!(o.contains(&Do::Free(7))); assert!(!t.c.busy());
        let mut t = T::new(); t.run(In { key: true, ..base() }, &f, 0.9); let o = t.run(In { able: false, ..base() }, &f, 0.1); assert!(o.contains(&Do::Free(7))); assert!(!t.c.busy());
        let f = [Foe { grit: 3.0, ..f[0] }]; let mut t = T::new(); t.run(In { key: true, ..base() }, &f, 0.9); let o = t.run(base(), &f, 12.0); assert!(o.contains(&Do::Free(7)), "a strong man breaks free");
    }
    #[test] fn hold_ups() {
        let far = Foe { dist: 6.0, ..foe(3, -0.8) }; let mut t = T::new(); let i = In { aimed: 3, ..base() }; let o = t.run(i, &[far], 2.0); assert_eq!(o.iter().filter(|x| matches!(x, Do::Him(3, Pose::HandsUp))).count(), 1); assert!(t.c.gave_up(3));
        let o = t.run(base(), &[far], 61.0); assert!(o.contains(&Do::Free(3)) && !t.c.gave_up(3));
        for f in [Foe { fearless: true, ..far }, Foe { knows: true, ..far }, Foe { dist: 30.0, ..far }] { let mut t = T::new(); assert!(!t.run(i, &[f], 2.0).iter().any(|x| matches!(x, Do::Him(..)))); }
        let mut t = T::new(); t.run(i, &[far], 1.0); let close = Foe { side: 0.9, ..foe(3, 0.9) }; let o = t.run(In { key: true, ..base() }, &[close], 0.9); assert!(o.contains(&Do::Me(Pose::Hold)), "one who gave up can be held from the front");
    }
}

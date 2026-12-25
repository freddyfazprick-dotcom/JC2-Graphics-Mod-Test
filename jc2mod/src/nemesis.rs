//! Nemeses: enemies who remember. A soldier who kills Rico, or lives through what Rico did to him, gets a name, a scar
//! and a grudge. He turns up again among his own people, stronger for what happened last time, until somebody ends it.
use crate::dice::Dice;
use crate::save::{field, Save};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum Grudge { #[default] KilledYou = 0, LeftForDead = 1, Humiliated = 2, MadeToTalk = 3, LostHim = 4 }
pub const TOUGH: u32 = 1; pub const EYES: u32 = 2; pub const FIGHTER: u32 = 4; pub const LEADER: u32 = 8; pub const FEARLESS: u32 = 16; pub const HUNTER: u32 = 32;
pub const TRAITS: [(u32, &str, &str); 6] = [(TOUGH, "Iron hide", "takes twice as much"), (EYES, "Sharp eyes", "notices you much sooner"), (FIGHTER, "Fighter", "cannot be grabbed from the front"),
    (LEADER, "Leader", "his men never give up"), (FEARLESS, "Fearless", "does not surrender or talk"), (HUNTER, "Hunter", "comes looking for you")];
const FIRST: [&str; 24] = ["Aziz", "Bakar", "Cheng", "Daud", "Faisal", "Goh", "Hafiz", "Idris", "Jamal", "Kamal", "Lim", "Mahmud", "Nazri", "Osman", "Putra", "Rahim", "Salleh", "Tan", "Umar", "Wira", "Yusof", "Zainal", "Razak", "Surya"];
const LAST: [&str; 20] = ["Abidin", "Besar", "Chandran", "Danial", "Effendi", "Harun", "Iskandar", "Jalil", "Kassim", "Latiff", "Megat", "Noordin", "Othman", "Pandak", "Ramli", "Samad", "Teoh", "Wahab", "Yaacob", "Zulkifli"];
const RANK: [&str; 6] = ["Private", "Corporal", "Sergeant", "Lieutenant", "Captain", "Major"];
const MOST: usize = 12;
const REST: f32 = 420.0;                // seconds between two appearances of the same man
const GAP: f32 = 150.0;                 // and between any two

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Nemesis { pub name: String, pub faction: i32, pub level: u32, pub traits: u32, pub grudge: Grudge, pub met: u32, pub won: u32, pub lost: u32, pub alive: bool, pub rest: f32 }
impl Nemesis {
    pub fn has(&self, t: u32) -> bool { self.traits & t != 0 }
    pub fn full_name(&self) -> String { format!("{} {}", RANK[(self.level as usize).min(5)], self.name) }
    pub fn title(&self) -> &'static str {
        match self.grudge { Grudge::KilledYou if self.won > 1 => "Your Executioner", Grudge::KilledYou => "The Man Who Killed You", Grudge::LeftForDead if self.lost > 1 => "The One Who Won't Die", Grudge::LeftForDead => "The Scarred",
            Grudge::Humiliated => "The One You Put Down", Grudge::MadeToTalk => "The Broken Tongue", Grudge::LostHim => "The Tracker" }
    }
    pub fn line(&self, d: &mut Dice) -> &'static str {
        let l: &[&str] = match self.grudge {
            Grudge::KilledYou => &["I put you in the ground once, Scorpio.", "Dead men should stay dead.", "They gave me a medal for killing you. I want another."],
            Grudge::LeftForDead => &["You should have checked if I was breathing.", "Look at my face. You did this.", "Doctors said I was finished. I said: not before him."],
            Grudge::Humiliated => &["Nobody puts me to sleep twice.", "My men laughed at me. They don't laugh now.", "No tricks this time. Come closer."],
            Grudge::MadeToTalk => &["You made me betray my own. You'll pay for every word.", "I have nothing left to tell you. Only this."],
            Grudge::LostHim => &["You ran from me. I never stopped walking.", "I know how you move now."],
        };
        d.pick(l).copied().unwrap_or("")
    }
    /// How much more health than a man of his kind.
    pub fn health(&self) -> f32 { (1.6 + 0.35 * self.level as f32) * if self.has(TOUGH) { 2.0 } else { 1.0 } }
    pub fn sight(&self) -> f32 { if self.has(EYES) { 2.0 } else { 1.25 } }
    /// How much more it takes to put him down with bare hands.
    pub fn grit(&self) -> f32 { 1.5 + 0.25 * self.level as f32 + if self.has(FIGHTER) { 1.0 } else { 0.0 } }
    fn harder(&mut self, d: &mut Dice) {
        self.level = (self.level + 1).min(5);
        let new: Vec<u32> = TRAITS.iter().map(|t| t.0).filter(|t| !self.has(*t)).collect();
        if self.traits.count_ones() < 1 + self.level { if let Some(t) = d.pick(&new) { self.traits |= t; } }
    }
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Foes { pub all: Vec<Nemesis>, pub here: Option<(u32, usize)>, gap: f32 }
impl Foes {
    pub fn living(&self) -> usize { self.all.iter().filter(|n| n.alive).count() }
    pub fn of(&self, who: u32) -> Option<&Nemesis> { self.here.filter(|h| h.0 == who).and_then(|h| self.all.get(h.1)) }
    /// A man earns his grudge: an old enemy grows, somebody new gets a name (unless there are enough of them).
    pub fn wrong(&mut self, who: u32, faction: i32, why: Grudge, d: &mut Dice) -> Option<usize> {
        if let Some((_, i)) = self.here.filter(|h| h.0 == who) {
            let n = self.all.get_mut(i)?; n.grudge = why; if why == Grudge::KilledYou { n.won += 1 } else { n.lost += 1 }
            n.harder(d); n.rest = REST; return Some(i);
        }
        if self.living() >= MOST { return None; }
        let mut name = String::new();
        for _ in 0..40 { name = format!("{} {}", d.pick(&FIRST)?, d.pick(&LAST)?); if !self.all.iter().any(|n| n.name == name) { break; } }
        let mut n = Nemesis { name, faction, level: 0, grudge: why, met: 1, won: (why == Grudge::KilledYou) as u32, lost: (why != Grudge::KilledYou) as u32, alive: true, rest: REST * 0.5, traits: 0 };
        n.harder(d);
        // the dead make room for the living in the book
        if self.all.len() >= 40 { if let Some(i) = self.all.iter().position(|n| !n.alive) { self.all.remove(i); if let Some(h) = self.here.as_mut() { if h.1 > i { h.1 -= 1; } else if h.1 == i { self.here = None; } } } }
        self.all.push(n); Some(self.all.len() - 1)
    }
    /// One of the soldiers near may turn out to be an old acquaintance. `men`: (id, faction). Returns who he is.
    pub fn appear(&mut self, men: &[(u32, i32)], hunted: bool, dt: f32, d: &mut Dice) -> Option<(u32, usize)> {
        self.gap = (self.gap - dt).max(0.0); for n in &mut self.all { n.rest = (n.rest - dt).max(0.0); }
        if self.here.is_some() || self.gap > 0.0 || men.is_empty() { return None; }
        let ready: Vec<usize> = (0..self.all.len()).filter(|&i| { let n = &self.all[i]; n.alive && n.rest <= 0.0 && men.iter().any(|m| m.1 == n.faction) }).collect();
        // about once in three minutes among his people; a hunter, or a pursuit, brings him sooner
        let i = *d.pick(&ready)?; let n = &mut self.all[i];
        let every = if hunted || n.has(HUNTER) { 60.0 } else { 180.0 };
        if !d.chance(dt / every) { return None; }
        let his: Vec<u32> = men.iter().filter(|m| m.1 == n.faction).map(|m| m.0).collect(); let who = *d.pick(&his)?;
        n.met += 1; self.here = Some((who, i)); self.here
    }
    /// Someone who remembers him has something to say over the radio, or has been promoted for hunting him.
    pub fn away(&mut self, promote: bool, d: &mut Dice) -> Option<(usize, &'static str)> {
        let l: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].alive && self.here.is_none_or(|h| h.1 != i) && (!promote || self.all[i].level < 4)).collect(); let i = *d.pick(&l)?;
        if promote { self.all[i].harder(d); } let l = self.all[i].line(d); Some((i, l))
    }
    /// The man is gone: dead for good, or out of sight.
    pub fn gone(&mut self, dead: bool) -> Option<usize> {
        let (_, i) = self.here.take()?; self.gap = GAP;
        let n = self.all.get_mut(i)?; n.rest = REST; if dead { n.alive = false; } Some(i)
    }
    pub fn store(&self, s: &mut Save) { for n in &self.all { s.row("nemesis", &[&n.name, &n.faction, &n.level, &n.traits, &(n.grudge as u32), &n.met, &n.won, &n.lost, &(n.alive as u32)]); } }
    pub fn load(s: &Save) -> Foes {
        let grudge = |v: u32| [Grudge::KilledYou, Grudge::LeftForDead, Grudge::Humiliated, Grudge::MadeToTalk, Grudge::LostHim][(v as usize).min(4)];
        Foes { all: s.rows("nemesis").iter().filter(|r| r.len() >= 9 && !r[0].is_empty()).take(40).map(|r| Nemesis { name: r[0].clone(), faction: field(r, 1), level: field::<u32>(r, 2).min(5), traits: field::<u32>(r, 3) & 63, grudge: grudge(field(r, 4)),
            met: field(r, 5), won: field(r, 6), lost: field(r, 7), alive: field::<u32>(r, 8) != 0, rest: 60.0 }).collect(), here: None, gap: 60.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn he_comes_back_stronger() {
        let mut d = Dice(11); let mut f = Foes::default(); let i = f.wrong(500, 0, Grudge::LeftForDead, &mut d).unwrap(); let first = f.all[i].clone();
        assert!(first.level == 1 && first.traits.count_ones() == 1 && first.health() > 1.9); let men = [(1u32, 0i32), (2, 0), (3, 4)];
        let mut t = 0.0; while f.here.is_none() { f.appear(&men, false, 0.125, &mut d); t += 0.125; assert!(t < 4000.0); } assert!(t > REST * 0.5 - 1.0);
        let (who, i) = f.here.unwrap(); assert!(who == 1 || who == 2); assert_eq!(f.of(who).unwrap().name, first.name); assert!(f.of(3).is_none());
        f.wrong(who, 0, Grudge::KilledYou, &mut d); f.gone(false); let n = &f.all[i]; assert!(n.level == 2 && n.won == 1 && n.health() > first.health() && n.title() == "The Man Who Killed You");
        for _ in 0..800 { assert!(f.appear(&men, true, 0.125, &mut d).is_none()); }                            // not at once
        for k in 0..30 { f.wrong(100 + k, 0, Grudge::Humiliated, &mut d); } assert_eq!(f.living(), MOST);
        let names: std::collections::HashSet<_> = f.all.iter().map(|n| n.name.clone()).collect(); assert_eq!(names.len(), f.all.len());
    }
    #[test] fn dead_is_dead_and_all_is_remembered() {
        let mut d = Dice(5); let mut f = Foes::default(); f.wrong(1, 3, Grudge::KilledYou, &mut d); f.all[0].rest = 0.0; while f.here.is_none() { f.appear(&[(9, 3)], true, 1.0, &mut d); } assert_eq!(f.gone(true), Some(0));
        for _ in 0..5000 { assert!(f.appear(&[(9, 3)], true, 1.0, &mut d).is_none()); }
        f.wrong(2, 0, Grudge::MadeToTalk, &mut d); let mut s = Save::default(); f.store(&mut s); let g = Foes::load(&Save::read(&s.text()));
        assert_eq!(g.all.len(), 2); assert!(!g.all[0].alive); assert_eq!((&g.all[1].name, g.all[1].traits, g.all[1].grudge), (&f.all[1].name, f.all[1].traits, Grudge::MadeToTalk));
        assert!(Foes::load(&Save::read("nemesis[] a|b\nnemesis[] X|0|99|4294967295|77|1|1|1|1")).all[0].level == 5);
    }
}

//! Fame: how well Panau knows Rico, and for what. It only ever grows, and the world answers to it: a known man is
//! recognised sooner and hunted longer, but men also give up to him sooner. What he is known for matters too: a ghost
//! makes them watchful, a butcher makes them put on armour.
use crate::events::Event;

pub const RANKS: [(&str, f32); 8] = [("Nobody", 0.0), ("Rumour", 120.0), ("Troublemaker", 350.0), ("Wanted", 800.0), ("Feared", 1600.0), ("Notorious", 2800.0), ("Infamous", 4500.0), ("Legend", 7000.0)];

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Fame { pub points: f32, pub quiet: f32, pub loud: f32 }
impl Fame {
    pub fn rank(&self) -> usize { RANKS.iter().rposition(|r| self.points >= r.1).unwrap_or(0) }
    pub fn title(&self) -> &'static str { RANKS[self.rank()].0 }
    /// 0-1 of the way to the next rank.
    pub fn progress(&self) -> f32 { let r = self.rank(); if r + 1 == RANKS.len() { 1.0 } else { (self.points - RANKS[r].1) / (RANKS[r + 1].1 - RANKS[r].1) } }
    /// 0 = only loud, 1 = only quiet, 0.5 = both or nothing yet.
    pub fn style(&self) -> f32 { let all = self.quiet + self.loud; if all < 1.0 { 0.5 } else { self.quiet / all } }
    pub fn known_as(&self) -> &'static str { let s = self.style(); if self.quiet + self.loud < 20.0 { "unknown" } else if s > 0.7 { "a ghost" } else if s < 0.3 { "a butcher" } else { "a soldier" } }

    /// How much faster guards recognise him.
    pub fn recognised(&self) -> f32 { 1.0 + 0.06 * self.rank() as f32 + 0.05 * self.rank() as f32 * (self.style() - 0.5).max(0.0) * 2.0 }
    /// How much longer they look for him.
    pub fn hunted(&self) -> f32 { 1.0 + 0.08 * self.rank() as f32 }
    /// How much more an enemy soldier can take: armour against a man who comes in shooting.
    pub fn armour(&self) -> f32 { 1.0 + 0.05 * self.rank() as f32 * (0.5 - self.style()).max(0.0) * 2.0 }
    /// 0-1: how likely a man with a gun at his back gives up, or talks.
    pub fn fear(&self) -> f32 { (0.45 + 0.06 * self.rank() as f32).min(0.9) }

    /// Returns true when a new rank is reached.
    pub fn hear(&mut self, e: &Event) -> bool {
        let before = self.rank();
        let (p, quiet, loud) = match *e {
            Event::KnockedOut { quiet, .. } => (3.0, if quiet { 2.0 } else { 0.5 }, 0.0),
            Event::Killed { quiet: true, .. } => (3.0, 1.0, 0.5), Event::Killed { quiet: false, .. } => (2.0, 0.0, 1.0),
            Event::Surrendered { .. } => (3.0, 1.0, 0.0), Event::Talked { told: true, .. } => (5.0, 1.0, 0.0), Event::Extracted { .. } => (6.0, 1.0, 0.0),
            Event::Spotted => (0.0, 0.0, 2.0), Event::Escaped => (12.0, 0.0, 0.0), Event::BaseTaken { .. } => (100.0, 0.0, 0.0), Event::Cargo { .. } => (15.0, 0.0, 0.0),
            Event::NemesisBeaten { rank } => (40.0 + 20.0 * rank as f32, 0.0, 0.0), Event::Rush => (5.0, 0.0, 1.0), Event::Papers => (20.0, 1.0, 0.0), Event::Raid { held: true } => (60.0, 0.0, 1.0), _ => (0.0, 0.0, 0.0),
        };
        self.points += p;
        // what he did lately counts most
        if quiet + loud > 0.0 { self.quiet = self.quiet * 0.99 + quiet; self.loud = self.loud * 0.99 + loud; }
        self.rank() > before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn grows_and_changes_the_game() {
        let mut f = Fame::default(); assert_eq!((f.rank(), f.recognised(), f.armour(), f.hunted()), (0, 1.0, 1.0, 1.0)); let mut ups = 0; let mut last = (0, 0.0);
        for i in 0..3000 { if f.hear(&if i % 40 == 0 { Event::BaseTaken { place: i } } else { Event::Killed { who: i, faction: 0, quiet: false } }) { ups += 1; } assert!(f.rank() >= last.0 && f.points >= last.1); last = (f.rank(), f.points); assert!((0.0..=1.0).contains(&f.progress())); }
        assert_eq!(ups, 7); assert_eq!(f.title(), "Legend"); assert_eq!(f.known_as(), "a butcher"); assert!(f.armour() > 1.3 && f.armour() <= 1.36 && f.fear() < 0.9);
        for i in 0..400 { f.hear(&Event::KnockedOut { who: i, faction: 0, quiet: true }); } assert_eq!(f.known_as(), "a ghost"); assert_eq!(f.armour(), 1.0); assert!(f.recognised() > 1.7);
    }
    #[test] fn a_night_of_play() { let mut f = Fame::default(); for i in 0..25 { f.hear(&Event::KnockedOut { who: i, faction: 0, quiet: true }); } f.hear(&Event::BaseTaken { place: 1 }); assert_eq!(f.title(), "Rumour"); }
}

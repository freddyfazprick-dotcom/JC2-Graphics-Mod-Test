//! Adrenaline burst: close to death there is a chance that Rico gets a second wind. For 30 to 60 seconds he shrugs off
//! most of what hits him and hits twice as hard.
use crate::dice::Dice;

pub const LOW: f32 = 0.25;              // of full health
const CHANCE: f32 = 0.35;
const REST: f32 = 120.0;                // seconds until it can happen again
const KEPT: f32 = 0.15;                 // of the damage that still counts

#[derive(Clone, Copy, Default, Debug)]
pub struct Rush { pub left: f32, pub whole: f32, rest: f32, low: bool, seen: f32 }
impl Rush {
    pub fn active(&self) -> bool { self.left > 0.0 }
    /// Returns the health to write, and whether it has just begun. One throw of the dice each time he drops below LOW.
    pub fn step(&mut self, health: f32, full: f32, more: f32, dt: f32, dice: &mut Dice) -> (Option<f32>, bool) {
        if !(full > 0.0) || health <= 0.0 { *self = Rush { rest: REST, ..Rush::default() }; return (None, false); }
        let was = if self.seen > 0.0 { self.seen } else { health }; self.seen = health;
        if self.active() {
            self.left = (self.left - dt).max(0.0);
            if health < was { self.seen = health + (was - health) * (1.0 - KEPT); return (Some(self.seen), false); }
            return (None, false);
        }
        self.rest = (self.rest - dt).max(0.0);
        let low = health < full * LOW; let fell = low && !self.low; self.low = low;
        if fell && self.rest <= 0.0 && dice.chance(CHANCE + more) { return (Some(self.start(health, full, dice)), true); }
        (None, false)
    }
    /// Begins it now; returns his new health.
    pub fn start(&mut self, health: f32, full: f32, dice: &mut Dice) -> f32 {
        let whole = dice.range(30.0, 60.0); let up = health.max(full * 0.5);
        *self = Rush { left: whole, whole, rest: REST, low: false, seen: up }; up
    }
}
/// What an enemy who has just lost `was - now` is left with, so that the hit counted twice. The last point of health is
/// left to the game: its own next hit kills him, with everything the game does at a death.
pub fn doubled(was: f32, now: f32) -> Option<f32> { (now > 1.0 && was > now + 0.01).then(|| (now - (was - now)).max(1.0)) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_chance_each_time_not_each_frame() {
        let mut d = Dice(7); let n = 4000; let mut hits = 0;
        for _ in 0..n { let mut r = Rush::default(); for _ in 0..50 { if r.step(100.0, 100.0, 0.0, 0.02, &mut d).1 { panic!() } } for _ in 0..200 { if r.step(20.0, 100.0, 0.0, 0.02, &mut d).1 { hits += 1; break; } } }
        let p = hits as f32 / n as f32; assert!((p - CHANCE).abs() < 0.03, "{p}");
    }
    #[test] fn lasts_and_protects() {
        let mut d = Dice(3); let mut r = Rush::default(); let mut h = r.start(12.0, 100.0, &mut d); assert_eq!(h, 50.0); assert!((30.0..=60.0).contains(&r.whole));
        h -= 40.0; h = r.step(h, 100.0, 0.0, 0.016, &mut d).0.unwrap(); assert!((h - 44.0).abs() < 0.01, "{h}"); assert_eq!(r.step(h, 100.0, 0.0, 0.016, &mut d).0, None);
        let mut t = 0.0; while r.active() { r.step(h, 100.0, 0.0, 0.1, &mut d); t += 0.1; } assert!((29.0..61.0).contains(&t));
        h -= 40.0; assert_eq!(r.step(h, 100.0, 1.0, 0.1, &mut d), (None, false), "it needs a rest"); r.step(0.0, 100.0, 1.0, 0.1, &mut d); assert!(!r.active());
    }
    #[test] fn twice_as_hard() { assert_eq!(doubled(100.0, 80.0), Some(60.0)); assert_eq!(doubled(100.0, 30.0), Some(1.0)); assert_eq!(doubled(100.0, 0.0), None); assert_eq!(doubled(80.0, 80.0), None); assert_eq!(doubled(80.0, 90.0), None); }
}

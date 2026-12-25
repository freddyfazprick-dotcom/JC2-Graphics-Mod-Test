//! Stealth: the rules, without touching the game (mods/police.rs applies them; this can be tested alone).
//!
//! In JC2 a guard who has you in his range and field of view attacks after at most a second, at any distance, standing or
//! crouched, day or night. Here each man has to notice you first: how fast depends on how far you are, how well you can
//! be seen and how much noise you make. Until then his eyes and ears are held shut; then the game's own test decides,
//! which also knows about walls.
use crate::tactics::{flat, hearing, sight, sub, Phase, V3};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum Stance { #[default] Stand = 0, Crouch = 1, Cover = 2, Swim = 3, Dive = 4, Air = 5, Ride = 6, Prone = 7, Hang = 8 }

/// The player, as others see and hear him.
#[derive(Clone, Copy, Default, Debug)]
pub struct You {
    pub stance: Stance, pub speed: f32,
    pub shot: bool,                     // fired within the last two seconds
    pub dark: f32, pub lit: f32,        // the night, and how much of it the lamps nearby take away (both 0-1)
    pub disguised: bool,
    pub plain: bool,                    // in plain sight: upright, unhurried, empty hands, nowhere he should not be
    pub hush: f32,                      // the gun is silenced: metres its shots carry (0 = it is not)
    pub leaves: f32,                    // how much of him is inside a bush, 0-1
    pub soft: f32, pub camo: f32,       // what his boots and his clothes take away, 0-1
    pub rain: f32,                      // it drowns steps and blurs what is far away, 0-1
}
impl You {
    fn night(&self) -> f32 { self.dark * (1.0 - self.lit.clamp(0.0, 1.0)) }
    /// How far off you can be made out, against someone standing upright in the open.
    pub fn visibility(&self) -> f32 {
        let base = match self.stance { Stance::Stand => 1.0, Stance::Crouch => 0.62, Stance::Cover => 0.35, Stance::Swim => 0.40, Stance::Dive => 0.04, Stance::Prone => 0.30, Stance::Air => 1.10, Stance::Hang => 0.80, Stance::Ride => 1.40 };
        let moving = match self.stance {
            Stance::Stand | Stance::Crouch | Stance::Prone if self.speed < 2.0 => 0.80 + 0.10 * self.speed.max(0.0),
            Stance::Stand | Stance::Crouch => 1.0 + 0.0625 * (self.speed - 2.0).min(4.0),
            _ => 1.0,
        };
        // a bush hides who keeps low and still in it; pushing through shakes it, and a muzzle flash shows where he is
        let low = match self.stance { Stance::Prone => 0.93, Stance::Crouch => 0.86, Stance::Cover => 0.60, Stance::Stand => 0.60, _ => 0.0 };
        let still = 1.0 - ((self.speed - 1.0) / 4.0).clamp(0.0, 0.75); let dark = if self.shot { if self.hush > 0.0 { 0.7 } else { 0.25 } } else { 1.0 };
        base * moving * (1.0 - self.leaves.clamp(0.0, 1.0) * low * still * dark) * (1.0 - if self.stance == Stance::Ride { 0.0 } else { self.camo.clamp(0.0, 0.5) })
    }
    /// How far your steps carry, in metres. Shots and engines go by what the man himself counts as loud (`loud`).
    pub fn noise(&self, loud: f32) -> f32 {
        let s = self.speed.max(0.0);
        let own = match self.stance {
            _ if s < 0.3 && self.stance != Stance::Ride => 0.0,
            Stance::Stand if s < 2.2 => 3.0,
            Stance::Stand => (3.0 + (s - 2.2) * 2.4).min(15.0),
            Stance::Crouch => (0.9 * s).min(6.0), Stance::Prone => (0.7 * s).min(2.0), Stance::Cover => 1.0, Stance::Hang => 2.0, Stance::Swim => 3.0, Stance::Dive | Stance::Air => 0.0,
            Stance::Ride => loud * if s > 1.0 { 0.6 } else { 0.3 },
        };
        let own = if self.stance == Stance::Ride { own } else { own * (1.0 - self.soft.clamp(0.0, 0.8)) + if self.leaves > 0.3 && s > 1.2 { 1.5 } else { 0.0 } };
        if self.shot { own.max(if self.hush > 0.0 { self.hush.min(loud * 0.5) } else { loud }) } else { own }
    }
    /// For the display: 0 = invisible, 1 = standing upright in daylight.
    pub fn shown(&self, phase: Phase) -> f32 { (self.visibility() * sight(phase, self.night(), self.disguised) / sight(phase, 0.0, false)).clamp(0.0, 1.0) }
}

/// One man, and where you are from him. `ahead`: 1 = he looks straight at you, -1 = you are behind him.
/// `wall`: something solid is between you; `leaves`: how much of the way goes through plants (0-1).
#[derive(Clone, Copy, Debug, Default)]
pub struct View { pub dist: f32, pub rise: f32, pub ahead: f32, pub range: f32, pub loud: f32, pub edge: f32, pub tall: f32, pub wall: bool, pub leaves: f32 }

/// How far this man makes you out right now.
pub fn reach(you: &You, v: &View, phase: Phase) -> f32 { v.range.clamp(20.0, 220.0) * sight(phase, you.night(), you.disguised) * you.visibility() * (1.0 - 0.7 * v.leaves.clamp(0.0, 1.0)) * (1.0 - 0.2 * you.rain) }

/// In plain sight nobody looks twice at a man who keeps this far away (metres).
pub const BLEND: f32 = 12.0;

/// How fast he notices you (per second), and how sure he can become of it (1 = he acts).
pub fn rate(you: &You, v: &View, phase: Phase) -> (f32, f32) {
    let alert = match phase { Phase::Calm => 1.0, Phase::Hot => 1.8, Phase::Search | Phase::Pursuit => 3.0 };
    let (mut r, mut sure) = (0.0f32, 0.0f32);
    let far = v.dist / reach(you, v, phase);
    if !v.wall && far < 1.0 && v.rise.abs() < v.tall && v.ahead > v.edge {
        let middle = ((v.ahead - v.edge) / (1.0 - v.edge).max(0.05)).clamp(0.0, 1.0);       // the corner of the eye is slower
        r = (0.3 + 0.7 * middle) / (0.3 + 3.7 * far * far.sqrt()); sure = 1.0;
        if you.plain && phase != Phase::Pursuit { let near = v.dist < BLEND; r *= if near { 0.5 } else { 0.12 }; if !near { sure = 0.6; } }        // one of many, until you come close
    }
    let ear = you.noise(v.loud) * hearing(phase) * (1.0 - 0.45 * you.rain) * if v.wall { 0.8 } else { 1.0 };
    if v.dist < ear {
        let bang = you.shot && you.hush <= 0.0; let loud = bang || you.stance == Stance::Ride;     // steps and a silenced shot make him turn his head, a bang tells him everything
        r += (1.0 - v.dist / ear) * if bang { 5.0 } else if you.shot { 2.5 } else { 1.5 } + if bang { 1.0 } else { 0.0 };
        sure = sure.max(if loud { 1.0 } else { 0.75 });
    }
    (r * alert, sure)
}

/// At the edge of a restricted area. Someone who strolls up to the gate with empty hands is sent away, not shot: first
/// they watch him, then they tell him to turn round, then they tell him once more. Going on, running, sneaking or
/// drawing a weapon ends it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Warning { #[default] None, Watched, Told, Last, Over }
#[derive(Clone, Copy, Default, Debug)]
pub struct Gate { pub stage: Warning, pub left: f32, from: V3, away: f32 }
const DEEP: f32 = 45.0;                 // metres from where you came in
impl Gate {
    /// `nearest`: the closest guard who can see you there; `known`: how famous you are (0-7).
    pub fn step(&mut self, zone: bool, phase: Phase, armed: bool, you: &You, pos: V3, nearest: f32, known: u32, dt: f32) -> Warning {
        if !zone {
            self.away += dt; if self.away > 15.0 || matches!(self.stage, Warning::Watched) { *self = Gate::default(); }
            return Warning::None;
        }
        let fresh = self.stage == Warning::None; self.away = 0.0;
        if fresh { self.from = pos; self.stage = Warning::Watched; self.left = 0.0; }
        let d = sub(pos, self.from); let ok = phase == Phase::Calm && !armed && !you.shot && known < 5 && you.stance == Stance::Stand && you.speed < 3.6 && flat(d) < DEEP;
        if !ok { self.stage = Warning::Over; }
        let pace = 1.0 + 0.2 * known as f32 + if nearest < 6.0 { 1.0 } else { 0.0 };
        match self.stage {
            Warning::Watched if nearest < 25.0 => { self.stage = Warning::Told; self.left = 9.0; }
            Warning::Told | Warning::Last => { if nearest < 40.0 { self.left -= dt * pace; } if self.left <= 0.0 { if self.stage == Warning::Told { self.stage = Warning::Last; self.left = 6.0; } else { self.stage = Warning::Over; } } }
            _ => {}
        }
        self.stage
    }
    /// They only watch and talk while this holds.
    pub fn holds(&self) -> bool { matches!(self.stage, Warning::Watched | Warning::Told | Warning::Last) }
}

const LOOK: f32 = 1.1;                  // with open eyes and nothing seen for this long, something is in the way
const DOUBT: f32 = 0.6;                 // he is this sure again after that
const HOLD: f32 = 1.2;                  // seconds before he starts to forget

/// What one man has noticed so far.
#[derive(Clone, Copy, Default, Debug)]
pub struct Notice { pub level: f32, hold: f32, open: f32, wait: f32, pub blocked: bool }
impl Notice {
    /// Returns true while the game may look for itself.
    pub fn step(&mut self, (rate, sure): (f32, f32), phase: Phase, dt: f32) -> bool {
        self.wait -= dt;
        if self.open > 0.0 {
            self.open += dt;
            if self.open < LOOK { return true; }
            *self = Notice { level: DOUBT, hold: HOLD, open: 0.0, wait: 1.4, blocked: true };
            return false;
        }
        if rate > 0.0 {
            let most = if self.wait > 0.0 { sure.min(DOUBT) } else { sure };
            if self.level < most { self.level = (self.level + rate * dt).min(most); }
            self.hold = HOLD;
            if self.level >= 1.0 { self.open = 1e-3; return true; }
        } else if self.hold > 0.0 { self.hold -= dt; } else {
            self.level = (self.level - dt * if phase == Phase::Calm { 0.30 } else { 0.15 }).max(0.0);
            if self.level < 0.2 { self.blocked = false; }
        }
        false
    }
    /// The game says he sees you, or he already knows about you.
    pub fn knows(&mut self) { *self = Notice { level: 0.9, hold: HOLD, ..Notice::default() }; }
    /// For the display. A man behind a wall only shows faintly.
    pub fn shown(&self) -> f32 { self.level * if self.blocked { 0.4 } else { 1.0 } }
}

/// The moment you are spotted: time runs slowly, so that you can still do something about it.
/// Others write the game's time scale too (the game over, cutscenes), so it starts only from 1 and lets go at once when
/// the value is no longer the one written here.
#[derive(Clone, Copy, Default, Debug)]
pub struct Reflex { pub left: f32, rest: f32, wrote: Option<f32> }
pub const REFLEX: f32 = 2.2;
const SLOW: f32 = 0.28;
const EASE: f32 = 0.45;
impl Reflex {
    /// `now`: the game's time scale; `dt`: real seconds. Returns what to write.
    pub fn step(&mut self, start: bool, now: f32, dt: f32) -> Option<f32> {
        if let Some(w) = self.wrote {
            if now != w { self.wrote = None; self.left = 0.0; return None; }
            self.left = (self.left - dt).max(0.0);
            let t = (self.left / EASE).min(1.0);
            let v = if t > 0.0 { (1.0 - (1.0 - SLOW) * t * t * (3.0 - 2.0 * t)).clamp(SLOW, 1.0) } else { 1.0 };
            self.wrote = (self.left > 0.0).then_some(v);
            return Some(v);
        }
        self.rest -= dt;
        if !start || self.rest > 0.0 || now != 1.0 { return None; }
        *self = Reflex { left: REFLEX, rest: 12.0, wrote: Some(SLOW) };
        Some(SLOW)
    }
    /// Back to normal, smoothly.
    pub fn stop(&mut self) { self.left = self.left.min(EASE); }
    pub fn active(&self) -> bool { self.wrote.is_some() }
}

/// How much light lamps throw on you, 0-1. Each: distance, range, brightness.
pub fn lit(lamps: impl Iterator<Item = (f32, f32, f32)>) -> f32 {
    let e: f32 = lamps.filter(|l| l.0 < l.1 && l.2 > 0.0).map(|(d, r, b)| { let k = 1.0 - (d / r) * (d / r); b * k * k }).sum();
    1.0 - (-1.5 * e).exp()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn man(dist: f32) -> View { View { dist, rise: 0.0, ahead: 1.0, range: 150.0, loud: 60.0, edge: 0.3, tall: 50.0, ..View::default() } }
    fn you(stance: Stance, speed: f32) -> You { You { stance, speed, ..You::default() } }
    /// Seconds until he is sure, or None within a minute.
    fn time(y: &You, v: &View, phase: Phase) -> Option<f32> {
        let mut n = Notice::default(); let mut t = 0.0;
        while t < 60.0 { t += 0.125; if n.step(rate(y, v, phase), phase, 0.125) { return Some(t); } } None
    }

    #[test] fn a_crouched_man_far_away_takes_longest() {
        let t = |s, v, d| time(&you(s, v), &man(d), Phase::Calm).unwrap_or(99.0);
        assert!(t(Stance::Stand, 5.0, 4.0) < 0.6); assert!(t(Stance::Stand, 5.0, 30.0) < 1.3);
        for d in [5.0, 15.0, 30.0, 45.0, 60.0] {
            let v = [t(Stance::Cover, 0.0, d), t(Stance::Crouch, 0.0, d), t(Stance::Crouch, 2.0, d), t(Stance::Stand, 1.5, d), t(Stance::Stand, 6.0, d)];
            assert!(v.windows(2).all(|w| w[0] >= w[1]), "{d} m: {v:?}");
        }
        assert!(t(Stance::Crouch, 0.0, 60.0) > 60.0); assert!(t(Stance::Stand, 6.0, 60.0) < 3.5); assert!(t(Stance::Dive, 0.0, 6.0) > 60.0);
    }
    #[test] fn the_night_hides_you_and_a_lamp_does_not_let_it() {
        let mut y = you(Stance::Crouch, 1.0); let d = time(&y, &man(40.0), Phase::Calm).unwrap();
        y.dark = 1.0; assert_eq!(time(&y, &man(40.0), Phase::Calm), None); y.lit = 1.0; assert_eq!(time(&y, &man(40.0), Phase::Calm), Some(d));
        assert!(y.shown(Phase::Calm) < 0.7); y.lit = 0.0; assert!(y.shown(Phase::Calm) < 0.4); assert_eq!(you(Stance::Stand, 6.0).shown(Phase::Calm), 1.0);
        assert!(lit([(3.0, 10.0, 2.0)].into_iter()) > 0.8); assert_eq!(lit([(30.0, 10.0, 2.0)].into_iter()), 0.0);
    }
    #[test] fn prone_and_plain_sight() {
        let t = |y: &You, d, p| time(y, &man(d), p).unwrap_or(99.0);
        for d in [5.0, 15.0, 30.0] { assert!(t(&you(Stance::Prone, 0.5), d, Phase::Calm) >= t(&you(Stance::Crouch, 0.5), d, Phase::Calm)); } assert!(you(Stance::Prone, 1.0).noise(60.0) < you(Stance::Crouch, 1.0).noise(60.0));
        let plain = You { plain: true, ..you(Stance::Stand, 1.5) }; assert!(t(&plain, 25.0, Phase::Search) > 59.0); assert!(t(&you(Stance::Stand, 1.5), 25.0, Phase::Search) < 2.0); assert!(t(&plain, 4.0, Phase::Search) < 3.0); assert!(t(&plain, 25.0, Phase::Pursuit) < 2.0);
    }
    #[test] fn the_gate() {
        let walk = you(Stance::Stand, 1.5); let go = |g: &mut Gate, y: &You, armed, near, secs: f32| { let mut w = Warning::None; for _ in 0..(secs * 8.0) as i32 { w = g.step(true, Phase::Calm, armed, y, [0.0; 3], near, 0, 0.125); } w };
        let mut g = Gate::default(); assert_eq!(go(&mut g, &walk, false, 60.0, 20.0), Warning::Watched); assert_eq!(go(&mut g, &walk, false, 20.0, 1.0), Warning::Told); assert_eq!(go(&mut g, &walk, false, 20.0, 9.0), Warning::Last); assert!(g.holds()); assert_eq!(go(&mut g, &walk, false, 20.0, 7.0), Warning::Over); assert!(!g.holds());
        assert_eq!(go(&mut g, &walk, false, 20.0, 1.0), Warning::Over, "no second chance inside"); for _ in 0..130 { g.step(false, Phase::Calm, false, &walk, [0.0; 3], 20.0, 0, 0.125); } assert_eq!(go(&mut g, &walk, false, 20.0, 1.0), Warning::Told, "but another day");
        for (y, armed) in [(walk, true), (you(Stance::Stand, 5.0), false), (you(Stance::Crouch, 1.0), false), (You { shot: true, ..walk }, false)] { let mut g = Gate::default(); assert_eq!(go(&mut g, &y, armed, 20.0, 0.5), Warning::Over); }
        let mut g = Gate::default(); g.step(true, Phase::Calm, false, &walk, [0.0; 3], 20.0, 0, 0.1); assert_eq!(g.step(true, Phase::Calm, false, &walk, [50.0, 0.0, 0.0], 20.0, 0, 0.1), Warning::Over); let mut g = Gate::default(); assert_eq!(g.step(true, Phase::Calm, false, &walk, [0.0; 3], 20.0, 6, 0.1), Warning::Over, "everyone knows a legend");
    }
    #[test] fn behind_his_back() {
        let back = View { ahead: -1.0, ..man(4.0) };
        assert_eq!(time(&you(Stance::Crouch, 2.0), &back, Phase::Calm), None);               // sneaking up works
        assert_eq!(rate(&you(Stance::Crouch, 2.0), &back, Phase::Calm).0, 0.0);
        let (r, sure) = rate(&you(Stance::Stand, 6.0), &back, Phase::Calm); assert!(r > 0.5 && sure < 1.0);          // running does not
        assert_eq!(rate(&you(Stance::Stand, 0.0), &back, Phase::Calm).0, 0.0);
        assert!(time(&You { shot: true, ..back_you() }, &View { ahead: -1.0, ..man(40.0) }, Phase::Calm).unwrap() < 1.0);
        assert_eq!(time(&You { shot: true, ..back_you() }, &View { ahead: -1.0, ..man(70.0) }, Phase::Calm), None);  // too far to hear
    }
    fn back_you() -> You { you(Stance::Crouch, 0.0) }
    #[test] fn alert_men_are_quicker() {
        let t = |p| time(&you(Stance::Crouch, 1.0), &man(35.0), p).unwrap(); let v = [t(Phase::Calm), t(Phase::Hot), t(Phase::Search)];
        assert!(v[0] > v[1] && v[1] > v[2] && v[2] < 1.0, "{v:?}");
    }
    #[test] fn a_wall_costs_him_time_and_he_forgets() {
        let mut n = Notice::default(); let r = rate(&you(Stance::Stand, 5.0), &man(10.0), Phase::Calm); let mut open = 0; let mut looks = 0;
        for _ in 0..160 { let was = n.open > 0.0; if n.step(r, Phase::Calm, 0.125) { open += 1; if !was { looks += 1; } } }       // 20 s in front of a wall
        assert!((4..=9).contains(&looks), "{looks}"); assert!(open < 80, "{open}"); assert!(n.blocked && n.shown() < 0.5);
        for _ in 0..80 { assert!(!n.step((0.0, 0.0), Phase::Calm, 0.125) || n.open > 0.0); } assert_eq!(n.level, 0.0); assert!(!n.blocked);
        n.knows(); assert!(!n.step((0.0, 0.0), Phase::Calm, 0.125));
    }
    #[test] fn a_bush_a_wall_and_a_silencer() {
        let see = |y: &You, v: &View| rate(y, v, Phase::Calm).0; let low = you(Stance::Crouch, 0.0); let bush = You { leaves: 0.95, ..low };
        assert!(reach(&bush, &man(30.0), Phase::Calm) < 0.25 * reach(&low, &man(30.0), Phase::Calm)); assert_eq!(see(&bush, &man(25.0)), 0.0); assert!(see(&bush, &man(4.0)) > 0.0, "not when he stands in front of it");
        assert!(bush.visibility() < You { speed: 3.0, ..bush }.visibility() * 0.6, "a shaking bush"); assert!(You { shot: true, ..bush }.visibility() > 3.0 * bush.visibility());
        assert_eq!(see(&you(Stance::Stand, 0.0), &View { wall: true, ..man(10.0) }), 0.0); assert!(see(&you(Stance::Stand, 5.0), &View { wall: true, ..man(5.0) }) > 0.0, "but he hears him"); assert!(see(&low, &View { leaves: 0.8, ..man(40.0) }) < 0.6 * see(&low, &man(40.0)));
        let shot = You { shot: true, hush: 12.0, ..low }; let back = View { ahead: -1.0, ..man(30.0) }; assert_eq!(rate(&shot, &back, Phase::Calm), (0.0, 0.0)); assert!(rate(&You { hush: 0.0, ..shot }, &back, Phase::Calm).0 > 1.0);
        let near = rate(&shot, &View { ahead: -1.0, ..man(8.0) }, Phase::Calm); assert!(near.0 > 0.5 && near.1 < 1.0, "he turns round, no more: {near:?}");
        let run = you(Stance::Stand, 4.0); assert!(You { soft: 0.4, ..run }.noise(60.0) < 0.7 * run.noise(60.0)); assert_eq!(rate(&You { rain: 1.0, ..run }, &View { ahead: -1.0, ..man(5.0) }, Phase::Calm).0, 0.0);
    }
    #[test] fn slow_motion_ends_and_never_fights_the_game() {
        let mut r = Reflex::default(); let mut now = 1.0f32; assert_eq!(r.step(false, now, 0.016), None);
        now = r.step(true, now, 0.016).unwrap(); assert_eq!(now, SLOW); let mut n = 0; let mut last = now;
        while r.active() { now = r.step(false, now, 1.0 / 60.0).unwrap(); assert!(now >= last && now <= 1.0); last = now; n += 1; assert!(n < 200); }
        assert_eq!(now, 1.0); assert!((n as f32 / 60.0 - REFLEX).abs() < 0.1); assert_eq!(r.step(true, now, 0.016), None, "it needs a rest");
        let mut r = Reflex::default(); r.step(true, 1.0, 0.016); assert_eq!(r.step(false, 0.1, 0.016), None); assert!(!r.active()); assert_eq!(r.step(true, 0.1, 99.0), None);   // the game over took it
        let mut r = Reflex::default(); let mut now = r.step(true, 1.0, 0.016).unwrap(); r.stop(); n = 0; while r.active() { now = r.step(false, now, 1.0 / 60.0).unwrap(); n += 1; } assert!(n < 30); assert_eq!(now, 1.0);
        let mut r = Reflex::default(); let now = r.step(true, 1.0, 0.016).unwrap(); assert_eq!(r.step(false, now, 5.0), Some(1.0)); assert!(!r.active());      // one long frame
    }
}

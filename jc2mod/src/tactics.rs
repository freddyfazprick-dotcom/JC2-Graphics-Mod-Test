//! Police tactics: the decisions, without touching the game (mods/police.rs reads and writes; this can be tested alone).
//!
//! JC2's own police cheat when they lose you: every man picks a random spot 4-20 m from where you REALLY are. Here they
//! work from what they know: where they last saw you, which way you were moving and how long ago that was. The searchers
//! split the area into sectors, the area grows with time, and in a fight half of a team holds the range while the other
//! half closes in.
pub type V3 = [f32; 3];

pub fn sub(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
pub fn dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn flat(a: V3) -> f32 { (a[0] * a[0] + a[2] * a[2]).sqrt() }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum Phase { #[default] Calm = 0, Pursuit = 1, Search = 2, Hot = 3 }

pub const HOT_SECONDS: f32 = 90.0;      // how long the police stay alert after they lost you
const HOT_KEEP: f32 = 0.7;              // seen again meanwhile: this much of the old heat is back at once
const NOTICE_KEEP: f32 = 0.5;           // a sighting counts for this long (it is sampled once per frame)
const LEAD: f32 = 6.0;                  // seconds they extrapolate your last movement
const STRIDE: f32 = 45.0;               // the longest leg of a searcher's walk

/// What the police know, updated every frame.
#[derive(Clone, Copy, Default, Debug)]
pub struct Known {
    pub phase: Phase, pub stars: u32,
    pub last: V3, pub vel: V3,          // where they last saw you, and how you were moving
    pub since: f32,                     // seconds since then
    pub hot: f32,                       // seconds left of the hot area
    pub radius: f32,                    // of the area they watch, round `last`
    pub peak: f32,                      // the most heat of this chase
    pub ride: usize,                    // the vehicle they saw you in (0 = on foot)
    pub disguised: bool,                // you are in another vehicle than the one they are looking for
}

/// The game's side of one frame.
#[derive(Clone, Copy, Default, Debug)]
pub struct Now { pub state: u32, pub amount: f32, pub full: f32, pub seen: bool, pub pos: V3, pub ride: usize }

/// The game's heat level, 0-5: it keeps only the amount, a fifth of the full one for each level (the story caps it at 20, 40 ... 100).
pub fn level(amount: f32, full: f32) -> u32 { if full > 0.0 && amount > 0.0 { ((amount / full * 5.0 - 0.01).ceil() as u32).clamp(1, 5) } else { 0 } }
/// One star per level while they are after you, and a sixth at the very top.
pub fn stars(amount: f32, full: f32) -> u32 { level(amount, full).max(1) + (full > 0.0 && amount >= full * 0.98) as u32 }

/// How far you can have got: the search widens from the last known position, further for more stars or a vehicle.
pub fn search_radius(k: &Known) -> f32 {
    let (start, speed, most) = if k.ride != 0 { (35.0, 7.0, 220.0) } else { (14.0, 1.8, 60.0 + 22.0 * k.stars as f32) };
    (start + speed * k.since).min(most)
}

/// Returns the heat to restore, when they find you again inside a hot area.
pub fn update(k: &mut Known, n: &Now, dt: f32) -> Option<f32> {
    let was = k.phase; let mut restore = None;
    // They know where you are while someone sees you. The first moments of a pursuit count too: something started it.
    if n.state == 3 && (n.seen || was != Phase::Pursuit) {
        if was == Phase::Pursuit && k.since < NOTICE_KEEP && dt > 0.0 {
            let v = sub(n.pos, k.last); let s = dt + k.since;
            for i in 0..3 { let now = (v[i] / s).clamp(-60.0, 60.0); k.vel[i] += (now - k.vel[i]) * (s * 4.0).min(1.0); }
        } else { k.vel = [0.0; 3]; }
        k.last = n.pos; k.since = 0.0; k.ride = n.ride;
    } else { k.since += dt; }
    match n.state {
        3 => {
            if was == Phase::Hot && k.peak * HOT_KEEP > n.amount { restore = Some(k.peak * HOT_KEEP); }
            if was == Phase::Calm { k.peak = 0.0; }
            k.phase = Phase::Pursuit; k.peak = k.peak.max(n.amount);
            k.stars = stars(restore.unwrap_or(n.amount), n.full); k.hot = 0.0;
        }
        2 => {
            if was == Phase::Calm { k.last = n.pos; k.since = 0.0; k.vel = [0.0; 3]; k.ride = n.ride; k.peak = n.amount; }
            k.phase = Phase::Search; k.stars = stars(n.amount, n.full);
        }
        _ => {
            if matches!(was, Phase::Pursuit | Phase::Search) { k.phase = Phase::Hot; k.hot = HOT_SECONDS; k.radius = search_radius(k).max(90.0 + 30.0 * k.stars as f32); }
            if k.phase == Phase::Hot {
                k.hot -= dt;
                if k.hot <= 0.0 || flat(sub(n.pos, k.last)) > k.radius { *k = Known::default(); }
            }
        }
    }
    if matches!(k.phase, Phase::Pursuit | Phase::Search) { k.radius = search_radius(k); }
    k.disguised = k.phase != Phase::Calm && k.since > NOTICE_KEEP && n.ride != 0 && n.ride != k.ride;
    restore
}

/// How fast the search gives up, against the game's own speed. Hiding inside the search area takes longest; getting out
/// of it, or into a vehicle they do not know, pays off.
pub fn cooling(k: &Known, pos: V3) -> f32 {
    let inside = flat(sub(pos, k.last)) < k.radius;
    let mut f = if inside { 0.6 } else { 1.7 };
    if k.disguised { f *= 1.6; }
    f * (1.15 - 0.09 * k.stars as f32).max(0.5)
}

/// Combat: how long they press on after losing sight, and how far from the last sighting that still holds (game: 20 s, 30 m).
pub fn persistence(stars: u32) -> (f32, f32) { let s = stars.clamp(1, 6) as f32; (11.0 + 3.0 * s, 25.0 + 9.0 * s) }

// ---- what a man can see and hear, against his own settings
/// 1 in the night, 0 by day. `hour`: 0-24.
pub fn darkness(hour: f32) -> f32 {
    let ramp = |a: f32, b: f32| { let t = ((hour - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
    if hour > 12.0 { ramp(18.3, 20.0) } else { 1.0 - ramp(5.0, 6.7) }
}
/// Factor for the distance at which he notices you.
pub fn sight(phase: Phase, dark: f32, disguised: bool) -> f32 {
    let (day, night) = match phase { Phase::Calm => (0.70, 0.40), Phase::Hot => (0.95, 0.60), Phase::Search => (1.05, 0.75), Phase::Pursuit => (1.20, 1.05) };
    (day + (night - day) * dark) * if disguised && phase != Phase::Pursuit { 0.45 } else { 1.0 }
}
pub fn hearing(phase: Phase) -> f32 { match phase { Phase::Calm => 1.0, Phase::Hot => 1.4, Phase::Search => 1.6, Phase::Pursuit => 1.6 } }

// ---- the search
fn spread(i: u32) -> f32 { (i as f32 * 0.618_034).fract() }

/// Where searcher `slot` of `men` goes on his `step`-th leg, from `from`. The first goes where you were heading, the
/// second to where you were last seen; everyone else sweeps his own sector, most of them on the side you ran to.
pub fn search_point(k: &Known, slot: u32, men: u32, step: u32, from: V3) -> V3 {
    let men = men.max(1); let r = k.radius.max(12.0);
    let speed = flat(k.vel); let lead = (speed * LEAD.min(k.since + 2.0)).min(r * 0.7);
    let dir = if speed > 0.8 { k.vel[0].atan2(k.vel[2]) } else { spread(k.last[0].abs() as u32 % 977) * core::f32::consts::TAU };
    let ahead = [k.last[0] + dir.sin() * lead, k.last[1], k.last[2] + dir.cos() * lead];
    let goal = if step == 0 && slot == 0 && speed > 0.8 { ahead } else if step == 0 && slot <= 1 { k.last } else {
        // sectors fan out from the direction of flight: 0, +1, -1, +2, -2 ...
        let width = core::f32::consts::TAU / men.max(3) as f32;
        let side = if slot % 2 == 1 { 1.0 } else { -1.0 } * slot.div_ceil(2) as f32;
        let a = dir + side * width + (spread(step * 3 + slot) - 0.5) * width * 0.9;
        let d = r * (0.30 + 0.65 * spread(step + slot * 5));
        // round a centre that moves towards where you were going
        let c = [k.last[0] + (ahead[0] - k.last[0]) * 0.5, k.last[1], k.last[2] + (ahead[2] - k.last[2]) * 0.5];
        [c[0] + a.sin() * d, k.last[1], c[2] + a.cos() * d]
    };
    // no longer than one leg; the height follows from his own to that of the last sighting (the game then finds the ground)
    let way = sub(goal, from); let len = flat(way);
    if len <= STRIDE { return goal; }
    let t = STRIDE / len; [from[0] + way[0] * t, from[1] + way[1] * t, from[2] + way[2] * t]
}

/// The game computes the spot as `target + 0.8 * (offset * matrix)`. Gives the offset that leads to `goal`, or None if
/// the matrix is not the plain rotation it should be. `m`: 16 floats, rows, translation last.
pub fn offset_for(goal: V3, target: V3, m: &[f32; 16], scale: f32) -> Option<V3> {
    let row = |i: usize| [m[i * 4], m[i * 4 + 1], m[i * 4 + 2]];
    for i in 0..3 { for j in i..3 { if (dot(row(i), row(j)) - (i == j) as u32 as f32).abs() > 0.01 { return None; } } }
    let d = sub(goal, target); let v = [d[0] / scale - m[12], d[1] / scale - m[13], d[2] / scale - m[14]];
    let o = [dot(v, row(0)), dot(v, row(1)), dot(v, row(2))];
    o.iter().all(|x| x.is_finite() && x.abs() < 2000.0).then_some(o)
}

/// A fight: how far a man closes in between his weapon's longest (0) and shortest range (1). Every other man is the
/// support element and holds the distance; with more stars the assault element comes closer.
pub fn close_in(slot: u32, stars: u32) -> f32 {
    if slot % 2 == 0 { 0.05 } else { (0.35 + 0.10 * stars.min(6) as f32 - 0.08 * (slot / 2 % 3) as f32).clamp(0.2, 0.9) }
}

/// Keeps each man's place: the first free number, for as long as he is on the list.
#[derive(Default)]
pub struct Roster { pub men: Vec<(usize, u32, u32)> }                 // who, place, legs walked
impl Roster {
    pub fn keep(&mut self, here: &[usize]) {
        self.men.retain(|m| here.contains(&m.0));
        for &w in here { if !self.men.iter().any(|m| m.0 == w) { let place = (0..).find(|p| !self.men.iter().any(|m| m.1 == *p)).unwrap_or(0); self.men.push((w, place, 0)); } }
    }
    pub fn place(&self, who: usize) -> Option<u32> { self.men.iter().find(|m| m.0 == who).map(|m| m.1) }
    pub fn next_leg(&mut self, who: usize) -> Option<(u32, u32)> { let m = self.men.iter_mut().find(|m| m.0 == who)?; m.2 += 1; Some((m.1, m.2 - 1)) }
    pub fn restart(&mut self) { for m in &mut self.men { m.2 = 0; } }
}

/// A value of the game that is scaled: remembers what it was, and starts again when the game wrote it anew.
#[derive(Clone, Copy, Debug)]
pub struct Scaled { pub own: f32, pub wrote: f32 }
impl Scaled {
    pub fn new(now: f32) -> Self { Scaled { own: now, wrote: now } }
    /// `now`: the value in the game. Returns what to write, if anything changes.
    pub fn set(&mut self, now: f32, f: impl Fn(f32) -> f32) -> Option<f32> {
        if now != self.wrote { self.own = now; }
        let v = f(self.own); self.wrote = v;
        (v != now).then_some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(state: u32, seen: bool, x: f32) -> Now { Now { state, amount: 60.0, full: 100.0, seen, pos: [x, 5.0, 0.0], ride: 0 } }
    fn chase() -> Known { let mut k = Known::default(); for i in 0..60 { update(&mut k, &n(3, true, i as f32 * 0.1), 1.0 / 60.0); } k }

    #[test] fn they_know_only_what_they_saw() {
        let mut k = chase(); assert_eq!((k.phase, k.stars), (Phase::Pursuit, 3)); assert!((k.vel[0] - 6.0).abs() < 0.2, "{:?}", k.vel);
        for _ in 0..60 { update(&mut k, &n(3, false, 80.0), 1.0 / 60.0); }                 // out of sight, still in the combat state
        assert!((k.last[0] - 5.9).abs() < 1e-3); assert!((k.since - 1.0).abs() < 0.02);
        update(&mut k, &n(2, false, 200.0), 0.1); assert_eq!(k.phase, Phase::Search); assert!((k.last[0] - 5.9).abs() < 1e-3);
    }
    #[test] fn stars_follow_the_amount() {
        assert_eq!([0.0, 0.5, 20.0, 20.5, 40.0, 60.0, 79.0, 81.0, 97.0, 100.0].map(|a| (level(a, 100.0), stars(a, 100.0))), [(0, 1), (1, 1), (1, 1), (2, 2), (2, 2), (3, 3), (4, 4), (5, 5), (5, 5), (5, 6)]);
        assert_eq!((level(5.0, 0.0), stars(5.0, 0.0)), (0, 1));
    }
    #[test] fn hot_area_ends_with_time_or_distance_and_brings_the_heat_back() {
        let mut k = chase(); update(&mut k, &n(2, false, 6.0), 0.1);
        let calm = |x| Now { state: 1, amount: 0.0, full: 100.0, seen: false, pos: [x, 5.0, 0.0], ride: 0 };
        update(&mut k, &calm(10.0), 0.1); assert_eq!((k.phase, k.stars), (Phase::Hot, 3)); assert!(k.radius >= 180.0);
        let mut far = k; update(&mut far, &calm(900.0), 0.1); assert_eq!((far.phase, far.stars), (Phase::Calm, 0));
        let mut late = k; update(&mut late, &calm(10.0), 91.0); assert_eq!(late.phase, Phase::Calm);
        let again = Now { amount: 2.0, ..n(3, true, 10.0) };
        assert_eq!(update(&mut k, &again, 0.1), Some(42.0)); assert_eq!(k.phase, Phase::Pursuit);
        assert_eq!(update(&mut k, &again, 0.1), None);                                        // once
        let mut fresh = Known::default(); assert_eq!(update(&mut fresh, &again, 0.1), None);
    }
    #[test] fn another_vehicle_is_a_disguise_until_they_see_it() {
        let mut k = Known::default(); update(&mut k, &Now { ride: 7, ..n(3, true, 0.0) }, 0.1); assert!(!k.disguised);
        update(&mut k, &Now { ride: 9, ..n(2, false, 0.0) }, 1.0); assert!(k.disguised); assert_eq!(k.ride, 7);
        update(&mut k, &Now { ride: 0, ..n(2, false, 0.0) }, 1.0); assert!(!k.disguised);
        update(&mut k, &Now { ride: 9, ..n(3, true, 0.0) }, 1.0); assert!(!k.disguised); assert_eq!(k.ride, 9);
    }
    #[test] fn leaving_the_area_pays_off() {
        let mut k = chase(); update(&mut k, &n(2, false, 6.0), 0.1);
        let (inn, out) = (cooling(&k, [6.0, 5.0, 0.0]), cooling(&k, [600.0, 5.0, 0.0])); assert!(inn < 1.0 && out > 1.2, "{inn} {out}");
        k.disguised = true; assert!(cooling(&k, [600.0, 5.0, 0.0]) > out);
        for s in 1..=6 { k.stars = s; assert!(cooling(&k, k.last) > 0.2); let (t, r) = persistence(s); assert!(t < 30.0 && r < 90.0); }
    }
    #[test] fn searchers_spread_out_inside_the_area() {
        let mut k = chase(); k.phase = Phase::Search; k.since = 20.0; k.radius = search_radius(&k); let from = k.last;
        assert!(flat(sub(search_point(&k, 1, 6, 0, from), k.last)) < 0.01);
        assert!(search_point(&k, 0, 6, 0, from)[0] > k.last[0] + 10.0);                       // the way you ran (+x)
        for men in 1..=12 { for step in 0..30 {
            let p: Vec<V3> = (0..men).map(|s| search_point(&k, s, men, step, from)).collect();
            for a in &p { assert!(a.iter().all(|v| v.is_finite())); let d = flat(sub(*a, k.last)); assert!(d <= k.radius * 1.35 + 0.1 && d <= STRIDE + 0.1, "{d} of {}", k.radius); }
        } }
        // six men on one leg do not walk to the same place
        let p: Vec<V3> = (0..6).map(|s| search_point(&k, s, 6, 4, from)).collect();
        let near = (0..6).flat_map(|i| (0..i).map(move |j| (i, j))).filter(|&(i, j)| flat(sub(p[i], p[j])) < 5.0).count(); assert!(near <= 1, "{p:?}");
        // over time a man visits different places
        let q: Vec<V3> = (1..8).map(|s| search_point(&k, 2, 6, s, from)).collect(); assert!(q.windows(2).all(|w| flat(sub(w[0], w[1])) > 2.0), "{q:?}");
        // a man far away comes in legs, at a height in between
        let far = search_point(&k, 1, 6, 0, [500.0, 45.0, 0.0]); assert!((far[0] - 455.0).abs() < 0.1 && far[1] < 45.0 && far[1] > 40.0);
    }
    #[test] fn offset_undoes_the_games_matrix() {
        let (s, c) = 2.0f32.sin_cos();
        let m = [c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0];
        let (goal, target) = ([120.0, 14.0, -30.0], [90.0, 10.0, 5.0]);
        let o = offset_for(goal, target, &m, 0.8).unwrap();
        for i in 0..3 { let v = o[0] * m[i] + o[1] * m[4 + i] + o[2] * m[8 + i] + m[12 + i]; assert!((target[i] + 0.8 * v - goal[i]).abs() < 1e-3); }   // as 0x4d7dc0 and 0x8539c0 do
        assert!(offset_for(goal, target, &[0.0; 16], 0.8).is_none()); assert!(offset_for([f32::NAN; 3], target, &m, 0.8).is_none());
    }
    #[test] fn senses_follow_the_alarm_and_the_night() {
        for d in [0.0, 0.5, 1.0] { let s = [Phase::Calm, Phase::Hot, Phase::Search, Phase::Pursuit].map(|p| sight(p, d, false)); assert!(s.windows(2).all(|w| w[0] < w[1]), "{s:?}"); }
        assert!(sight(Phase::Calm, 1.0, false) < sight(Phase::Calm, 0.0, false)); assert!(sight(Phase::Search, 0.0, true) < 0.5);
        assert_eq!((darkness(12.0), darkness(0.0), darkness(23.0), darkness(3.0), darkness(9.0)), (0.0, 1.0, 1.0, 1.0, 0.0));
        for h in 0..240 { let d = darkness(h as f32 / 10.0); assert!((0.0..=1.0).contains(&d)); }
    }
    #[test] fn half_of_them_hold_the_range() { for s in 1..=6 { for i in 0..12 { let c = close_in(i, s); assert!((0.0..=0.9).contains(&c)); assert_eq!(i % 2 == 0, c < 0.1); } } }
    #[test] fn places_stay_and_are_reused() {
        let mut r = Roster::default(); r.keep(&[10, 20, 30]); assert_eq!(r.place(30), Some(2)); assert_eq!(r.next_leg(30), Some((2, 0))); assert_eq!(r.next_leg(30), Some((2, 1)));
        r.keep(&[30, 40]); assert_eq!((r.place(30), r.place(40), r.place(10)), (Some(2), Some(0), None)); r.restart(); assert_eq!(r.next_leg(30), Some((2, 0)));
    }
    #[test] fn scaled_values_do_not_pile_up() {
        let mut s = Scaled::new(100.0); let mut now = 100.0;
        for _ in 0..5 { if let Some(v) = s.set(now, |v| v * 1.5) { now = v; } } assert_eq!(now, 150.0);
        if let Some(v) = s.set(now, |v| v) { now = v; } assert_eq!(now, 100.0);
        now = 40.0; assert_eq!(s.set(now, |v| v * 1.5), Some(60.0));                          // the game loaded another value
    }
}

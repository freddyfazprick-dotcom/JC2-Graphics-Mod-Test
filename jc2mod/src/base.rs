//! Mother Base: a conquered place, held for Rico by one of Panau's gangs. Men he extracts work there, its workshops
//! grow with the materials he brings, and it gives him jobs and sends its own teams out.
use crate::dice::Dice;
use crate::events::Event;
use crate::save::{field, Save};

pub const UNITS: [(&str, &str); 5] = [("Combat", "better odds for teams you send out"), ("Workshop", "harder hands: men go down after fewer blows"), ("Support", "faster extraction"),
    ("Intel", "prisoners know more, nearby guards get marked"), ("Medical", "the adrenaline burst comes more often")];
pub const GOODS: [&str; 4] = ["fuel", "metal", "medicine", "cash"];
pub const GANGS: [(i32, &str); 3] = [(1, "Reapers"), (2, "Roaches"), (3, "Ular Boys")];      // as the game numbers them in its map icons
const GRADE: [char; 5] = ['E', 'D', 'C', 'B', 'A'];
const NAMES: [&str; 20] = ["Red", "Quiet", "Iron", "Old", "Lucky", "Silent", "Broken", "Swift", "Stone", "Night", "River", "Salt", "Ash", "Copper", "Blind", "Laughing", "Tall", "Bitter", "Wild", "Grey"];
const BEASTS: [&str; 20] = ["Hornbill", "Tapir", "Gecko", "Cobra", "Macaque", "Civet", "Pangolin", "Eagle", "Tiger", "Crab", "Heron", "Python", "Ox", "Shark", "Wasp", "Leopard", "Mantis", "Otter", "Raven", "Boar"];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Hand { pub name: String, pub unit: usize, pub skill: u32 }
impl Hand { pub fn grade(&self) -> char { GRADE[(self.skill as usize).min(4)] } }
/// A job for Rico himself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job { Take(u32), Cargo(u32), Extract(u32), Talk(u32), Quiet(u32) }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contract { pub job: Job, pub pay: [f32; 4], pub taken: bool }
/// A team that is out without him.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Team { pub kind: usize, pub men: u32, pub left: f32, pub odds: f32 }
pub const SORTIES: [(&str, u32, f32, f32, [f32; 4]); 4] = [("Scavenge a wreck", 2, 240.0, 0.85, [40.0, 60.0, 0.0, 0.0]), ("Raid a convoy", 4, 480.0, 0.65, [120.0, 60.0, 30.0, 150.0]),
    ("Rob a pharmacy depot", 3, 420.0, 0.7, [0.0, 0.0, 120.0, 60.0]), ("Hit an army payroll", 6, 900.0, 0.5, [60.0, 60.0, 0.0, 900.0])];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Base { pub place: Option<u32>, pub gang: i32, pub staff: Vec<Hand>, pub level: [u32; 5], pub goods: [f32; 4], pub jobs: Vec<Contract>, pub teams: Vec<Team>, wait: f32 }
impl Base {
    pub fn found(&mut self, place: u32, gang: i32) { if self.place.is_none() { self.goods = [60.0, 60.0, 30.0, 100.0]; } self.place = Some(place); self.gang = gang; }
    pub fn gang_name(&self) -> &'static str { GANGS.iter().find(|g| g.0 == self.gang).map(|g| g.1).unwrap_or("nobody") }
    pub fn room(&self) -> usize { (0..5).map(|u| self.beds(u)).sum() }
    pub fn beds(&self, unit: usize) -> usize { 3 + 3 * self.level[unit] as usize }
    pub fn count(&self, unit: usize) -> usize { self.staff.iter().filter(|h| h.unit == unit).count() }
    /// 0-1: how good a unit is, by its size, its people's skill and its workshop.
    pub fn power(&self, unit: usize) -> f32 { if self.place.is_none() { return 0.0; } let s: f32 = self.staff.iter().filter(|h| h.unit == unit).map(|h| 1.0 + h.skill as f32 * 0.5).sum(); (s / 40.0 + self.level[unit] as f32 * 0.08).min(1.0) }
    /// A new man. Returns his line in the news, or None if there is no bed.
    pub fn join(&mut self, d: &mut Dice) -> Option<String> {
        self.place?;
        let unit = (0..5).filter(|&u| self.count(u) < self.beds(u)).min_by(|&a, &b| (self.count(a) * 10 + a).cmp(&(self.count(b) * 10 + b)))?;
        let mut name = String::new(); for _ in 0..30 { name = format!("{} {}", d.pick(&NAMES)?, d.pick(&BEASTS)?); if !self.staff.iter().any(|h| h.name == name) { break; } }
        let r = d.roll(); let skill = if r < 0.40 { 0 } else if r < 0.72 { 1 } else if r < 0.90 { 2 } else if r < 0.98 { 3 } else { 4 };
        let h = Hand { name, unit, skill }; let l = format!("{} (grade {}) joins {}", h.name, h.grade(), UNITS[unit].0); self.staff.push(h); Some(l)
    }
    pub fn move_on(&mut self, i: usize) -> bool {
        let Some(from) = self.staff.get(i).map(|h| h.unit) else { return false };
        for k in 1..5 { let u = (from + k) % 5; if self.count(u) < self.beds(u) { self.staff[i].unit = u; return true; } } false
    }
    pub fn price(&self, unit: usize) -> [f32; 4] { let k = (self.level[unit] + 1) as f32; [60.0 * k, 90.0 * k, if unit == 4 { 80.0 * k } else { 15.0 * k }, 120.0 * k * k] }
    pub fn affords(&self, p: &[f32; 4]) -> bool { (0..4).all(|i| self.goods[i] >= p[i]) }
    pub fn build(&mut self, unit: usize) -> bool { let p = self.price(unit); if self.place.is_none() || self.level[unit] >= 5 || !self.affords(&p) { return false; } for i in 0..4 { self.goods[i] -= p[i]; } self.level[unit] += 1; true }
    pub fn idle(&self) -> u32 { (self.count(0) as u32).saturating_sub(self.teams.iter().map(|t| t.men).sum()) }
    pub fn odds(&self, kind: usize) -> f32 { (SORTIES[kind].3 + 0.35 * self.power(0)).min(0.97) }
    pub fn send(&mut self, kind: usize) -> bool { let s = &SORTIES[kind]; if self.place.is_none() || self.idle() < s.1 || self.teams.len() >= 3 { return false; } let odds = self.odds(kind); self.teams.push(Team { kind, men: s.1, left: s.2, odds }); true }
    fn earn(&mut self, p: [f32; 4]) { for i in 0..4 { self.goods[i] = (self.goods[i] + p[i]).min(99_999.0); } }
    /// Time passes. `places`: what a job could be about (id, whether it still stands, whether there is cargo).
    pub fn step(&mut self, dt: f32, places: &dyn Fn(bool, &mut Dice) -> Option<u32>, d: &mut Dice) -> Vec<String> {
        let mut news = vec![]; if self.place.is_none() { return news; }
        for t in &mut self.teams { t.left -= dt; }
        for t in std::mem::take(&mut self.teams) {
            if t.left > 0.0 { self.teams.push(t); continue; }
            let s = &SORTIES[t.kind];
            if d.chance(t.odds) { let k = d.range(0.8, 1.3); self.earn(s.4.map(|v| (v * k).round())); news.push(format!("{}: done. {}", s.0, Self::list(&s.4.map(|v| (v * k).round())))); }
            else if let Some(i) = self.staff.iter().position(|h| h.unit == 0).filter(|_| d.chance(0.5)) { let h = self.staff.remove(i); news.push(format!("{}: failed. {} did not come back", s.0, h.name)); }
            else { news.push(format!("{}: failed, everyone is back", s.0)); }
        }
        self.wait -= dt;
        if self.wait <= 0.0 && self.jobs.len() < 4 {
            self.wait = 90.0;
            let n = 2 + d.below(3) as u32; let r = |d: &mut Dice, a: f32| (d.range(0.8, 1.2) * a / 5.0).round() * 5.0;
            let c = match d.below(5) {
                0 => places(false, d).map(|p| (Job::Take(p), [r(d, 150.0), r(d, 200.0), r(d, 60.0), r(d, 600.0)])), 1 => places(true, d).map(|p| (Job::Cargo(p), [r(d, 80.0), r(d, 80.0), r(d, 40.0), r(d, 120.0)])),
                2 => Some((Job::Extract(n), [0.0, 0.0, 0.0, r(d, 90.0) * n as f32])), 3 => Some((Job::Talk(n.min(3)), [r(d, 40.0), r(d, 40.0), 0.0, r(d, 60.0) * n as f32])), _ => Some((Job::Quiet(n + 2), [0.0, r(d, 60.0), r(d, 60.0), r(d, 80.0)])),
            };
            if let Some((job, pay)) = c { if !self.jobs.iter().any(|j| std::mem::discriminant(&j.job) == std::mem::discriminant(&job)) { self.jobs.push(Contract { job, pay, taken: false }); } }
        }
        news
    }
    pub fn list(p: &[f32; 4]) -> String { let l: Vec<String> = (0..4).filter(|&i| p[i] > 0.0).map(|i| format!("{:.0} {}", p[i], GOODS[i])).collect(); if l.is_empty() { "nothing".into() } else { l.join(", ") } }
    /// What happened counts for the jobs he has taken, and fills the stores.
    pub fn hear(&mut self, e: &Event) -> Vec<String> {
        if self.place.is_none() { return vec![]; }
        match *e { Event::BaseTaken { .. } => self.earn([60.0, 80.0, 20.0, 200.0]), Event::Cargo { .. } => self.earn([30.0, 30.0, 15.0, 80.0]), _ => {} }
        let mut news = vec![]; let mut pay = vec![];
        self.jobs.retain_mut(|c| {
            if !c.taken { return true; }
            let done = |n: &mut u32| { *n = n.saturating_sub(1); *n == 0 };
            let over = match (&mut c.job, e) {
                (Job::Take(p), Event::BaseTaken { place }) => *p == *place, (Job::Cargo(p), Event::Cargo { place }) => *p == *place, (Job::Extract(n), Event::Extracted { .. }) => done(n),
                (Job::Talk(n), Event::Talked { told: true, .. }) => done(n), (Job::Quiet(n), Event::KnockedOut { quiet: true, .. }) => done(n), _ => false,
            };
            if over { pay.push(c.pay); } !over
        });
        for p in pay { self.earn(p); news.push(format!("Job done: {}", Self::list(&p))); }
        news
    }
    pub fn store(&self, s: &mut Save) {
        let Some(p) = self.place else { return }; s.put("base_place", p); s.put("base_gang", self.gang);
        for (i, v) in self.level.iter().enumerate() { s.put(&format!("base_level{i}"), v); } for (i, v) in self.goods.iter().enumerate() { s.put(&format!("base_goods{i}"), v); }
        for h in &self.staff { s.row("staff", &[&h.name, &h.unit, &h.skill]); } for t in &self.teams { s.row("team", &[&t.kind, &t.men, &t.left, &t.odds]); }
        for c in &self.jobs { let (k, v) = match c.job { Job::Take(v) => (0, v), Job::Cargo(v) => (1, v), Job::Extract(v) => (2, v), Job::Talk(v) => (3, v), Job::Quiet(v) => (4, v) }; s.row("job", &[&k, &v, &c.pay[0], &c.pay[1], &c.pay[2], &c.pay[3], &(c.taken as u32)]); }
    }
    pub fn load(s: &Save) -> Base {
        let mut b = Base { place: s.get("base_place"), gang: s.num("base_gang") as i32, ..Base::default() };
        for i in 0..5 { b.level[i] = (s.num(&format!("base_level{i}")) as u32).min(5); } for i in 0..4 { b.goods[i] = s.num(&format!("base_goods{i}")).clamp(0.0, 99_999.0); }
        b.staff = s.rows("staff").iter().take(90).map(|r| Hand { name: field(r, 0), unit: field::<usize>(r, 1).min(4), skill: field::<u32>(r, 2).min(4) }).collect();
        b.teams = s.rows("team").iter().take(3).map(|r| Team { kind: field::<usize>(r, 0).min(3), men: field(r, 1), left: field(r, 2), odds: field(r, 3) }).collect();
        b.jobs = s.rows("job").iter().take(4).map(|r| { let v: u32 = field(r, 1); Contract { job: match field::<u32>(r, 0) { 0 => Job::Take(v), 1 => Job::Cargo(v), 2 => Job::Extract(v.max(1)), 3 => Job::Talk(v.max(1)), _ => Job::Quiet(v.max(1)) }, pay: [2, 3, 4, 5].map(|i| field::<f32>(r, i)), taken: field::<u32>(r, 6) != 0 } }).collect();
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn some(_: bool, d: &mut Dice) -> Option<u32> { Some(d.below(9) as u32) }
    #[test] fn grows_with_what_he_brings() {
        let mut d = Dice(9); let mut b = Base::default(); assert!(b.join(&mut d).is_none() && !b.build(0) && b.power(0) == 0.0); b.found(77, 2); assert_eq!(b.gang_name(), "Roaches");
        for _ in 0..15 { assert!(b.join(&mut d).is_some()); } assert!(b.join(&mut d).is_none(), "full"); assert_eq!(b.room(), 15); for u in 0..5 { assert_eq!(b.count(u), 3); }
        assert!(!b.build(1), "cannot pay"); b.goods = [500.0; 4]; let before = b.power(1); assert!(b.build(1)); assert!(b.power(1) > before && b.goods[3] == 380.0); assert!(b.join(&mut d).is_some());
        while b.goods[0] < 9e4 { b.goods = [9.9e4; 4]; } while b.build(1) {} assert_eq!(b.level[1], 5); assert!(b.power(1) <= 1.0); assert!(b.move_on(0));
    }
    #[test] fn jobs_and_teams_pay() {
        let mut d = Dice(4); let mut b = Base::default(); b.found(1, 1); for _ in 0..15 { b.join(&mut d); } let mut kinds = std::collections::HashSet::new();
        for _ in 0..200 { for n in b.step(60.0, &some, &mut d) { assert!(!n.is_empty()); } assert!(b.jobs.len() <= 4); if let Some(c) = b.jobs.first() { kinds.insert(std::mem::discriminant(&c.job)); } if b.jobs.len() == 4 { b.jobs.remove(0); } } assert!(kinds.len() >= 4);
        b.jobs = vec![Contract { job: Job::Extract(2), pay: [0.0, 0.0, 0.0, 100.0], taken: true }, Contract { job: Job::Take(5), pay: [10.0; 4], taken: false }]; let cash = b.goods[3];
        assert!(b.hear(&Event::Extracted { who: 1, faction: 0 }).is_empty()); assert_eq!(b.hear(&Event::Extracted { who: 1, faction: 0 }).len(), 1); assert_eq!(b.goods[3], cash + 100.0); b.hear(&Event::BaseTaken { place: 5 }); assert_eq!(b.jobs.len(), 1);
        assert!(!b.send(3), "too few"); assert!(b.send(0)); assert_eq!(b.idle(), 1); let mut n = 0; for _ in 0..300 { n += b.step(1.0, &some, &mut d).iter().filter(|l| l.starts_with("Scavenge")).count(); } assert_eq!(n, 1); assert!(b.teams.is_empty());
        let mut s = Save::default(); b.store(&mut s); let r = Base::load(&Save::read(&s.text())); assert_eq!((&r.staff, r.goods, &r.jobs, r.level, r.place), (&b.staff, b.goods, &b.jobs, b.level, b.place)); assert_eq!(Base::load(&Save::default()).place, None);
    }
}

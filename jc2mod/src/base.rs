//! Mother Base: a conquered place, held for Rico by one of Panau's gangs. Men he extracts work there, its workshops
//! grow with the materials he brings, and it gives him jobs and sends its own teams out.
use crate::dice::Dice;
use crate::events::Event;
use crate::save::{field, Save};

pub const UNITS: [(&str, &str); 5] = [("Combat", "better odds for teams you send out"), ("Workshop", "harder hands: men go down after fewer blows"), ("Support", "faster extraction"),
    ("Intel", "prisoners know more, nearby guards get marked"), ("Medical", "the adrenaline burst comes more often")];
/// What the workshops can work out: (name, what it does, unit, that unit's level, price).
pub const RESEARCH: [(&str, &str, usize, u32, [f32; 4]); 8] = [("Silencer supply", "a new silencer every five minutes, three more when you visit", 1, 1, [0.0, 120.0, 0.0, 150.0]), ("Hardened silencers", "they last twice as long", 1, 2, [0.0, 260.0, 0.0, 400.0]),
    ("Soft soles", "your steps carry two thirds as far", 1, 1, [0.0, 60.0, 40.0, 200.0]), ("Jungle camouflage", "you are made out from less far", 3, 1, [40.0, 40.0, 0.0, 300.0]), ("Ballistic vest", "a quarter less damage", 1, 3, [0.0, 400.0, 60.0, 700.0]),
    ("Field medicine", "wounds close by themselves while nobody hunts you", 4, 1, [0.0, 0.0, 200.0, 250.0]), ("Weighted magazines", "thrown further, heard further", 1, 1, [0.0, 80.0, 0.0, 80.0]), ("Radio intercept", "you hear when a post is about to be checked, and who carries documents", 3, 2, [60.0, 120.0, 0.0, 500.0])];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Know { Supply, Hard, Soft, Camo, Vest, Heal, Toss, Radio }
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
pub enum Job { Take(u32), Cargo(u32), Extract(u32), Talk(u32), Quiet(u32), Papers(u32), Escape(u32) }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contract { pub job: Job, pub pay: [f32; 4], pub taken: bool }
/// A team that is out without him.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Team { pub kind: usize, pub men: u32, pub left: f32, pub odds: f32 }
pub const SORTIES: [(&str, u32, f32, f32, [f32; 4]); 6] = [("Scavenge a wreck", 2, 240.0, 0.85, [40.0, 60.0, 0.0, 0.0]), ("Raid a convoy", 4, 480.0, 0.65, [120.0, 60.0, 30.0, 150.0]),
    ("Rob a pharmacy depot", 3, 420.0, 0.7, [0.0, 0.0, 120.0, 60.0]), ("Hit an army payroll", 6, 900.0, 0.5, [60.0, 60.0, 0.0, 900.0]),
    ("Smuggle fuel by boat", 2, 360.0, 0.75, [160.0, 0.0, 0.0, 80.0]), ("Recruit in the villages", 2, 600.0, 0.6, [0.0, 0.0, 0.0, 0.0])];
/// The team whose success is a new man.
const RECRUIT: usize = 5;
/// An attack on the base: seconds until it is decided, and how close he has to be to hold it with them.
pub const RAID: f32 = 180.0; pub const RAID_NEAR: f32 = 200.0; const HOLD: f32 = 45.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Base { pub place: Option<u32>, pub gang: i32, pub staff: Vec<Hand>, pub level: [u32; 5], pub goods: [f32; 4], pub jobs: Vec<Contract>, pub teams: Vec<Team>, wait: f32, pub known: u32, pub raid: Option<(f32, f32)>, quiet: f32 }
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
    pub fn knows(&self, k: Know) -> bool { self.known & 1 << k as u32 != 0 }
    /// What a piece of research still needs: None = it can start.
    pub fn lacks(&self, i: usize) -> Option<String> { let r = &RESEARCH[i]; if self.level[r.2] < r.3 { Some(format!("needs {} level {}", UNITS[r.2].0, r.3)) } else if !self.affords(&r.4) { Some("not enough".into()) } else { None } }
    pub fn research(&mut self, i: usize) -> bool { if self.place.is_none() || self.known & 1 << i != 0 || self.lacks(i).is_some() { return false; } for k in 0..4 { self.goods[k] -= RESEARCH[i].4[k]; } self.known |= 1 << i; true }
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
            if t.kind == RECRUIT { news.push(match d.chance(t.odds).then(|| self.join(d)) { Some(Some(l)) => l, Some(None) => format!("{}: someone would come, but there is no bed", s.0), None => format!("{}: nobody wanted to", s.0) }); continue; }
            if d.chance(t.odds) { let k = d.range(0.8, 1.3); self.earn(s.4.map(|v| (v * k).round())); news.push(format!("{}: done. {}", s.0, Self::list(&s.4.map(|v| (v * k).round())))); }
            else if let Some(i) = self.staff.iter().position(|h| h.unit == 0).filter(|_| d.chance(0.5)) { let h = self.staff.remove(i); news.push(format!("{}: failed. {} did not come back", s.0, h.name)); }
            else { news.push(format!("{}: failed, everyone is back", s.0)); }
        }
        self.wait -= dt;
        if self.wait <= 0.0 && self.jobs.len() < 4 {
            self.wait = 90.0;
            let n = 2 + d.below(3) as u32; let r = |d: &mut Dice, a: f32| (d.range(0.8, 1.2) * a / 5.0).round() * 5.0;
            let c = match d.below(7) { 5 => Some((Job::Papers(1), [r(d, 60.0), r(d, 60.0), 0.0, r(d, 350.0)])), 6 => Some((Job::Escape(n.min(3)), [r(d, 60.0), 0.0, r(d, 30.0), r(d, 80.0) * n as f32])),
                0 => places(false, d).map(|p| (Job::Take(p), [r(d, 150.0), r(d, 200.0), r(d, 60.0), r(d, 600.0)])), 1 => places(true, d).map(|p| (Job::Cargo(p), [r(d, 80.0), r(d, 80.0), r(d, 40.0), r(d, 120.0)])),
                2 => Some((Job::Extract(n), [0.0, 0.0, 0.0, r(d, 90.0) * n as f32])), 3 => Some((Job::Talk(n.min(3)), [r(d, 40.0), r(d, 40.0), 0.0, r(d, 60.0) * n as f32])), _ => Some((Job::Quiet(n + 2), [0.0, r(d, 60.0), r(d, 60.0), r(d, 80.0)])),
            };
            if let Some((job, pay)) = c { if !self.jobs.iter().any(|j| std::mem::discriminant(&j.job) == std::mem::discriminant(&job)) { self.jobs.push(Contract { job, pay, taken: false }); } }
        }
        news
    }
    /// The army finds the place now and then, sooner the better he is known. `near`: he is there. Some(true): held, Some(false): overrun.
    pub fn raided(&mut self, dt: f32, near: bool, rank: usize, news: &mut Vec<String>, d: &mut Dice) -> Option<bool> {
        self.place?;
        let Some((left, held)) = self.raid.as_mut() else {
            if self.quiet <= 0.0 { self.quiet = d.range(1500.0, 3000.0) * (1.0 - 0.06 * rank as f32); } self.quiet -= dt;
            if self.quiet <= 0.0 && self.staff.len() >= 4 { self.raid = Some((RAID, 0.0)); news.push("Mother Base is under attack! Get there within three minutes, or trust your men".into()); } return None;
        };
        *left -= dt; if near { *held += dt; } let (left, held) = (*left, *held);
        if held >= HOLD { self.raid = None; self.earn([40.0, 60.0, 20.0, 250.0]); news.push("The attack is beaten back. They fight harder with you there".into()); return Some(true); }
        if left > 0.0 { return None; } self.raid = None;
        if d.chance((0.35 + 0.6 * self.power(0) + held / HOLD * 0.3).min(0.95)) { news.push("Your men held Mother Base without you".into()); return Some(true); }
        for g in &mut self.goods { *g = (*g * 0.7).round(); } let who = d.below(self.staff.len()); let h = self.staff.remove(who); news.push(format!("Mother Base was overrun: a third of the stores is gone, and so is {}", h.name)); Some(false)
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
                (Job::Talk(n), Event::Talked { told: true, .. }) => done(n), (Job::Quiet(n), Event::KnockedOut { quiet: true, .. }) => done(n), (Job::Papers(n), Event::Papers) | (Job::Escape(n), Event::Escaped) => done(n), _ => false,
            };
            if over { pay.push(c.pay); } !over
        });
        for p in pay { self.earn(p); news.push(format!("Job done: {}", Self::list(&p))); }
        news
    }
    pub fn store(&self, s: &mut Save) {
        let Some(p) = self.place else { return }; s.put("base_place", p); s.put("base_gang", self.gang); s.put("base_known", self.known);
        for (i, v) in self.level.iter().enumerate() { s.put(&format!("base_level{i}"), v); } for (i, v) in self.goods.iter().enumerate() { s.put(&format!("base_goods{i}"), v); }
        for h in &self.staff { s.row("staff", &[&h.name, &h.unit, &h.skill]); } for t in &self.teams { s.row("team", &[&t.kind, &t.men, &t.left, &t.odds]); }
        for c in &self.jobs { let (k, v) = match c.job { Job::Take(v) => (0, v), Job::Cargo(v) => (1, v), Job::Extract(v) => (2, v), Job::Talk(v) => (3, v), Job::Quiet(v) => (4, v), Job::Papers(v) => (5, v), Job::Escape(v) => (6, v) }; s.row("job", &[&k, &v, &c.pay[0], &c.pay[1], &c.pay[2], &c.pay[3], &(c.taken as u32)]); }
    }
    pub fn load(s: &Save) -> Base {
        let mut b = Base { place: s.get("base_place"), gang: s.num("base_gang") as i32, known: s.get::<u32>("base_known").unwrap_or(0) & 0xff, ..Base::default() };
        for i in 0..5 { b.level[i] = (s.num(&format!("base_level{i}")) as u32).min(5); } for i in 0..4 { b.goods[i] = s.num(&format!("base_goods{i}")).clamp(0.0, 99_999.0); }
        b.staff = s.rows("staff").iter().take(90).map(|r| Hand { name: field(r, 0), unit: field::<usize>(r, 1).min(4), skill: field::<u32>(r, 2).min(4) }).collect();
        b.teams = s.rows("team").iter().take(3).map(|r| Team { kind: field::<usize>(r, 0).min(SORTIES.len() - 1), men: field(r, 1), left: field(r, 2), odds: field(r, 3) }).collect();
        b.jobs = s.rows("job").iter().take(4).map(|r| { let v: u32 = field(r, 1); Contract { job: match field::<u32>(r, 0) { 0 => Job::Take(v), 1 => Job::Cargo(v), 2 => Job::Extract(v.max(1)), 3 => Job::Talk(v.max(1)), 5 => Job::Papers(v.max(1)), 6 => Job::Escape(v.max(1)), _ => Job::Quiet(v.max(1)) }, pay: [2, 3, 4, 5].map(|i| field::<f32>(r, i)), taken: field::<u32>(r, 6) != 0 } }).collect();
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn research_and_raids() {
        let mut d = Dice(5); let mut b = Base::default(); b.found(7, 1); assert!(!b.research(0)); b.level = [2, 3, 1, 2, 1]; b.goods = [900.0; 4]; for i in 0..RESEARCH.len() { b.goods = [900.0; 4]; assert_eq!(b.lacks(i), None, "{i}"); assert!(b.research(i)); assert!(!b.research(i)); }
        assert!([Know::Supply, Know::Hard, Know::Soft, Know::Camo, Know::Vest, Know::Heal, Know::Toss, Know::Radio].iter().all(|k| b.knows(*k))); let mut s = Save::default(); b.store(&mut s); assert_eq!(Base::load(&s).known, 255);
        for _ in 0..6 { b.join(&mut d); } let mut news = vec![]; let mut t = 0.0; while b.raid.is_none() { b.raided(1.0, false, 0, &mut news, &mut d); t += 1.0; assert!(t < 3100.0); } assert!(t >= 1500.0 && news.len() == 1);
        let mut r = None; for _ in 0..46 { r = r.or(b.raided(1.0, true, 0, &mut news, &mut d)); } assert_eq!(r, Some(true)); assert!(b.raid.is_none());
        let (mut held, mut lost) = (0, 0); for _ in 0..200 { while b.staff.len() < 6 { b.join(&mut d); } b.goods = [100.0; 4]; b.raid = Some((RAID, 0.0)); let mut r = None; while r.is_none() { r = b.raided(1.0, false, 0, &mut news, &mut d); } if r == Some(true) { held += 1; } else { lost += 1; assert_eq!((b.goods[0], b.staff.len()), (70.0, 5)); } } assert!(held > 60 && lost > 30, "{held} {lost}");
        b.jobs = vec![Contract { job: Job::Papers(1), pay: [0.0, 0.0, 0.0, 50.0], taken: true }, Contract { job: Job::Escape(2), pay: [0.0; 4], taken: true }]; assert_eq!(b.hear(&Event::Papers).len(), 1); b.hear(&Event::Escaped); assert_eq!(b.jobs[0].job, Job::Escape(1));
        let n = b.staff.len(); b.teams = vec![Team { kind: RECRUIT, men: 2, left: 0.5, odds: 1.0 }]; b.step(1.0, &|_, _| None, &mut d); assert_eq!(b.staff.len(), n + 1);
    }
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

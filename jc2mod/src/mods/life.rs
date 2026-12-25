//! The living world around Rico, and what he carries: silencers, bushes and walls that hide him, the radio, officers with
//! documents, people who talk to him, posts that have to answer, attacks on Mother Base, and what its research gives him.
//! Part of mods/ops.rs, which calls `carry_on` on every tick and `live` four times a second.
use super::*;
use crate::base::Know;
use crate::gear::{Gear, Said, KINDS};
use crate::hush;
use crate::plants::Plants;

#[derive(Default)]
pub struct Life {
    pub gear: Gear, pub plants: Plants, pub gun: u32, pub guns: Vec<u32>, shot: Option<u32>, walls: HashMap<u32, (bool, f32)>, turn: usize,
    radio: Vec<(f32, String, String)>, pub fallen: Vec<(V3, f32)>, check: f32, call: Option<(f32, u32)>, warned: bool, officer: Option<(u32, bool)>, calm: f32, spoken: HashSet<u32>, mood: f32, supply: f32, visit: f32, near: bool, hp: f32, pub hour: f32,
}
/// Off when the game's plants are not where this build's map says.
pub static BUSHES: AtomicBool = AtomicBool::new(true);
/// How far off an officer can be told from the others once he has been marked.
const SEEN: f32 = 90.0;
/// How long a post may take to answer.
const ANSWER: f32 = 12.0;
const POSTS: [&str; 6] = ["Post one", "Post two", "Post three", "Post four", "North gate", "Patrol two"];
pub const HOURS: [(&str, f32); 4] = [("morning", 6.5), ("noon", 12.0), ("evening", 18.8), ("night", 23.5)];

impl Ops {
    pub(super) fn load_life(&mut self, s: &Save) { self.life.gear = Gear::load(s, self.base.knows(Know::Hard)); }
    pub(super) fn store_life(&self, s: &mut Save) { self.life.gear.store(s); }
    fn calm_now(&self) -> bool { self.phase == Phase::Calm as u32 }

    /// Every tick: the gun in his hands, who can see him at all, wounds that close.
    pub(super) fn carry_on(&mut self, me: Actor, silence: bool, health: f32, full: f32, dt: f32) {
        let gun = body::held(me.0).filter(|h| !h.1).and_then(|h| body::kind_of(h.0)).unwrap_or(0); self.life.gun = gun;
        let quiet = on(Part::Silencers);
        if silence && quiet {
            let name = crate::gear::kind(gun).map_or("", |i| KINDS[i].name); let t = match self.life.gear.toggle(gun) { Said::On => format!("Silencer on: {name}"), Said::Off => format!("Silencer off: {name}"), Said::None => "No silencer left".into(), Said::Never => if gun == 0 { "Nothing in your hands that takes a silencer".into() } else { "This gun takes no silencer".into() } };
            self.tell(t); self.dirty = true;
        }
        let at = body::shot_at(me.0); if self.life.shot.replace(at).is_some_and(|was| was != at) && at != 0 && quiet && self.life.gear.fired(gun) { let n = self.life.gear.spare; self.tell(if self.life.gear.quiet(gun).is_some() { format!("The silencer is worn out, a new one is on ({n} left)") } else { "The last silencer is worn out".into() }); self.dirty = true; }
        hush::set(self.life.gear.quiet(gun).filter(|_| quiet && self.armed), self.me);
        if BUSHES.load(Ordering::Relaxed) { self.life.plants.step(self.me); } self.lines(me);
        // the vest gives back a part of what a hit took; wounds close in peace
        let now = me.health(); if self.life.hp > 0.0 && now > 0.0 && now < self.life.hp - 0.5 && self.base.knows(Know::Vest) { me.set_health((now + (self.life.hp - now) * 0.25).min(full)); }
        let mend = if self.calm_now() && self.base.knows(Know::Heal) { 0.012 } else { 0.0 } + if self.life.near { 0.05 } else { 0.0 };
        if mend > 0.0 && health > 0.0 && me.health() < full { me.set_health((me.health() + full * mend * dt).min(full)); } self.life.hp = me.health();
    }
    /// A few men per tick: is there something solid between their eyes and him?
    fn lines(&mut self, me: Actor) {
        if me.rides() { self.life.walls.clear(); return; } let tall = match self.stance { Stance::Prone => 0.35, Stance::Crouch | Stance::Cover => 1.0, _ => 1.6 };
        let men: Vec<(u32, V3)> = self.seen.list.iter().filter(|c| c.dist < 130.0 && c.flags & (F_THREAT | F_HOSTILE) != 0).map(|c| (c.id, c.pos)).collect(); self.life.walls.retain(|id, _| men.iter().any(|m| m.0 == *id));
        for _ in 0..men.len().min(3) {
            self.life.turn = (self.life.turn + 1) % men.len(); let (id, at) = men[self.life.turn]; let at = Actor::of(id).and_then(|a| a.pos()).unwrap_or(at); let eye = [at[0], at[1] + 1.6, at[2]]; let ray = |f: V3, d: V3, l: f32| crate::native::ray(f, d, l, me.0);
            let shut = [tall, tall * 0.5].iter().all(|h| crate::climb::hidden(eye, [self.me[0], self.me[1] + h, self.me[2]], &ray)); self.life.walls.insert(id, (shut, self.clock));
        }
    }
    /// What the men's senses have to know (police.rs).
    pub(super) fn cover(&self, o: &mut police::Orders) {
        let l = &self.life; o.walls = l.walls.iter().filter(|w| w.1.0 && self.clock - w.1.1 < 1.5).map(|w| *w.0 as usize).collect(); o.plants = l.plants.near(self.me, 60.0, 64);
        o.hush = if on(Part::Silencers) { l.gear.heard(l.gun).unwrap_or(0.0) } else { 0.0 }; o.soft = if self.base.knows(Know::Soft) { 0.35 } else { 0.0 }; o.camo = if self.base.knows(Know::Camo) { 0.15 } else { 0.0 };
        if on(Part::World) { o.rain = hush::rains() as u32 as f32; if self.sleepy() { for c in self.seen.list.iter().filter(|c| c.flags & F_THREAT != 0 && c.id / 64 % 5 == 0) { o.sharp.push((c.id as usize, 0.4)); } } }
    }
    /// Between one and five at night every fifth guard can hardly keep his eyes open.
    fn sleepy(&self) -> bool { self.calm_now() && (1.0..5.0).contains(&self.life.hour) }
    pub(super) fn toss(&self) -> f32 { if self.base.knows(Know::Toss) { 1.5 } else { 1.0 } }

    /// Four times a second.
    pub(super) fn live(&mut self, dt: f32) {
        self.life.guns = police::player_character().map(body::carried).unwrap_or_default(); self.life.hour = police::world_time(None).map_or(12.0, |t| t.0);
        for f in &mut self.life.fallen { f.1 += dt; } self.life.fallen.retain(|f| f.1 < 240.0);
        let due: Vec<(String, String)> = { for r in &mut self.life.radio { r.0 -= dt; } let (now, later) = std::mem::take(&mut self.life.radio).into_iter().partition(|r| r.0 <= 0.0 && self.calm_now()); self.life.radio = later; let now: Vec<(f32, String, String)> = now; now.into_iter().map(|r| (r.1, r.2)).collect() }; for (w, t) in due { self.say(&w, t); }
        if on(Part::World) { self.officers(); self.posts(dt); }
        // a voice on the radio now and then: someone who remembers him
        if on(Part::Nemesis) { self.life.mood += dt; if self.life.mood > 300.0 { self.life.mood = self.dice.range(-200.0, 60.0); let up = self.dice.chance(0.3); if let Some((i, line)) = self.foes.away(up, &mut self.dice) {
            let n = self.foes.all[i].full_name(); if up { self.tell(format!("{n} has been promoted for hunting you")); self.dirty = true; } else if self.calm_now() { self.say(&format!("{n} (radio)"), line); } } } }
        if on(Part::Base) { self.home(dt); }
    }
    /// Mother Base itself: attacks on it, and what it has for him when he is there.
    fn home(&mut self, dt: f32) {
        let Some(at) = self.base.place.and_then(|p| self.places.find(p)).map(|p| p.pos) else { self.life.near = false; return }; let d = flat(sub(at, self.me)); let mut news = vec![];
        let r = self.base.raided(dt, d < crate::base::RAID_NEAR, self.fame.rank(), &mut news, &mut self.dice); for n in news { self.dirty = true; self.tell(n); } if let Some(held) = r { self.hear(Event::Raid { held }); }
        self.life.near = d < 120.0 && self.base.raid.is_none(); self.life.visit -= dt; self.life.supply += dt;
        if self.life.near && self.life.visit <= 0.0 { self.life.visit = 300.0; let n = self.life.gear.found(if self.base.knows(Know::Supply) { 3 } else { 1 }); self.tell(if n > 0 { format!("Mother Base: wounds are seen to, {n} silencer{} for you", if n > 1 { "s" } else { "" }) } else { "Mother Base: wounds are seen to".into() }); self.dirty = true; }
        if self.life.supply > 300.0 { self.life.supply = 0.0; if self.base.knows(Know::Supply) && self.life.gear.found(1) > 0 { self.tell("A silencer from the workshop is in your bag"); self.dirty = true; } }
    }
    /// One of the soldiers of a base is an officer who carries documents.
    fn officers(&mut self) {
        if self.seen.heat.zone == 0 { self.life.calm += 0.25; if self.life.calm > 30.0 { self.life.officer = None; } } else { self.life.calm = 0.0; }
        if let Some((id, known)) = self.life.officer {
            if id == 0 { return; }                                                  // his papers are taken already
            let Some(a) = Actor::of(id) else { self.life.officer = Some((0, true)); return };
            if !known && self.seen.list.iter().any(|c| c.id == id && c.dist < SEEN && c.flags & police::F_MARKED != 0) { self.life.officer = Some((id, true)); self.say("Rico", "An officer. He'll have papers on him."); }
            let lies = self.down.contains_key(&id) || a.health() <= 0.0 || self.cqc.held() == Some(id) && self.cqc.holding(); if lies && a.pos().is_some_and(|p| { let w = sub(p, self.me); flat(w) < 2.4 && w[1].abs() < 2.0 }) { self.papers(); }
            return;
        }
        let men: Vec<u32> = self.seen.list.iter().filter(|c| c.flags & F_THREAT != 0 && c.dist < 200.0 && c.dist > 12.0).map(|c| c.id).collect();
        if self.seen.heat.zone > 0 && men.len() >= 4 { if let Some(&id) = self.dice.pick(&men) { let known = self.base.knows(Know::Radio); if known { police::mark(id); } self.life.officer = Some((id, known)); crate::log!("World: one of {} soldiers here is an officer with documents", men.len()); } }
    }
    fn papers(&mut self) {
        self.life.officer = Some((0, true)); self.hear(Event::Papers); let mut n = 0;
        for crates in [false, true, true] { let (tips, taken) = (&self.tips, &self.taken); let p = self.places.nearest(self.me, |p| (p.kind == Kind::Crate) == crates && p.kind != Kind::Stronghold && !p.complete && !taken.contains(&p.id) && !tips.iter().any(|t| t.place == p.id)).filter(|p| p.0 > 60.0).map(|p| (p.1.id, p.1.flags)); if let Some((id, flags)) = p { self.places.name(id); self.tip(id, flags); n += 1; } }
        let l: Vec<u32> = self.seen.list.iter().filter(|c| c.flags & F_THREAT != 0 && c.dist < 220.0).map(|c| c.id).collect(); for i in &l { police::mark(*i); }
        self.life.gear.found(1); self.tell(format!("Documents: {n} place{} on your map, {} men of this post marked, one silencer", if n == 1 { "" } else { "s" }, l.len()));
    }
    /// The posts of a base are called over the radio. One that lies on the ground does not answer.
    fn posts(&mut self, dt: f32) {
        if self.seen.heat.zone == 0 || !self.calm_now() { self.life.call = None; self.life.check = 0.0; self.life.warned = false; return; }
        let ears = self.base.knows(Know::Radio); let hears = ears || self.seen.list.iter().any(|c| c.flags & F_THREAT != 0 && c.dist < 45.0);
        if let Some((left, post)) = self.life.call {
            if left - dt > 0.0 { self.life.call = Some((left - dt, post)); return; } self.life.call = None;
            let (me, name) = (self.me, POSTS[post as usize % POSTS.len()]);
            if self.cqc.held().is_some() && self.cqc.holding() { self.say("Soldier", "...All quiet here. Nothing to report."); return; }
            let lost = self.down.keys().filter(|k| self.carry.is_none_or(|c| c.0 != **k)).filter_map(|k| Actor::of(*k)?.pos()).chain(self.life.fallen.iter().map(|f| f.0)).filter(|p| flat(sub(*p, me)) < 180.0).min_by(|a, b| flat(sub(*a, me)).total_cmp(&flat(sub(*b, me))));
            match lost { Some(at) if police::alarm(at, 75.0) => { crate::log!("World: a post does not answer, they look for it {:.0} m from you", flat(sub(at, me))); self.life.fallen.clear(); self.say("Radio", format!("{name} is not answering. Check that post!")); } _ => if hears { self.say("Radio", format!("{name}, all quiet.")); } } return;
        }
        if self.life.check <= 0.0 { self.life.check = self.dice.range(70.0, 130.0); self.life.warned = false; } self.life.check -= dt;
        if ears && !self.life.warned && self.life.check < 20.0 { self.life.warned = true; self.tell("Intercept: the posts will be called in 20 seconds"); }
        if self.life.check <= 0.0 { let post = self.dice.below(POSTS.len()) as u32; if hears { self.say("Radio", format!("{}, report in.", POSTS[post as usize])); } self.life.call = Some((ANSWER, post)); }
    }
    /// What the radio makes of it, a little later.
    pub(super) fn broadcast(&mut self, e: &Event) {
        if !on(Part::World) { return; } let who = "Radio Panau"; let name = self.fame.known_as();
        let t = match *e {
            Event::BaseTaken { place } => { let n = self.places.called(place); format!("The army has pulled out of {n}. The government speaks of a planned exercise.") }
            Event::NemesisBeaten { rank } if rank > 1 => "A decorated officer has died in an accident while cleaning his gun, says the ministry.".into(), Event::Raid { held: true } => "Troops were seen running from a camp of the rebels. The army denies it was ever there.".into(),
            Event::Raid { held: false } => "The army has destroyed a nest of rebels. The President sends his congratulations.".into(), Event::Escaped if self.dice.chance(0.3) => format!("Police have ended their search for {name}. Citizens are asked not to pick up strangers."),
            Event::Papers if self.dice.chance(0.5) => "Rumours of missing army documents are lies, the ministry says. All documents are where they belong.".into(), _ => return,
        };
        let wait = self.dice.range(25.0, 70.0); if self.life.radio.len() < 3 { self.life.radio.push((wait, who.into(), t)); }
    }
    /// Someone unarmed or neutral in front of him who has not talked to him yet.
    pub(super) fn neighbour(&self) -> Option<(u32, i32)> {
        if !on(Part::World) || self.phase == Phase::Pursuit as u32 || self.cqc.busy() || self.carry.is_some() { return None; }
        self.seen.list.iter().filter(|c| c.flags & (F_HOSTILE | F_THREAT) == 0 && c.dist < 2.6 && !self.life.spoken.contains(&c.id)).find(|c| { let w = sub(c.pos, self.me); (w[0] * self.dir[0] + w[2] * self.dir[2]) / flat(w).max(0.05) > 0.5 && Actor::of(c.id).is_some_and(|a| a.health() > 0.0 && !a.rides()) }).map(|c| (c.id, c.faction))
    }
    pub(super) fn chat(&mut self, me: Actor, id: u32, faction: i32) {
        if self.life.spoken.len() > 300 { self.life.spoken.clear(); } self.life.spoken.insert(id); let _ = me; let rank = self.fame.rank();
        if let (Some(a), false) = (Actor::of(id), self.armed) { a.turn_to(self.me); }
        let who = if (1..=3).contains(&faction) { "Rebel" } else { "Local" };
        if self.armed { let l = *self.dice.pick(&["Please, take the gun down. I have children.", "I saw nothing. I swear, nothing!", "Don't hurt me!"]).unwrap(); self.say(who, l); return; }
        if self.dice.chance(0.35 + 0.03 * rank as f32) {
            if let Some((_, false)) = self.life.officer.filter(|o| o.0 != 0) { let i = self.life.officer.unwrap().0; police::mark(i); self.life.officer = Some((i, true)); self.say(who, "There's an officer up there. He never lets go of his papers."); return; }
            let crates = self.dice.chance(0.6); let (tips, taken) = (&self.tips, &self.taken); let p = self.places.nearest(self.me, |p| (p.kind == Kind::Crate) == crates && p.kind != Kind::Stronghold && !p.complete && !taken.contains(&p.id) && !tips.iter().any(|t| t.place == p.id)).filter(|p| p.0 > 40.0 && p.0 < 5000.0).map(|(d, p)| (d, p.id, p.kind, p.flags));
            if let Some((d, id, kind, flags)) = p { self.places.name(id); let n = self.places.called(id); self.tip(id, flags); self.say(who, if kind == Kind::Crate { format!("The army lost something {:.0} metres from here. Nobody dares to touch it.", (d / 10.0).round() * 10.0) } else { format!("My cousin worked at {n}. Go and look, it's {:.1} kilometres.", d / 1000.0) }); return; }
        }
        let l: &[&str] = if rank == 0 { &["You are not from here.", "Hot today. It will rain.", "Tourist? Take pictures of the temple, not of the soldiers."] } else if rank < 4 { &["I know your face. From the posters?", "They say someone is robbing the army. Good.", "Keep walking. They pay for names."] }
            else if self.fame.style() > 0.6 { &["They say you are a ghost. You look tired for a ghost.", "The soldiers don't sleep any more because of you.", "I never saw you. That's what everyone says, isn't it?"] } else { &["It's you! Please, not here.", "My brother is a soldier. Please leave him alive.", "They bury somebody every day since you came."] };
        let l = *self.dice.pick(l).unwrap(); self.say(who, l);
    }
    /// What it costs to have a search called off.
    pub fn bribe(&self) -> f32 { (120.0 * self.seen.heat.stars.max(1) as f32 * (1.0 + 0.1 * self.fame.rank() as f32) / 10.0).round() * 10.0 }
    pub fn searched(&self) -> bool { self.phase == Phase::Search as u32 || self.phase == Phase::Hot as u32 }
    pub(super) fn pay(&mut self) { let c = self.bribe(); if self.searched() && self.base.goods[3] >= c { self.base.goods[3] -= c; police::cool(); police::forget(); self.tell("The right man got an envelope. The search is off"); } else { self.tell(if self.searched() { "Not enough cash in the stores" } else { "Nobody is looking for you" }); } }
    pub(super) fn wait(&mut self, i: usize) {
        if !self.calm_now() || self.seen.heat.zone > 0 { self.tell("Not here and not now"); return; } let (name, h) = HOURS[i.min(3)]; if police::world_time(Some((0x20, h))).is_some() { self.tell(format!("You wait until {name}")); }
    }
    pub(super) fn draw_life(&self, c: &mut Canvas) {
        let l = &self.life;
        if on(Part::Silencers) { if let Some(i) = l.gear.quiet(l.gun).filter(|_| self.armed) { let (k, n) = l.gear.left(i); let col = if k < 0.2 { RED } else { WHITE }; c.text(RIGHT, -250.0, 846.0, 16.0, ui::fade(col, 0.9), &format!("SILENCER  {n:.0}")); c.bar(RIGHT, -250.0, 868.0, 200.0, 5.0, k, ui::fade(col, 0.9)); } }
        if let Some((id, true)) = l.officer { if let Some(m) = self.seen.list.iter().find(|m| m.id == id && m.dist < 200.0) { c.mark([m.pos[0], m.pos[1] + 2.25, m.pos[2]], AMBER, "Officer"); } }
        if let (Some((left, held)), Some(p)) = (self.base.raid, self.base.place.and_then(|p| self.places.find(p))) { c.mark([p.pos[0], p.pos[1] + 6.0, p.pos[2]], RED, "Mother Base under attack"); c.label(MIDDLE, 0.0, 150.0, 20.0, RED, &format!("Mother Base is under attack  {:.0}:{:02.0}", (left / 60.0).floor(), (left % 60.0).floor())); if held > 0.0 { c.bar(MIDDLE, -120.0, 178.0, 240.0, 5.0, held / 45.0, GREEN); } }
        if self.stance == Stance::Prone || self.stance == Stance::Crouch { let k = crate::plants::cover(&l.plants.near(self.me, 5.0, 8), self.me, if self.stance == Stance::Prone { 0.45 } else { 1.1 }); if k > 0.4 && on(Part::Prompts) { c.label(MIDDLE, 0.0, 1012.0, 16.0, ui::fade(GREEN, 0.85), "in the bushes"); } }
    }
}
#[cfg(test)] impl Life { pub fn officer(&self) -> Option<(u32, bool)> { self.officer } pub fn soon(&mut self) { self.check = 0.3; } pub fn walls(&self) -> usize { self.walls.values().filter(|w| w.0).count() } pub fn news(&self) -> usize { self.radio.len() } }

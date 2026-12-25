//! The in-game menu: fame, Mother Base, nemeses, what you were told, JC2FX's picture settings and the mod's switches.
//! Tab changes the page, the arrows move and change, Enter does it, Esc or the menu key closes.
use crate::base::{Base, Job, GANGS, GOODS, RESEARCH, SORTIES, UNITS};
use crate::mods::ops::{on, Ops, Part, PARTS};
use crate::mods::police;
use crate::nemesis::TRAITS;
use crate::places::{Kind, Place};
use crate::tactics::{flat, sub};
use crate::ui::{fade, wrap, Canvas, AMBER, BAR, BLUE, DIM, GREEN, LEFT, MIDDLE, PANEL, RED, WHITE};
use core::ffi::{c_char, CStr};

/// One of JC2FX's settings (its overlay.h `k_vars`).
#[repr(C)] #[derive(Clone, Copy)]
pub struct Var { name: *const c_char, value: *mut f32, lo: f32, hi: f32, what: *const c_char, key: *const c_char }
unsafe impl Send for Var {}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { None, Switch(Part), Stealth, Tactics, Reflex, Found(u32, i32), Build(usize), Send(usize), Take(usize), Move(usize), Dismiss(usize), Forget(usize), Research(usize), Wait(usize), Pay, Var(usize, f32), Gun(usize, f32), GunBack, Run(&'static CStr) }

struct Row { left: String, right: String, hint: String, enter: Act, side: Option<(Act, Act)>, head: bool, bar: Option<f32> }
fn row(left: impl Into<String>, right: impl Into<String>, hint: impl Into<String>, enter: Act) -> Row { Row { left: left.into(), right: right.into(), hint: hint.into(), enter, side: None, head: false, bar: None } }
fn head(s: impl Into<String>) -> Row { Row { head: true, ..row(s, "", "", Act::None) } }
const PAGES: [&str; 8] = ["RICO", "MOTHER BASE", "NEMESES", "INTEL", "GEAR", "GUNS", "PICTURE", "OPTIONS"];
const SHOWN: usize = 17;

pub struct Menu { pub open: bool, page: usize, at: usize, top: usize, was: [bool; 9], hold: f32, vars: Vec<(String, String, Var)>, run: Option<unsafe extern "C" fn(*const c_char)>, gang: usize, sure: Option<Act> }
impl Default for Menu { fn default() -> Menu { Menu { open: false, page: 0, at: 0, top: 0, was: [false; 9], hold: 0.0, vars: vec![], run: None, gang: 0, sure: None } } }

impl Menu {
    pub fn connect(&mut self, vars: &[Var], run: Option<unsafe extern "C" fn(*const c_char)>) {
        let s = |p: *const c_char| if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() };
        self.vars = vars.iter().filter(|v| !v.value.is_null()).map(|v| (s(v.name), s(v.what), *v)).collect(); self.run = run;
    }
    fn rows(&self, o: &Ops) -> Vec<Row> {
        let mut l = vec![]; let yes = |b: bool| if b { "on" } else { "off" };
        let far = |p: &Place| format!("{:.1} km", o.here().map_or(0.0, |m| flat(sub(p.pos, m))) / 1000.0);
        match self.page {
            0 => {
                let f = &o.fame; l.push(head("Fame")); l.push(Row { bar: Some(f.progress()), ..row(f.title(), format!("{:.0}", f.points), "Fame grows with everything you do and never goes away.", Act::None) });
                l.push(row("Known as", f.known_as(), "A ghost is recognised sooner. Against a butcher they wear armour.", Act::None)); l.push(row("They recognise you", format!("{:.0}% faster", (f.recognised() - 1.0) * 100.0), "", Act::None)); l.push(row("They hunt you", format!("{:.0}% longer", (f.hunted() - 1.0) * 100.0), "", Act::None));
                l.push(row("Soldiers withstand", format!("{:.0}% more", (f.armour() - 1.0) * 100.0), "", Act::None)); l.push(row("Men who give up or talk", format!("{:.0}%", f.fear() * 100.0), "Aim at the back of a man who has not noticed you.", Act::None));
                l.push(head("Body")); l.push(row("Adrenaline burst", o.rush_text(), "A chance each time: health back to half, twice the damage, little of theirs, for 30 to 60 seconds.", Act::None));
                l.push(head("Time and trouble")); let h = o.life.hour; for (i, (n, _)) in crate::mods::ops::life::HOURS.iter().enumerate() { l.push(row(format!("Wait until {n}"), if i == 0 { format!("it is {:02.0}:{:02.0}", h.floor(), (h.fract() * 60.0).floor()) } else { String::new() }, "Not in a restricted area, and not while they look for you. At night guards see less, and some of them doze.", Act::Wait(i))); }
                l.push(row("Pay to have the search called off", if o.searched() { format!("{:.0} cash", o.bribe()) } else { "nobody looks for you".into() }, "The cash comes out of Mother Base's stores.", Act::Pay));
            }
            1 => match o.base.place {
                None => {
                    l.push(head("Choose a conquered place")); let mut c: Vec<&Place> = o.places.all.iter().filter(|p| p.kind != Kind::Crate && (p.complete || o.taken.contains(&p.id))).collect(); c.sort_by(|a, b| (a.kind != Kind::Stronghold).cmp(&(b.kind != Kind::Stronghold)).then(a.id.cmp(&b.id)));
                    if c.is_empty() { l.push(row("You hold no base and no stronghold yet", "", "Finish a military base, airfield or port, or clear it of soldiers, or win a gang's stronghold.", Act::None)); }
                    for p in c { let gang = if p.kind == Kind::Stronghold && (1..=3).contains(&p.gang) { p.gang } else { GANGS[self.gang].0 }; let name = GANGS.iter().find(|g| g.0 == gang).map_or("", |g| g.1);
                        l.push(Row { side: (p.kind != Kind::Stronghold).then_some((Act::None, Act::None)), ..row(o.places.called(p.id), format!("{name}   {}", far(p)), "Left and right choose the gang that holds it for you. Enter makes it Mother Base.", Act::Found(p.id, gang)) }); }
                }
                Some(p) => {
                    let b = &o.base; l.push(head(format!("{}  -  held by the {}", o.places.called(p), b.gang_name()))); l.push(row("Stores", Base::list(&b.goods), "Bases you take, cargo, jobs and your teams fill them.", Act::None)); l.push(row("People", format!("{} of {}", b.staff.len(), b.room()), "Put a soldier to sleep and send him here: hold the talk key next to him.", Act::None));
                    l.push(head("Units")); for (u, (n, what)) in UNITS.iter().enumerate() { let price = b.price(u); let max = b.level[u] >= 5; let r = if max { "complete".into() } else { format!("build: {}", (0..4).map(|i| format!("{:.0} {}", price[i], GOODS[i])).collect::<Vec<_>>().join(", ")) };
                        l.push(Row { bar: Some(b.power(u)), ..row(format!("{n}  level {}  ({}/{})", b.level[u], b.count(u), b.beds(u)), if !max && !b.affords(&price) { format!("{r}  (not enough)") } else { r }, format!("Gives {what}."), Act::Build(u)) }); }
                    l.push(head("Research")); for (i, r) in RESEARCH.iter().enumerate() { let has = b.known & 1 << i != 0; l.push(row(r.0, if has { "done".into() } else { let p = Base::list(&r.4); b.lacks(i).map_or(p.clone(), |w| format!("{p}  ({w})")) }, format!("{}.", capital(r.1)), if has { Act::None } else { Act::Research(i) })); }
                    l.push(head("Jobs for you")); if b.jobs.is_empty() { l.push(row("Nothing right now", "", "New ones come in while you play.", Act::None)); }
                    for (i, j) in b.jobs.iter().enumerate() { let t = match j.job { Job::Take(p) => format!("Take {}", o.places.called(p)), Job::Cargo(p) => format!("Bring in the cargo {}", o.places.find(p).map_or(String::new(), |p| format!("({})", far(p)))), Job::Extract(n) => format!("Extract {n} more soldiers"), Job::Talk(n) => format!("Make {n} more men talk"), Job::Papers(_) => "Bring in an officer's documents".into(), Job::Escape(n) => format!("Shake off {n} more pursuits"), Job::Quiet(n) => format!("Put {n} more men down unseen") };
                        l.push(row(format!("{}{t}", if j.taken { "* " } else { "" }), Base::list(&j.pay), if j.taken { "Yours. Enter gives it back." } else { "Enter takes the job." }, Act::Take(i))); }
                    l.push(head(format!("Teams  ({} fighters free)", b.idle()))); for t in &b.teams { l.push(row(SORTIES[t.kind].0, format!("back in {:.0} min", (t.left / 60.0).ceil()), "", Act::None)); }
                    for (k, s) in SORTIES.iter().enumerate() { l.push(row(format!("Send: {}", s.0), format!("{} men, {:.0} min, {:.0}%: {}", s.1, s.2 / 60.0, b.odds(k) * 100.0, Base::list(&s.4)), "Teams come from the Combat unit. A failed job can cost a life.", Act::Send(k))); }
                    l.push(head("Staff")); for (i, h) in b.staff.iter().enumerate() { l.push(Row { side: Some((Act::Dismiss(i), Act::Move(i))), ..row(format!("{}  grade {}", h.name, h.grade()), UNITS[h.unit].0, "Right or Enter: next unit. Left twice: let go.", Act::Move(i)) }); }
                }
            },
            2 => {
                l.push(head(format!("Those who remember you  ({} alive)", o.foes.living()))); if o.foes.all.is_empty() { l.push(row("Nobody yet", "", "Whoever kills you, or lives through what you did to him, comes back.", Act::None)); }
                let mut v: Vec<_> = o.foes.all.iter().collect(); v.sort_by_key(|n| (!n.alive, 9 - n.level));
                for n in v { let t: Vec<String> = TRAITS.iter().filter(|t| n.has(t.0)).map(|t| format!("{} ({})", t.1, t.2)).collect(); l.push(Row { bar: n.alive.then_some((n.level + 1) as f32 / 6.0), ..row(format!("{}  -  {}", n.full_name(), n.title()), if n.alive { format!("killed you {}x, beaten {}x", n.won, n.lost) } else { "dead".into() }, t.join(", "), Act::None) }); }
            }
            3 => {
                l.push(head("What you were told")); if o.tips.is_empty() { l.push(row("Nothing yet", "", "Grab a man from behind and make him talk.", Act::None)); }
                for (i, t) in o.tips.iter().enumerate() { if let Some(p) = o.places.find(t.place) { l.push(row(if p.kind == Kind::Crate { "Cargo".into() } else { o.places.called(p.id) }, format!("{}   {}", p.kind.word(), far(p)), "Shown in the world. Enter forgets it.", Act::Forget(i))); } }
                l.push(head("Yours")); let mut n = 0; for p in o.places.all.iter().filter(|p| p.kind != Kind::Crate && (p.complete || o.taken.contains(&p.id))) { n += 1; if n <= 60 { l.push(row(o.places.called(p.id), format!("{}   {}", p.kind.word(), far(p)), "", Act::None)); } } if n == 0 { l.push(row("No base yet", "", "", Act::None)); }
            }
            4 => {
                use crate::gear::{kind, KINDS}; let (g, l_) = (&o.life.gear, &o.life); let key = crate::controls::name(crate::controls::Key::Silence);
                l.push(head(format!("Silencers  -  {} spare", g.spare))); for (i, k) in KINDS.iter().enumerate() { let (left, n) = g.left(i); let mine = l_.guns.contains(&k.gun);
                    l.push(Row { bar: Some(left), ..row(format!("{}{}", k.name, if l_.gun == k.gun { "  (in your hands)" } else if mine { "  (carried)" } else { "" }), if g.is_on(i) { format!("on, {n:.0} shots left") } else if left > 0.0 { format!("off, {n:.0} shots left") } else { "none fitted".into() }, format!("[{key}] with the gun in your hands puts it on and takes it off. A shot is then heard {:.0} metres away.", k.heard), Act::None) }); }
                let other: Vec<String> = l_.guns.iter().filter(|g| kind(**g).is_none()).map(|&g| capital(&crate::sight::of(&crate::sight::defaults(), g).name)).collect(); l.push(row("Carried without one", if other.is_empty() { "-".into() } else { other.join(", ") }, "Revolvers, shotguns, machine guns and launchers take no silencer.", Act::None));
                l.push(head("What Mother Base has made for you")); let have: Vec<_> = RESEARCH.iter().enumerate().filter(|r| o.base.known & 1 << r.0 != 0).collect(); if have.is_empty() { l.push(row("Nothing yet", "", "Research is on the page MOTHER BASE.", Act::None)); } for (_, r) in have { l.push(row(r.0, "in use", format!("{}.", capital(r.1)), Act::None)); }
            }
            5 => match crate::mods::aim::gun() {
                None => l.push(row("Take a gun in your hands first", "", "This page then shows its own aiming numbers.", Act::None)),
                Some(g) => {
                    use crate::sight::{FIELDS, ON_GUN, SIDE, TIME}; let name = capital(&g.name);
                    for (i, f) in FIELDS.iter().enumerate() {
                        match i { SIDE => l.push(head(format!("{name}  -  over the shoulder"))), ON_GUN => l.push(head(format!("{name}  -  down the sights"))), TIME => l.push(head(format!("{name}  -  feel"))), _ => {} }
                        let (what, v) = (f.what.rsplit_once(": ").map_or(f.what, |x| if i < ON_GUN || (11..13).contains(&i) { x.1 } else { f.what }), g.n[i]);
                        l.push(Row { side: Some((Act::Gun(i, -1.0), Act::Gun(i, 1.0))), bar: Some((v - f.lo) / (f.hi - f.lo)), ..row(capital(what), if f.step >= 1.0 { format!("{v:.0}") } else if f.step < 0.01 { format!("{v:.3}") } else { format!("{v:.2}") }, format!("Aim, then open this menu: the aim stays and shows every change. {} in JC2Mod_guns.ini.", f.key), Act::None) });
                    }
                    l.push(row("Put this gun back to the way it came", "", "Only the gun in your hands.", Act::GunBack));
                }
            },
            6 => {
                l.push(head("Picture (JC2FX)")); if self.vars.is_empty() { l.push(row("JC2FX is not connected", "", "The menu needs JC2FX 4.52 or newer.", Act::None)); }
                for (i, (n, what, v)) in self.vars.iter().enumerate() { let x = unsafe { *v.value }; let step = nice((v.hi - v.lo) / 40.0); l.push(Row { side: Some((Act::Var(i, -step), Act::Var(i, step))), bar: Some((x - v.lo) / (v.hi - v.lo).max(1e-6)), ..row(capital(what), format!("{x:.2}"), format!("Console name: {n}. Left and right change it at once."), Act::None) }); }
                if !self.vars.is_empty() { l.push(row("Save these settings", "", "Writes them into JC2FX.ini. Without this they last until you quit.", Act::Run(c"save"))); l.push(row("All effects on / off", "", "", Act::Run(c"fx"))); l.push(row("Stars, radar and markers on / off", "", "", Act::Run(c"hud"))); }
            }
            _ => {
                l.push(head("What the mod does")); for (p, key, name) in PARTS { l.push(row(name, yes(on(p)), format!("Until you quit. For good: {key}=0 or 1 in JC2Mod.ini."), Act::Switch(p))); }
                let s = police::states(); l.push(row("Stealth: guards need time to notice you", yes(s[1]), "", Act::Stealth)); l.push(row("Police and army tactics", yes(s[0]), "", Act::Tactics)); l.push(row("Slow motion when spotted", yes(s[2]), "", Act::Reflex));
                l.push(head("Keys")); use crate::controls::{name, Key::*}; let (sp, lmb) = (name(Dive), name(Fist));
                for (k, what) in [(name(Stance), "tap: crouch, stand up. Hold: lie down".to_string()), (sp.clone(), "moving, tap: dive. Hold: jump. Lying, with left or right: roll. Aiming: evade".into()), (lmb.clone(), "close to a man, not aiming: strike. Hold: grab, choke".into()), (name(Cqc), "the same, always".into()),
                    (name(Talk), "interrogate; pick a sleeping man up, put him down".into()), (name(Use), "hold next to a sleeping man: send him to Mother Base".into()), (name(Throw), "throw an empty magazine: guards look there".into()), (name(Silence), "silencer on, off".into()), (name(Walk), "hold: walk slowly".into()), (name(Prone), "lie down, get up".into()), (format!("{} / {}", name(Menu), name(Menu2)), "this menu".into())] { l.push(row(what, k, "Change it in JC2Mod.ini.", Act::None)); }
            }
        }
        l
    }
    /// menu key, up, down, left, right, enter, escape, previous page, next page
    pub fn keys(&mut self, now: [bool; 9], dt: f32, o: &Ops) -> Option<Act> {
        let mut new = [false; 9]; for i in 0..9 { new[i] = now[i] && !self.was[i]; }
        let arrow = (1..5).find(|&i| now[i] && self.was[i]); self.hold = if arrow.is_some() { self.hold + dt } else { 0.0 }; if self.hold > 0.35 { self.hold -= 0.06; if let Some(i) = arrow { new[i] = true; } } self.was = now;
        if new[0] { self.open = !self.open; self.sure = None; } if !self.open { return None; } if new[6] { self.open = false; return None; }
        if new[7] || new[8] { self.page = (self.page + if new[8] { 1 } else { PAGES.len() - 1 }) % PAGES.len(); self.at = 0; self.top = 0; self.sure = None; }
        let rows = self.rows(o); let n = rows.len(); let stop = |r: &Row| !r.head;
        if self.at >= n || !stop(&rows[self.at]) { self.at = rows.iter().position(stop).unwrap_or(0); }
        for (k, d) in [(1usize, -1i32), (2, 1)] { if new[k] { let mut i = self.at as i32; loop { i += d; if i < 0 || i >= n as i32 { break; } if stop(&rows[i as usize]) { self.at = i as usize; self.sure = None; break; } } } }
        if self.at < self.top + 1 { self.top = self.at.saturating_sub(1); } if self.at >= self.top + SHOWN { self.top = self.at + 1 - SHOWN; }
        let r = &rows[self.at]; let mut act = Act::None;
        if new[5] { act = r.enter; }
        if let Some((a, b)) = r.side { if new[3] { act = a; } if new[4] { act = b; } if (new[3] || new[4]) && matches!(r.enter, Act::Found(..)) { self.gang = (self.gang + if new[4] { 1 } else { 2 }) % 3; } }
        if matches!(act, Act::Dismiss(_)) && self.sure != Some(act) { self.sure = Some(act); return None; }
        self.sure = None;
        match act {
            Act::None => None,
            Act::Gun(i, by) => { crate::mods::aim::change(i, by); None }
            Act::GunBack => { crate::mods::aim::reset(); None }
            Act::Var(i, by) => { if let Some((_, _, v)) = self.vars.get(i) { unsafe { let x = (*v.value + by).clamp(v.lo, v.hi); *v.value = (x / by.abs()).round() * by.abs(); if *v.value > v.hi || *v.value < v.lo { *v.value = x; } } } None }
            Act::Run(c) => { if let Some(f) = self.run { unsafe { f(c.as_ptr()) } } None }
            a => Some(a),
        }
    }
    pub fn draw(&self, c: &mut Canvas, o: &Ops) {
        if !self.open { return; }
        // what you change on these two pages is in the middle of the screen, so the panel stands beside it
        let beside = self.page == 5 || self.page == 6; let (at, w0, x) = if beside { (LEFT, 800.0, 24.0) } else { (MIDDLE, 1240.0, -620.0) }; let (y, mid, k) = (130.0, x + w0 / 2.0, if beside { 0.86 } else { 1.0 }); let fits = ((w0 - 330.0) / (9.45 * 19.0 / 17.0 * k)) as usize; c.rect(at, x, y, w0, 820.0, PANEL); c.rect(at, x, y, w0, 3.0, BLUE);
        let mut px = x + 34.0; for (i, p) in PAGES.iter().enumerate() { let me = i == self.page; c.text(at, px, y + 22.0, 22.0 * if beside { 0.72 } else { 1.0 }, if me { WHITE } else { fade(DIM, 0.7) }, p); let w = p.len() as f32 * 12.4 * if beside { 0.72 } else { 1.0 }; if me { c.rect(at, px, y + 54.0, w, 3.0, BLUE); } px += w + if beside { 28.0 } else { 44.0 }; }
        let rows = self.rows(o); let mut ry = y + 80.0;
        for (i, r) in rows.iter().enumerate().skip(self.top).take(SHOWN) {
            if r.head { c.text(at, x + 34.0, ry + 10.0, 18.0, AMBER, &r.left.to_uppercase()); c.rect(at, x + 34.0, ry + 34.0, w0 - 68.0, 1.0, fade(AMBER, 0.4)); ry += 38.0; continue; }
            if i == self.at { c.rect(at, x + 20.0, ry, w0 - 40.0, 34.0, BAR); }
            c.text(at, x + 38.0, ry + 7.0, 19.0 * k, WHITE, &if r.bar.is_some() { r.left.chars().take(fits).collect::<String>() } else { r.left.clone() }); let right: String = r.right.chars().take(70).collect(); let w = right.chars().count() as f32 * 9.45;
            let long = if beside { 110.0 } else { 180.0 }; let bx = x + w0 - 40.0 - long; if let Some(b) = r.bar { c.bar(at, bx, ry + 14.0, long, 7.0, b, if self.page == 2 { RED } else { GREEN }); } c.text(at, (if r.bar.is_some() { bx - 20.0 } else { x + w0 - 38.0 }) - w, ry + 8.0, 17.0, DIM, &right); ry += 36.0;
        }
        if self.top + SHOWN < rows.len() { c.label(at, mid, y + 748.0, 16.0, DIM, "v  more  v"); }
        if let Some(r) = rows.get(self.at) { let h = if self.sure.is_some() { "Press left again to let this person go." } else { &r.hint }; for (i, s) in wrap(h, if beside { 78 } else { 110 }).iter().take(2).enumerate() { c.text(at, x + 38.0, y + 766.0 + i as f32 * 20.0, 16.0, if self.sure.is_some() { RED } else { DIM }, s); } }
        c.label(at, mid, y + 830.0, 16.0, DIM, if beside { "Q/E pages    Up/Down choose    Left/Right change    Enter do it    Esc close" } else { "Q / E  pages      Up / Down  choose      Left / Right  change      Enter  do it      Esc  close" });
    }
}
fn nice(v: f32) -> f32 { let p = 10f32.powf(v.max(1e-4).log10().floor()); let m = v / p; p * if m < 1.5 { 1.0 } else if m < 3.5 { 2.0 } else if m < 7.5 { 5.0 } else { 10.0 } }
fn capital(s: &str) -> String { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() }

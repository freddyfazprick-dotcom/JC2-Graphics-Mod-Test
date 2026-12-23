//! Settlements, bases, strongholds and crates, as the game's map icons have them.
//!
//! From the disassembly (Steam 2026-12 layout):
//!   icons       *0x1190c6c: three vectors of pointers at +0x28, +0x38 and +0x48
//!   icon        +8 its type (+4 kind, +6 gang, +0xc flags: 1 done), +0x10 position, +0x1c hash of its name, +0x24 kind,
//!               +0x30 flags; settlements also: +0x54 row of the settlement table, +0x60 things to do, +0x62 done; flag
//!               0x10 = complete (0x68a280)
//!   settlements *0x1190498: +0x14 count, +0x18 rows of 0x28 bytes: name's hash, +4 kind, +8 discovered, +0xc text id
use crate::iat::get;
use crate::mem::{p, u, v3};
use crate::tactics::{flat, sub, V3};

const ICONS: usize = 0x0119_0c6c;
const TABLE: usize = 0x0119_0498;
const SETTLEMENT: u32 = 0x00eb_9064;
const STRONGHOLD: u32 = 0x00eb_9088;
const PLAIN: u32 = 0x00eb_8dd8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind { #[default] Base, Airfield, Port, Stronghold, Crate }
impl Kind { pub fn word(self) -> &'static str { match self { Kind::Base => "military base", Kind::Airfield => "military airfield", Kind::Port => "military port", Kind::Stronghold => "gang stronghold", Kind::Crate => "crate" } } }
#[derive(Clone, Debug, Default)]
pub struct Place { pub id: u32, pub kind: Kind, pub gang: i32, pub pos: V3, pub done: u32, pub all: u32, pub complete: bool, pub flags: u32, pub name: Option<String>, pub row: usize }

#[derive(Default)]
pub struct Places { pub all: Vec<Place>, next: usize, building: Vec<Place>, pub rounds: u32 }
fn read(icon: usize) -> Option<Place> {
    let class = u(icon)?; if !matches!(class, SETTLEMENT | STRONGHOLD | PLAIN) { return None; }
    let (kind, flags, id) = (u(icon + 0x24)?, u(icon + 0x30)?, u(icon + 0x1c)?);
    let kind = match (class, kind) { (PLAIN, 8..=10) => Kind::Crate, (PLAIN, _) => return None, (_, 24) => Kind::Base, (_, 25) => Kind::Airfield, (_, 26) => Kind::Port, (_, 32) => Kind::Stronghold, _ => return None };
    let pos = v3(icon + 0x10)?; if id == 0 || pos == [0.0; 3] { return None; }
    let (gang, look) = p(icon + 8).map(|t| (get::<u16>(t + 6).unwrap_or(0) as i32, u(t + 0xc).unwrap_or(0))).unwrap_or((0, 0));
    let mut l = Place { id, kind, gang, pos, flags, ..Place::default() };
    if kind != Kind::Crate {
        let row = u(icon + 0x54)? as usize; let t = p(TABLE)?; if row < u(t + 0x14)? as usize { l.row = p(t + 0x18)? + row * 0x28; }
        l.all = get::<u16>(icon + 0x60)? as u32; l.done = get::<u16>(icon + 0x62)? as u32; l.complete = flags & 0x10 != 0 || kind == Kind::Stronghold && look & 1 != 0;
    }
    Some(l)
}
impl Places {
    /// A few icons each tick; a round of all of them takes about a third of a second.
    pub fn step(&mut self, most: usize) {
        let Some(h) = p(ICONS) else { self.next = 0; self.building.clear(); return };
        let lists = [0x28, 0x38, 0x48].map(|o| match (u(h + o), u(h + o + 4)) { (Some(b), Some(e)) if e >= b && b >= 0x10000 && (e - b) % 4 == 0 && e - b < 40_000 => (b as usize, ((e - b) / 4) as usize), _ => (0, 0) });
        let all: usize = lists.iter().map(|l| l.1).sum();
        for _ in 0..most {
            if self.next >= all {
                if all > 0 { let mut new = std::mem::take(&mut self.building); for n in &mut new { if n.kind != Kind::Crate { n.name = self.find(n.id).and_then(|o| o.name.clone()); } } self.all = new; self.rounds += 1; }
                self.next = 0; self.building.clear(); return;
            }
            let mut i = self.next; self.next += 1;
            for (b, n) in lists { if i < n { if let Some(x) = p(b + i * 4).and_then(read) { self.building.push(x); } break; } i -= n; }
        }
    }
    pub fn find(&self, id: u32) -> Option<&Place> { self.all.iter().find(|x| x.id == id) }
    pub fn nearest(&self, at: V3, ok: impl Fn(&Place) -> bool) -> Option<(f32, &Place)> { self.all.iter().filter(|x| ok(x)).map(|x| (flat(sub(x.pos, at)), x)).min_by(|a, b| a.0.total_cmp(&b.0)) }
    /// Asks the game for the names that are still missing (simulation thread only), one at a time.
    pub fn name(&mut self, id: u32) {
        if let Some(l) = self.all.iter_mut().find(|x| x.id == id && x.name.is_none() && x.row != 0) { l.name = Some(crate::native::settlement_name(l.row).unwrap_or_else(|| l.kind.word().into())); }
    }
    pub fn called(&self, id: u32) -> String { self.find(id).map(|l| l.name.clone().unwrap_or_else(|| l.kind.word().into())).unwrap_or_else(|| "an unknown place".into()) }
}

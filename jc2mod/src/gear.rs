//! Silencers: which guns take one, how far a silenced shot still carries, and how long the thing lasts. The rules only;
//! mods/ops.rs counts the shots and hush.rs turns the sound down.
use crate::save::{field, Save};

pub struct Kind { pub gun: u32, pub name: &'static str, pub heard: f32, pub life: f32, pub long: f32, pub thick: f32, pub end: [f32; 3] }
/// Guns that take a silencer (their number in weapons.bin), metres a shot carries with it, shots it lasts, its length and radius,
/// and where the barrel ends on the gun's own axes (metres; it points along -z).
/// A revolver lets the noise out beside the barrel, and nobody has made one for a shotgun or a machine gun here.
pub const KINDS: [Kind; 4] = [Kind { gun: 2, name: "Pistol", heard: 9.0, life: 45.0, long: 0.16, thick: 0.0155, end: [0.0, 0.113, -0.268] }, Kind { gun: 5, name: "Submachine gun", heard: 13.0, life: 100.0, long: 0.19, thick: 0.017, end: [-0.0015, 0.122, -0.449] },
    Kind { gun: 11, name: "Assault rifle", heard: 19.0, life: 70.0, long: 0.21, thick: 0.0185, end: [0.0, 0.125, -0.690] }, Kind { gun: 14, name: "Sniper rifle", heard: 25.0, life: 14.0, long: 0.27, thick: 0.020, end: [0.0025, 0.115, -0.948] }];
/// He never carries more spare ones than this.
pub const MOST: u32 = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Gear { on: [bool; 4], left: [f32; 4], pub spare: u32, pub tough: bool }
impl Default for Gear { fn default() -> Gear { Gear { on: [false; 4], left: [0.0; 4], spare: 4, tough: false } } }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said { On, Off, None, Never }

pub fn kind(gun: u32) -> Option<usize> { KINDS.iter().position(|k| k.gun == gun) }
impl Gear {
    /// Screws it on or takes it off. A new one comes out of the bag when the old one is worn out.
    pub fn toggle(&mut self, gun: u32) -> Said {
        let Some(i) = kind(gun) else { return Said::Never };
        if self.on[i] { self.on[i] = false; return Said::Off; }
        if self.left[i] <= 0.0 { if self.spare == 0 { return Said::None; } self.spare -= 1; self.left[i] = 1.0; }
        self.on[i] = true; Said::On
    }
    pub fn quiet(&self, gun: u32) -> Option<usize> { kind(gun).filter(|&i| self.on[i] && self.left[i] > 0.0) }
    /// One shot. True when that was its last: the next spare one goes on by itself, if there is one.
    pub fn fired(&mut self, gun: u32) -> bool {
        let Some(i) = self.quiet(gun) else { return false };
        self.left[i] -= 1.0 / (KINDS[i].life * if self.tough { 2.0 } else { 1.0 }); if self.left[i] > 1e-4 { return false; }
        if self.spare > 0 { self.spare -= 1; self.left[i] = 1.0; } else { self.left[i] = 0.0; self.on[i] = false; } true
    }
    /// How far a shot is heard with it; it leaks a little more towards its end.
    pub fn heard(&self, gun: u32) -> Option<f32> { self.quiet(gun).map(|i| KINDS[i].heard * (1.0 + 0.4 * (1.0 - self.left[i] * 4.0).max(0.0))) }
    /// 0-1: what is left of it, and the shots that makes.
    pub fn left(&self, i: usize) -> (f32, f32) { (self.left[i], (self.left[i] * KINDS[i].life * if self.tough { 2.0 } else { 1.0 }).ceil()) }
    pub fn is_on(&self, i: usize) -> bool { self.on[i] }
    /// Returns how many of them he could take.
    pub fn found(&mut self, n: u32) -> u32 { let got = n.min(MOST - self.spare.min(MOST)); self.spare += got; got }
    pub fn store(&self, s: &mut Save) { s.put("silencers", self.spare); for i in 0..4 { s.row("silencer", &[&(self.on[i] as u32), &self.left[i]]); } }
    pub fn load(s: &Save, tough: bool) -> Gear {
        let mut g = Gear { tough, ..Gear::default() }; if let Some(n) = s.get::<u32>("silencers") { g.spare = n.min(MOST); }
        for (i, r) in s.rows("silencer").iter().take(4).enumerate() { g.left[i] = field::<f32>(r, 1).clamp(0.0, 1.0); g.on[i] = field::<u32>(r, 0) != 0 && g.left[i] > 0.0; } g
    }
}

/// The silencer as JC2FX draws it (its overlay.h `OvTube`): the middle of its two ends as the camera sees them, x to the
/// right, y up, z backwards, in metres. `on` = 0: there is none.
#[repr(C)] #[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Jc2Tube { pub on: u32, pub from: [f32; 3], pub to: [f32; 3], pub thick: f32 }
/// Both matrices as the game keeps them: rows right, up, back, place.
pub fn tube(cam: &[f32; 16], gun: &[f32; 16], k: &Kind) -> Option<Jc2Tube> {
    let world = |p: [f32; 3]| [0, 1, 2].map(|i| gun[12 + i] - cam[12 + i] + p[0] * gun[i] + p[1] * gun[4 + i] + p[2] * gun[8 + i]);
    let seen = |p: [f32; 3]| { let w = world(p); [0, 1, 2].map(|r| w[0] * cam[r * 4] + w[1] * cam[r * 4 + 1] + w[2] * cam[r * 4 + 2]) };
    let t = Jc2Tube { on: 1, from: seen(k.end), to: seen([k.end[0], k.end[1], k.end[2] - k.long]), thick: k.thick }; let far = t.from.iter().chain(&t.to).fold(0.0f32, |a, v| if v.is_finite() { a.max(v.abs()) } else { f32::MAX }); (far < 30.0).then_some(t)
}

/// The names the game's sound bank gives to shots (weapons.fev), and to the echoes that belong to them.
pub fn is_shot(name: &str) -> bool {
    let n = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    ["ar_lowrate", "ar_midrate", "ar_highrate", "smg_lowrate", "smg_midrate", "smg_highrate", "signaturegun_shot", "pistol_shot", "sniper"].iter().any(|s| n.starts_with(s)) || is_echo(&n)
}
pub fn is_echo(name: &str) -> bool { let n = name.to_ascii_lowercase(); n.starts_with("slapback") || n.starts_with("earlyreflection") || n.ends_with("_acoustics") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn on_off_and_worn_out() {
        let mut g = Gear::default(); assert_eq!(g.toggle(13), Said::Never); assert_eq!(g.toggle(2), Said::On); assert_eq!((g.spare, g.quiet(2), g.quiet(11)), (3, Some(0), None));
        for _ in 0..10 { assert!(!g.fired(2)); } assert_eq!(g.left(0).1, 35.0); assert_eq!(g.toggle(2), Said::Off); assert!(!g.fired(2) && g.heard(2).is_none()); assert_eq!(g.toggle(2), Said::On); assert_eq!((g.spare, g.left(0).1), (3, 35.0), "the same one goes back on");
        let mut n = 0; while !g.fired(2) { n += 1; } assert_eq!(n, 34); assert_eq!((g.spare, g.left(0).1, g.is_on(0)), (2, 45.0, true)); g.spare = 0; while !g.fired(2) {} assert!(!g.is_on(0)); assert_eq!(g.toggle(2), Said::None);
        assert_eq!(g.found(20), 12); assert_eq!(g.found(1), 0); g.tough = true; g.toggle(11); assert_eq!(g.left(2).1, 140.0);
        let mut s = Save::default(); g.store(&mut s); assert_eq!(Gear::load(&Save::read(&s.text()), true), g); assert_eq!(Gear::load(&Save::default(), false), Gear::default());
    }
    #[test] fn sits_on_the_barrel() {
        let one = |at: [f32; 3]| [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, at[0], at[1], at[2], 1.0]; let t = tube(&one([100.0, 50.0, 7.0]), &one([100.3, 49.8, 5.0]), &KINDS[2]).unwrap();
        for (a, b) in t.from.iter().zip([0.3, -0.075, -2.69]) { assert!((a - b).abs() < 1e-4, "{t:?}"); } assert!((t.to[2] - t.from[2] + 0.21).abs() < 1e-4);
        let turned = [0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]; let t = tube(&turned, &turned, &KINDS[0]).unwrap(); assert!((t.from[2] + 0.268).abs() < 1e-5 && (t.from[1] - 0.113).abs() < 1e-5, "the camera turns with it"); assert!(tube(&one([0.0; 3]), &one([500.0, 0.0, 0.0]), &KINDS[0]).is_none());
    }
    #[test] fn leaks_at_the_end() { let mut g = Gear::default(); g.toggle(14); let a = g.heard(14).unwrap(); for _ in 0..13 { g.fired(14); } assert!(g.heard(14).unwrap() > a * 1.1 && g.heard(14).unwrap() < 40.0); }
    #[test] fn the_games_sounds() { for n in ["AR_MidRate", "weapons/player/Pistol_Shot", "Sniper", "SlapBack_OpenField_FarOff", "Revolver_Acoustics"] { assert!(is_shot(n), "{n}"); } for n in ["Rain_Water", "Shotgun_Shot", "MiniGun_Fire", "Rocket Launcher Shot", "Reload"] { assert!(!is_shot(n), "{n}"); } }
}

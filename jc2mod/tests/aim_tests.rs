//! mods/aim.rs against the same stand-in: the camera of the game over Rico's shoulder, a gun in his hands, and what the
//! mod makes of it frame by frame.
use super::*;
use crate::sight::{self, M4};
const DT: f32 = 1.0 / 60.0; const PRESET: usize = 0x2000_0000; const MGR: usize = 0x2100_0000; const CAMS: usize = 0x2200_0000; const CAM: usize = 0x2210_0000; const GUN: usize = 0x2300_0000; const SET: usize = 0x2310_0000; const INV: usize = 0x2320_0000;
fn turned(yaw: f32, pitch: f32, p: V3) -> M4 { let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos()); [cy, 0.0, -sy, 0.0, sy * sp, cp, cy * sp, 0.0, sy * cp, -sp, cy * cp, 0.0, p[0], p[1], p[2], 1.0] }
struct Aim { g: Game, player: usize }
impl Aim {
    fn new(kind: u32) -> Aim {
        let g = Game::start(0); let player = ru(ru(0x118fb24) + 0x3570); for (a, n) in [(PRESET, 0x178 * 2), (MGR, 0x400), (CAMS, 0x40), (CAM, 0x800), (GUN, 0x400), (SET, 0x40), (INV, 0x100)] { map(a, n); } map(0x1190000, 0x2000);
        for (i, (id, look, pos, s)) in aimtable::PRESETS.iter().enumerate() { let a = PRESET + i * 0x178; wu(a, *id as usize); wv(a + 0x30, *look); wv(a + 0x84, *pos); wf(a + 0xe4, *s); }
        wu(0x11900f8, MGR); wu(MGR + 0x40, PRESET); wu(MGR + 0x44, PRESET + 2 * 0x178); wu(MGR + 0x18, 0); wu(MGR + 0x10, 0); wu(0x11919f4, CAMS); wu(CAMS + 0x10, CAM);
        wu(g.me + 0x484, INV); wu(INV + 0x64, 3); wu(INV + 0x4c, GUN); wu(GUN + 4, 0xe3830c); wu(GUN + 0x224, SET); wu(SET, kind as usize); aimreal::start_for_test(); wu(player + 0x300, 0); Aim { g, player }
    }
    /// One frame of the game: its camera, the gun in his hands a little out of line, then the mod.
    fn frame(&mut self, k: &[i32], yaw: f32, pitch: f32) {
        *safemode::DOWN.lock().unwrap() = k.iter().copied().chain([255]).collect(); let p = rv(self.g.me + 0x18c); assert!(poke(CAM + 0x24, turned(yaw, pitch, [p[0] + 0.5, p[1] + 1.6, p[2] + 2.0]))); assert!(poke(CAM + 0x264, get::<M4>(CAM + 0x24).unwrap())); wf(CAM + 0x624, 0.5);
        assert!(poke(GUN + 0x54, turned(yaw + 0.1, pitch - 0.08, [p[0] + 0.15, p[1] + 1.35, p[2] - 0.3]))); aimreal::camera(DT); aimreal::frame(DT);
    }
    fn run(&mut self, k: &[i32], secs: f32, yaw: f32, pitch: f32) { for _ in 0..(secs / DT).round() as i32 { self.frame(k, yaw, pitch); } }
    fn view(&self) -> f32 { rf(MGR + 0x18c + 0x70).to_degrees() }
}
/// Where the gun's sight point is on screen, in degrees.
fn on_screen(kind: u32) -> [f32; 2] {
    let g = sight::of(&sight::defaults(), kind); let (c, w) = (get::<M4>(CAM + 0x264).unwrap(), get::<M4>(GUN + 0x54).unwrap()); let s = [g.n[sight::X], g.n[sight::Y], g.n[sight::Z]];
    let d: V3 = std::array::from_fn(|k| (0..3).map(|i| s[i] * w[i * 4 + k]).sum::<f32>() + w[12 + k] - c[12 + k]); let a = |i: usize| (0..3).map(|k| d[k] * c[i * 4 + k]).sum::<f32>(); [(a(0) / -a(2)).atan().to_degrees(), (a(1) / -a(2)).atan().to_degrees()]
}
#[test] fn from_the_hip_to_the_sights() {
    for kind in [2u32, 4, 5, 6, 11, 13, 14, 16, 17, 28, 66, 3] {
        let mut a = Aim::new(kind); let d = sight::of(&sight::defaults(), kind); a.run(&[], 0.2, 0.0, 0.0); assert_eq!(rf(CAM + 0x624), 0.5, "not aiming nothing changes"); assert_eq!(rv(CAM + 0x264 + 48), rv(CAM + 0x24 + 48));
        wu(a.player + 0x300, 1); a.run(&[], 0.6, 0.4, 0.2); assert!((a.view() - d.n[sight::VIEW]).abs() < 0.2, "{} {}", d.name, a.view()); assert_eq!(rf(CAM + 0x624), 0.5);
        let mut last = a.view(); a.run(&[86], 0.05, 0.4, 0.2); for _ in 0..60 { a.frame(&[], 0.4, 0.2); assert!(a.view() <= last + 1e-3, "raising the sights never zooms out"); last = a.view(); }
        assert!((last - d.n[sight::SIGHT]).abs() < 0.2, "{last}"); assert_eq!(rf(CAM + 0x624), 0.1, "or the gun is cut away"); let s = on_screen(kind); let sway = d.n[sight::SWAY] + 0.05; assert!(s[0].abs() < sway && s[1].abs() < sway, "{} {s:?}", d.name); assert_eq!(rv(CAM + 0x24 + 48), rv(CAM + 0x264 + 48));
        assert_eq!(get::<M4>(CAM + 0x264).unwrap()[..12], turned(0.4, 0.2, [0.0; 3])[..12], "the direction stays the player's");
        // looking around and shooting keep it there
        a.run(&[], 0.3, 2.0, -0.6); let s = on_screen(kind); assert!(s[0].abs() < sway && s[1].abs() < sway); wu(a.g.me + 0xa08, 1000); a.run(&[], 0.05, 2.0, -0.6); wu(a.g.me + 0xa08, 1090); let mut far = 0.0f32; for _ in 0..6 { a.frame(&[], 2.0, -0.6); far = far.max(on_screen(kind)[1].abs()); } a.run(&[], 1.0, 2.0, -0.6); assert!(on_screen(kind)[1].abs() < sway, "it comes back"); assert!(far < 3.0, "{far}");
        // letting go, and the next aim starts where this one was
        wu(a.player + 0x300, 0); a.run(&[], 0.2, 0.0, 0.0); assert_eq!(rf(CAM + 0x624), 0.5); wu(a.player + 0x300, 1); a.run(&[], 0.6, 0.0, 0.0); assert_eq!(rf(CAM + 0x624), 0.1); a.run(&[86], 0.05, 0.0, 0.0); a.run(&[], 0.8, 0.0, 0.0); assert_eq!(rf(CAM + 0x624), 0.5, "the key goes back to the shoulder");
    }
}
#[test] fn guns_without_sights_use_his_eye() {
    let mut a = Aim::new(26); wu(a.player + 0x300, 1); a.run(&[86], 0.05, 0.0, 0.0); a.run(&[], 0.8, 0.0, 0.0); let (c, p) = (rv(CAM + 0x264 + 48), rv(a.g.me + 0x18c)); assert!((c[1] - p[1] - 1.63).abs() < 0.02 && (p[2] - c[2] - 0.17).abs() < 0.02, "{c:?} {p:?}");
    // a gun that points somewhere else (reloading): the same
    let mut a = Aim::new(11); wu(a.player + 0x300, 1); a.run(&[86], 0.05, 0.0, 0.0); a.run(&[], 0.8, 0.0, 0.0); assert!(poke(GUN + 0x54, turned(1.4, 0.0, [0.0, 11.0, 0.0]))); let was = get::<M4>(GUN + 0x54).unwrap(); assert!(poke(CAM + 0x264, turned(0.0, 0.0, [0.5, 11.6, 2.0]))); aimreal::camera(DT); assert_eq!(get::<M4>(GUN + 0x54).unwrap(), was);
    // no gun, no camera, no person: nothing happens
    wu(INV + 0x4c, 0); a.run(&[], 0.1, 0.0, 0.0); wu(0x11919f4, 0); aimreal::camera(DT); wu(CAMS + 0x10, 0); aimreal::camera(DT); wu(0x118fb24, 0); aimreal::camera(DT); aimreal::frame(DT);
}
#[test] fn every_gun_keeps_its_own_numbers() {
    let mut a = Aim::new(11); wu(a.player + 0x300, 1); a.run(&[], 0.5, 0.0, 0.0); let f = module_dir().join("JC2Mod_guns.ini"); let t = std::fs::read_to_string(&f).unwrap(); assert!(t.contains("; assault rifle") && t.contains("[14]"));
    aimreal::change(sight::VIEW, -5.0); assert_eq!(aimreal::gun().unwrap().n[sight::VIEW], 13.0); a.run(&[], 1.2, 0.0, 0.0); assert!((a.view() - 13.0).abs() < 0.1, "{}", a.view()); assert!(std::fs::read_to_string(&f).unwrap().contains("ShoulderView=13"), "written");
    wu(SET, 2); a.run(&[], 0.5, 0.0, 0.0); assert!((a.view() - 20.0).abs() < 0.1, "the pistol is as it was"); wu(SET, 11); a.run(&[], 0.5, 0.0, 0.0); aimreal::reset(); a.run(&[], 0.8, 0.0, 0.0); assert!((a.view() - 18.0).abs() < 0.1);
    std::thread::sleep(std::time::Duration::from_millis(20)); std::fs::write(&f, "[11]\nShoulderView=10\n").unwrap(); a.run(&[], 2.0, 0.0, 0.0); assert!((a.view() - 10.0).abs() < 0.1, "edited while the game runs: {}", a.view());
    for i in 0..sight::COUNT { for s in [-1000.0, 1000.0] { aimreal::change(i, s); a.run(&[86], 0.05, 0.3, 0.1); a.run(&[], 0.3, 0.3, 0.1); assert!((0..3).all(|k| rv(CAM + 0x264 + 48)[k].is_finite())); } }
}

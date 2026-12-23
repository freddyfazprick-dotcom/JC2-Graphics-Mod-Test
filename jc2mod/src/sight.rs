//! Aiming, gun by gun: every weapon's own numbers, the file they are kept in, and where the eye goes when Rico looks down
//! the sights. Pure code without Windows calls.
//!
//! The sight points were measured on the game's own weapon models: x to the right, y up, z back from the grip, in metres.
//! The eye is not put at a fixed spot of the body: it goes behind the front sight of the gun as it is in Rico's hands in
//! this frame, so the sights are in the middle of the screen in every stance and step.
pub type M4 = [f32; 16];

/// One gun. `n` holds the numbers in the order of FIELDS.
#[derive(Clone, PartialEq, Debug)]
pub struct Gun { pub kind: u32, pub name: String, pub n: [f32; COUNT] }
pub const COUNT: usize = 16;
pub struct Field { pub key: &'static str, pub what: &'static str, pub lo: f32, pub hi: f32, pub step: f32 }
const fn f(key: &'static str, what: &'static str, lo: f32, hi: f32, step: f32) -> Field { Field { key, what, lo, hi, step } }
pub const SIDE: usize = 0; pub const HEIGHT: usize = 1; pub const BACK: usize = 2; pub const VIEW: usize = 3; pub const SPEED: usize = 4;
pub const ON_GUN: usize = 5; pub const X: usize = 6; pub const Y: usize = 7; pub const Z: usize = 8; pub const EYE: usize = 9; pub const RISE: usize = 10; pub const SIGHT: usize = 11; pub const SIGHT_SPEED: usize = 12;
pub const TIME: usize = 13; pub const KICK: usize = 14; pub const SWAY: usize = 15;
pub const FIELDS: [Field; COUNT] = [
    f("ShoulderSide", "over the shoulder: how far to the side of Rico, m", 0.1, 1.2, 0.02), f("ShoulderHeight", "over the shoulder: higher or lower than the game's, m", -0.5, 0.6, 0.02), f("ShoulderBack", "over the shoulder: how far behind him, m", 0.6, 4.0, 0.1),
    f("ShoulderView", "over the shoulder: field of view, degrees (less = closer)", 6.0, 40.0, 1.0), f("ShoulderMouse", "over the shoulder: mouse speed (1 = as on screen without aiming)", 0.2, 3.0, 0.05),
    f("Sights", "eye: 1 = behind the gun's sights, 0 = Rico's own", 0.0, 1.0, 1.0),
    f("SightX", "middle of the screen: right of the grip, m", -0.3, 0.3, 0.002), f("SightY", "middle of the screen: above the grip, m", -0.1, 0.5, 0.002), f("SightZ", "middle of the screen: behind the grip, m (- ahead)", -1.3, 0.8, 0.01),
    f("EyeDistance", "from the eye to that point, m", 0.2, 1.5, 0.02), f("EyeRise", "eye higher than that point, m: looks over the gun", -0.05, 0.1, 0.002), f("SightView", "down the sights: field of view, degrees", 4.0, 40.0, 1.0), f("SightMouse", "down the sights: mouse speed", 0.2, 3.0, 0.05),
    f("SightTime", "seconds until the sights are up", 0.03, 1.0, 0.02), f("Kick", "how far the gun jumps with a shot, degrees", 0.0, 8.0, 0.2), f("Sway", "how much the gun moves with his breath, degrees", 0.0, 1.0, 0.02)];

fn gun(kind: u32, name: &str, shoulder: [f32; 3], on: f32, at: [f32; 3], eye: [f32; 2], view: f32, feel: [f32; 3]) -> Gun {
    Gun { kind, name: name.into(), n: [0.46, shoulder[0], shoulder[1], shoulder[2], 1.0, on, at[0], at[1], at[2], eye[0], eye[1], view, 1.0, feel[0], feel[1], feel[2]] }
}
/// Every hand weapon of weapons.bin by its type there; the last one stands for any other.
pub fn defaults() -> Vec<Gun> {
    vec![gun(2, "pistol", [0.05, 1.8, 20.0], 1.0, [0.0, 0.139, -0.262], [0.70, 0.006], 18.0, [0.14, 2.6, 0.10]),
        gun(4, "revolver", [0.05, 1.8, 19.0], 1.0, [0.0, 0.146, -0.300], [0.72, 0.006], 17.0, [0.18, 5.0, 0.12]),
        gun(6, "sawed-off shotgun", [0.05, 1.9, 20.0], 1.0, [0.0, 0.146, -0.120], [0.55, 0.010], 19.0, [0.16, 6.0, 0.14]),
        gun(5, "submachine gun", [0.05, 1.8, 20.0], 1.0, [0.0, 0.200, -0.390], [0.80, 0.006], 17.0, [0.15, 0.9, 0.10]),
        gun(13, "shotgun", [0.05, 1.9, 20.0], 1.0, [0.0, 0.146, -0.680], [0.78, 0.012], 18.0, [0.22, 4.4, 0.08]),
        gun(11, "assault rifle", [0.05, 1.8, 18.0], 1.0, [0.0, 0.183, -0.460], [0.56, 0.0], 15.0, [0.20, 1.1, 0.06]),
        gun(28, "machine gun", [0.05, 2.1, 18.0], 1.0, [0.0, 0.216, -0.610], [0.78, 0.006], 16.0, [0.32, 1.3, 0.08]),
        gun(131, "heavy machine gun", [0.05, 2.3, 18.0], 0.0, [0.0, 0.190, -0.370], [0.98, 0.0], 17.0, [0.36, 1.6, 0.0]),
        gun(14, "sniper rifle", [0.05, 1.9, 16.0], 1.0, [0.0, 0.236, -0.360], [0.60, 0.004], 10.0, [0.28, 3.6, 0.04]),
        gun(16, "rocket launcher", [0.08, 2.2, 19.0], 1.0, [0.045, 0.222, -0.120], [0.50, 0.004], 16.0, [0.36, 3.0, 0.10]),
        gun(66, "rocket launcher (Panau)", [0.08, 2.2, 19.0], 1.0, [0.045, 0.222, -0.120], [0.50, 0.004], 16.0, [0.36, 3.0, 0.10]),
        gun(17, "grenade launcher", [0.05, 2.0, 20.0], 1.0, [0.0, 0.238, -0.240], [0.68, 0.004], 18.0, [0.24, 3.4, 0.10]),
        gun(3, "bubble gun", [0.05, 1.8, 20.0], 1.0, [0.0, 0.150, -0.200], [0.64, 0.006], 18.0, [0.14, 0.6, 0.10]),
        gun(26, "minigun", [0.05, 2.4, 20.0], 0.0, [0.0, 0.340, 0.420], [0.60, 0.03], 19.0, [0.40, 0.5, 0.0]),
        gun(0, "any other gun", [0.05, 2.0, 20.0], 0.0, [0.0, 0.150, -0.300], [0.70, 0.006], 18.0, [0.20, 1.5, 0.05])]
}
/// The gun of a weapon type; a type without its own numbers gets those of the last entry, under its own name.
pub fn of(list: &[Gun], kind: u32) -> Gun { list.iter().find(|g| g.kind == kind && kind != 0).cloned().unwrap_or_else(|| { let mut g = list.iter().find(|g| g.kind == 0).cloned().unwrap_or_else(|| defaults().pop().unwrap()); if kind != 0 { g.kind = kind; g.name = format!("weapon type {kind}"); } g }) }
pub fn put(list: &mut Vec<Gun>, g: Gun) { match list.iter_mut().find(|o| o.kind == g.kind) { Some(o) => *o = g, None => { let i = list.len().saturating_sub(1); list.insert(i, g) } } }

pub fn write(list: &[Gun]) -> String {
    let mut s = String::from("; JC2Mod - aiming, one block per gun. Change a number and save the file: the game takes it over within a second.\r\n; The menu's page \"Guns\" changes the gun in Rico's hands and writes this file. A block that is missing comes back with its defaults.\r\n;\r\n");
    for f in &FIELDS { s += &format!(";   {:<15} {} ({} to {})\r\n", f.key, f.what, f.lo, f.hi); }
    for g in list { s += &format!("\r\n[{}]\r\n; {}\r\n", g.kind, g.name); for (f, v) in FIELDS.iter().zip(g.n) { let t = format!("{v:.4}"); s += &format!("{}={}\r\n", f.key, t.trim_end_matches('0').trim_end_matches('.')); } }
    s
}
/// The file over the defaults: unknown words are skipped, numbers are kept inside their range.
pub fn read(text: &str) -> Vec<Gun> {
    let mut l = defaults(); let mut now: Option<Gun> = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') { continue; }
        if let Some(k) = line.strip_prefix('[').and_then(|x| x.split(']').next()) { if let Some(g) = now.take() { put(&mut l, g); } now = k.trim().parse().ok().map(|k| of(&l, k)); continue; }
        if let (Some(g), Some((k, v))) = (&mut now, line.split_once('=')) { if let (Some(i), Ok(v)) = (FIELDS.iter().position(|f| f.key.eq_ignore_ascii_case(k.trim())), v.split(';').next().unwrap_or("").trim().replace(',', ".").parse::<f32>()) { if v.is_finite() { g.n[i] = v.clamp(FIELDS[i].lo, FIELDS[i].hi); } } }
    }
    if let Some(g) = now { put(&mut l, g); } l
}

type V = [f32; 3];
fn row(m: &M4, i: usize) -> V { [m[i * 4], m[i * 4 + 1], m[i * 4 + 2]] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn mix(a: V, k: f32, b: V, l: f32) -> V { [a[0] * k + b[0] * l, a[1] * k + b[1] * l, a[2] * k + b[2] * l] }
fn len(a: V) -> f32 { dot(a, a).sqrt() }
/// A right-handed place in the world with axes of length 1 (the 4 by 4 matrices of the game: rows right, up, back, position).
pub fn sound(m: &M4) -> bool { (0..3).all(|i| (len(row(m, i)) - 1.0).abs() < 0.02) && dot(row(m, 0), row(m, 1)).abs() < 0.02 && dot(row(m, 1), row(m, 2)).abs() < 0.02 && row(m, 3).iter().all(|v| v.is_finite()) }
fn at(m: &M4, p: V) -> V { let q = row(m, 3); std::array::from_fn(|k| p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k] + q[k]) }
fn place(right: V, up: V, back: V, p: V) -> M4 { [right[0], right[1], right[2], 0.0, up[0], up[1], up[2], 0.0, back[0], back[1], back[2], 0.0, p[0], p[1], p[2], 1.0] }

/// No gun is turned further than this to get in line with the view (cosine; 30 degrees): then something else is going on.
const IN_LINE: f32 = 0.866;
/// The eye behind the sights. `cam`: the view as the game made it, `gun`: the weapon as he holds it, `tilt`: how far it points
/// up and to the right of the view just now (kick, breath; radians). Gives the eye and the weapon in line with the view.
pub fn eye(cam: &M4, gun: &M4, g: &Gun, tilt: [f32; 2]) -> Option<(V, M4)> {
    if g.n[ON_GUN] < 0.5 || !sound(cam) || !sound(gun) { return None; }
    let (r, u, b) = (row(cam, 0), row(cam, 1), row(cam, 2)); if dot(row(gun, 2), b) < IN_LINE || dot(row(gun, 1), u) < IN_LINE - 0.2 { return None; }
    let grip = row(gun, 3); let s = [g.n[X], g.n[Y], g.n[Z]]; let mid = at(&place(r, u, b, grip), s);
    let e = mix(mix(mid, 1.0, b, g.n[EYE]), 1.0, u, g.n[RISE]);
    // the view passes over the sight point when the eye is raised: the gun is lifted by the same angle, so the point stays in the middle
    let up = tilt[0] + (g.n[RISE] / g.n[EYE]).atan(); let (su, cu, sr, cr) = (up.sin(), up.cos(), tilt[1].sin(), tilt[1].cos());
    let b2 = mix(b, cu, u, -su); let u2 = mix(u, cu, b, su); let b3 = mix(b2, cr, r, -sr); let r3 = mix(r, cr, b2, sr);
    // turned about the point behind which the eye is, moved into the middle of the view
    let line = mix(e, 1.0, b, -(g.n[EYE].powi(2) + g.n[RISE].powi(2)).sqrt()); let turned = at(&place(r3, u2, b3, [0.0; 3]), s);
    Some((e, place(r3, u2, b3, mix(line, 1.0, turned, -1.0))))
}
/// Moves the view towards the eye: `k` 0 = as the game has it, 1 = there. Only the position; the direction stays the player's.
pub fn blend(cam: &M4, eye: V, k: f32) -> M4 { let mut m = *cam; let k = k * k * (3.0 - 2.0 * k); for i in 0..3 { m[12 + i] += (eye[i] - m[12 + i]) * k; } m }

/// The gun's own life in his hands: the jump of a shot and his breath.
#[derive(Default, Debug, Clone, Copy)]
pub struct Hands { up: f32, speed: f32, side: f32, time: f32 }
impl Hands {
    pub const NEW: Hands = Hands { up: 0.0, speed: 0.0, side: 0.0, time: 0.0 };
    pub fn shot(&mut self, degrees: f32, side: f32) { self.speed += degrees.to_radians() * 34.0; self.side += degrees.to_radians() * 0.25 * side; }
    pub fn step(&mut self, sway: f32, dt: f32) -> [f32; 2] {
        let dt = dt.clamp(0.0, 0.1); self.time += dt; let mut left = dt;
        while left > 0.0 { let h = left.min(1.0 / 240.0); left -= h; self.speed += (-self.up * 520.0 - self.speed * 40.0) * h; self.up += self.speed * h; } self.side *= (-dt * 14.0).exp();
        let (s, t) = (sway.to_radians(), self.time); [self.up + s * ((t * 1.35).sin() * 0.7 + (t * 0.53).sin() * 0.3), self.side + s * ((t * 0.71).sin() * 0.7 + (t * 0.31).cos() * 0.3)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cam(yaw: f32, pitch: f32, p: V) -> M4 { let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos()); let (r, b) = ([cy, 0.0, -sy], [sy * cp, -sp, cy * cp]); let u = [b[1] * r[2] - b[2] * r[1], b[2] * r[0] - b[0] * r[2], b[0] * r[1] - b[1] * r[0]]; place(r, u, b, p) }
    /// Where a point of the gun is on screen, in degrees from the middle.
    fn seen(c: &M4, e: V, gun: &M4, p: V) -> [f32; 3] { let d = mix(at(gun, p), 1.0, e, -1.0); let z = -dot(d, row(c, 2)); [(dot(d, row(c, 0)) / z).atan().to_degrees(), (dot(d, row(c, 1)) / z).atan().to_degrees(), z] }
    #[test] fn the_sight_is_in_the_middle_of_the_screen() {
        for g in defaults().iter().filter(|g| g.n[ON_GUN] > 0.5) { for (yaw, pitch) in [(0.0, 0.0), (1.2, 0.4), (-2.8, -0.7), (3.0, 1.0)] {
            let c = cam(yaw, pitch, [5000.0, 210.0, -7000.0]); assert!(sound(&c)); let held = cam(yaw + 0.12, pitch - 0.1, [5000.2, 209.8, -7000.4]); let (e, m) = eye(&c, &held, g, [0.0; 2]).unwrap(); assert!(sound(&m));
            let s = seen(&c, e, &m, [g.n[X], g.n[Y], g.n[Z]]); assert!(s[0].abs() < 0.1 && s[1].abs() < 0.1, "{} {s:?}", g.name); assert!((s[2] - g.n[EYE]).abs() < 0.01);
            // the gun stays in his hand: the grip moves by no more than a finger's width
            assert!(len(mix(row(&m, 3), 1.0, row(&held, 3), -1.0)) < 0.03, "{}", g.name); assert!(len(mix(e, 1.0, row(&held, 3), -1.0)) < 0.75, "{}: the eye is near his head", g.name); } }
    }
    #[test] fn a_shot_lifts_the_gun_and_it_comes_back() {
        let g = &defaults()[0]; let c = cam(0.3, 0.1, [0.0; 3]); let mut h = Hands::default(); h.shot(g.n[KICK], 1.0); let mut top = 0.0f32; for _ in 0..60 { let t = h.step(0.0, 1.0 / 60.0); let (e, m) = eye(&c, &c, g, t).unwrap(); top = top.max(seen(&c, e, &m, [0.0, g.n[Y], g.n[Z] - 0.3])[1]); } assert!((0.2..4.0).contains(&top), "{top}"); assert!(h.step(0.0, 0.0)[0].abs() < 0.002);
        let mut h = Hands::default(); let m = (0..3000).map(|_| h.step(0.1, 1.0 / 60.0)).fold(0.0f32, |a, t| a.max(t[0].abs()).max(t[1].abs())); assert!((0.05f32.to_radians()..=0.101f32.to_radians()).contains(&m));
        let mut a = Hands::default(); let mut b = Hands::default(); a.shot(5.0, 0.0); b.shot(5.0, 0.0); a.step(0.0, 0.1); for _ in 0..10 { b.step(0.0, 0.01); } assert!((a.up - b.up).abs() < 1e-3, "the same at any frame rate");
    }
    #[test] fn a_gun_that_is_not_aimed_is_left_alone() {
        let g = &defaults()[5]; let c = cam(0.0, 0.0, [0.0; 3]); assert!(eye(&c, &cam(1.0, 0.0, [0.0; 3]), g, [0.0; 2]).is_none()); assert!(eye(&c, &[0.0; 16], g, [0.0; 2]).is_none()); let mut n = c; n[12] = f32::NAN; assert!(eye(&c, &n, g, [0.0; 2]).is_none());
        let m = defaults().into_iter().find(|g| g.kind == 26).unwrap(); assert!(eye(&c, &c, &m, [0.0; 2]).is_none(), "the minigun hangs at his hip: from his eye");
        assert_eq!(blend(&c, [1.0, 2.0, 3.0], 0.0), c); assert_eq!(blend(&c, [1.0, 2.0, 3.0], 1.0)[12..15], [1.0, 2.0, 3.0]);
    }
    #[test] fn the_file() {
        let d = defaults(); assert_eq!(read(&write(&d)), d); assert_eq!(read(""), d); assert_eq!(read("rubbish\n[x]\nKick=3\n[11]\nNope=1\nKick=abc"), d);
        let l = read("[11]\nkick = 2,5 ; softer\nSightView=900\n[77]\nSightView=12\n"); assert_eq!(of(&l, 11).n[KICK], 2.5); assert_eq!(of(&l, 11).n[SIGHT], 40.0); assert_eq!(of(&l, 11).n[Y], 0.183); assert_eq!((of(&l, 77).n[SIGHT], of(&l, 77).name.as_str()), (12.0, "weapon type 77")); assert_eq!(of(&l, 78).n[SIGHT], 18.0); assert_eq!(l.last().unwrap().kind, 0); assert_eq!(read(&write(&l)), l);
        for g in &d { for (f, v) in FIELDS.iter().zip(g.n) { assert!(v >= f.lo && v <= f.hi, "{} {}", g.name, f.key); } assert!(g.n[VIEW] <= 20.0 && g.n[SIGHT] < g.n[VIEW], "{}: raising the sights never zooms out", g.name); }
    }
}

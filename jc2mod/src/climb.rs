//! Getting over a wall, onto it, up it, and hanging from its edge. The rules only: mods/moves.rs carries them out.
//!
//! What is in front of him is found with rays through whatever stands still (ground, buildings, rocks). While he climbs
//! the game's physics leaves him alone and he follows a path drawn against the edge, at the pace of the animation.
use crate::tactics::{dot, flat, sub, V3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit { pub dist: f32, pub normal: V3 }
/// From where, which way (length 1), how far.
pub type Ray<'a> = &'a dyn Fn(V3, V3, f32) -> Option<Hit>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Vault, Mount, Climb, Hang }
/// An edge he can get hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub kind: Kind,
    pub at: V3,             // on the edge, in front of him
    pub into: V3,           // level, away from him
    pub room: bool,         // he can stand up there
    pub land: V3,           // where he ends up: behind a wall he vaults, on top of anything else
}

const DOWN: V3 = [0.0, -1.0, 0.0]; const UP: V3 = [0.0, 1.0, 0.0];
/// Lower than this he just steps up; the highest he vaults or steps onto, climbs from the ground, jumps up to, runs up to.
pub const LOW: f32 = 0.5; pub const WAIST: f32 = 1.3; pub const HEAD: f32 = 1.95; pub const JUMP: f32 = 2.75; pub const RUN: f32 = 3.35;
/// His feet under the edge he hangs from, and in front of the wall.
pub const HANG: f32 = 2.02; const OFF: f32 = 0.36;
const REACH: f32 = 1.15; const STEP: f32 = 0.35; const SHIMMY: f32 = 0.65;

pub fn add(a: V3, b: V3, k: f32) -> V3 { [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k] }
fn level(v: V3) -> Option<V3> { let l = flat(v); (l > 1e-3).then(|| [v[0] / l, 0.0, v[2] / l]) }
/// To the right of someone who looks along `d`.
pub fn right(d: V3) -> V3 { [-d[2], 0.0, d[0]] }

/// The lowest edge between `low` and `high` metres above his feet, in the direction he looks.
fn edge(feet: V3, dir: V3, low: f32, high: f32, reach: f32, ray: Ray) -> Option<(V3, V3)> {
    let at = |h: f32| ray([feet[0], feet[1] + h, feet[2]], dir, reach);
    let mut h = low; let mut below: Option<Hit> = at(h);
    while h < high {
        let above = h + STEP; let next = at(above);
        if let Some(w) = below { if next.is_none_or(|n| n.dist > w.dist + 0.40) {
            // solid here, open a little higher: the edge is in between
            let into = level([-w.normal[0], 0.0, -w.normal[2]]).filter(|n| w.normal[1].abs() < 0.5 && dot(*n, dir) > 0.55);
            if let Some(into) = into {
                let face = add([feet[0], feet[1] + above, feet[2]], dir, w.dist);
                if let Some(t) = ray(add(face, into, 0.10), DOWN, STEP + 0.25).filter(|t| t.normal[1] > 0.7) { return Some(([face[0], face[1] - t.dist, face[2]], into)); }
            }
        } }
        below = next; h = above;
    }
    None
}
fn free(from: V3, dir: V3, far: f32, ray: Ray) -> bool { ray(from, dir, far).is_none() }
/// Whether he can stand on top, a step behind the edge.
fn room(at: V3, into: V3, ray: Ray) -> bool { let p = add(at, into, 0.45); free([p[0], p[1] + 0.15, p[2]], UP, 1.70, ray) && ray([p[0], p[1] + 0.4, p[2]], DOWN, 0.75).is_some() }

/// What he could do with the wall in front of him. `high`: how far up he gets hold of an edge.
pub fn find(feet: V3, dir: V3, high: f32, ray: Ray) -> Option<Edge> {
    let dir = level(dir)?; let (at, into) = edge(feet, dir, 0.35, high, REACH, ray)?; let h = at[1] - feet[1]; if h < LOW || h > high { return None; }
    // nothing over his own head on the way up
    if !free([feet[0], feet[1] + 1.0, feet[2]], UP, (h + 0.5).max(1.0) - 1.0 + 0.4, ray) { return None; }
    if h <= WAIST {
        // how thick it is: the first place behind the edge that is a good deal lower
        let deep = [0.3f32, 0.6, 0.9].into_iter().find_map(|k| { let p = add(at, into, k); match ray([p[0], p[1] + 0.3, p[2]], DOWN, 0.3 + 1.2 + h) { None => Some((k, None)), Some(t) if t.dist > 0.3 + 0.35 => Some((k, Some(p[1] + 0.3 - t.dist))), _ => None } });
        if let Some((k, Some(ground))) = deep {
            let far = k + 0.45; let land = add(at, into, far); let land = [land[0], ground, land[2]];
            let clear = free(add([at[0], at[1] + 0.45, at[2]], into, -0.4), into, far + 0.75, ray) && free([land[0], land[1] + 0.2, land[2]], UP, 1.65, ray);
            if clear { return Some(Edge { kind: Kind::Vault, at, into, room: false, land }); }
        }
        if deep.is_some_and(|d| d.0 < 0.5) { return None; }                         // a railing with nothing behind it
    }
    let room = room(at, into, ray); let land = add(at, into, 0.45);
    let kind = if room && h <= WAIST { Kind::Mount } else if room && h <= HEAD { Kind::Climb } else if h > HANG - 0.45 { Kind::Hang } else { return None };
    Some(Edge { kind, at, into, room, land })
}
/// An edge his hands pass while he falls.
pub fn grab(feet: V3, dir: V3, ray: Ray) -> Option<Edge> {
    let dir = level(dir)?; let (at, into) = edge(feet, dir, 1.40, 2.45, 0.95, ray)?; let h = at[1] - feet[1];
    ((1.55..=2.45).contains(&h) && free([feet[0], feet[1] + 1.0, feet[2]], UP, h - 1.0, ray)).then(|| Edge { kind: Kind::Hang, at, into, room: room(at, into, ray), land: add(at, into, 0.45) })
}

/// What he does, for the animation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pose { Vault, Mount, Climb, Reach, Hang, Left, Right, Pull }
/// Seconds each one lasts; jc2_makeclips.py makes the clips this long.
pub const fn length(p: Pose) -> f32 { match p { Pose::Vault => 0.75, Pose::Mount => 0.80, Pose::Climb => 1.00, Pose::Reach => 0.40, Pose::Pull => 1.20, _ => 0.0 } }
/// Where his feet are during a move: (part of its time, metres past the edge, height against the edge). None = where he starts or lands.
type Way = &'static [(f32, Option<(f32, f32)>)];
const fn way(p: Pose) -> Way {
    match p {
        Pose::Vault => &[(0.0, None), (0.30, Some((-0.38, -0.62))), (0.55, Some((0.12, -0.42))), (0.78, Some((0.62, -0.62))), (1.0, None)],
        Pose::Mount => &[(0.0, None), (0.35, Some((-0.36, -0.70))), (0.70, Some((0.02, -0.12))), (1.0, None)],
        Pose::Climb => &[(0.0, None), (0.20, Some((-0.36, -1.45))), (0.60, Some((-0.30, -0.80))), (0.82, Some((0.05, -0.14))), (1.0, None)],
        Pose::Reach => &[(0.0, None), (1.0, Some((-OFF, -HANG)))],
        _ => &[(0.0, None), (0.12, Some((-OFF, -HANG))), (0.55, Some((-0.32, -1.05))), (0.82, Some((0.05, -0.16))), (1.0, None)],
    }
}

/// What the player wants while he climbs.
#[derive(Clone, Copy, Default, Debug)]
pub struct Want { pub side: f32, pub ahead: f32, pub up: bool, pub drop: bool }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Then { On, Stand, Fall }
#[derive(Clone, Copy, Debug)]
pub struct Climb { pub edge: Edge, pub pose: Pose, time: f32, from: V3, look: V3, pub feet: V3, pub dir: V3 }
impl Climb {
    pub fn new(edge: Edge, feet: V3, dir: V3) -> Climb {
        let pose = match edge.kind { Kind::Vault => Pose::Vault, Kind::Mount => Pose::Mount, Kind::Climb => Pose::Climb, Kind::Hang => Pose::Reach };
        Climb { edge, pose, time: 0.0, from: feet, look: dir, feet, dir }
    }
    pub fn hangs(&self) -> bool { matches!(self.pose, Pose::Hang | Pose::Left | Pose::Right) }
    fn spot(&self, past: f32, over: f32) -> V3 { let p = add(self.edge.at, self.edge.into, past); [p[0], p[1] + over, p[2]] }
    fn start(&mut self, p: Pose) { self.pose = p; self.time = 0.0; self.from = self.feet; self.look = self.dir; }
    pub fn step(&mut self, w: &Want, dt: f32, ray: Ray) -> Then {
        self.time += dt; let whole = length(self.pose);
        if whole > 0.0 {
            // a wall lower than the path expects: he never goes below the ground he started from on the way up
            let k = (self.time / whole).min(1.0); let l = way(self.pose); let i = l.iter().rposition(|x| x.0 <= k).unwrap_or(0).min(l.len() - 2);
            let end = |j: usize| l[j].1.map(|(p, o)| { let mut s = self.spot(p, o); if !matches!(self.pose, Pose::Reach) { s[1] = s[1].max(self.from[1].min(self.edge.at[1])); } s }).unwrap_or(if j == 0 { self.from } else { self.edge.land });
            let (a, b) = (end(i), end(i + 1)); let t = (k - l[i].0) / (l[i + 1].0 - l[i].0); let t = if l.len() == 2 { t * (2.0 - t) } else { t };
            self.feet = [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * t);
            let turn = (self.time / 0.18).min(1.0); if let Some(d) = level([0, 1, 2].map(|j| self.look[j] + (self.edge.into[j] - self.look[j]) * turn)) { self.dir = d; }
            if self.time < whole { return Then::On; }
            if self.pose != Pose::Reach { self.feet = self.edge.land; return Then::Stand; }
            if self.edge.room && w.ahead > 0.4 { self.start(Pose::Pull); } else { self.start(Pose::Hang); } return Then::On;
        }
        if w.drop { return Then::Fall; }
        if w.up || w.ahead > 0.6 && self.time > 0.45 { if self.edge.room { self.start(Pose::Pull); return Then::On; } if w.up { return Then::Fall; } }
        let go = if w.side.abs() > 0.3 { w.side.signum() } else { 0.0 }; let moved = go != 0.0 && self.along(go, SHIMMY * w.side.abs().min(1.0) * dt, ray);
        let pose = if !moved { Pose::Hang } else if go < 0.0 { Pose::Left } else { Pose::Right }; if pose != self.pose { self.pose = pose; self.time = self.time.max(0.45); }
        self.feet = self.spot(-OFF, -HANG); self.dir = self.edge.into; Then::On
    }
    /// Hand over hand along the edge, as long as it goes on and nothing is in the way.
    fn along(&mut self, side: f32, by: f32, ray: Ray) -> bool {
        let (e, r) = (self.edge, right(self.edge.into)); let to = add(e.at, r, side * by); let ahead = add(e.at, r, side * (by + 0.30));
        let body = add([e.at[0], e.at[1] - 0.7, e.at[2]], e.into, -OFF); let go = [r[0] * side, 0.0, r[2] * side]; if !free(body, go, by + 0.35, ray) { return false; }
        // his hand is a little ahead of him: there has to be an edge there too
        let hold = |p: V3| { let face = ray(add([p[0], p[1] - 0.12, p[2]], e.into, -0.5), e.into, 0.85)?; let top = ray(add([p[0], p[1] + 0.4, p[2]], e.into, face.dist - 0.5 + 0.10), DOWN, 0.8).filter(|t| t.normal[1] > 0.7)?;
            let n = level([-face.normal[0], 0.0, -face.normal[2]]).filter(|n| dot(*n, e.into) > 0.8)?; let q = add(p, e.into, face.dist - 0.5); Some(([q[0], p[1] + 0.4 - top.dist, q[2]], n)) };
        let (Some(_), Some((at, into))) = (hold(ahead), hold(to)) else { return false }; if (at[1] - e.at[1]).abs() > 0.2 { return false; }
        self.edge = Edge { at, into, room: room(at, into, ray), land: add(at, into, 0.45), ..e }; true
    }
}
/// Whether the ground is within a step under his feet.
pub fn stands(feet: V3, ray: Ray) -> bool { ray([feet[0], feet[1] + 0.5, feet[2]], DOWN, 0.9).is_some() }
/// Whether a wall is between two points.
pub fn hidden(from: V3, to: V3, ray: Ray) -> bool { let w = sub(to, from); let l = dot(w, w).sqrt(); l > 0.3 && ray(from, [w[0] / l, w[1] / l, w[2] / l], l - 0.25).is_some() }

/// Boxes for the tests: what a ray meets first, from outside.
#[cfg(test)]
pub fn boxes(all: &[(V3, V3)], from: V3, dir: V3, far: f32) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for (lo, hi) in all {
        let (mut a, mut b, mut n) = (-1e9f32, 1e9f32, 0usize);
        for k in 0..3 { if dir[k].abs() < 1e-7 { if from[k] < lo[k] || from[k] > hi[k] { a = 1e9; } continue; } let (x, y) = ((lo[k] - from[k]) / dir[k], (hi[k] - from[k]) / dir[k]); let (x, y) = (x.min(y), x.max(y)); if x > a { a = x; n = k; } b = b.min(y); }
        if a >= 0.0 && a <= b && a <= far && best.is_none_or(|h| a < h.dist) { let mut normal = [0.0; 3]; normal[n] = -dir[n].signum(); best = Some(Hit { dist: a, normal }); }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1.0 / 60.0;
    const GROUND: (V3, V3) = ([-50.0, -5.0, -50.0], [50.0, 0.0, 50.0]);
    /// A wall across the way, `h` high and `d` deep, 0.7 m in front of him; he looks along +x.
    fn wall(h: f32, d: f32) -> Vec<(V3, V3)> { vec![GROUND, ([0.7, 0.0, -4.0], [0.7 + d, h, 4.0])] }
    const ME: V3 = [0.0; 3]; const X: V3 = [1.0, 0.0, 0.0];
    fn look(w: &[(V3, V3)], high: f32) -> Option<Edge> { find(ME, X, high, &|a, d, l| boxes(w, a, d, l)) }
    /// Climbs until it is over; checks that he never passes through anything thicker than a rail and never jumps.
    fn go(w: &[(V3, V3)], e: Edge, want: impl Fn(&Climb) -> Want) -> (Vec<Pose>, V3, Then, f32) {
        let mut c = Climb::new(e, ME, X); let mut p = vec![c.pose]; let mut t = 0.0;
        loop {
            let was = c.feet; let then = c.step(&want(&c), DT, &|a, d, l| boxes(w, a, d, l)); t += DT; if c.pose != *p.last().unwrap() { p.push(c.pose); }
            let m = sub(c.feet, was); assert!(dot(m, m).sqrt() < 0.20, "{:?} jumps {m:?}", c.pose); assert!((flat(c.dir) - 1.0).abs() < 1e-3 && c.feet.iter().all(|v| v.is_finite()));
            let hips = add(c.feet, UP, 1.0); assert!(!w.iter().any(|(a, b)| (0..3).all(|k| hips[k] > a[k] + 0.02 && hips[k] < b[k] - 0.02)), "{:?}: his hips are inside the wall at {hips:?}", c.pose);
            if then != Then::On { return (p, c.feet, then, t); } assert!(t < 30.0);
        }
    }

    #[test] fn what_the_wall_is_good_for() {
        let k = |h, d, high| look(&wall(h, d), high).map(|e| e.kind);
        assert_eq!(k(0.3, 3.0, JUMP), None, "a step"); assert_eq!(k(0.9, 0.2, JUMP), Some(Kind::Vault)); assert_eq!(k(1.2, 0.6, JUMP), Some(Kind::Vault)); assert_eq!(k(0.9, 3.0, JUMP), Some(Kind::Mount)); assert_eq!(k(1.7, 3.0, JUMP), Some(Kind::Climb));
        assert_eq!(k(2.5, 3.0, JUMP), Some(Kind::Hang)); assert_eq!(k(3.2, 3.0, JUMP), None, "too high standing"); assert_eq!(k(3.2, 3.0, RUN), Some(Kind::Hang), "but not with a run-up"); assert_eq!(k(6.0, 3.0, RUN), None); assert_eq!(look(&[GROUND], RUN), None);
        for h in [0.55f32, 0.7, 0.95, 1.29, 1.4, 1.9, 2.2, 2.6] { let e = look(&wall(h, 3.0), JUMP).unwrap_or_else(|| panic!("{h}")); assert!((e.at[1] - h).abs() < 0.01 && (e.at[0] - 0.7).abs() < 0.01 && e.into == X && e.room, "{h}: {e:?}"); }
    }
    #[test] fn what_is_in_the_way() {
        // a railing on a cliff; a wall in a low tunnel; a ledge under a ceiling; a window sill with more wall above; walking along the wall, not at it
        let cliff = vec![([-50.0, -5.0, -50.0], [0.8, 0.0, 50.0]), ([0.7, 0.0, -4.0], [0.8, 1.0, 4.0])]; assert_eq!(look(&cliff, JUMP), None);
        let mut low = wall(1.6, 3.0); low.push(([-3.0, 1.9, -4.0], [6.0, 2.2, 4.0])); assert_eq!(look(&low, JUMP), None);
        let mut shelf = wall(2.3, 3.0); shelf.push(([0.7, 3.1, -4.0], [6.0, 3.4, 4.0])); let e = look(&shelf, JUMP).unwrap(); assert!(e.kind == Kind::Hang && !e.room);
        let mut sill = wall(1.0, 0.25); sill.push(([0.95, 0.0, -4.0], [1.2, 5.0, 4.0])); assert_eq!(look(&sill, JUMP), None);
        assert_eq!(find(ME, [0.4, 0.0, 0.9], JUMP, &|a, d, l| boxes(&wall(1.0, 3.0), a, d, l)), None); assert!(find(ME, [0.9, 0.0, 0.4], JUMP, &|a, d, l| boxes(&wall(1.0, 3.0), a, d, l)).is_some());
        // two steps of a terrace: the lower one first
        let mut two = wall(1.0, 1.0); two.push(([1.7, 0.0, -4.0], [5.0, 2.0, 4.0])); assert!((look(&two, JUMP).unwrap().at[1] - 1.0).abs() < 0.01);
    }
    #[test] fn over_onto_and_up() {
        for (h, d, pose) in [(0.6, 0.2, Pose::Vault), (1.1, 0.5, Pose::Vault), (0.7, 3.0, Pose::Mount), (1.25, 3.0, Pose::Mount), (1.4, 3.0, Pose::Climb), (1.9, 3.0, Pose::Climb)] {
            let w = wall(h, d); let (p, end, then, t) = go(&w, look(&w, JUMP).unwrap(), |_| Want::default()); assert_eq!((p.as_slice(), then), (&[pose][..], Then::Stand)); assert!((t - length(pose)).abs() < 0.03);
            let high = if pose == Pose::Vault { 0.0 } else { h }; assert!((end[1] - high).abs() < 0.02 && end[0] > 0.7 + if pose == Pose::Vault { d } else { 0.3 }, "{h}: {end:?}");
        }
    }
    #[test] fn hanging() {
        let w = wall(2.6, 3.0); let e = look(&w, JUMP).unwrap(); let ahead = Want { ahead: 1.0, ..Want::default() };
        let (p, end, then, t) = go(&w, e, |_| ahead); assert_eq!((p.as_slice(), then), (&[Pose::Reach, Pose::Pull][..], Then::Stand)); assert!((end[1] - 2.6).abs() < 0.02 && t < 1.7);
        let (p, end, then, _) = go(&w, e, |c| Want { drop: c.hangs(), ..Want::default() }); assert_eq!((p.as_slice(), then), (&[Pose::Reach, Pose::Hang][..], Then::Fall)); assert!((end[1] - (2.6 - HANG)).abs() < 0.02);
        // along the edge to its end at z = 4 (his right, looking along x), then up
        let mut c = Climb::new(e, ME, X); let ray = |a, d, l| boxes(&w, a, d, l); for _ in 0..900 { assert_eq!(c.step(&Want { side: 1.0, ..Want::default() }, DT, &ray), Then::On); } assert!(c.feet[2] > 3.4 && c.feet[2] < 4.0 && c.pose == Pose::Hang, "{:?}", c.feet);
        for _ in 0..60 { c.step(&Want { side: -1.0, ..Want::default() }, DT, &ray); } assert_eq!(c.pose, Pose::Left); assert!(c.feet[2] < 3.2); c.step(&Want { up: true, ..Want::default() }, DT, &ray); assert_eq!(c.pose, Pose::Pull);
        // no room above: the same key lets go
        let mut shelf = wall(2.3, 3.0); shelf.push(([0.7, 3.1, -4.0], [6.0, 3.4, 4.0])); let e = look(&shelf, JUMP).unwrap(); let (p, _, then, _) = go(&shelf, e, |c| Want { up: c.hangs(), ahead: 1.0, ..Want::default() }); assert_eq!((p.as_slice(), then), (&[Pose::Reach, Pose::Hang][..], Then::Fall));
        // another wall stands in the way of his shoulder
        let mut corner = wall(2.6, 3.0); corner.push(([-3.0, 0.0, 1.5], [0.7, 5.0, 2.0])); let mut c = Climb::new(look(&corner, JUMP).unwrap(), ME, X); for _ in 0..600 { c.step(&Want { side: 1.0, ..Want::default() }, DT, &|a, d, l| boxes(&corner, a, d, l)); } assert!(c.feet[2] < 1.2 && c.feet[2] > 0.8, "{:?}", c.feet);
    }
    #[test] fn catching_an_edge_in_the_air() {
        let w = wall(8.0, 3.0); let ray = |a, d, l| boxes(&w, a, d, l); let mut y = 9.0f32; let mut at = None; while y > 0.0 { if let Some(e) = grab([0.3, y, 0.0], X, &ray) { at = Some((y, e)); break; } y -= 0.1; }
        let (y, e) = at.unwrap(); assert!((5.5..6.5).contains(&y)); assert!(e.room && (e.at[1] - 8.0).abs() < 0.01); assert!(grab([-0.6, y, 0.0], X, &ray).is_none(), "out of reach"); assert!(grab([0.3, y, 0.0], [-1.0, 0.0, 0.0], &ray).is_none(), "he looks away");
    }
    #[test] fn seeing_and_standing() {
        let w = wall(1.5, 0.2); let ray = |a, d, l| boxes(&w, a, d, l); assert!(hidden([0.0, 1.0, 0.0], [5.0, 1.0, 0.0], &ray)); assert!(!hidden([0.0, 1.7, 0.0], [5.0, 1.7, 0.0], &ray)); assert!(stands(ME, &ray)); assert!(!stands([0.0, 2.0, 0.0], &ray));
    }
}

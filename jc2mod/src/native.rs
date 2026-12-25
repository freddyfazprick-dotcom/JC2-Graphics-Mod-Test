//! Calls into the game's own functions. Only from the game's simulation thread (sim.rs), and only after `known_build`
//! has found every one of them where the map says.
//!
//!   0x614d30  put a person's state machine into a state (this: person +0xf0; pointer to the id). Unknown id: nothing
//!   0x730490  send a person's state machine an action (the same way)
//!   0x5ae3a0  put a person somewhere, the way the game teleports people: ends what he does, leaves vehicles (matrix)
//!   0x86e420  only his place, for the picture and the physics, and no speed left (this: person +0xf0; matrix). What he
//!             is doing goes on. (0x6e0100, which a teleport calls after it, puts his state machine back to its start.)
//!   0x9a9a50  what a ray meets first (this: the physics system; ray, from, to, hit, filter, three zeros)
//!   0x5c0ba0  put a weapon away (this: inventory; which: the inventory's own state number)
//!   0x4e9e40  the text for a name in the game's language (this: the locator; result, name: std::string)
use crate::climb::Hit;
use crate::mem::{holds, p, u};

unsafe fn one(func: usize, this: usize, arg: usize) { let f: unsafe extern "thiscall" fn(usize, usize) -> u32 = core::mem::transmute(func); f(this, arg); }

pub fn force(person: usize, id: u32) { unsafe { one(0x0061_4d30, person + 0xf0, &id as *const u32 as usize) } }
pub fn send(person: usize, id: u32) { unsafe { one(0x0073_0490, person + 0xf0, &id as *const u32 as usize) } }
pub fn teleport(person: usize, m: &[f32; 16]) { unsafe { one(0x005a_e3a0, person, m.as_ptr() as usize) } }
pub fn shift(person: usize, m: &[f32; 16]) { unsafe { one(0x0086_e420, person + 0xf0, m.as_ptr() as usize); } }

#[repr(C, align(16))] struct Filter([u32; 64]);
/// The first thing a ray meets within `far` metres that stands still: ground, buildings, rocks, no vehicles and no people.
/// `skip`: a person the ray starts in.
pub fn ray(from: [f32; 3], dir: [f32; 3], far: f32, skip: usize) -> Option<Hit> {
    let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt(); if !(l > 1e-4) || !(far > 0.0) || !from.iter().all(|v| v.is_finite()) { return None; }
    let world = p(0x0118_fff4)?; let layers = u(0x0106_f574)?;
    let ray = [from[0], from[1], from[2], dir[0] / l, dir[1] / l, dir[2] / l];
    let mut hit = [0u32; 16]; hit[1] = 1.0f32.to_bits(); hit[4] = 1.0f32.to_bits(); for h in &mut hit[7..11] { *h = u32::MAX; }
    let mut filter = Filter([0; 64]);
    let met = unsafe {
        let new: unsafe extern "thiscall" fn(*mut u32, u32, u32, u32) -> usize = core::mem::transmute(0x009a_cca0usize); new(filter.0.as_mut_ptr(), 0, 0, 0);
        filter.0[0] = 0x00eb_c954; filter.0[0x70 / 4] = layers | 0x100; filter.0[0x90 / 4] = skip as u32;
        let cast: unsafe extern "thiscall" fn(usize, *const f32, f32, f32, *mut u32, *mut u32, u32, u32, u32) -> u8 = core::mem::transmute(0x009a_9a50usize);
        cast(world, ray.as_ptr(), 0.0, far, hit.as_mut_ptr(), filter.0.as_mut_ptr(), 0, 0, 0) != 0
    };
    let k = f32::from_bits(hit[4]); let normal = [1, 2, 3].map(|i| f32::from_bits(hit[i]));
    (met && (0.0..=1.0).contains(&k) && normal.iter().all(|v| v.is_finite())).then_some(Hit { dist: far * k, normal })
}
pub fn put_away(person: usize) {
    let Some(inv) = p(person + 0x484).filter(|&i| u(i) == Some(0x00eb_a66c)) else { return };
    if let Some(which) = u(inv + 0x64).filter(|w| (1..=5).contains(w)) { unsafe { one(0x005c_0ba0, inv, which as usize) } }
}

/// Whether an action of the game's key bindings is held down (0x984140: this: input device; its record, state in the low bits of byte 3).
pub fn pressed(input: usize, action: usize) -> bool {
    if input < 0x10000 { return false; }
    let r = unsafe { let f: unsafe extern "thiscall" fn(usize, usize) -> usize = core::mem::transmute(0x0098_4140usize); f(input, action) };
    crate::iat::get::<u8>(r + 3).is_some_and(|v| matches!(v & 7, 2 | 3))
}

/// Text of a std::string of the game's C++ library (28 bytes: +4 the characters or a pointer to them, +0x14 length, +0x18 room).
fn string(at: usize) -> Option<String> {
    let (len, room) = (u(at + 0x14)? as usize, u(at + 0x18)? as usize);
    if len > 200 || room < len { return None; }
    let from = if room < 16 { at + 4 } else { u(at + 4)? as usize };
    let mut b = vec![0u8; len]; crate::iat::copy(from, &mut b).then(|| String::from_utf8_lossy(&b).into_owned())
}
/// The name of a settlement in the game's language; `record` is its entry in the settlement table.
pub fn settlement_name(record: usize) -> Option<String> {
    let locator = p(0x0119_0020)?; string(record + 0xc)?;
    let mut out = [0u32; 8];                                                                      // the game constructs the string in it
    unsafe {
        let f: unsafe extern "thiscall" fn(usize, *mut u32, usize) -> usize = core::mem::transmute(0x004e_9e40usize);
        f(locator, out.as_mut_ptr(), record + 0xc);
        let text = string(out.as_ptr() as usize);
        if let Some(end) = u(0x00d9_3244).map(|v| v as usize).filter(|&v| v >= 0x10000) { let g: unsafe extern "thiscall" fn(*mut u32) = core::mem::transmute(end); g(out.as_mut_ptr()); }
        text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }
}

pub fn known_build() -> bool {
    holds(&[(0x0061_4d30, &[0x55, 0x8b, 0xec, 0x56, 0x8b, 0xf1, 0x83, 0xbe, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x74]), (0x0073_0490, &[0x55, 0x8b, 0xec, 0x51, 0x53, 0x56, 0x8b, 0xd9, 0x32, 0xc0, 0x33, 0xf6, 0x39, 0xb3]),
            (0x005a_e3a0, &[0x55, 0x8b, 0xec, 0x56, 0x57, 0x8b, 0xf9, 0x8b, 0x87, 0xf0, 0x00, 0x00, 0x00, 0x8b]), (0x0086_e420, &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x0c, 0x8b, 0x55, 0x08, 0x53, 0x8b, 0xd9, 0x56, 0x57]),
            (0x005c_0ba0, &[0x55, 0x8b, 0xec, 0x8b, 0x45, 0x08, 0x83, 0xc0, 0xff, 0x83, 0xf8, 0x04, 0x56, 0x8b]),
            (0x009a_9a50, &[0x53, 0x8b, 0xdc, 0x83, 0xec, 0x08, 0x83, 0xe4, 0xf0, 0x83, 0xc4, 0x04, 0x55, 0x8b]), (0x009a_cca0, &[0x55, 0x8b, 0xec, 0xf3, 0x0f, 0x10, 0x05, 0x68, 0x06, 0xe2, 0x00, 0x8b, 0xc1, 0x83]),
            (0x0069_5410, &[0x89, 0x75, 0xe0, 0xc7, 0x85, 0x50, 0xff, 0xff, 0xff, 0x54, 0xc9, 0xeb, 0x00, 0x89]), (0x0069_5581, &[0xe8, 0xca, 0x44, 0x31, 0x00, 0x84, 0xc0]), (0x0099_6550, &[0x8b, 0x81, 0x80, 0x00, 0x00, 0x00, 0xc3]),
            (0x0098_4140, &[0x55, 0x8b, 0xec, 0x8b, 0x45, 0x08, 0x6a, 0xff]), (0x004e_9e40, &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x20, 0xa1, 0xec, 0x55, 0x09, 0x01, 0x33, 0xc5, 0x89])])
}

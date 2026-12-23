//! Reading the game's objects: every address is checked first, so an object the game has just freed gives None.
use crate::iat::{copy, get};
use crate::tactics::V3;

pub fn u(a: usize) -> Option<u32> { if a & 3 != 0 { None } else { get(a) } }
/// A pointer that can be one.
pub fn p(a: usize) -> Option<usize> { u(a).map(|v| v as usize).filter(|&v| v >= 0x10000 && v & 3 == 0) }
pub fn f(a: usize) -> Option<f32> { get::<f32>(a).filter(|v| v.is_finite()) }
pub fn v3(a: usize) -> Option<V3> { get::<V3>(a).filter(|v| v.iter().all(|x| x.is_finite() && x.abs() < 1.0e6)) }
/// An object of the given class (its vtable).
pub fn is(a: usize, class: u32) -> bool { u(a) == Some(class) }
/// The object of a weak pointer, if it still exists.
pub fn weak(a: usize) -> Option<usize> { let block = p(a + 4)?; if (1..100_000).contains(&u(block + 4)?) { p(a) } else { None } }
/// A vector of shared pointers whose begin and end are at `a` and `a + 4`.
pub fn shared(a: usize, most: usize) -> Vec<usize> {
    let Some([b, e]) = get::<[u32; 2]>(a) else { return vec![] };
    let (b, e) = (b as usize, e as usize);
    if b < 0x10000 || b & 3 != 0 || e < b || (e - b) % 8 != 0 || (e - b) / 8 > most { return vec![]; }
    let mut bytes = vec![0u8; e - b];
    if !copy(b, &mut bytes) { return vec![]; }
    bytes.chunks_exact(8).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize).filter(|&v| v >= 0x10000 && v & 3 == 0).collect()
}
/// The game's code at these places is what this build's map expects.
pub fn holds(sig: &[(usize, &[u8])]) -> bool {
    sig.iter().all(|(a, b)| crate::iat::readable(*a, b.len()) && unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } == *b)
}

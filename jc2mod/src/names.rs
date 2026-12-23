//! The game names states, actions and settlements by the 32-bit hash of their text (Bob Jenkins' lookup3, public domain).

const fn word(s: &[u8], at: usize) -> u32 {
    let mut v = 0u32; let mut i = 0;
    while i < 4 { if at + i < s.len() { v |= (s[at + i] as u32) << (8 * i); } i += 1; }
    v
}
pub const fn hash(name: &str) -> u32 {
    let s = name.as_bytes(); let mut left = s.len(); let mut at = 0;
    let mut a = 0xdead_beefu32.wrapping_add(s.len() as u32); let mut b = a; let mut c = a;
    if left == 0 { return c; }
    while left > 12 {
        a = a.wrapping_add(word(s, at)); b = b.wrapping_add(word(s, at + 4)); c = c.wrapping_add(word(s, at + 8));
        a = a.wrapping_sub(c) ^ c.rotate_left(4); c = c.wrapping_add(b);
        b = b.wrapping_sub(a) ^ a.rotate_left(6); a = a.wrapping_add(c);
        c = c.wrapping_sub(b) ^ b.rotate_left(8); b = b.wrapping_add(a);
        a = a.wrapping_sub(c) ^ c.rotate_left(16); c = c.wrapping_add(b);
        b = b.wrapping_sub(a) ^ a.rotate_left(19); a = a.wrapping_add(c);
        c = c.wrapping_sub(b) ^ b.rotate_left(4); b = b.wrapping_add(a);
        left -= 12; at += 12;
    }
    a = a.wrapping_add(word(s, at)); b = b.wrapping_add(word(s, at + 4)); c = c.wrapping_add(word(s, at + 8));
    c = (c ^ b).wrapping_sub(b.rotate_left(14)); a = (a ^ c).wrapping_sub(c.rotate_left(11));
    b = (b ^ a).wrapping_sub(a.rotate_left(25)); c = (c ^ b).wrapping_sub(b.rotate_left(16));
    a = (a ^ c).wrapping_sub(c.rotate_left(4)); b = (b ^ a).wrapping_sub(a.rotate_left(14));
    (c ^ b).wrapping_sub(b.rotate_left(24))
}

#[cfg(test)]
mod tests {
    use super::hash;
    #[test] fn the_games_own_names() {
        for (n, h) in [("S_CROUCH", 0xd8d4dc10u32), ("T_CROUCH", 0xa445f7a9), ("Transition0", 0xeeb862e0), ("Transition1", 0x6b8aa8be), ("S_CLOSE_COMBAT_KICK", 0x7379ab6e), ("S_UPRIGHT_BASIC_NAVIGATION", 0xb49818ce)] {
            assert_eq!(hash(n), h, "{n}");
        }
    }
}

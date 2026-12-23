//! Chance. A small generator (xorshift) whose state is saved, so a reload does not change what was going to happen.
#[derive(Clone, Copy, Debug)]
pub struct Dice(pub u32);
impl Default for Dice { fn default() -> Dice { Dice(0x2F6E_2B1D) } }
impl Dice {
    pub fn next(&mut self) -> u32 { let mut x = if self.0 == 0 { 1 } else { self.0 }; x ^= x << 13; x ^= x >> 17; x ^= x << 5; self.0 = x; x }
    /// 0 to 1, without 1.
    pub fn roll(&mut self) -> f32 { (self.next() >> 8) as f32 / 16_777_216.0 }
    pub fn chance(&mut self, p: f32) -> bool { self.roll() < p }
    pub fn range(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.roll() }
    pub fn below(&mut self, n: usize) -> usize { ((self.roll() * n as f32) as usize).min(n.saturating_sub(1)) }
    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> { if of.is_empty() { None } else { Some(&of[self.below(of.len())]) } }
}
#[cfg(test)]
mod tests {
    use super::Dice;
    #[test] fn fair_enough() {
        let mut d = Dice::default(); let n = 20_000; let hits = (0..n).filter(|_| d.chance(0.35)).count() as f32 / n as f32;
        assert!((hits - 0.35).abs() < 0.02, "{hits}"); let mut seen = [0; 5]; for _ in 0..5000 { seen[d.below(5)] += 1; } assert!(seen.iter().all(|&s| s > 850), "{seen:?}");
        for _ in 0..1000 { let r = d.range(30.0, 60.0); assert!((30.0..60.0).contains(&r)); }
    }
}

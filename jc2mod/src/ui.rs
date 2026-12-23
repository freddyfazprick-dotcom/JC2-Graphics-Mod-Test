//! What the mod shows on screen, as a list of simple shapes. JC2FX draws them (its overlay.h `OvDraw`); a picture that
//! is 1080 units high is assumed, `anchor` says which edge x counts from.
#[repr(C)] #[derive(Clone, Copy, Debug)]
pub struct Jc2Draw { pub kind: u32, pub anchor: u32, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub color: [f32; 4], pub size: f32, pub pos: [f32; 3], pub text: [u8; 100] }
const _: () = assert!(core::mem::size_of::<Jc2Draw>() == 156);
pub const RECT: u32 = 0; pub const TEXT: u32 = 1; pub const LABEL: u32 = 2;     // LABEL: centred on x
pub const MARK: u32 = 3;                                                        // at `pos` in the world: a diamond, the text and the distance
pub const LEFT: u32 = 0; pub const MIDDLE: u32 = 1; pub const RIGHT: u32 = 2;
pub type Color = [f32; 4];
pub const WHITE: Color = [0.93, 0.95, 0.96, 1.0]; pub const DIM: Color = [0.62, 0.67, 0.70, 1.0]; pub const AMBER: Color = [1.0, 0.68, 0.22, 1.0]; pub const RED: Color = [1.0, 0.27, 0.20, 1.0];
pub const BLUE: Color = [0.48, 0.80, 1.0, 1.0]; pub const GREEN: Color = [0.52, 0.90, 0.55, 1.0]; pub const PANEL: Color = [0.03, 0.045, 0.055, 0.86]; pub const BAR: Color = [0.20, 0.42, 0.55, 0.55];
pub fn fade(c: Color, a: f32) -> Color { [c[0], c[1], c[2], c[3] * a.clamp(0.0, 1.0)] }

#[derive(Default)]
pub struct Canvas { pub list: Vec<Jc2Draw> }
impl Canvas {
    fn put(&mut self, kind: u32, anchor: u32, r: [f32; 4], color: Color, size: f32, pos: [f32; 3], s: &str) {
        if self.list.len() >= 400 || color[3] <= 0.0 { return; }
        let mut text = [0u8; 100]; for (o, c) in text[..99].iter_mut().zip(s.chars().map(plain)) { *o = c; }
        self.list.push(Jc2Draw { kind, anchor, x: r[0], y: r[1], w: r[2], h: r[3], color, size, pos, text });
    }
    pub fn rect(&mut self, anchor: u32, x: f32, y: f32, w: f32, h: f32, c: Color) { self.put(RECT, anchor, [x, y, w, h], c, 0.0, [0.0; 3], "") }
    pub fn text(&mut self, anchor: u32, x: f32, y: f32, size: f32, c: Color, s: &str) { self.put(TEXT, anchor, [x, y, 0.0, 0.0], c, size, [0.0; 3], s) }
    pub fn label(&mut self, anchor: u32, x: f32, y: f32, size: f32, c: Color, s: &str) { self.put(LABEL, anchor, [x, y, 0.0, 0.0], c, size, [0.0; 3], s) }
    pub fn mark(&mut self, pos: [f32; 3], c: Color, s: &str) { self.put(MARK, 0, [0.0; 4], c, 18.0, pos, s) }
    pub fn bar(&mut self, anchor: u32, x: f32, y: f32, w: f32, h: f32, k: f32, c: Color) { self.rect(anchor, x, y, w, h, fade(PANEL, 0.9)); self.rect(anchor, x, y, w * k.clamp(0.0, 1.0), h, c); }
}
/// The overlay's font has the printable ASCII characters.
fn plain(c: char) -> u8 {
    match c { ' '..='~' => c as u8, 'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => b'a', 'é' | 'è' | 'ê' | 'ë' => b'e', 'í' | 'ì' | 'î' | 'ï' => b'i', 'ó' | 'ò' | 'ô' | 'õ' | 'ö' => b'o', 'ú' | 'ù' | 'û' | 'ü' => b'u', 'ç' => b'c', 'ñ' => b'n', '’' | '‘' => b'\'', '–' | '—' => b'-', _ => b'?' }
}
/// Breaks a sentence into lines of at most `n` characters.
pub fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![]; for w in s.split_whitespace() { match out.last_mut() { Some(l) if l.chars().count() + 1 + w.chars().count() <= n => { l.push(' '); l.push_str(w); } _ => out.push(w.to_string()) } } out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn text_fits() { let mut c = Canvas::default(); c.text(0, 1.0, 2.0, 18.0, WHITE, &"é".repeat(300)); assert_eq!((c.list[0].text[98], c.list[0].text[99]), (b'e', 0)); for _ in 0..999 { c.rect(0, 0.0, 0.0, 1.0, 1.0, WHITE); } assert_eq!(c.list.len(), 400);
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]); assert!(wrap("", 5).is_empty()); }
}

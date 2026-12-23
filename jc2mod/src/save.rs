//! One small text file with everything the mod remembers between sessions: `key value` lines, one list entry per line
//! (`key[] a|b|c`). It is written to a second file first and then renamed, so a power cut leaves the old one.
use std::collections::HashMap;
use std::path::Path;

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Save { one: HashMap<String, String>, many: HashMap<String, Vec<Vec<String>>> }

fn clean(s: &str) -> String { s.chars().map(|c| if c == '|' || c.is_control() { ' ' } else { c }).collect() }
impl Save {
    pub fn read(text: &str) -> Save {
        let mut s = Save::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once(' ') else { continue };
            if let Some(k) = k.strip_suffix("[]") { s.many.entry(k.into()).or_default().push(v.split('|').map(str::to_string).collect()); } else { s.one.insert(k.into(), v.into()); }
        }
        s
    }
    pub fn text(&self) -> String {
        let mut l: Vec<String> = self.one.iter().map(|(k, v)| format!("{k} {v}")).collect(); l.sort();
        let mut keys: Vec<_> = self.many.keys().collect(); keys.sort();
        for k in keys { for r in &self.many[k] { l.push(format!("{k}[] {}", r.join("|"))); } }
        l.join("\n") + "\n"
    }
    pub fn load(path: &Path) -> Save { std::fs::read_to_string(path).map(|t| Save::read(&t)).unwrap_or_default() }
    pub fn store(&self, path: &Path) -> std::io::Result<()> {
        let new = path.with_extension("new"); std::fs::write(&new, self.text())?; std::fs::rename(&new, path)
    }
    pub fn put(&mut self, k: &str, v: impl ToString) { self.one.insert(k.into(), clean(&v.to_string())); }
    pub fn row(&mut self, k: &str, v: &[&dyn ToString]) { self.many.entry(k.into()).or_default().push(v.iter().map(|x| clean(&x.to_string())).collect()); }
    pub fn get<T: std::str::FromStr>(&self, k: &str) -> Option<T> { self.one.get(k)?.parse().ok() }
    pub fn num(&self, k: &str) -> f32 { self.get::<f32>(k).filter(|v| v.is_finite()).unwrap_or(0.0) }
    pub fn rows(&self, k: &str) -> &[Vec<String>] { self.many.get(k).map(|v| &v[..]).unwrap_or(&[]) }
}
/// Field `i` of a row, or its zero if the file has been damaged.
pub fn field<T: std::str::FromStr + Default>(row: &[String], i: usize) -> T { row.get(i).and_then(|v| v.parse().ok()).unwrap_or_default() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn comes_back_as_it_was() {
        let mut s = Save::default(); s.put("fame", 12.5); s.put("name", "a|b\nc"); s.row("foe", &[&"Captain Ali", &3, &0.25]); s.row("foe", &[&"X", &1, &1.0]);
        let r = Save::read(&s.text()); assert_eq!(r, s); assert_eq!(r.num("fame"), 12.5); assert_eq!(r.get::<String>("name").unwrap(), "a b c");
        assert_eq!(field::<u32>(&r.rows("foe")[0], 1), 3); assert_eq!(field::<f32>(&r.rows("foe")[1], 9), 0.0); assert!(r.rows("none").is_empty());
        let bad = Save::read("garbage\nfame x\nfoe[] \n\0\0\0"); assert_eq!(bad.num("fame"), 0.0); assert_eq!(field::<u32>(&bad.rows("foe")[0], 0), 0);
        let p = std::env::temp_dir().join("jc2mod_save_test.txt"); s.store(&p).unwrap(); s.store(&p).unwrap(); assert_eq!(Save::load(&p), s); std::fs::remove_file(p).unwrap();
    }
}

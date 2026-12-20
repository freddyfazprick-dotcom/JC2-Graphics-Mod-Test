//! JC2Mod.ini: plain `key=value` lines, `;` comments, [sections] ignored. Missing keys use defaults.
use std::collections::HashMap;

#[derive(Clone)]
pub struct Config { v: HashMap<String, String> }

impl Config {
    pub fn load(path: &std::path::Path) -> Config {
        let mut v = HashMap::new();
        if let Ok(s) = std::fs::read_to_string(path) {
            for line in s.lines() {
                let line = line.split(';').next().unwrap_or("").trim();
                if line.starts_with('[') || line.is_empty() { continue; }
                if let Some((k, val)) = line.split_once('=') { v.insert(k.trim().to_ascii_lowercase(), val.trim().to_string()); }
            }
            crate::log!("config: {} settings from {}", v.len(), path.display());
        } else {
            crate::log!("config: {} not found, using defaults", path.display());
        }
        Config { v }
    }
    pub fn flag(&self, key: &str, default: bool) -> bool {
        match self.v.get(&key.to_ascii_lowercase()) { Some(s) => s != "0" && !s.eq_ignore_ascii_case("false"), None => default }
    }
    #[allow(dead_code)]
    pub fn float(&self, key: &str, default: f32) -> f32 {
        self.v.get(&key.to_ascii_lowercase()).and_then(|s| s.parse().ok()).unwrap_or(default)
    }
}

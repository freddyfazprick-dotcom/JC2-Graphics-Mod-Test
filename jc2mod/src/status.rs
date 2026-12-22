//! A short self-report other DLLs (JC2FX's menu, plugins) can show: build, map, safe mode, hooks, plugins.
use std::sync::Mutex;

static S: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

pub fn set(key: &'static str, v: &str) {
    let mut s = S.lock().unwrap_or_else(|p| p.into_inner());
    match s.iter_mut().find(|(k, _)| *k == key) { Some(e) => e.1 = v.to_string(), None => s.push((key, v.to_string())) }
}
pub fn get(key: &str) -> Option<String> {
    S.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(k, _)| *k == key).map(|e| e.1.clone())
}

pub fn text() -> String {
    let mut t = format!("JC2Mod {}\n", env!("CARGO_PKG_VERSION"));
    for (k, v) in S.lock().unwrap_or_else(|p| p.into_inner()).iter() { t.push_str(&format!("{k}: {v}\n")); }
    t
}

/// Writes "key: value" lines (UTF-8, NUL-terminated, cut to fit) into buf; returns the bytes the full text needs.
#[no_mangle]
pub unsafe extern "C" fn jc2mod_status(buf: *mut u8, len: u32) -> u32 {
    let t = text();
    if !buf.is_null() && len > 0 {
        let n = t.len().min(len as usize - 1);
        core::ptr::copy_nonoverlapping(t.as_ptr(), buf, n);
        *buf.add(n) = 0;
    }
    t.len() as u32 + 1
}

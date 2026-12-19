//! Timestamped log file (JC2Mod.log next to the DLL).
use std::io::Write;
use std::sync::Mutex;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);

pub fn open(path: &std::path::Path) {
    if let Ok(f) = std::fs::File::create(path) { *LOG.lock().unwrap_or_else(|p| p.into_inner()) = Some(f); }
}

pub fn write(msg: &str) {
    let t = unsafe { let mut t = core::mem::zeroed(); GetLocalTime(&mut t); t };
    if let Some(f) = LOG.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        let _ = writeln!(f, "[{:02}:{:02}:{:02}.{:03}] {}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds, msg);
        let _ = f.flush();
    }
}

#[macro_export]
macro_rules! log { ($($a:tt)*) => { $crate::log::write(&format!($($a)*)) } }

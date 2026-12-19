//! CrtGuard: stop the game's C runtime (MSVCR80) from killing the game over a bad argument.
//!
//! Found in a JC2Mod crash dump: JC2's paged file reader (JustCause2.exe+0xdc80b) calls fread on a cached FILE* that
//! another thread has just fclose'd (the game closes the file BEFORE taking the lock that clears its cache). Visual C++
//! 2005's runtime treats fread on a closed stream as an "invalid parameter" and, by default, terminates the process on
//! the spot (exception 0xC000000D, no normal crash path). The window is tiny in the original game; different thread
//! timing (Vulkan, profiling) makes it much easier to hit.
//! With an invalid-parameter handler installed the runtime instead RETURNS an error from that call (fread reads 0
//! bytes, errno EINVAL) - the game's reader then simply re-reads on its next request. Each occurrence is logged.
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

static HITS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn on_invalid_parameter(_expr: *const u16, _func: *const u16, _file: *const u16, _line: u32, _reserved: usize) {
    let n = HITS.fetch_add(1, Ordering::Relaxed) + 1;
    crate::flight::event(format!("CrtGuard: C runtime rejected a bad call (#{n})"));
    if n == 1 { crate::crashdump::write("crtguard", core::ptr::null_mut()); }   // one diagnostic dump: who made the bad call
    if n <= 20 || n % 1000 == 0 {
        crate::log!("CrtGuard: the game's C runtime rejected a bad call (#{n}, e.g. fread on a file another thread just closed) - returned an error instead of closing the game");
    }
}

type SetHandler = unsafe extern "C" fn(unsafe extern "C" fn(*const u16, *const u16, *const u16, u32, usize)) -> usize;

pub fn install(cfg: &crate::config::Config) {
    if !cfg.flag("CrtGuard", true) { crate::log!("CrtGuard: off in JC2Mod.ini"); return; }
    unsafe {
        let m = GetModuleHandleA(b"MSVCR80.dll\0".as_ptr());
        if m.is_null() { crate::log!("CrtGuard: MSVCR80.dll not loaded - nothing to guard"); return; }
        match GetProcAddress(m, b"_set_invalid_parameter_handler\0".as_ptr()) {
            Some(f) => {
                let set: SetHandler = core::mem::transmute(f);
                let prev = set(on_invalid_parameter);
                crate::log!("CrtGuard: on (MSVCR80 invalid-parameter handler installed{})", if prev != 0 { ", replacing the game's" } else { "" });
            }
            None => crate::log!("CrtGuard: MSVCR80 has no _set_invalid_parameter_handler - not installed"),
        }
    }
}

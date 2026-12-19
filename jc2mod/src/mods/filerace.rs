//! FileRaceFix: close JC2's file race at its source.
//!
//! JC2's paged reader keeps the last FILE* it read from in a global cache and reads under the game's file lock. The
//! close path calls fclose OUTSIDE that lock and clears the cache afterwards, so a loader thread can fread the FILE
//! another thread has just closed (MSVCR80 then kills the process, or - with CrtGuard - the read fails and the game
//! writes past a buffer). Here every fclose of the game runs inside the game's own file lock and, if the file being
//! closed is the cached one, clears the cache in the same step. A reader then either finishes before the close or sees
//! an empty cache and reopens - never a closed file. The CRITICAL_SECTION is re-entrant, so threads already holding it
//! are unaffected.
use crate::map::Map;
use core::ffi::c_void;
use windows_sys::Win32::System::Threading::{EnterCriticalSection, LeaveCriticalSection, CRITICAL_SECTION};
use std::sync::atomic::{AtomicU32, Ordering};

static mut O_FCLOSE: usize = 0;
static mut CACHE: usize = 0;
static mut LOCK_PTR: usize = 0;
static CLEARED: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn h_fclose(f: *mut c_void) -> i32 {
    let real = core::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void) -> i32>(O_FCLOSE);
    let lock = *(LOCK_PTR as *const *mut CRITICAL_SECTION);
    if lock.is_null() { return real(f); }
    EnterCriticalSection(lock);
    let cache = CACHE as *mut usize;
    let was_cached = *cache == f as usize;
    if was_cached { *cache = usize::MAX; }            // -1: "no file cached", as the game itself writes it
    let r = real(f);
    LeaveCriticalSection(lock);
    if was_cached {
        let n = CLEARED.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 5 { crate::log!("FileRaceFix: closed the game's cached file inside its file lock (#{n})"); }
    }
    r
}

pub fn install(cfg: &crate::config::Config, map: &'static Map) {
    if !cfg.flag("FileRaceFix", true) { crate::log!("FileRaceFix: off in JC2Mod.ini"); return; }
    unsafe {
        CACHE = map.file_cache; LOCK_PTR = map.file_lock_ptr;
        let exe = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) as usize;
        match crate::iat::hook_into(exe, "MSVCR80.dll", "fclose", h_fclose as *const () as usize, &raw mut O_FCLOSE) {
            Some(_) => crate::log!("FileRaceFix: the game's fclose now runs inside its file lock (cache {:#x}, lock {:#x})", map.file_cache, map.file_lock_ptr),
            None => crate::log!("FileRaceFix: fclose import not found - not installed"),
        }
    }
}

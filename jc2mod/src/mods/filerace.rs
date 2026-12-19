//! FileRaceFix: JC2 reads files that another of its threads has already closed. Fixed by closing read-only files late.
//!
//! Found in two crash dumps: the game's paged reader (JustCause2.exe+0xdc7c0, under the game's file lock) freads a
//! FILE whose flags show it was already fclose'd (read flag gone, neighbouring open FILEs still have it). The game
//! closes a file entry on one loader thread while another thread still holds that entry and reads it a moment later.
//! MSVCR80 then aborts the game; with the read merely failing, the game builds a texture from a header it never read
//! (garbage mip count) and overruns its stack.
//!
//! Taking the lock alone cannot fix that (the late reader still holds a pointer to a closed FILE), so every fclose of
//! a READ-ONLY file is deferred: the file stays open DeferSeconds (default 10) longer and is then closed inside the
//! game's own file lock, clearing the game's cached FILE* if it is that one. Late readers get the right data from a
//! still-open file, and the FILE slot cannot be reused for another file in the meantime. Files opened for writing (saves,
//! settings) are closed at once, exactly as before.
use crate::map::Map;
use core::ffi::c_void;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::System::Threading::{EnterCriticalSection, LeaveCriticalSection, Sleep, CRITICAL_SECTION};

static mut O_FCLOSE: usize = 0;
static mut O_FCLOSE_CPP: usize = 0;
static mut CACHE: usize = 0;
static mut LOCK_PTR: usize = 0;
static DEFER_MS: AtomicU32 = AtomicU32::new(10_000);
static DEFERRED: AtomicU32 = AtomicU32::new(0);
static PENDING: Mutex<VecDeque<(usize, u32)>> = Mutex::new(VecDeque::new());

const IOREAD: u32 = 0x1; const IOWRT: u32 = 0x2; const IORW: u32 = 0x80;     // MSVCR80 FILE::_flag bits

fn now_ms() -> u32 { unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() } }

unsafe fn real_close(f: usize) -> i32 {
    let real = core::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void) -> i32>(O_FCLOSE);
    let lock = *(LOCK_PTR as *const *mut CRITICAL_SECTION);
    if !lock.is_null() { EnterCriticalSection(lock); }
    let cache = CACHE as *mut usize;
    if *cache == f { *cache = usize::MAX; }               // -1: "no file cached", as the game itself writes it
    let r = real(f as *mut c_void);
    if !lock.is_null() { LeaveCriticalSection(lock); }
    r
}

unsafe extern "C" fn h_fclose(f: *mut c_void) -> i32 {
    if f.is_null() { return real_close(0); }
    let flag = *((f as usize + 12) as *const u32);
    let read_only = flag & IOREAD != 0 && flag & (IOWRT | IORW) == 0;
    if !read_only { return real_close(f as usize); }
    let mut q = PENDING.lock().unwrap_or_else(|p| p.into_inner());
    if q.iter().any(|&(g, _)| g == f as usize) { return 0; }            // the game closing the same FILE twice
    q.push_back((f as usize, now_ms()));
    let over = if q.len() > 256 { q.pop_front() } else { None };          // never hold more than 256 extra files open
    drop(q);
    if let Some((g, _)) = over { real_close(g); }
    let n = DEFERRED.fetch_add(1, Ordering::Relaxed) + 1;
    crate::flight::event(format!("fclose deferred: FILE {:p} (#{n})", f));
    if n <= 3 { crate::log!("FileRaceFix: read-only file close deferred (#{n}) - late readers keep valid data"); }
    0
}

unsafe extern "system" fn closer_thread(_: *mut c_void) -> u32 {
    loop {
        Sleep(500);
        let due: Vec<usize> = {
            let mut q = PENDING.lock().unwrap_or_else(|p| p.into_inner());
            let t = now_ms(); let wait = DEFER_MS.load(Ordering::Relaxed);
            let mut v = Vec::new();
            while let Some(&(f, at)) = q.front() { if t.wrapping_sub(at) >= wait { v.push(f); q.pop_front(); } else { break; } }
            v
        };
        for f in due { real_close(f); }
    }
}

pub fn install(cfg: &crate::config::Config, map: &'static Map) {
    if !cfg.flag("FileRaceFix", true) { crate::log!("FileRaceFix: off in JC2Mod.ini"); return; }
    DEFER_MS.store((cfg.float("DeferSeconds", 10.0).max(1.0) * 1000.0) as u32, Ordering::Relaxed);
    unsafe {
        CACHE = map.file_cache; LOCK_PTR = map.file_lock_ptr;
        let exe = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) as usize;
        let a = crate::iat::hook_into(exe, "MSVCR80.dll", "fclose", h_fclose as *const () as usize, &raw mut O_FCLOSE);
        let cpp = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(b"MSVCP80.dll\0".as_ptr()) as usize;
        let b = crate::iat::hook_into(cpp, "MSVCR80.dll", "fclose", h_fclose as *const () as usize, &raw mut O_FCLOSE_CPP);
        if O_FCLOSE == 0 { O_FCLOSE = O_FCLOSE_CPP; }
        if a.is_none() && b.is_none() { crate::log!("FileRaceFix: fclose import not found - not installed"); return; }
        let h = windows_sys::Win32::System::Threading::CreateThread(core::ptr::null(), 0, Some(closer_thread), core::ptr::null(), 0, core::ptr::null_mut());
        if !h.is_null() { windows_sys::Win32::Foundation::CloseHandle(h); }
        crate::log!("FileRaceFix: read-only files close {} s late, inside the game's file lock (exe {}, MSVCP80 {})",
                    DEFER_MS.load(Ordering::Relaxed) / 1000, if a.is_some() { "hooked" } else { "-" }, if b.is_some() { "hooked" } else { "-" });
    }
}

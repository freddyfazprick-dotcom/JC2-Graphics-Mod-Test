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
/// FILE* -> lower-case path, for files the game opened through fopen/_wfopen/_fsopen/_wfsopen
static PATHS: Mutex<Option<std::collections::HashMap<usize, String>>> = Mutex::new(None);
static mut GAME_DIR: String = String::new();
static mut O_FOPEN: usize = 0; static mut O_WFOPEN: usize = 0; static mut O_FSOPEN: usize = 0; static mut O_WFSOPEN: usize = 0;
static mut O_CFA: usize = 0; static mut O_CFW: usize = 0;

fn norm(p: &str) -> String { p.replace('/', "\\").to_ascii_lowercase() }

/// 0.7.3 Redirect: a file at <game>\JC2Remaster\<path> replaces the game's <game>\<path> at open time - nothing in
/// Steam's files is changed, so Steam (which now puts its own files back) has nothing to restore. Read-only opens only.
struct Redir { a: Vec<u8>, w: Vec<u16>, used: core::sync::atomic::AtomicBool }
static REDIR: std::sync::OnceLock<std::collections::HashMap<String, Redir>> = std::sync::OnceLock::new();
fn build_redirects(game: &str) -> usize {
    let root = format!("{game}\\JC2Remaster");
    let mut map = std::collections::HashMap::new();
    let mut stack = vec![std::path::PathBuf::from(&root)];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() { stack.push(p); continue; }
            let full = p.to_string_lossy().to_string();
            let Some(rel) = full.get(root.len() + 1..) else { continue };
            let key = norm(&format!("{game}\\{rel}"));
            let mut a: Vec<u8> = full.as_bytes().to_vec(); a.push(0);
            let mut w: Vec<u16> = full.encode_utf16().collect(); w.push(0);
            map.insert(key, Redir { a, w, used: core::sync::atomic::AtomicBool::new(false) });
        }
    }
    let n = map.len();
    let _ = REDIR.set(map);
    n
}
fn redirect_of(path: &str, write: bool) -> Option<&'static Redir> {
    if write { return None; }
    let r = REDIR.get()?;
    if r.is_empty() { return None; }
    let e = r.get(&norm(&full_path(path)))?;
    if !e.used.swap(true, core::sync::atomic::Ordering::Relaxed) {
        crate::log!("Redirect: {} -> {}", path, String::from_utf8_lossy(&e.a[..e.a.len() - 1]));
    }
    Some(e)
}
unsafe fn cstr(p: *const u8) -> String { if p.is_null() { return String::new(); } let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf8_lossy(core::slice::from_raw_parts(p, n)).into_owned() }
unsafe fn wstr(p: *const u16) -> String { if p.is_null() { return String::new(); } let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf16_lossy(core::slice::from_raw_parts(p, n)) }
fn full_path(p: &str) -> String {
    let n = norm(p);
    if n.len() > 1 && (n.as_bytes()[1] == b':' || n.starts_with("\\\\")) { n } else { format!("{}\\{}", unsafe { (*(&raw const GAME_DIR)).clone() }, n.trim_start_matches(".\\")) }
}
/// Before the game opens a path, close any deferred FILE of that same path, so the open can never be blocked by it.
fn before_open(path: &str) {
    let full = full_path(path);
    let victims: Vec<usize> = {
        let paths = PATHS.lock().unwrap_or_else(|p| p.into_inner());
        let Some(m) = paths.as_ref() else { return };
        let mut q = PENDING.lock().unwrap_or_else(|p| p.into_inner());
        let v: Vec<usize> = q.iter().map(|&(f, _)| f).filter(|f| m.get(f).map(|p| *p == full).unwrap_or(false)).collect();
        q.retain(|(f, _)| !v.contains(f));
        v
    };
    for f in victims { unsafe { real_close(f); } crate::flight::event(format!("deferred file closed early: the game reopens {full}")); }
}
fn remember(f: *mut c_void, path: String) {
    if f.is_null() { return; }
    PATHS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(Default::default).insert(f as usize, full_path(&path));
}
/// (0.6.5 closed a deferred FILE early only for write reopens and kept files open until exit; that left the game
/// stuck on the main menu with garbled menu textures, so 0.6.6 is back to 0.6.4: any reopen closes it early.)
fn wants_write_mode(m: &str) -> bool { m.contains('w') || m.contains('a') || m.contains('+') }
fn wants_write_access(a: u32) -> bool { a & (0x4000_0000 | 0x0001_0000 | 0x0000_0002 | 0x0000_0004 | 0x1000_0000) != 0 }
unsafe extern "C" fn h_fopen(n: *const u8, m: *const u8) -> *mut c_void {
    let mut p = cstr(n); let mut n = n;
    if let Some(r) = redirect_of(&p, wants_write_mode(&cstr(m))) { n = r.a.as_ptr(); p = cstr(n); }
    before_open(&p);
    let f = core::mem::transmute::<usize, unsafe extern "C" fn(*const u8, *const u8) -> *mut c_void>(O_FOPEN)(n, m); remember(f, p); f
}
unsafe extern "C" fn h_wfopen(n: *const u16, m: *const u16) -> *mut c_void {
    let mut p = wstr(n); let mut n = n;
    if let Some(r) = redirect_of(&p, wants_write_mode(&wstr(m))) { n = r.w.as_ptr(); p = wstr(n); }
    before_open(&p);
    let f = core::mem::transmute::<usize, unsafe extern "C" fn(*const u16, *const u16) -> *mut c_void>(O_WFOPEN)(n, m); remember(f, p); f
}
unsafe extern "C" fn h_fsopen(n: *const u8, m: *const u8, sh: i32) -> *mut c_void {
    let mut p = cstr(n); let mut n = n;
    if let Some(r) = redirect_of(&p, wants_write_mode(&cstr(m))) { n = r.a.as_ptr(); p = cstr(n); }
    before_open(&p);
    let f = core::mem::transmute::<usize, unsafe extern "C" fn(*const u8, *const u8, i32) -> *mut c_void>(O_FSOPEN)(n, m, sh); remember(f, p); f
}
unsafe extern "C" fn h_wfsopen(n: *const u16, m: *const u16, sh: i32) -> *mut c_void {
    let mut p = wstr(n); let mut n = n;
    if let Some(r) = redirect_of(&p, wants_write_mode(&wstr(m))) { n = r.w.as_ptr(); p = wstr(n); }
    before_open(&p);
    let f = core::mem::transmute::<usize, unsafe extern "C" fn(*const u16, *const u16, i32) -> *mut c_void>(O_WFSOPEN)(n, m, sh); remember(f, p); f
}
type CFW = unsafe extern "system" fn(*const u16, u32, u32, *const c_void, u32, u32, *mut c_void) -> *mut c_void;
type CFA = unsafe extern "system" fn(*const u8, u32, u32, *const c_void, u32, u32, *mut c_void) -> *mut c_void;
unsafe extern "system" fn h_cfw(n: *const u16, a: u32, sh: u32, sa: *const c_void, cd: u32, fl: u32, t: *mut c_void) -> *mut c_void {
    let e = windows_sys::Win32::Foundation::GetLastError();
    let mut n = n; if let Some(r) = redirect_of(&wstr(n), wants_write_access(a)) { n = r.w.as_ptr(); }
    before_open(&wstr(n)); windows_sys::Win32::Foundation::SetLastError(e);
    core::mem::transmute::<usize, CFW>(O_CFW)(n, a, sh, sa, cd, fl, t)
}
unsafe extern "system" fn h_cfa(n: *const u8, a: u32, sh: u32, sa: *const c_void, cd: u32, fl: u32, t: *mut c_void) -> *mut c_void {
    let e = windows_sys::Win32::Foundation::GetLastError();
    let mut n = n; if let Some(r) = redirect_of(&cstr(n), wants_write_access(a)) { n = r.a.as_ptr(); }
    before_open(&cstr(n)); windows_sys::Win32::Foundation::SetLastError(e);
    core::mem::transmute::<usize, CFA>(O_CFA)(n, a, sh, sa, cd, fl, t)
}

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

/// The path of a FILE that was opened before JC2Mod started (JC2FX starts it when the game creates its graphics device,
/// and the game opens its first archives before that). Asked from Windows through the file handle behind the FILE.
unsafe fn path_from_file(f: *mut c_void) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    let crt = GetModuleHandleA(b"MSVCR80.dll\0".as_ptr());
    if crt.is_null() { return None; }
    let get = GetProcAddress(crt, b"_get_osfhandle\0".as_ptr())?;
    let get: unsafe extern "C" fn(i32) -> isize = core::mem::transmute(get);
    let fd = *((f as usize + 16) as *const i32);                     // FILE::_file
    if fd < 0 || fd > 2048 { return None; }
    let h = get(fd);
    if h == -1 || h == 0 { return None; }
    let mut buf = [0u16; 520];
    let n = GetFinalPathNameByHandleW(h as _, buf.as_mut_ptr(), buf.len() as u32, 0) as usize;
    if n == 0 || n >= buf.len() { return None; }
    let p = String::from_utf16_lossy(&buf[..n]);
    let p = p.strip_prefix("\\\\?\\").unwrap_or(&p).to_string();        // "\\?\D:\..." -> "D:\..."
    Some(norm(&p))
}

unsafe extern "C" fn h_fclose(f: *mut c_void) -> i32 {
    if f.is_null() { return real_close(0); }
    let flag = *((f as usize + 12) as *const u32);
    let read_only = flag & IOREAD != 0 && flag & (IOWRT | IORW) == 0;
    // only the game's own data files: read-only, inside the Just Cause 2 folder. Files opened through the hooks are
    // known by path; files opened before JC2Mod started are looked up from their handle (0.6.4: these were closed at
    // once, so the start-up race - fread on a closed FILE, then garbage at JustCause2.exe+0x55064d - could still happen)
    let known = PATHS.lock().unwrap_or_else(|p| p.into_inner()).as_mut().and_then(|m| m.remove(&(f as usize)));
    let path = match known { Some(p) => Some(p), None if read_only => path_from_file(f), None => None };
    let game_data = path.as_ref().map(|p| p.starts_with(&*(&raw const GAME_DIR))).unwrap_or(false);
    if !read_only || !game_data { return real_close(f as usize); }
    let mut q = PENDING.lock().unwrap_or_else(|p| p.into_inner());
    if q.iter().any(|&(g, _)| g == f as usize) { return 0; }            // the game closing the same FILE twice
    q.push_back((f as usize, now_ms()));
    let over = if q.len() > 200 { q.pop_front() } else { None };          // never hold more than 200 extra files open
    drop(q);
    if let Some((g, _)) = over { real_close(g); }
    let n = DEFERRED.fetch_add(1, Ordering::Relaxed) + 1;
    crate::flight::event(format!("fclose deferred: {} (#{n})", path.unwrap_or_default()));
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
            while let Some(&(f, at)) = q.front() { if wait != u32::MAX && t.wrapping_sub(at) >= wait { v.push(f); q.pop_front(); } else { break; } }
            v
        };
        for f in due { real_close(f); }
    }
}

pub fn install(cfg: &crate::config::Config, map: &'static Map) {
    if !cfg.flag("FileRaceFix", true) { crate::log!("FileRaceFix: off in JC2Mod.ini"); return; }
    // 0.6.6: 30 s by default - the game read dropzone\separate_files.arc 14.5 s after closing it (past the old 10 s);
    // 0 = until exit (0.6.5 behaviour, which left the game stuck on the menu)
    let ds = cfg.float("DeferSeconds", 30.0);
    DEFER_MS.store(if ds <= 0.0 { u32::MAX } else { (ds.max(1.0) * 1000.0) as u32 }, Ordering::Relaxed);
    unsafe {
        CACHE = map.file_cache; LOCK_PTR = map.file_lock_ptr;
        let exe = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) as usize;
        let a = crate::iat::hook_into(exe, "MSVCR80.dll", "fclose", h_fclose as *const () as usize, &raw mut O_FCLOSE);
        let cpp = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(b"MSVCP80.dll\0".as_ptr()) as usize;
        let b = crate::iat::hook_into(cpp, "MSVCR80.dll", "fclose", h_fclose as *const () as usize, &raw mut O_FCLOSE_CPP);
        if O_FCLOSE == 0 { O_FCLOSE = O_FCLOSE_CPP; }
        let mut buf = [0u16; 260];
        let n = windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(core::ptr::null_mut(), buf.as_mut_ptr(), 260) as usize;
        let exe_path = norm(&String::from_utf16_lossy(&buf[..n]));
        GAME_DIR = exe_path.rsplit_once('\\').map(|(d, _)| d.to_string()).unwrap_or_default();
        *PATHS.lock().unwrap_or_else(|p| p.into_inner()) = Some(Default::default());
        let nr = build_redirects(&(*(&raw const GAME_DIR)).clone());
        crate::log!("Redirect: {nr} file(s) in JC2Remaster\\ replace the game's own at open time (Steam's files untouched)");
        let mut opens = 0;
        for m in [exe, cpp] {
            for (name, new, slot) in [("fopen", h_fopen as *const () as usize, &raw mut O_FOPEN), ("_wfopen", h_wfopen as *const () as usize, &raw mut O_WFOPEN),
                                      ("_fsopen", h_fsopen as *const () as usize, &raw mut O_FSOPEN), ("_wfsopen", h_wfsopen as *const () as usize, &raw mut O_WFSOPEN)] {
                if crate::iat::hook_into(m, "MSVCR80.dll", name, new, slot).is_some() { opens += 1; }
            }
            if crate::iat::hook_into(m, "KERNEL32.dll", "CreateFileW", h_cfw as *const () as usize, &raw mut O_CFW).is_some() { opens += 1; }
            if crate::iat::hook_into(m, "KERNEL32.dll", "CreateFileA", h_cfa as *const () as usize, &raw mut O_CFA).is_some() { opens += 1; }
        }
        let gd = (*(&raw const GAME_DIR)).clone();
        crate::log!("FileRaceFix: {opens} open functions watched; only read-only files inside {gd} are closed late, and a file the game reopens is closed first");
        if a.is_none() && b.is_none() { crate::log!("FileRaceFix: fclose import not found - not installed"); return; }
        let h = windows_sys::Win32::System::Threading::CreateThread(core::ptr::null(), 0, Some(closer_thread), core::ptr::null(), 0, core::ptr::null_mut());
        if !h.is_null() { windows_sys::Win32::Foundation::CloseHandle(h); }
        let dm = DEFER_MS.load(Ordering::Relaxed);
        crate::log!("FileRaceFix: read-only game files close {}, inside the game's file lock (exe {}, MSVCP80 {})",
                    if dm == u32::MAX { "when the game exits (or when the same file is opened for writing)".to_string() } else { format!("{} s late", dm / 1000) }, if a.is_some() { "hooked" } else { "-" }, if b.is_some() { "hooked" } else { "-" });
    }
}

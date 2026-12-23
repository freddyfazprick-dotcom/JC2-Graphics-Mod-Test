//! CrashDumps: a crash dump for every way the game can end other than the player quitting, and for every hang.
//!
//!   - unhandled exceptions: our filter stays installed even when the game sets its own (the game's filter is chained
//!     after ours, so its own justcause2_*_crash dumps still get written)
//!   - TerminateProcess on the game itself, and Rust panics in JC2Mod: dump, then let it end
//!   - hangs: every second the game window is checked with Windows' own "Not Responding" test (IsHungAppWindow);
//!     after HangSeconds (default 10) of not responding, one dump of every thread is written per hang
//!   - ExitProcess = the game quitting normally: logged, no dump
//! Dumps: JC2Mod_<reason>_<date>_<time>.dmp next to JC2Mod.dll. The one end no program can catch from the inside is a
//! Windows "fail fast" (used for heap corruption and stack-cookie failures): for that, JC2Mod_enable_windows_dumps.reg
//! turns on Windows' own dumps for JustCause2.exe (%LOCALAPPDATA%\CrashDumps).
use core::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HWND, LPARAM, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE};
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, SetUnhandledExceptionFilter, EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress, LoadLibraryA};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{CreateThread, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetProcessId, Sleep, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsHungAppWindow, IsWindowVisible, GetWindow, GW_OWNER};

#[repr(C)]
struct MinidumpExceptionInformation { thread_id: u32, exception_pointers: *mut EXCEPTION_POINTERS, client_pointers: BOOL }
type MiniDumpWriteDumpFn = unsafe extern "system" fn(HANDLE, u32, HANDLE, u32, *const MinidumpExceptionInformation, *const c_void, *const c_void) -> BOOL;

static GAME_FILTER: AtomicUsize = AtomicUsize::new(0);
static EXITING: AtomicBool = AtomicBool::new(false);
static DUMPED_FATAL: AtomicBool = AtomicBool::new(false);
static mut O_TERMINATE: usize = 0; static mut O_EXIT: usize = 0; static mut O_SUEF: usize = 0;
static HANG_SECONDS: AtomicU32 = AtomicU32::new(10);
static EXIT_DUMPS: AtomicBool = AtomicBool::new(true);
/// Set once the build is known: (game_ptr, quit_byte_offset, app_state, app_flag)
pub static EXIT_PROBE: std::sync::Mutex<Option<(usize, usize, usize, usize)>> = std::sync::Mutex::new(None);
pub static WM_QUIT_SEEN: AtomicU32 = AtomicU32::new(0);
fn exit_state() -> String {
    let Some((gp, off, st, fl)) = *EXIT_PROBE.lock().unwrap_or_else(|p| p.into_inner()) else { return "no map for this build".into() };
    unsafe {
        let game = *(gp as *const usize);
        let qb = if game != 0 { *((game + off) as *const u8) as i32 } else { -1 };
        let state = *(st as *const u32); let flag = *(fl as *const u8);
        let wq = WM_QUIT_SEEN.load(Ordering::SeqCst);
        format!("quit byte {qb}, app state {state}, app flag {flag}, WM_QUIT received {wq}x -> ended by {}",
            if wq > 0 { "a WM_QUIT message" } else if qb > 0 { "the game object's quit byte" } else if state == 1 && flag != 0 { "the app-state condition" }
            else if game == 0 { "a normal quit (the game had already shut its game object down; quit byte -1 = object gone)" } else { "none of the known conditions" })
    }
}

struct Job { reason: &'static str, tid: u32, ep: *mut EXCEPTION_POINTERS }

unsafe extern "system" fn writer_thread(p: *mut c_void) -> u32 {
    let job = &*(p as *const Job);
    let Some(f) = (|| { let m = LoadLibraryA(b"dbghelp.dll\0".as_ptr()); if m.is_null() { return None; }
                        GetProcAddress(m, b"MiniDumpWriteDump\0".as_ptr()).map(|f| core::mem::transmute::<_, MiniDumpWriteDumpFn>(f)) })() else {
        crate::log!("CrashDumps: dbghelp.dll unavailable - no dump"); return 0 };
    let mut t = core::mem::zeroed(); GetLocalTime(&mut t);
    let name = format!("JC2Mod_{}_{:04}{:02}{:02}_{:02}{:02}{:02}.dmp", job.reason, t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let path = crate::module_dir().join(&name);
    let w: Vec<u16> = path.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let h = CreateFileW(w.as_ptr(), FILE_GENERIC_WRITE, 0, core::ptr::null(), CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, core::ptr::null_mut());
    if h == INVALID_HANDLE_VALUE { crate::log!("CrashDumps: cannot create {name}"); return 0; }
    let info = MinidumpExceptionInformation { thread_id: job.tid, exception_pointers: job.ep, client_pointers: 0 };
    // thread info, referenced memory, data segments, handles, unloaded modules: enough to read every thread's stack
    let kind = 0x0000_0001 | 0x0000_0040 | 0x0000_0004 | 0x0000_1000 | 0x0000_0020;
    let ok = f(GetCurrentProcess(), GetCurrentProcessId(), h, kind, if job.ep.is_null() { core::ptr::null() } else { &info }, core::ptr::null(), core::ptr::null());
    CloseHandle(h);
    crate::flight::event(format!("dump written: {}", job.reason));
    crate::flight::save(&name);
    crate::log!("CrashDumps: {} -> {} (+ _events.txt: the last events before it)", job.reason, if ok != 0 { name.clone() } else { format!("{name} FAILED") });
    prune_dumps(KEEP_DUMPS.load(Ordering::Relaxed) as usize);
    0
}

/// 0.6.4: old dumps are removed whenever a new one is written - the newest DumpsKeep (default 3) stay, each with its
/// _events.txt. Only JC2Mod's own JC2Mod_*.dmp files next to JC2Mod.dll are touched.
pub static KEEP_DUMPS: AtomicU32 = AtomicU32::new(3);
fn prune_dumps(keep: usize) {
    let dir = crate::module_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mut dumps: Vec<(std::time::SystemTime, std::path::PathBuf)> = rd.filter_map(|e| e.ok()).filter_map(|e| {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with("JC2Mod_") && n.ends_with(".dmp") { Some((e.metadata().and_then(|m| m.modified()).ok()?, e.path())) } else { None }
    }).collect();
    dumps.sort_by(|a, b| b.0.cmp(&a.0));                                 // newest first
    let mut removed = 0;
    for (_, p) in dumps.into_iter().skip(keep.max(1)) {
        let ev = p.with_file_name(p.file_name().map(|n| n.to_string_lossy().replace(".dmp", "_events.txt")).unwrap_or_default());
        if std::fs::remove_file(&p).is_ok() { removed += 1; }
        let _ = std::fs::remove_file(ev);
    }
    if removed > 0 { crate::log!("CrashDumps: removed {removed} older dump(s), kept the newest {}", keep.max(1)); }
}

/// "module+offset" for an address (or "outside every module").
pub fn where_is(addr: usize) -> String {
    unsafe {
        let mut m = core::ptr::null_mut();
        if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, addr as *const u16, &mut m) == 0 {
            return format!("{addr:#x} (outside every module)");
        }
        let mut buf = [0u16; 260];
        let n = windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(m, buf.as_mut_ptr(), 260) as usize;
        let full = String::from_utf16_lossy(&buf[..n]);
        let name = full.rsplit('\\').next().unwrap_or(&full).to_string();
        format!("{name}+{:#x}", addr - m as usize)
    }
}
fn describe(ep: *const EXCEPTION_POINTERS) -> String {
    unsafe {
        if ep.is_null() || (*ep).ExceptionRecord.is_null() { return "no exception record".into(); }
        let r = &*(*ep).ExceptionRecord;
        let mut s = format!("{:#010x} at {} (thread {})", r.ExceptionCode as u32, where_is(r.ExceptionAddress as usize), GetCurrentThreadId());
        if r.ExceptionCode as u32 == 0xC0000005 && r.NumberParameters >= 2 {
            let op = match r.ExceptionInformation[0] { 0 => "reading", 1 => "writing", 8 => "executing", _ => "accessing" };
            s += &format!(", {op} address {:#x}", r.ExceptionInformation[1]);
        }
        s
    }
}

/// Writes a dump from a separate thread (works even when the failing thread has no stack left).
pub fn write(reason: &'static str, ep: *mut EXCEPTION_POINTERS) {
    let job = Job { reason, tid: unsafe { GetCurrentThreadId() }, ep };
    unsafe {
        let h = CreateThread(core::ptr::null(), 0, Some(writer_thread), &job as *const Job as *const c_void, 0, core::ptr::null_mut());
        if !h.is_null() { WaitForSingleObject(h, 60_000); CloseHandle(h); }
    }
}

unsafe extern "system" fn our_filter(ep: *const EXCEPTION_POINTERS) -> i32 {
    if !DUMPED_FATAL.swap(true, Ordering::SeqCst) {
        let what = describe(ep);
        crate::flight::event(format!("unhandled exception {what}"));
        crate::log!("CrashDumps: unhandled exception {what} - writing a dump");
        write("crash", ep as *mut _);
    }
    let g = GAME_FILTER.load(Ordering::SeqCst);
    if g != 0 { return core::mem::transmute::<usize, unsafe extern "system" fn(*const EXCEPTION_POINTERS) -> i32>(g)(ep); }
    0 // EXCEPTION_CONTINUE_SEARCH: Windows' own handling (and WER) goes on
}
/// The game (or its C runtime) installing its own filter: remember it and keep ours in front.
unsafe extern "system" fn h_suef(f: LPTOP_LEVEL_EXCEPTION_FILTER) -> LPTOP_LEVEL_EXCEPTION_FILTER {
    let prev = GAME_FILTER.swap(f.map(|x| x as usize).unwrap_or(0), Ordering::SeqCst);
    if prev == 0 { None } else { Some(core::mem::transmute::<usize, unsafe extern "system" fn(*const EXCEPTION_POINTERS) -> i32>(prev)) }
}
unsafe extern "system" fn h_terminate(p: HANDLE, code: u32) -> BOOL {
    if (p == GetCurrentProcess() || GetProcessId(p) == GetCurrentProcessId()) && !EXITING.load(Ordering::SeqCst) && !DUMPED_FATAL.swap(true, Ordering::SeqCst) {
        let who = game_callers();
        crate::flight::event(format!("TerminateProcess({code:#x}) called from {who}"));
        crate::log!("CrashDumps: the game is being terminated (TerminateProcess, code {code:#x}) from {who} - writing a dump");
        write("terminated", core::ptr::null_mut());
    }
    core::mem::transmute::<usize, unsafe extern "system" fn(HANDLE, u32) -> BOOL>(O_TERMINATE)(p, code)
}
/// Return addresses into game code found on the current stack (who asked for this exit / termination).
/// Only values that follow a real call instruction count: e8 rel32, ff 15 [abs32], ff d0-d7 (register),
/// ff 50-57 disp8 and ff 90-97 disp32 (through a register, e.g. a virtual call).
pub fn game_callers() -> String {
    let marker = 0u32;
    let sp = &marker as *const u32 as usize;
    let mut out = Vec::new();
    unsafe {
        let exe = GetModuleHandleA(core::ptr::null()) as usize;
        let mut mb: windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION = core::mem::zeroed();
        if windows_sys::Win32::System::Memory::VirtualQuery(sp as *const c_void, &mut mb, core::mem::size_of_val(&mb)) == 0 { return "stack unreadable".into(); }
        let top = mb.BaseAddress as usize + mb.RegionSize;
        let mut a = sp;
        while a + 4 <= top && out.len() < 16 {
            let v = *(a as *const usize);
            if v > exe + 0x1010 && v < exe + 0x0099_2000 {
                let b = core::slice::from_raw_parts((v - 7) as *const u8, 7);
                let call = b[2] == 0xE8
                    || (b[1] == 0xFF && b[2] == 0x15)
                    || (b[5] == 0xFF && (0xD0..=0xD7).contains(&b[6]))
                    || (b[4] == 0xFF && (0x50..=0x57).contains(&b[5]))
                    || (b[1] == 0xFF && (0x90..=0x97).contains(&b[2]));
                if call { out.push(format!("JustCause2.exe+{:#x}", v - exe)); }
            }
            a += 4;
        }
    }
    if out.is_empty() { "none (called from the very top of the thread: the game's main loop ended normally)".into() } else { out.join(" < ") }
}

/// Steam's copy protection (CEG) quits with ExitProcess from a game worker thread, leaving its marker 0x8000dead just
/// above the call (as the exit code or as a fake return address), when it finds the game's code changed in memory or
/// a debugger attached. Recognising it tells a protection exit apart from a real quit.
unsafe fn ceg_marker(code: u32) -> bool {
    if code == 0x8000_DEAD { return true; }
    let mut probe = 0u32;
    let mut p = (&mut probe as *mut u32) as usize;
    let end = p + 0x400;
    while p < end {
        if !crate::iat::readable(p, 4) { break; }
        if *(p as *const u32) == 0x8000_DEAD { return true; }
        p += 4;
    }
    false
}

/// True once the ExitProcess hook is in (safe mode can only count crashes when it sees normal quits).
pub fn exit_hooked() -> bool { unsafe { O_EXIT != 0 } }

unsafe extern "system" fn h_exit(code: u32) -> ! {
    EXITING.store(true, Ordering::SeqCst);
    if ceg_marker(code) {
        crate::flight::event("ExitProcess by Steam's copy protection (marker 0x8000dead)".into());
        crate::log!("CrashDumps: STEAM COPY PROTECTION ended the game (exit marker 0x8000dead, thread {}). It does this when the game's own code was changed in memory or a debugger is seen - a mod that patches JustCause2.exe's code (or a CPU debug-register breakpoint) is the usual cause. JC2Mod does neither unless AllowCodePatches=1 / QuitFlag=1.", windows_sys::Win32::System::Threading::GetCurrentThreadId());
    }
    if !ceg_marker(code) {   // the game ended itself: a normal quit, whatever its exit code
        crate::plugins::shutdown();
        crate::safemode::mark_clean();
    }
    let who = game_callers();
    let why = exit_state();
    crate::flight::event(format!("ExitProcess({code}) called from {who}; {why}"));
    crate::log!("CrashDumps: the game is quitting (ExitProcess, code {code}); game code on the stack: {who}");
    crate::log!("CrashDumps: main loop state at exit: {why}");
    if EXIT_DUMPS.load(Ordering::Relaxed) && !DUMPED_FATAL.swap(true, Ordering::SeqCst) { write("exit", core::ptr::null_mut()); }
    core::mem::transmute::<usize, unsafe extern "system" fn(u32) -> !>(O_EXIT)(code)
}

/// First-chance faults that no handler can recover from: running code outside every loaded module (the game jumped
/// into garbage) and stack overflow. Those often end the process before any filter runs, so the dump is written here,
/// at the first such fault. Everything else is left to the game's own handlers.
unsafe extern "system" fn fatal_veh(ep: *mut EXCEPTION_POINTERS) -> i32 {
    if ep.is_null() || (*ep).ExceptionRecord.is_null() || DUMPED_FATAL.load(Ordering::SeqCst) { return 0; }
    let rec = &*(*ep).ExceptionRecord;
    let code = rec.ExceptionCode as u32;
    let fatal = if code == 0xC00000FD { true }                                     // stack overflow
        else if code == 0xC0000005 || code == 0xC000001D || code == 0xC0000096 {  // access violation, illegal/privileged instruction
            let mut m = core::ptr::null_mut();
            GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, rec.ExceptionAddress as *const u16, &mut m) == 0
        } else { false };
    if fatal && !DUMPED_FATAL.swap(true, Ordering::SeqCst) {
        let what = describe(ep);
        crate::flight::event(format!("FATAL fault {what}"));
        crate::log!("CrashDumps: fatal fault {what} (code outside every module, or stack overflow) - writing a dump");
        let _ = code;
        write("crash", ep);
    }
    0 // EXCEPTION_CONTINUE_SEARCH
}

/// Called by the panic hook: dump before the abort.
pub fn on_panic() { if !DUMPED_FATAL.swap(true, Ordering::SeqCst) { write("panic", core::ptr::null_mut()); } }

unsafe extern "system" fn find_window(h: HWND, out: LPARAM) -> BOOL {
    let mut pid = 0u32; GetWindowThreadProcessId(h, &mut pid);
    if pid == GetCurrentProcessId() && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() { *(out as *mut HWND) = h; return 0; }
    1
}
/// JC2Launch 1.3 sets this for the game it starts. It then writes the hang report itself: a frozen game often cannot
/// (Update 84: every thread stopped, the one that writes the dump included).
fn watched_from_outside() -> bool { std::env::var_os("JC2LAUNCH_WATCH").is_some() }

unsafe extern "system" fn hang_watch(_: *mut c_void) -> u32 {
    let limit = HANG_SECONDS.load(Ordering::Relaxed).max(3);
    let (mut hung_for, mut dumped) = (0u32, false);
    loop {
        Sleep(1000);
        if EXITING.load(Ordering::SeqCst) { return 0; }
        let mut wnd: HWND = core::ptr::null_mut();
        EnumWindows(Some(find_window), &mut wnd as *mut HWND as LPARAM);
        if wnd.is_null() { continue; }
        crate::mods::quitwatch::watch_window(wnd);
        if IsHungAppWindow(wnd) != 0 {
            hung_for += 1;
            if hung_for >= limit && !dumped && watched_from_outside() {
                dumped = true;
                crate::log!("CrashDumps: the game has not responded for {hung_for} s - JC2Launch is writing the report from outside (JC2Launch_hang.txt)");
            }
            if hung_for >= limit && !dumped {
                crate::flight::event(format!("not responding for {hung_for} s"));
                crate::log!("CrashDumps: the game has not responded for {hung_for} s - writing a dump of every thread");
                write("hang", core::ptr::null_mut()); dumped = true;
            }
        } else {
            if dumped { crate::log!("CrashDumps: the game is responding again after {hung_for} s"); }
            hung_for = 0; dumped = false;
        }
    }
}

pub fn install(cfg: &crate::config::Config) {
    KEEP_DUMPS.store(cfg.float("DumpsKeep", 3.0).max(1.0) as u32, Ordering::Relaxed);
    if !cfg.flag("CrashDumps", true) { crate::log!("CrashDumps: off in JC2Mod.ini"); return; }
    HANG_SECONDS.store(cfg.float("HangSeconds", 10.0) as u32, Ordering::Relaxed);
    EXIT_DUMPS.store(cfg.flag("ExitDumps", false), Ordering::Relaxed);
    unsafe {
        AddVectoredExceptionHandler(1, Some(fatal_veh));
        let prev = SetUnhandledExceptionFilter(Some(our_filter));
        if let Some(p) = prev { GAME_FILTER.store(p as usize, Ordering::SeqCst); }
        let mut n = 0;
        for m in [&b"JustCause2.exe\0"[..], b"MSVCR80.dll\0", b"MSVCP80.dll\0"] {
            let base = GetModuleHandleA(m.as_ptr()) as usize;
            if crate::iat::hook_into(base, "KERNEL32.dll", "SetUnhandledExceptionFilter", h_suef as *const () as usize, &raw mut O_SUEF).is_some() { n += 1; }
            if crate::iat::hook_into(base, "KERNEL32.dll", "TerminateProcess", h_terminate as *const () as usize, &raw mut O_TERMINATE).is_some() { n += 1; }
            if crate::iat::hook_into(base, "KERNEL32.dll", "ExitProcess", h_exit as *const () as usize, &raw mut O_EXIT).is_some() { n += 1; }
        }
        let h = CreateThread(core::ptr::null(), 0, Some(hang_watch), core::ptr::null(), 0, core::ptr::null_mut());
        if !h.is_null() { CloseHandle(h); }
        crate::log!("CrashDumps: on (crash filter kept in front of the game's, {n} exit/filter imports hooked, hang dump after {} s not responding)", HANG_SECONDS.load(Ordering::Relaxed));
    }
    let _ = INFINITE;
}

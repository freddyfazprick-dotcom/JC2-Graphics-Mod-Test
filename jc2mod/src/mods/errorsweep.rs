//! ErrorSweep: every place the game, its libraries or Windows report a problem, in one log.
//!
//!   - failed GAME ASSERTIONS: the game's assertion handler is compiled out in the release build but still called,
//!     only when a check fails, with the condition, function, source file and line. Each distinct one is logged
//!     (first time in full, then a count), so null objects, missing resources and broken states show up by name.
//!   - OutputDebugString text from every module (the game, DXVK, Steam, drivers) - libraries print their errors there.
//!   - FIRST-CHANCE EXCEPTIONS: every exception any code raises, even ones that are caught and hidden (benign
//!     thread-naming / debug-print exceptions skipped), deduplicated by code and place.
//!   - a MODULE INVENTORY: every DLL loaded in the game with its path; anything from outside Windows and the game
//!     folder (overlays, injectors, recorders) is flagged.
//! Everything also goes into the flight recorder, so it is saved with every dump.
use core::ffi::c_void;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS};

static SEEN: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);
static TOTAL: AtomicU32 = AtomicU32::new(0);
static mut O_ODSA: usize = 0; static mut O_ODSW: usize = 0;

/// Log a line once per distinct key; repeats are counted and reported every 100th time (at most 2000 lines in all).
fn once(kind: &str, key: String, line: impl FnOnce() -> String) {
    let n = {
        let mut g = SEEN.lock().unwrap_or_else(|p| p.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        let c = m.entry(key).or_insert(0); *c += 1; *c
    };
    if (n == 1 || n % 100 == 0) && TOTAL.fetch_add(1, Ordering::Relaxed) < 2000 {
        let l = line();
        crate::flight::event(format!("{kind}: {l}{}", if n > 1 { format!(" (x{n})") } else { String::new() }));
        crate::log!("{kind}: {l}{}", if n > 1 { format!(" (seen {n} times)") } else { String::new() });
    }
}
unsafe fn cstr(p: *const u8, max: usize) -> String {
    if p.is_null() { return "?".into(); }
    let mut mb: windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION = core::mem::zeroed();
    if windows_sys::Win32::System::Memory::VirtualQuery(p as *const c_void, &mut mb, core::mem::size_of_val(&mb)) == 0 || mb.State != 0x1000 { return "?".into(); }
    let mut n = 0; while n < max && *p.add(n) != 0 { n += 1; }
    String::from_utf8_lossy(core::slice::from_raw_parts(p, n)).into_owned()
}

// ---- failed game assertions
unsafe extern "C" fn on_assert(expr: *const u8, func: *const u8, file: *const u8, line: u32) {
    let e = cstr(expr, 200); let f = cstr(func, 300); let fl = cstr(file, 200);
    let short = fl.rsplit(['\\', '/']).next().unwrap_or(&fl).to_string();
    let caller = crate::crashdump::game_callers().split(" < ").next().unwrap_or("").to_string();
    once("GameAssert", format!("{e}|{short}|{line}|{caller}"), || format!("FAILED CHECK \"{e}\" in {f} ({short}:{line}), called from {caller}"));
}

// ---- OutputDebugString
unsafe extern "system" fn h_odsa(s: *const u8) {
    let t = cstr(s, 600); let t = t.trim_end().to_string();
    if !t.is_empty() { once("DebugText", t.clone(), || t.clone()); }
    core::mem::transmute::<usize, unsafe extern "system" fn(*const u8)>(O_ODSA)(s)
}
unsafe extern "system" fn h_odsw(s: *const u16) {
    if !s.is_null() { let mut n = 0; while n < 600 && *s.add(n) != 0 { n += 1; }
        let t = String::from_utf16_lossy(core::slice::from_raw_parts(s, n)).trim_end().to_string();
        if !t.is_empty() { once("DebugText", t.clone(), || t.clone()); } }
    core::mem::transmute::<usize, unsafe extern "system" fn(*const u16)>(O_ODSW)(s)
}

// ---- first-chance exceptions
unsafe extern "system" fn first_chance(ep: *mut EXCEPTION_POINTERS) -> i32 {
    if ep.is_null() || (*ep).ExceptionRecord.is_null() { return 0; }
    let r = &*(*ep).ExceptionRecord; let code = r.ExceptionCode as u32;
    // thread naming, debug-print, our own single-step / breakpoint machinery: not errors
    if matches!(code, 0x406D_1388 | 0x4001_0006 | 0x4001_000A | 0x8000_0004 | 0x8000_0003) { return 0; }
    let at = crate::crashdump::where_is(r.ExceptionAddress as usize);
    let what = match code { 0xC000_0005 => "access violation", 0xE06D_7363 => "C++ exception (thrown, maybe caught)", 0xC000_00FD => "stack overflow",
        0xC000_001D => "illegal instruction", 0xC000_0094 => "integer divide by zero", 0xC000_008E | 0xC000_0090 | 0xC000_0091 => "float error",
        0xC000_0374 => "HEAP CORRUPTION", 0xC000_0409 => "stack buffer overrun", 0xC000_000D => "invalid parameter", 0x8000_0002 => "misaligned data", _ => "exception" };
    let detail = if code == 0xC000_0005 && r.NumberParameters >= 2 {
        format!(", {} {:#x}", match r.ExceptionInformation[0] { 0 => "reading", 1 => "writing", 8 => "executing", _ => "at" }, r.ExceptionInformation[1]) } else { String::new() };
    once("Exception", format!("{code:x}@{at}"), || format!("{what} {code:#010x} at {at}{detail} (thread {})", windows_sys::Win32::System::Threading::GetCurrentThreadId()));
    0 // keep searching: the game's own handlers decide
}

// ---- module inventory
pub fn inventory(tag: &str) {
    unsafe {
        use windows_sys::Win32::System::ProcessStatus::{EnumProcessModules, GetModuleFileNameExW};
        let proc_ = windows_sys::Win32::System::Threading::GetCurrentProcess();
        let mut mods = [core::ptr::null_mut(); 512]; let mut need = 0u32;
        if EnumProcessModules(proc_, mods.as_mut_ptr(), core::mem::size_of_val(&mods) as u32, &mut need) == 0 { return; }
        let n = (need as usize / core::mem::size_of::<usize>()).min(512);
        let game = crate::module_dir().to_string_lossy().to_lowercase();
        let (mut sys, mut ours, mut other) = (0, 0, Vec::new());
        for &m in &mods[..n] {
            let mut b = [0u16; 520]; let l = GetModuleFileNameExW(proc_, m, b.as_mut_ptr(), 520) as usize;
            let path = String::from_utf16_lossy(&b[..l]); let low = path.to_lowercase();
            if low.starts_with("c:\\windows\\") { sys += 1; }
            else if low.starts_with(&game) { ours += 1; once("Module", low.clone(), || format!("game-folder module: {path}")); }
            else { other.push(path.clone()); once("Module", low.clone(), || format!("OUTSIDE MODULE (not Windows, not the game folder): {path}")); }
        }
        crate::log!("ErrorSweep: module inventory {tag}: {n} loaded - {sys} Windows, {ours} game folder, {} from elsewhere", other.len());
    }
}
unsafe extern "system" fn later(_: *mut c_void) -> u32 { windows_sys::Win32::System::Threading::Sleep(30_000); inventory("after 30 s"); 0 }

pub fn install(cfg: &crate::config::Config, map: Option<&'static crate::map::Map>) {
    if !cfg.flag("ErrorSweep", true) { crate::log!("ErrorSweep: off in JC2Mod.ini"); return; }
    unsafe {
        AddVectoredExceptionHandler(0, Some(first_chance));           // last in line: sees what the others pass on
        let a = crate::iat::hook_all_modules("KERNEL32.dll", "OutputDebugStringA", h_odsa as *const () as usize, &raw mut O_ODSA);
        let w = crate::iat::hook_all_modules("KERNEL32.dll", "OutputDebugStringW", h_odsw as *const () as usize, &raw mut O_ODSW);
        let asrt = match map {
            Some(m) => match crate::hook::install(&m.assert_fn, on_assert as *const () as usize) { Ok(_) => "hooked".to_string(), Err(e) => e },
            None => "no map for this build".into(),
        };
        crate::log!("ErrorSweep: on - game assertions {asrt}; debug text from {} modules; first-chance exceptions logged", a + w);
        inventory("at start");
        let h = windows_sys::Win32::System::Threading::CreateThread(core::ptr::null(), 0, Some(later), core::ptr::null(), 0, core::ptr::null_mut());
        if !h.is_null() { windows_sys::Win32::Foundation::CloseHandle(h); }
    }
}

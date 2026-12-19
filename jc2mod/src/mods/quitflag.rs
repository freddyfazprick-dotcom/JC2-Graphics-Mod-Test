//! QuitFlag: catch the exact game code that decides to quit.
//!
//! The game's main loop ends when the quit byte of the game object becomes non-zero (map: game_ptr, quit_byte_offset).
//! A CPU data breakpoint (debug register DR0, "break on write", 1 byte) is put on that byte in every game thread; when
//! any instruction writes it, the processor stops right after it, and JC2Mod logs the instruction's place in the game,
//! the value written and the game code on the stack, then lets the game continue. If the value is non-zero (quit), a
//! dump is written too. Threads created later are armed by a watcher that runs once a second.
use core::ffi::c_void;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, GetThreadContext, SetThreadContext, CONTEXT, EXCEPTION_POINTERS};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId, OpenThread, ResumeThread, Sleep, SuspendThread,
    THREAD_GET_CONTEXT, THREAD_SET_CONTEXT, THREAD_SUSPEND_RESUME};

const CONTEXT_DEBUG_REGISTERS_X86: u32 = 0x0001_0010;
static TARGET: AtomicUsize = AtomicUsize::new(0);
static HITS: AtomicU32 = AtomicU32::new(0);
static ARMED: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

unsafe extern "system" fn veh(ep: *mut EXCEPTION_POINTERS) -> i32 {
    let rec = &*(*ep).ExceptionRecord; let ctx = &mut *(*ep).ContextRecord;
    if rec.ExceptionCode as u32 != 0x8000_0004 || ctx.Dr6 & 1 == 0 { return 0; }   // not our single-step: pass on
    ctx.Dr6 &= !0xF;
    let t = TARGET.load(Ordering::SeqCst);
    let val = if t != 0 { *(t as *const u8) } else { 0 };
    let n = HITS.fetch_add(1, Ordering::Relaxed) + 1;
    if val != 0 || n <= 5 {
        let at = crate::crashdump::where_is(ctx.Eip as usize);
        let who = crate::crashdump::game_callers();
        crate::flight::event(format!("QUIT BYTE written = {val} by instruction before {at}; game code: {who}"));
        crate::log!("QuitFlag: the game's quit byte was set to {val} by the instruction just before {at} (thread {}); game code on the stack: {who}", GetCurrentThreadId());
        if val != 0 { crate::crashdump::write("quitflag", ep); }
    }
    -1 // EXCEPTION_CONTINUE_EXECUTION
}

unsafe fn arm_all(target: usize) {
    let me = GetCurrentThreadId(); let pid = GetCurrentProcessId();
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    if snap.is_null() || snap as isize == -1 { return; }
    let mut te: THREADENTRY32 = core::mem::zeroed(); te.dwSize = core::mem::size_of::<THREADENTRY32>() as u32;
    let mut todo = Vec::with_capacity(256);
    let mut ok = Thread32First(snap, &mut te);
    while ok != 0 { if te.th32OwnerProcessID == pid && te.th32ThreadID != me { todo.push(te.th32ThreadID); } ok = Thread32Next(snap, &mut te); }
    CloseHandle(snap);
    let mut armed = ARMED.lock().unwrap_or_else(|p| p.into_inner());
    let set = armed.get_or_insert_with(HashSet::new);
    let mut newly = 0;
    for tid in todo {
        if set.contains(&tid) { continue; }
        let h = OpenThread(THREAD_GET_CONTEXT | THREAD_SET_CONTEXT | THREAD_SUSPEND_RESUME, 0, tid);
        if h.is_null() { continue; }
        if SuspendThread(h) != u32::MAX {
            let mut c: CONTEXT = core::mem::zeroed(); c.ContextFlags = CONTEXT_DEBUG_REGISTERS_X86;
            if GetThreadContext(h, &mut c) != 0 && c.Dr7 & 0xFF == 0 {                 // never take over registers in use
                c.Dr0 = target as u32;
                c.Dr7 = (c.Dr7 & !0x000F_0003) | 0x1 | (0b01 << 16);                     // L0 on, RW0 = write, LEN0 = 1 byte
                if SetThreadContext(h, &c) != 0 { set.insert(tid); newly += 1; }
            }
            ResumeThread(h);
        }
        CloseHandle(h);
    }
    if newly > 0 && set.len() == newly { crate::log!("QuitFlag: data breakpoint on the quit byte ({target:#x}) armed in {newly} threads"); }
}

unsafe extern "system" fn watcher(p: *mut c_void) -> u32 {
    let (game_ptr, off) = { let m = &*(p as *const crate::map::Map); (m.game_ptr, m.quit_byte_offset) };
    loop {
        Sleep(1000);
        let game = *(game_ptr as *const usize);
        if game == 0 { continue; }
        let t = game + off;
        if TARGET.swap(t, Ordering::SeqCst) != t {
            *ARMED.lock().unwrap_or_else(|p| p.into_inner()) = Some(HashSet::new());
            crate::log!("QuitFlag: game object at {game:#x}, quit byte at {t:#x} (now {})", *(t as *const u8));
        }
        arm_all(t);
    }
}

pub fn install(cfg: &crate::config::Config, map: &'static crate::map::Map) {
    if !cfg.flag("QuitFlag", false) { crate::log!("QuitFlag: off (Steam's copy protection treats CPU debug registers as a debugger and quits the game; QuitFlag=1 to force)"); return; }
    unsafe {
        AddVectoredExceptionHandler(1, Some(veh));
        let h = windows_sys::Win32::System::Threading::CreateThread(core::ptr::null(), 0, Some(watcher), map as *const _ as *const c_void, 0, core::ptr::null_mut());
        if !h.is_null() { CloseHandle(h); }
    }
    crate::log!("QuitFlag: watching for the game object; a CPU data breakpoint will catch whoever sets its quit byte");
}

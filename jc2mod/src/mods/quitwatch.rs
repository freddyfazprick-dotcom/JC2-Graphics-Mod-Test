//! QuitWatch: find out who tells the game to quit.
//! The last exits came from the very top of the main thread (WinMain returned): the main loop ended as if told to
//! quit. This logs every way that can happen: the game calling PostQuitMessage or DestroyWindow, any WM_CLOSE /
//! WM_DESTROY / WM_QUIT / WM_ENDSESSION / SC_CLOSE posted or sent through its imports, and - by watching the game
//! window itself - those messages arriving from anywhere else (Windows, Steam, another program).
use core::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM, BOOL};
use windows_sys::Win32::UI::WindowsAndMessaging::{CallWindowProcW, SetWindowLongW, GWL_WNDPROC};

static mut O_PQM: usize = 0; static mut O_DW: usize = 0;
static mut O_PMA: usize = 0; static mut O_PMW: usize = 0; static mut O_SMA: usize = 0; static mut O_SMW: usize = 0;
static OLD_PROC: AtomicIsize = AtomicIsize::new(0);

fn name(msg: u32, wp: usize) -> Option<&'static str> {
    match msg { 0x0002 => Some("WM_DESTROY"), 0x0010 => Some("WM_CLOSE"), 0x0012 => Some("WM_QUIT"), 0x0011 => Some("WM_QUERYENDSESSION"),
                0x0016 => Some("WM_ENDSESSION"), 0x0112 if wp & 0xFFF0 == 0xF060 => Some("WM_SYSCOMMAND SC_CLOSE"), _ => None }
}
fn note(what: String) {
    let who = crate::crashdump::game_callers();
    crate::flight::event(format!("QUIT TRACE: {what}; game code: {who}"));
    crate::log!("QuitWatch: {what}; game code on the stack: {who}");
}
unsafe extern "system" fn h_pqm(code: i32) { note(format!("the game called PostQuitMessage({code})")); core::mem::transmute::<usize, unsafe extern "system" fn(i32)>(O_PQM)(code) }
unsafe extern "system" fn h_dw(h: HWND) -> BOOL { note(format!("the game called DestroyWindow({h:p})")); core::mem::transmute::<usize, unsafe extern "system" fn(HWND) -> BOOL>(O_DW)(h) }
type Msg = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> isize;
unsafe extern "system" fn h_pma(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> isize { if let Some(n) = name(m, w) { note(format!("the game posted {n}")); } core::mem::transmute::<usize, Msg>(O_PMA)(h, m, w, l) }
unsafe extern "system" fn h_pmw(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> isize { if let Some(n) = name(m, w) { note(format!("the game posted {n}")); } core::mem::transmute::<usize, Msg>(O_PMW)(h, m, w, l) }
unsafe extern "system" fn h_sma(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> isize { if let Some(n) = name(m, w) { note(format!("the game sent {n}")); } core::mem::transmute::<usize, Msg>(O_SMA)(h, m, w, l) }
unsafe extern "system" fn h_smw(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> isize { if let Some(n) = name(m, w) { note(format!("the game sent {n}")); } core::mem::transmute::<usize, Msg>(O_SMW)(h, m, w, l) }

unsafe extern "system" fn wnd_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(n) = name(m, w) { note(format!("the game window received {n}")); }
    CallWindowProcW(core::mem::transmute::<isize, windows_sys::Win32::UI::WindowsAndMessaging::WNDPROC>(OLD_PROC.load(Ordering::SeqCst)), h, m, w, l)
}
/// Called by the hang watcher once it has found the game window.
pub fn watch_window(h: HWND) {
    if OLD_PROC.load(Ordering::SeqCst) != 0 || h.is_null() { return; }
    let old = unsafe { SetWindowLongW(h, GWL_WNDPROC, wnd_proc as *const () as i32) } as isize;
    if old != 0 { OLD_PROC.store(old, Ordering::SeqCst); crate::log!("QuitWatch: watching the game window {h:p} for close/quit messages"); }
}

pub fn install() {
    let mut n = 0;
    unsafe {
        let exe = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) as usize;
        for (f, new, slot) in [("PostQuitMessage", h_pqm as *const () as usize, &raw mut O_PQM), ("DestroyWindow", h_dw as *const () as usize, &raw mut O_DW),
                               ("PostMessageA", h_pma as *const () as usize, &raw mut O_PMA), ("PostMessageW", h_pmw as *const () as usize, &raw mut O_PMW),
                               ("SendMessageA", h_sma as *const () as usize, &raw mut O_SMA), ("SendMessageW", h_smw as *const () as usize, &raw mut O_SMW)] {
            if crate::iat::hook_into(exe, "USER32.dll", f, new, slot).is_some() { n += 1; }
        }
    }
    crate::log!("QuitWatch: {n} quit-related imports watched; the game window is watched once it exists");
    let _: Option<*mut c_void> = None;
}

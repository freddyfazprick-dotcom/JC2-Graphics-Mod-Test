//! Dialogs: record every message box the game shows (title and text) in JC2Mod.log and the flight recorder.
//! The game reports some fatal errors with a message box and then quits; behind a full-screen game window the box can
//! be invisible, so the reason would otherwise be lost. The box itself is still shown as normal.
use core::ffi::c_void;
static mut O_MBA: usize = 0; static mut O_MBW: usize = 0; static mut O_MBXA: usize = 0; static mut O_MBXW: usize = 0;

unsafe fn a(p: *const u8) -> String { if p.is_null() { return String::new(); } let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf8_lossy(core::slice::from_raw_parts(p, n)).into_owned() }
unsafe fn w(p: *const u16) -> String { if p.is_null() { return String::new(); } let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf16_lossy(core::slice::from_raw_parts(p, n)) }
fn note(title: String, text: String) {
    let t = text.replace(['\r', '\n'], " ");
    crate::flight::event(format!("MESSAGE BOX \"{title}\": {t}"));
    crate::log!("Dialogs: the game shows a message box \"{title}\": {t}");
}
unsafe extern "system" fn h_mba(h: *mut c_void, text: *const u8, cap: *const u8, ty: u32) -> i32 {
    note(a(cap), a(text)); core::mem::transmute::<usize, unsafe extern "system" fn(*mut c_void, *const u8, *const u8, u32) -> i32>(O_MBA)(h, text, cap, ty)
}
unsafe extern "system" fn h_mbw(h: *mut c_void, text: *const u16, cap: *const u16, ty: u32) -> i32 {
    note(w(cap), w(text)); core::mem::transmute::<usize, unsafe extern "system" fn(*mut c_void, *const u16, *const u16, u32) -> i32>(O_MBW)(h, text, cap, ty)
}
unsafe extern "system" fn h_mbxa(h: *mut c_void, text: *const u8, cap: *const u8, ty: u32, lang: u16) -> i32 {
    note(a(cap), a(text)); core::mem::transmute::<usize, unsafe extern "system" fn(*mut c_void, *const u8, *const u8, u32, u16) -> i32>(O_MBXA)(h, text, cap, ty, lang)
}
unsafe extern "system" fn h_mbxw(h: *mut c_void, text: *const u16, cap: *const u16, ty: u32, lang: u16) -> i32 {
    note(w(cap), w(text)); core::mem::transmute::<usize, unsafe extern "system" fn(*mut c_void, *const u16, *const u16, u32, u16) -> i32>(O_MBXW)(h, text, cap, ty, lang)
}

pub fn install() {
    let mut n = 0;
    unsafe {
        for m in [&b"JustCause2.exe\0"[..], b"MSVCR80.dll\0", b"MSVCP80.dll\0", b"steam_api.dll\0"] {
            let base = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(m.as_ptr()) as usize;
            for (f, new, slot) in [("MessageBoxA", h_mba as *const () as usize, &raw mut O_MBA), ("MessageBoxW", h_mbw as *const () as usize, &raw mut O_MBW),
                                   ("MessageBoxExA", h_mbxa as *const () as usize, &raw mut O_MBXA), ("MessageBoxExW", h_mbxw as *const () as usize, &raw mut O_MBXW)] {
                if crate::iat::hook_into(base, "USER32.dll", f, new, slot).is_some() { n += 1; }
            }
        }
    }
    crate::log!("Dialogs: {n} message-box imports watched (exe, MSVCR80, MSVCP80, steam_api)");
}

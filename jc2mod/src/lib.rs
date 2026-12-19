//! JC2Mod - a hook-based modding framework for an installed copy of Just Cause 2.
//!
//! Loaded by JC2FX (dxgi.dll) or any DLL loader. On load it:
//!   1. identifies the game build by fingerprinting the exe's code section,
//!   2. reads JC2Mod.ini,
//!   3. installs only the hooks whose target bytes match what the address map expects for that build.
//! Nothing of the game is copied: hooks redirect the game's own functions to the code in `mods/`.

mod config;
mod gamebuild;
mod hook;
mod log;
mod map;
mod mods;

use core::ffi::c_void;
use windows_sys::Win32::Foundation::{BOOL, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::System::Threading::CreateThread;

static mut MODULE: HMODULE = core::ptr::null_mut();

/// Folder this DLL was loaded from (where JC2Mod.ini and JC2Mod.log live).
pub fn module_dir() -> std::path::PathBuf {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(MODULE, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let p = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    p.parent().map(|d| d.to_path_buf()).unwrap_or_default()
}

unsafe extern "system" fn init_thread(_: *mut c_void) -> u32 {
    log::open(&module_dir().join("JC2Mod.log"));
    log!("JC2Mod {} loaded", env!("CARGO_PKG_VERSION"));
    let cfg = config::Config::load(&module_dir().join("JC2Mod.ini"));
    let build = gamebuild::identify();
    log!("game build: {}", build.describe());
    let Some(map) = map::for_build(&build) else {
        log!("no address map for this build: no hooks installed (the game runs unmodified)");
        return 0;
    };
    mods::install_all(&cfg, map);
    log!("ready");
    0
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "system" fn DllMain(inst: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE = inst;
        DisableThreadLibraryCalls(inst);
        // never do real work under the loader lock: start a thread
        let h = CreateThread(core::ptr::null(), 0, Some(init_thread), core::ptr::null(), 0, core::ptr::null_mut());
        if !h.is_null() { windows_sys::Win32::Foundation::CloseHandle(h); }
    }
    1
}

/// For loaders that prefer an explicit call (JC2FX calls this if present). Safe to call more than once.
#[no_mangle]
pub extern "C" fn jc2mod_version() -> u32 { 0x0001_0000 }

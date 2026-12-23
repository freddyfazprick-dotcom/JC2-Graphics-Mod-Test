//! Plugins: DLLs in <game>\JC2Mod\plugins\ get JC2Mod's API (a versioned C table, sdk/jc2mod_plugin.h) and a call every
//! frame. A plugin exports
//!   int  jc2mod_plugin_init(const Jc2Api *api)   required; return 0 to stay loaded
//!   void jc2mod_plugin_frame(float dt)           optional; called once per frame (JC2FX's present)
//!   void jc2mod_plugin_shutdown(void)            optional; called when the game quits normally
//! Plugins run inside the game: a crash in one is a game crash (JC2Mod's crash dump names its DLL). PluginsEnabled=0
//! in JC2Mod.ini, safe mode, or deleting the DLL turns them off.
use core::ffi::{c_char, c_void};
use std::sync::Mutex;

pub const API_VERSION: u32 = 1;

#[repr(C)]
pub struct Jc2Api {
    pub size: u32,
    pub version: u32,
    pub log: unsafe extern "C" fn(*const c_char),
    pub get_state: unsafe extern "C" fn(*mut crate::mods::gamestate::Jc2State, u32) -> u32,
    pub get_lights: unsafe extern "C" fn(*mut crate::mods::lights::Jc2Light, u32) -> u32,
    pub read_mem: unsafe extern "C" fn(usize, *mut u8, u32) -> u32,
    pub ini_float: unsafe extern "C" fn(*const c_char, f32) -> f32,
    pub game_dir: *const c_char,
}
unsafe impl Sync for Jc2Api {}

struct Plugin { name: String, frame: Option<unsafe extern "C" fn(f32)>, shutdown: Option<unsafe extern "C" fn()> }
static PLUGINS: Mutex<Vec<Plugin>> = Mutex::new(Vec::new());
static mut API: Option<Jc2Api> = None;
static mut CFG: Option<crate::config::Config> = None;
static mut DIR_C: Vec<u8> = Vec::new();

unsafe fn cstr(p: *const c_char) -> String {
    if p.is_null() { return String::new(); }
    std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
}
unsafe extern "C" fn api_log(msg: *const c_char) { crate::log!("plugin: {}", cstr(msg)); }
unsafe extern "C" fn api_read(addr: usize, out: *mut u8, len: u32) -> u32 {
    if out.is_null() || len == 0 || len > 1 << 20 || addr < 0x10000 || !crate::iat::readable(addr, len as usize) { return 0; }
    core::ptr::copy_nonoverlapping(addr as *const u8, out, len as usize);
    len
}
unsafe extern "C" fn api_ini(key: *const c_char, def: f32) -> f32 {
    match (*(&raw const CFG)).as_ref() { Some(c) => c.float(&cstr(key), def), None => def }
}

pub fn load(cfg: &crate::config::Config) {
    if !cfg.flag("PluginsEnabled", true) { crate::log!("Plugins: off in JC2Mod.ini"); return; }
    let dir = crate::module_dir().join("JC2Mod").join("plugins");
    let Ok(rd) = std::fs::read_dir(&dir) else { crate::log!("Plugins: none (put plugin DLLs in JC2Mod\\plugins\\)"); return; };
    unsafe {
        *(&raw mut CFG) = Some(cfg.clone());
        let mut d = crate::module_dir().to_string_lossy().as_bytes().to_vec(); d.push(0);
        *(&raw mut DIR_C) = d;
        *(&raw mut API) = Some(Jc2Api {
            size: core::mem::size_of::<Jc2Api>() as u32, version: API_VERSION,
            log: api_log, get_state: crate::mods::gamestate::jc2mod_get_state, get_lights: crate::mods::lights::jc2mod_get_lights,
            read_mem: api_read, ini_float: api_ini, game_dir: (*(&raw const DIR_C)).as_ptr() as *const c_char,
        });
    }
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()).map(|x| !x.eq_ignore_ascii_case("dll")).unwrap_or(true) { continue; }
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        let w: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
        unsafe {
            let m = windows_sys::Win32::System::LibraryLoader::LoadLibraryW(w.as_ptr());
            if m.is_null() { crate::log!("Plugins: {name} could not be loaded (error {})", windows_sys::Win32::Foundation::GetLastError()); continue; }
            let sym = |s: &[u8]| windows_sys::Win32::System::LibraryLoader::GetProcAddress(m, s.as_ptr());
            let Some(init) = sym(b"jc2mod_plugin_init\0") else {
                crate::log!("Plugins: {name} has no jc2mod_plugin_init - unloaded");
                windows_sys::Win32::Foundation::FreeLibrary(m); continue;
            };
            let init: unsafe extern "C" fn(*const Jc2Api) -> i32 = core::mem::transmute(init);
            let api = (*(&raw const API)).as_ref().unwrap() as *const Jc2Api;
            let r = init(api);
            if r != 0 { crate::log!("Plugins: {name} declined to start ({r}) - unloaded"); windows_sys::Win32::Foundation::FreeLibrary(m); continue; }
            let frame = sym(b"jc2mod_plugin_frame\0").map(|f| core::mem::transmute::<_, unsafe extern "C" fn(f32)>(f));
            let shutdown = sym(b"jc2mod_plugin_shutdown\0").map(|f| core::mem::transmute::<_, unsafe extern "C" fn()>(f));
            crate::log!("Plugins: {name} loaded{}{}", if frame.is_some() { ", per-frame" } else { "" }, if shutdown.is_some() { ", shutdown hook" } else { "" });
            PLUGINS.lock().unwrap_or_else(|p| p.into_inner()).push(Plugin { name, frame, shutdown });
            n += 1;
        }
    }
    crate::log!("Plugins: {n} loaded from JC2Mod\\plugins\\ (API version {API_VERSION})");
}

/// Called by JC2FX once per frame (its present hook).
#[no_mangle]
pub unsafe extern "C" fn jc2mod_on_frame(dt: f32) {
    crate::mods::aim::frame(dt);
    crate::mods::police::frame(dt);
    crate::mods::ops::frame(dt);
    let Ok(list) = PLUGINS.try_lock() else { return };     // never block the render thread
    for p in list.iter() { if let Some(f) = p.frame { f(dt); } }
}

pub fn shutdown() {
    let list = PLUGINS.lock().unwrap_or_else(|p| p.into_inner());
    for p in list.iter() {
        if let Some(f) = p.shutdown { crate::log!("Plugins: {} shutting down", p.name); unsafe { f() } }
    }
}

pub fn count() -> usize { PLUGINS.lock().map(|l| l.len()).unwrap_or(0) }

#[allow(dead_code)]
fn _assert_ffi(_: *const c_void) {}

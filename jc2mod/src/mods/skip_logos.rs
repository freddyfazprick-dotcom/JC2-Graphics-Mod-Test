//! SkipLogos: answer "yes" whenever the title-screen script asks whether to skip the intro logos, so the game goes
//! straight to the title screen. OFF by default: it patches the game's code, which Steam's copy protection detects (the
//! game then quits by itself). Needs SkipLogos=1 and AllowCodePatches=1.
use crate::config::Config;
use crate::map::Map;
use core::ffi::c_void;

unsafe extern "thiscall" fn detour(_this: *mut c_void, out: *mut u8) {
    if !out.is_null() { *out = 1; }
    crate::mods::bootprof::boot_finished("title screen reached");
}

pub fn install(cfg: &Config, map: &'static Map) {
    if !cfg.flag("SkipLogos", false) { crate::log!("SkipLogos: off in JC2Mod.ini"); return; }
    match unsafe { crate::hook::install(&map.skip_title_logos, detour as *const () as usize) } {
        Ok(_) => crate::log!("SkipLogos: hooked {} at {:#x}", map.skip_title_logos.name, map.skip_title_logos.addr),
        Err(e) => crate::log!("SkipLogos: {}", e),
    }
}

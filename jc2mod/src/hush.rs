//! What JC2Mod does with the game's sounds: a silenced shot of Rico's is turned down, and the rain is listened to, because
//! it also drowns his steps. The game plays its sounds through FMOD's event system, whose functions it imports by name.
use crate::gear;
use crate::tactics::V3;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Set by mods/ops.rs: the gun in his hands is silenced, and where he is.
static QUIET: AtomicBool = AtomicBool::new(false);
static KIND: AtomicUsize = AtomicUsize::new(0);
static AT: Mutex<V3> = Mutex::new([0.0; 3]);
static RAIN: AtomicUsize = AtomicUsize::new(0);
static HUSHED: AtomicU32 = AtomicU32::new(0);
/// How loud a silenced shot stays, and the echo from the hills.
pub const SHOT: f32 = 0.16; pub const ECHO: f32 = 0.03;

/// `quiet`: which of gear.rs's kinds is silenced in his hands.
pub fn set(quiet: Option<usize>, at: V3) { KIND.store(quiet.unwrap_or(0), Ordering::Relaxed); let quiet = quiet.is_some(); QUIET.store(quiet, Ordering::Relaxed); if let Ok(mut a) = AT.lock() { *a = at; } }
pub fn fitted() -> Option<&'static gear::Kind> { if QUIET.load(Ordering::Relaxed) { gear::KINDS.get(KIND.load(Ordering::Relaxed)) } else { None } }
/// For JC2FX: 1 while it rains, so that it can wet the ground.
#[no_mangle] pub extern "C" fn jc2mod_rain() -> u32 { rains() as u32 }
pub fn rains() -> bool { RAIN.load(Ordering::Relaxed) != 0 }
pub fn hushed() -> u32 { HUSHED.load(Ordering::Relaxed) }
/// What a sound that starts now should be turned to. `at`: where it is, if it knows already; `shot`: he has just fired.
pub fn volume(name: &str, at: Option<V3>, quiet: bool, me: V3, shot: bool) -> Option<f32> {
    if !quiet || !gear::is_shot(name) { return None; } let echo = gear::is_echo(name.rsplit('/').next().unwrap_or(name));
    let his = match at.filter(|p| *p != [0.0; 3]) { Some(p) => { let d = [p[0] - me[0], p[1] - me[1], p[2] - me[2]]; let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt(); if echo { shot } else { l < 4.0 } } None => shot };
    his.then_some(if echo { ECHO } else { SHOT })
}

#[cfg(all(windows, not(test)))]
mod hooks {
    use super::*;
    type This = usize;
    type Start = unsafe extern "system" fn(This) -> u32; type Stop = unsafe extern "system" fn(This, u8) -> u32; type Volume = unsafe extern "system" fn(This, f32) -> u32;
    type Info = unsafe extern "system" fn(This, *mut i32, *mut *const u8, *mut u8) -> u32; type Where = unsafe extern "system" fn(This, *mut f32, *mut f32, *mut f32) -> u32;
    static START: AtomicUsize = AtomicUsize::new(0); static STOP: AtomicUsize = AtomicUsize::new(0); static VOLUME: AtomicUsize = AtomicUsize::new(0); static INFO: AtomicUsize = AtomicUsize::new(0); static WHERE: AtomicUsize = AtomicUsize::new(0);
    /// Sounds that were turned down and get their voice back when they start for somebody else.
    static LOW: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    unsafe fn name(e: This) -> Option<String> {
        let f = INFO.load(Ordering::Relaxed); if f == 0 { return None; } let f: Info = core::mem::transmute(f); let mut n: *const u8 = core::ptr::null();
        if f(e, core::ptr::null_mut(), &mut n, core::ptr::null_mut()) != 0 { return None; } let mut b = [0u8; 64]; for (i, o) in b.iter_mut().enumerate() { *o = crate::iat::get::<u8>(n as usize + i)?; if *o == 0 { return Some(String::from_utf8_lossy(&b[..i]).into_owned()); } } None
    }
    unsafe extern "system" fn start(e: This) -> u32 {
        let own: Start = core::mem::transmute(START.load(Ordering::Relaxed)); let quiet = QUIET.load(Ordering::Relaxed);
        let was = LOW.lock().is_ok_and(|l| l.contains(&e));
        if let Some(n) = name(e) {
            if n.starts_with("Rain_") { RAIN.store(e, Ordering::Relaxed); }
            else if (quiet || was) && gear::is_shot(&n) {
                let me = AT.lock().map(|a| *a).unwrap_or_default(); let mut at = [0.0f32; 3];
                let known = { let f = WHERE.load(Ordering::Relaxed); f != 0 && { let f: Where = core::mem::transmute(f); f(e, at.as_mut_ptr(), core::ptr::null_mut(), core::ptr::null_mut()) == 0 } };
                let shot = crate::mods::police::player_character().is_some_and(crate::mods::player::shot_now);
                let set: Volume = core::mem::transmute(VOLUME.load(Ordering::Relaxed));
                match volume(&n, known.then_some(at), quiet, me, shot) {
                    Some(v) => { set(e, v); if !was { if let Ok(mut l) = LOW.lock() { if l.len() > 200 { l.remove(0); } l.push(e); } } if HUSHED.fetch_add(1, Ordering::Relaxed) < 6 { crate::log!("Silencer: \"{n}\" turned down to {v}{}", if known { "" } else { " (no place given)" }); } }
                    None => if was { set(e, 1.0); if let Ok(mut l) = LOW.lock() { l.retain(|x| *x != e); } },
                }
            }
        }
        own(e)
    }
    unsafe extern "system" fn stop(e: This, now: u8) -> u32 { let _ = RAIN.compare_exchange(e, 0, Ordering::Relaxed, Ordering::Relaxed); let own: Stop = core::mem::transmute(STOP.load(Ordering::Relaxed)); own(e, now) }
    pub fn install() -> bool {
        const DLL: &str = "fmod_event.dll"; let get = |n: &[u8]| unsafe { let m = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(c"fmod_event.dll".as_ptr() as *const u8); if m.is_null() { 0 } else { windows_sys::Win32::System::LibraryLoader::GetProcAddress(m, n.as_ptr()).map_or(0, |f| f as usize) } };
        INFO.store(get(b"?getInfo@Event@FMOD@@QAG?AW4FMOD_RESULT@@PAHPAPADPAUFMOD_EVENT_INFO@@@Z\0"), Ordering::Relaxed); VOLUME.store(get(b"?setVolume@Event@FMOD@@QAG?AW4FMOD_RESULT@@M@Z\0"), Ordering::Relaxed);
        WHERE.store(get(b"?get3DAttributes@Event@FMOD@@QAG?AW4FMOD_RESULT@@PAUFMOD_VECTOR@@00@Z\0"), Ordering::Relaxed);
        if INFO.load(Ordering::Relaxed) == 0 || VOLUME.load(Ordering::Relaxed) == 0 { return false; }
        let exe = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) } as usize;
        unsafe { crate::iat::hook_into(exe, DLL, "?stop@Event@FMOD@@QAG?AW4FMOD_RESULT@@_N@Z", stop as *const () as usize, STOP.as_ptr()).is_some() && crate::iat::hook_into(exe, DLL, "?start@Event@FMOD@@QAG?AW4FMOD_RESULT@@XZ", start as *const () as usize, START.as_ptr()).is_some() }
    }
}
#[cfg(all(windows, not(test)))] pub use hooks::install;
#[cfg(any(not(windows), test))] pub fn install() -> bool { true }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_his_own_shots() {
        let me = [100.0, 5.0, 100.0]; let near = Some([100.5, 6.4, 99.5]); let far = Some([130.0, 5.0, 100.0]);
        assert_eq!(volume("SMG_HighRate", near, true, me, true), Some(SHOT)); assert_eq!(volume("SMG_HighRate", far, true, me, true), None, "someone else's"); assert_eq!(volume("SMG_HighRate", near, false, me, true), None);
        assert_eq!(volume("SMG_HighRate", None, true, me, true), Some(SHOT)); assert_eq!(volume("SMG_HighRate", Some([0.0; 3]), true, me, false), None); assert_eq!(volume("SlapBack_OpenField_FarOff", far, true, me, true), Some(ECHO)); assert_eq!(volume("Explosion", near, true, me, true), None);
    }
}

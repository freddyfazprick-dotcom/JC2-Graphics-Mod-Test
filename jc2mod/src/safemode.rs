//! Safe mode: if the game did not end normally twice in a row (a crash, a hang that had to be killed), or Shift is
//! held while it starts, or SafeMode=1 is in JC2Mod.ini, JC2Mod starts with only its logging, crash dumps and crash fixes -
//! no game-state readers, no plugins - and tells JC2FX (jc2mod_safe_mode) to keep its effects off. A session that then ends normally
//! clears the count, so the next start is normal again.
use core::sync::atomic::{AtomicBool, Ordering};

static SAFE: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);

#[link(name = "user32")]
extern "system" { fn GetAsyncKeyState(key: i32) -> i16; }

fn path() -> std::path::PathBuf { crate::module_dir().join("JC2Mod_session.txt") }

/// Decides safe mode at start-up and marks this session as running.
pub fn check(cfg: &crate::config::Config) -> bool {
    let shift = unsafe { GetAsyncKeyState(0x10) } as u16 & 0x8000 != 0;
    let forced = cfg.flag("SafeMode", false);
    if !crate::crashdump::exit_hooked() {
        // without the ExitProcess hook a normal quit cannot be told from a crash: no automatic safe mode
        let _ = std::fs::remove_file(path());
        let safe = forced || shift;
        if safe { crate::log!("SAFE MODE ({}): no game hooks, no plugins, JC2FX effects off", if forced { "SafeMode=1" } else { "Shift held at start" }); }
        else { crate::log!("SafeMode: automatic safe mode is off because CrashDumps=0 (it needs the exit hook to see normal quits)"); }
        SAFE.store(safe, Ordering::SeqCst);
        return safe;
    }
    let prev = std::fs::read_to_string(path()).unwrap_or_default();
    let mut unclean: u32 = prev.split_whitespace().find_map(|w| w.strip_prefix("unclean=")).and_then(|n| n.parse().ok()).unwrap_or(0);
    if prev.starts_with("running") { unclean += 1; } else { unclean = 0; }
    let _ = std::fs::write(path(), format!("running unclean={unclean}\n"));
    ARMED.store(true, Ordering::SeqCst);
    let auto = cfg.flag("AutoSafeMode", true) && unclean >= 2;
    let safe = forced || shift || auto;
    if unclean > 0 { crate::log!("SafeMode: the last {unclean} session(s) did not end normally (crash, or the game was killed)"); }
    if safe {
        crate::log!("SAFE MODE ({}): only logging, crash dumps and crash fixes run - no game-state readers, no plugins, JC2FX effects off. \
                     It ends by itself after one session that exits normally (or set SafeMode=0 / AutoSafeMode=0).",
                    if forced { "SafeMode=1 in JC2Mod.ini" } else if shift { "Shift held at start" } else { "two unclean endings in a row" });
    }
    SAFE.store(safe, Ordering::SeqCst);
    safe
}

/// The game is quitting normally (ExitProcess from the game itself, not Steam's copy protection).
pub fn mark_clean() {
    if ARMED.swap(false, Ordering::SeqCst) { let _ = std::fs::write(path(), "clean unclean=0\n"); }
}

/// Key state as Windows gives it: negative while the key is down.
pub unsafe fn key_state(key: i32) -> i16 { GetAsyncKeyState(key) }

pub fn is_safe() -> bool { SAFE.load(Ordering::SeqCst) }

/// For JC2FX: 1 = keep the effects off this session.
#[no_mangle]
pub extern "C" fn jc2mod_safe_mode() -> u32 { is_safe() as u32 }

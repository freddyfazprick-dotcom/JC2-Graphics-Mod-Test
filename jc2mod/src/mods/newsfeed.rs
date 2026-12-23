//! NewsFeed: the game's 2010 news feed ("Infocast") asks a server at Eidos that no longer answers.
//!
//! The game asks at start, a minute later and then every five minutes, on its own thread. Each try waits about 21 seconds
//! for Windows to give up on the connection. Quitting waits for that thread, so quitting during a try left the game
//! "Not Responding" for up to 21 seconds (freeze report of 2026-12-22: the main thread in CGame's destructor, waiting for
//! the thread, which was inside connect()).
//!
//! The name of that one server is now answered with "not found", so a try ends at once and quitting takes a second at
//! most. Every other name goes to Windows as before. Import-table hook: any build, no game code changed.
use core::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

static ORIG: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicU32 = AtomicU32::new(0);
const WSAHOST_NOT_FOUND: i32 = 11001;

fn is_news_server(name: &[u8]) -> bool {
    const HOST: &[u8] = b"infocast.eidos.co.uk";
    let Some(at) = name.len().checked_sub(HOST.len()) else { return false };
    name[at..].eq_ignore_ascii_case(HOST) && (at == 0 || name[at - 1] == b'.')
}

unsafe extern "system" fn by_name(name: *const u8) -> *mut c_void {
    if !name.is_null() && is_news_server(core::ffi::CStr::from_ptr(name as *const _).to_bytes()) {
        if ASKED.fetch_add(1, Ordering::Relaxed) == 0 { crate::log!("NewsFeed: the game asked for its old news server - answered \"not found\""); }
        windows_sys::Win32::Networking::WinSock::WSASetLastError(WSAHOST_NOT_FOUND);
        return core::ptr::null_mut();
    }
    let f: unsafe extern "system" fn(*const u8) -> *mut c_void = core::mem::transmute(ORIG.load(Ordering::Acquire));
    f(name)
}

pub fn install(cfg: &crate::config::Config) {
    if cfg.flag("NewsFeed", false) { crate::log!("NewsFeed: on in JC2Mod.ini (quitting can hang for up to 21 s)"); return; }
    let exe = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) } as usize;
    // gethostbyname is export number 52 of WS2_32
    let a = unsafe { crate::iat::hook_into(exe, "WS2_32.dll", "#52", by_name as *const () as usize, ORIG.as_ptr()) };
    crate::log!("NewsFeed: {}", if a.is_some() { "off (its server is gone, and quitting had to wait for it)" } else { "import NOT found - quitting can still hang for up to 21 s" });
}

#[cfg(test)]
mod tests {
    use super::is_news_server;
    #[test]
    fn only_the_news_server() {
        assert!(is_news_server(b"jc2-pc-game.infocast.eidos.co.uk"));
        assert!(is_news_server(b"INFOCAST.eidos.co.uk"));
        assert!(!is_news_server(b"notinfocast.eidos.co.uk"));
        assert!(!is_news_server(b"www.eidos.co.uk"));
        assert!(!is_news_server(b""));
    }
}

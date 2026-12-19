//! Flight recorder: a constant diagnostic loop, so every crash comes with what led up to it.
//!
//!   - every HeartbeatSeconds (default 5) a heartbeat line in JC2Mod.log: 32-bit address space used / free (the game's
//!     4 GB limit), largest free block, private memory, handles, threads
//!   - the last 512 events (files opened, file closes deferred, CrtGuard hits, hangs, faults) in a ring buffer
//!   - the moment a crash, termination, panic or hang dump is written, the ring buffer and a final heartbeat are saved
//!     next to it as JC2Mod_<reason>_<time>_events.txt
use core::ffi::c_void;
use std::collections::VecDeque;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_FREE};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount, Sleep};

static RING: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static BEAT_S: AtomicU32 = AtomicU32::new(5);

fn stamp() -> String { let mut t = unsafe { core::mem::zeroed() }; unsafe { GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}.{:03}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds) }

/// Record one event (cheap; never blocks the game for long).
pub fn event(s: String) {
    let mut r = RING.lock().unwrap_or_else(|p| p.into_inner());
    if r.len() >= 512 { r.pop_front(); }
    r.push_back(format!("[{}] {}", stamp(), s));
}

/// One line describing the process' health right now.
pub fn health() -> String {
    unsafe {
        let mut ms: MEMORYSTATUSEX = core::mem::zeroed(); ms.dwLength = core::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut ms);
        let used = (ms.ullTotalVirtual - ms.ullAvailVirtual) as f64 / 1048576.0;
        // largest free block of the address space: what a big allocation (texture, container) can still get
        let (mut addr, mut largest) = (0x10000usize, 0usize);
        while addr < 0xFFFF_0000 {
            let mut mb: MEMORY_BASIC_INFORMATION = core::mem::zeroed();
            if VirtualQuery(addr as *const c_void, &mut mb, core::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 { break; }
            if mb.State == MEM_FREE && mb.RegionSize > largest { largest = mb.RegionSize; }
            let next = mb.BaseAddress as usize + mb.RegionSize; if next <= addr { break; } addr = next;
        }
        let mut handles = 0u32; GetProcessHandleCount(GetCurrentProcess(), &mut handles);
        format!("address space used {:.0} MB of {:.0} MB, largest free block {:.0} MB, handles {}",
                used, ms.ullTotalVirtual as f64 / 1048576.0, largest as f64 / 1048576.0, handles)
    }
}

/// Save the ring buffer next to a dump.
pub fn save(dump_name: &str) {
    let path = crate::module_dir().join(dump_name.replace(".dmp", "_events.txt"));
    if let Ok(mut f) = std::fs::File::create(&path) {
        let _ = writeln!(f, "JC2Mod flight recorder - the last events before {dump_name}\nnow: {}\n", health());
        for l in RING.lock().unwrap_or_else(|p| p.into_inner()).iter() { let _ = writeln!(f, "{l}"); }
    }
}

unsafe extern "system" fn beat(_: *mut c_void) -> u32 {
    loop {
        Sleep(BEAT_S.load(Ordering::Relaxed) * 1000);
        let h = health();
        event(format!("heartbeat: {h}"));
        crate::log!("heartbeat: {h}");
    }
}

pub fn start(cfg: &crate::config::Config) {
    BEAT_S.store(cfg.float("HeartbeatSeconds", 5.0).max(1.0) as u32, Ordering::Relaxed);
    crate::log!("Flight recorder: on (heartbeat every {} s, last 512 events saved with every dump); now: {}", BEAT_S.load(Ordering::Relaxed), health());
    unsafe { let h = windows_sys::Win32::System::Threading::CreateThread(core::ptr::null(), 0, Some(beat), core::ptr::null(), 0, core::ptr::null_mut());
             if !h.is_null() { windows_sys::Win32::Foundation::CloseHandle(h); } }
}

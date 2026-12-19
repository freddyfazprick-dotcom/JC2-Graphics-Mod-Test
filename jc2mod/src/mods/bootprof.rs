//! BootProfile + Prefetch: make start-up faster by learning what the game reads while it starts.
//!
//! Profile (every launch while BootProfile=1): the game's file API calls (CreateFileA/W, ReadFile, ReadFileEx,
//! MapViewOfFile, through the import tables of JustCause2.exe, MSVCR80 and MSVCP80) are timed and every byte range it
//! reads is recorded, until the title screen asks whether to skip the logos (the end of the boot load), or 180 s.
//! Results: JC2Mod_boot.txt (where start-up time goes, per file) and JC2Mod_prefetch.txt (the byte ranges read).
//!
//! Prefetch (next launches, Prefetch=1): as soon as JC2Mod loads, a background thread reads exactly those ranges, in
//! the order the game used them, so Windows already holds them in memory when the game's own loader asks.
use core::ffi::c_void;
use std::collections::HashMap;
use std::io::Write;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{BOOL, HANDLE, INVALID_HANDLE_VALUE, CloseHandle, GetLastError, SetLastError};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, SetFilePointerEx, FILE_BEGIN, FILE_CURRENT, FILE_FLAG_SEQUENTIAL_SCAN, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, FILE_GENERIC_READ};
use windows_sys::Win32::System::IO::OVERLAPPED;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

#[derive(Default)]
struct FileStat { path: String, opens: u32, bytes: u64, ticks: i64, ranges: Vec<(u64, u64)> }
#[derive(Default)]
struct State { active: bool, handles: HashMap<usize, usize>, files: Vec<FileStat>, by_path: HashMap<String, usize>, start: i64, open_ticks: i64 }

static ST: Mutex<Option<State>> = Mutex::new(None);
static mut O_CFA: usize = 0; static mut O_CFW: usize = 0; static mut O_RF: usize = 0; static mut O_RFX: usize = 0; static mut O_MVF: usize = 0;
static mut DIR: Option<std::path::PathBuf> = None;

fn now() -> i64 { let mut t = 0i64; unsafe { QueryPerformanceCounter(&mut t); } t }
fn freq() -> f64 { let mut f = 0i64; unsafe { QueryPerformanceFrequency(&mut f); } f as f64 }

fn on_open(h: HANDLE, path: String, ticks: i64) {
    if h == INVALID_HANDLE_VALUE || h.is_null() { return; }
    let mut g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_mut() else { return };
    if !s.active { return; }
    s.open_ticks += ticks;
    let key = path.to_ascii_lowercase();
    let i = match s.by_path.get(&key) { Some(&i) => i, None => { s.files.push(FileStat { path, ..Default::default() }); s.by_path.insert(key, s.files.len() - 1); s.files.len() - 1 } };
    s.files[i].opens += 1;
    s.handles.insert(h as usize, i);
    drop(g);
    crate::flight::event(format!("open {}", path_for_event(i)));
}
fn path_for_event(i: usize) -> String { ST.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map(|s| s.files[i].path.clone()).unwrap_or_default() }
fn on_read(h: HANDLE, off: u64, len: u64, ticks: i64) {
    let mut g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_mut() else { return };
    if !s.active { return; }
    let Some(&i) = s.handles.get(&(h as usize)) else { return };
    let f = &mut s.files[i];
    f.bytes += len; f.ticks += ticks;
    match f.ranges.last_mut() { Some(r) if r.0 + r.1 == off => r.1 += len, _ => f.ranges.push((off, len)) }
}

unsafe fn wide(p: *const u16) -> String { if p.is_null() { return String::new(); } let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf16_lossy(core::slice::from_raw_parts(p, n)) }
unsafe fn narrow(p: *const u8) -> String { if p.is_null() { return String::new(); } let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf8_lossy(core::slice::from_raw_parts(p, n)).into_owned() }

type CFW = unsafe extern "system" fn(*const u16, u32, u32, *const c_void, u32, u32, HANDLE) -> HANDLE;
type CFA = unsafe extern "system" fn(*const u8, u32, u32, *const c_void, u32, u32, HANDLE) -> HANDLE;
type RF = unsafe extern "system" fn(HANDLE, *mut c_void, u32, *mut u32, *mut OVERLAPPED) -> BOOL;
type RFX = unsafe extern "system" fn(HANDLE, *mut c_void, u32, *mut OVERLAPPED, usize) -> BOOL;
type MVF = unsafe extern "system" fn(HANDLE, u32, u32, u32, usize) -> *mut c_void;

unsafe extern "system" fn h_cfw(n: *const u16, a: u32, sh: u32, sa: *const c_void, cd: u32, fl: u32, t: HANDLE) -> HANDLE {
    let t0 = now(); let h = core::mem::transmute::<usize, CFW>(O_CFW)(n, a, sh, sa, cd, fl, t);
    let e = GetLastError(); on_open(h, wide(n), now() - t0); SetLastError(e); h
}
unsafe extern "system" fn h_cfa(n: *const u8, a: u32, sh: u32, sa: *const c_void, cd: u32, fl: u32, t: HANDLE) -> HANDLE {
    let t0 = now(); let h = core::mem::transmute::<usize, CFA>(O_CFA)(n, a, sh, sa, cd, fl, t);
    let e = GetLastError(); on_open(h, narrow(n), now() - t0); SetLastError(e); h
}
unsafe fn offset_of(h: HANDLE, ov: *const OVERLAPPED) -> u64 {
    if !ov.is_null() { let o = &(*ov).Anonymous.Anonymous; return o.Offset as u64 | (o.OffsetHigh as u64) << 32; }
    let e = GetLastError();
    let mut pos = 0i64; let r = if SetFilePointerEx(h, 0, &mut pos, FILE_CURRENT) != 0 { pos as u64 } else { u64::MAX };
    SetLastError(e); r
}
unsafe extern "system" fn h_rf(h: HANDLE, b: *mut c_void, n: u32, got: *mut u32, ov: *mut OVERLAPPED) -> BOOL {
    let off = offset_of(h, ov); let t0 = now();
    let r = core::mem::transmute::<usize, RF>(O_RF)(h, b, n, got, ov);
    let e = GetLastError();                       // e.g. ERROR_IO_PENDING for the game's asynchronous archive reads
    if off != u64::MAX { on_read(h, off, n as u64, now() - t0); }
    SetLastError(e); r
}
unsafe extern "system" fn h_rfx(h: HANDLE, b: *mut c_void, n: u32, ov: *mut OVERLAPPED, cb: usize) -> BOOL {
    let off = offset_of(h, ov); let t0 = now();
    let r = core::mem::transmute::<usize, RFX>(O_RFX)(h, b, n, ov, cb);
    let e = GetLastError();
    if off != u64::MAX { on_read(h, off, n as u64, now() - t0); }
    SetLastError(e); r
}
unsafe extern "system" fn h_mvf(m: HANDLE, acc: u32, hi: u32, lo: u32, n: usize) -> *mut c_void {
    core::mem::transmute::<usize, MVF>(O_MVF)(m, acc, hi, lo, n)
}

/// Called when the title screen asks about the logos: the boot load is over.
pub fn boot_finished(reason: &str) {
    let mut g = ST.lock().unwrap_or_else(|p| p.into_inner());
    let Some(s) = g.as_mut() else { return };
    if !s.active { return; }
    s.active = false;
    let f = freq(); let total = (now() - s.start) as f64 / f;
    let dir = unsafe { (*(&raw const DIR)).clone() }.unwrap_or_default();
    let mut files: Vec<&FileStat> = s.files.iter().filter(|x| x.bytes > 0).collect();
    files.sort_by(|a, b| b.ticks.cmp(&a.ticks));
    let (bytes, ticks): (u64, i64) = files.iter().fold((0, 0), |a, x| (a.0 + x.bytes, a.1 + x.ticks));
    if let Ok(mut o) = std::fs::File::create(dir.join("JC2Mod_boot.txt")) {
        let _ = writeln!(o, "JC2Mod boot profile ({reason})\n{total:.1} s from JC2Mod start to the title screen");
        let _ = writeln!(o, "files read: {}, {:.0} MB, {:.1} s inside the game's read calls, {:.2} s opening files\n",
                         files.len(), bytes as f64 / 1e6, ticks as f64 / f, s.open_ticks as f64 / f);
        let _ = writeln!(o, "{:>8} {:>10} {:>6}  file", "seconds", "MB", "opens");
        for x in files.iter().take(60) { let _ = writeln!(o, "{:>8.2} {:>10.1} {:>6}  {}", x.ticks as f64 / f, x.bytes as f64 / 1e6, x.opens, x.path); }
    }
    // prefetch list: the ranges in the order first read, small gaps merged, at most 2 GB
    if let Ok(mut o) = std::fs::File::create(dir.join("JC2Mod_prefetch.txt")) {
        let mut budget: u64 = 2 << 30;
        for x in s.files.iter().filter(|x| x.bytes > 0) {
            let mut r = x.ranges.clone(); r.sort();
            let mut merged: Vec<(u64, u64)> = Vec::new();
            for (a, n) in r { match merged.last_mut() { Some(m) if a <= m.0 + m.1 + (256 << 10) => { let e = (a + n).max(m.0 + m.1); m.1 = e - m.0; } _ => merged.push((a, n)) } }
            for (a, n) in merged { if n > budget { break; } budget -= n; let _ = writeln!(o, "{}\t{}\t{}", x.path, a, n); }
        }
    }
    crate::log!("BootProfile: {reason} after {total:.1} s; {} files, {:.0} MB read in {:.1} s of read calls - see JC2Mod_boot.txt",
                files.len(), bytes as f64 / 1e6, ticks as f64 / f);
}

unsafe extern "system" fn prefetch_thread(_: *mut c_void) -> u32 {
    let dir = (*(&raw const DIR)).clone().unwrap_or_default();
    let Ok(list) = std::fs::read_to_string(dir.join("JC2Mod_prefetch.txt")) else { return 0 };
    let t0 = now(); let mut total = 0u64; let mut buf = vec![0u8; 1 << 20];
    let mut cur: Option<(String, HANDLE)> = None;
    for line in list.lines() {
        let mut it = line.split('\t');
        let (Some(p), Some(a), Some(n)) = (it.next(), it.next(), it.next()) else { continue };
        let (Ok(a), Ok(mut n)) = (a.parse::<u64>(), n.parse::<u64>()) else { continue };
        if cur.as_ref().map(|c| c.0 != p).unwrap_or(true) {
            if let Some((_, h)) = cur.take() { CloseHandle(h); }
            let w: Vec<u16> = p.encode_utf16().chain(Some(0)).collect();
            let h = CreateFileW(w.as_ptr(), FILE_GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, core::ptr::null(), OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, core::ptr::null_mut());
            if h == INVALID_HANDLE_VALUE { continue; }
            cur = Some((p.to_string(), h));
        }
        let h = cur.as_ref().unwrap().1;
        if SetFilePointerEx(h, a as i64, core::ptr::null_mut(), FILE_BEGIN) == 0 { continue; }
        while n > 0 {
            let want = n.min(buf.len() as u64) as u32; let mut got = 0u32;
            if ReadFile(h, buf.as_mut_ptr(), want, &mut got, core::ptr::null_mut()) == 0 || got == 0 { break; }
            n -= got as u64; total += got as u64;
        }
    }
    if let Some((_, h)) = cur.take() { CloseHandle(h); }
    crate::log!("Prefetch: {:.0} MB of start-up data read ahead in {:.1} s", total as f64 / 1e6, (now() - t0) as f64 / freq());
    0
}

pub fn start(cfg: &crate::config::Config) {
    unsafe { DIR = Some(crate::module_dir()); }
    if cfg.flag("Prefetch", true) {
        if crate::module_dir().join("JC2Mod_prefetch.txt").exists() {
            unsafe {
                let h = windows_sys::Win32::System::Threading::CreateThread(core::ptr::null(), 0, Some(prefetch_thread), core::ptr::null(), 0, core::ptr::null_mut());
                if !h.is_null() { CloseHandle(h); }
            }
            crate::log!("Prefetch: reading the start-up data learned last time (JC2Mod_prefetch.txt)");
        } else { crate::log!("Prefetch: nothing learned yet - this launch is profiled, the next one is prefetched"); }
    }
    if !cfg.flag("BootProfile", true) { return; }
    *ST.lock().unwrap_or_else(|p| p.into_inner()) = Some(State { active: true, start: now(), ..Default::default() });
    let mut n = 0;
    for m in [&b"JustCause2.exe\0"[..], b"MSVCR80.dll\0", b"MSVCP80.dll\0"] {
        let base = unsafe { GetModuleHandleA(m.as_ptr()) } as usize;
        unsafe {
            for (f, new, slot) in [("CreateFileW", h_cfw as *const () as usize, &raw mut O_CFW), ("CreateFileA", h_cfa as *const () as usize, &raw mut O_CFA),
                                   ("ReadFile", h_rf as *const () as usize, &raw mut O_RF), ("ReadFileEx", h_rfx as *const () as usize, &raw mut O_RFX),
                                   ("MapViewOfFile", h_mvf as *const () as usize, &raw mut O_MVF)] {
                if crate::iat::hook_into(base, "KERNEL32.dll", f, new, slot).is_some() { n += 1; }
            }
        }
    }
    crate::log!("BootProfile: {n} file API imports hooked (exe, MSVCR80, MSVCP80)");
    unsafe {
        let h = windows_sys::Win32::System::Threading::CreateThread(core::ptr::null(), 0, Some(timeout_thread), core::ptr::null(), 0, core::ptr::null_mut());
        if !h.is_null() { CloseHandle(h); }
    }
}
unsafe extern "system" fn timeout_thread(_: *mut c_void) -> u32 { windows_sys::Win32::System::Threading::Sleep(180_000); boot_finished("180 s limit"); 0 }

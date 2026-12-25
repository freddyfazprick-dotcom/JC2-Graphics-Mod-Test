//! JC2Mod - a hook-based modding framework for an installed copy of Just Cause 2.
//!
//! Loaded by JC2FX (dxgi.dll) or any DLL loader. On load it:
//!   1. identifies the game build by fingerprinting the exe's code section,
//!   2. reads JC2Mod.ini,
//!   3. installs only the hooks whose target bytes match what the address map expects for that build.
//! Nothing of the game is copied: hooks redirect the game's own functions to the code in `mods/`.

mod actor;
mod adrenaline;
mod aimtable;
mod base;
mod climb;
mod blocks;
mod config;
mod console;
mod controls;
mod cqc;
pub mod crashdump;
mod dice;
mod events;
mod fame;
pub mod flight;
mod gamebuild;
mod gear;
mod hook;
mod hush;
mod iat;
mod log;
mod map;
mod mem;
mod menu;
mod mods;
mod names;
mod native;
mod nemesis;
mod places;
mod plants;
mod plugins;
mod safemode;
mod save;
mod sight;
mod sim;
mod status;
mod stealth;
mod tactics;
mod ui;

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

static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Everything JC2Mod does at start-up. Runs once: called by JC2FX right after loading the DLL (on the game's own
/// thread, before the game creates its graphics device), or by the fallback thread below for other loaders.
fn start() {
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
    log::open(&module_dir().join("JC2Mod.log"));
    // a panic aborts the process at once (panic=abort, nothing may unwind through the game): say where, first
    std::panic::set_hook(Box::new(|info| { log!("FATAL: JC2Mod panicked: {info} - the game will close now"); crashdump::on_panic(); }));
    log!("JC2Mod {} loaded", env!("CARGO_PKG_VERSION"));
    let cfg = config::Config::load(&module_dir().join("JC2Mod.ini"));
    // build-independent (import-table hooks): these run on any exe
    flight::start(&cfg);
    hook::ALLOW_EXE_PATCHES.store(cfg.flag("AllowCodePatches", false), core::sync::atomic::Ordering::Relaxed);
    crashdump::install(&cfg);
    let safe = safemode::check(&cfg);
    status::set("safe_mode", if safe { "on" } else { "off" });
    mods::crtguard::install(&cfg);
    mods::dialogs::install();
    mods::quitwatch::install();
    mods::nocuda::install(&cfg);
    mods::newsfeed::install(&cfg);
    mods::texguard::install(&cfg);
    if !safe { mods::bootprof::start(&cfg); }
    dropzone_check();
    mods::remastercheck::start();
    let build = gamebuild::identify();
    log!("game build: {}", build.describe());
    status::set("build", &build.describe());
    let map = match map::for_build(&build) {
        Some(m) => m,
        None => match map::by_layout() {
            (Some(m), _) => {
                log!("game build: same code layout as Steam 2026-12 ({} code signatures match) - Steam re-stamped the exe; using that map", m.signatures.len());
                status::set("map", "Steam 2026-12 (by code layout)");
                m
            }
            (None, bad) => {
                log!("no address map for this build ({} code signature(s) differ: {}): game-function hooks skipped (the game runs unmodified)", bad.len(), bad.join(", "));
                status::set("map", "none - game-function hooks skipped");
                if safe { log!("ready (SAFE MODE)"); return; }
                mods::gamestate::install_scanned(&cfg);
                plugins::load(&cfg);
                status::set("plugins", &plugins::count().to_string());
                log!("ready (no address map)");
                return;
            }
        },
    };
    if status::get("map").is_none() { status::set("map", "exact build match"); }
    if safe {
        mods::install_fixes(&cfg, map);
        status::set("plugins", "off (safe mode)");
        log!("ready (SAFE MODE: crash fixes only - no game-state readers, no plugins)");
        return;
    }
    mods::install_all(&cfg, map);
    plugins::load(&cfg);
    status::set("plugins", &plugins::count().to_string());
    log!("ready");
}

/// The game copies every loose dropzone file into dropzone\separate_files.arc at start-up and reads that file with
/// 32-bit seeks: past 2 GB it reads the wrong bytes (garbled textures, endless loads, characters without their
/// animation rules). Say so before it happens. JC2Pack moves the files into 1 GB archives instead.
fn dropzone_check() {
    let dz = module_dir().join("dropzone");
    let Ok(rd) = std::fs::read_dir(&dz) else { return };
    let (mut n, mut bytes) = (0u64, 0u64);
    // 1.0.2: the game sizes memory per kind of container; a bigger one makes texture creation read garbage
    // ("Fatal DirectX error! Code: 17 ... E_INVALIDARG"). Largest sizes known to load:
    //   general.blz 57.7 MiB (memorylimits.bin holds 61), location .nlz 9.4 MB (vanilla's largest)
    let mut oversize = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.starts_with("separate_files.") { continue; }
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                n += 1; bytes += m.len();
                let mib = m.len() as f64 / 1048576.0;
                let limit = match name.as_str() { "general.blz" => Some(57.7), "areaset13.blz" => Some(17.8), n if n.ends_with(".nlz") => Some(9.0), _ => None };
                if let Some(l) = limit { if mib > l { oversize.push(format!("{name} {mib:.1} MiB (known to load: up to {l} MiB)")); } }
            }
        }
    }
    for o in &oversize {
        log!("DROPZONE: container too big for the game's memory budget: {o} - expect \"Fatal DirectX error! Code: 17\" while loading; use a budget-fitted version");
    }
    let gb = bytes as f64 / 1073741824.0;
    let packed = module_dir().join("JC2Pack").join("manifest.txt").exists();
    if bytes > 0x7000_0000 {
        log!("DROPZONE: {n} loose files, {gb:.2} GB - OVER the game's limit (it cannot read a dropzone past 2 GB: garbled textures, endless loading, character crashes). Run PACK.bat (JC2Pack) to move them into proper archives.");
    } else if bytes > 0x5000_0000 {
        log!("DROPZONE: {n} loose files, {gb:.2} GB - getting close to the game's 2 GB dropzone limit; run PACK.bat (JC2Pack)");
    } else {
        log!("dropzone: {n} loose files, {gb:.2} GB{}", if packed { " (the rest is in JC2Pack's archives)" } else { "" });
    }
}

/// Called by JC2FX (4.27+) right after LoadLibrary.
#[no_mangle]
pub extern "C" fn jc2mod_start() { start(); }

unsafe extern "system" fn fallback_thread(_: *mut c_void) -> u32 {
    windows_sys::Win32::System::Threading::Sleep(3000);
    start();
    0
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "system" fn DllMain(inst: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE = inst;
        DisableThreadLibraryCalls(inst);
        // never do real work under the loader lock; JC2FX calls jc2mod_start at once, other loaders get this thread
        let h = CreateThread(core::ptr::null(), 0, Some(fallback_thread), core::ptr::null(), 0, core::ptr::null_mut());
        if !h.is_null() { windows_sys::Win32::Foundation::CloseHandle(h); }
    }
    1
}

/// For loaders that prefer an explicit call (JC2FX calls this if present). Safe to call more than once.
#[no_mangle]
pub extern "C" fn jc2mod_version() -> u32 { 0x0001_0000 }   // API level 1.0 (JC2Mod 1.0.0)

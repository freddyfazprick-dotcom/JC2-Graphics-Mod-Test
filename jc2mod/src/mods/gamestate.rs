//! GameState: reads the game's world state (time of day, the sky's sun-side direction) with plain memory reads and
//! hands it to JC2FX through `jc2mod_get_state`. Nothing is written and no code is patched, so Steam's copy
//! protection has nothing to react to. Every pointer is checked before it is read: committed readable memory, the sky
//! object's vtable must be the sky class's, and the values must be in range - otherwise that part reads as invalid.
use crate::config::Config;
use crate::map::Map;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;

/// Shared with JC2FX (jc2fx.c `JC2State`): only ever append fields, and bump `version`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Jc2State {
    pub version: u32,
    /// bit 0: world time valid, bit 1: sky valid
    pub flags: u32,
    pub time_of_day: f32,
    pub time_speed: f32,
    pub day: i32,
    pub month: i32,
    pub hours_per_day: i32,
    /// sky +0x14: time of day as 0..1 (the sky gradient row is this x16)
    pub sky_phase: f32,
    /// sky +0x18..+0x20: the direction the sky dome is turned to (x, y, z as stored)
    pub sky_dir: [f32; 3],
    /// how many times the state has been read
    pub reads: u32,
}
pub const STATE_VERSION: u32 = 1;
pub const VALID_TIME: u32 = 1;
pub const VALID_SKY: u32 = 2;

/// The addresses GameState reads: from the verified address map, or found by pattern search in an unknown build.
#[derive(Clone, Copy)]
struct Addrs { world_time_ptr: usize, landscape_mgr_ptr: usize, landscape_off: usize, sky_off: usize, sky_vtable: usize }
static ADDRS: OnceLock<Addrs> = OnceLock::new();
static READS: AtomicU32 = AtomicU32::new(0);
static WARNED_SKY: AtomicBool = AtomicBool::new(false);

unsafe fn rd<T: Copy>(a: usize) -> Option<T> {
    if a < 0x10000 || !crate::iat::readable(a, core::mem::size_of::<T>()) { return None; }
    Some(core::ptr::read_volatile(a as *const T))
}
fn finite(v: f32) -> bool { v.is_finite() && v.abs() < 1.0e6 }

/// Reads the state now (cheap: a few VirtualQuery calls). Safe to call from any thread.
pub fn read() -> Jc2State {
    let mut s = Jc2State { version: STATE_VERSION, ..Default::default() };
    let Some(map) = ADDRS.get() else { return s };
    s.reads = READS.fetch_add(1, Ordering::Relaxed) + 1;
    unsafe {
        if let Some(wt) = rd::<usize>(map.world_time_ptr) {
            if let (Some(hpd), Some(dpm), Some(month), Some(day), Some(t), Some(sp)) =
                (rd::<i32>(wt + 0x0c), rd::<i32>(wt + 0x10), rd::<i32>(wt + 0x18), rd::<i32>(wt + 0x1c), rd::<f32>(wt + 0x20), rd::<f32>(wt + 0x24))
            {
                if (1..=1000).contains(&hpd) && finite(t) && t >= 0.0 && t <= hpd as f32 && finite(sp) && (0..=10000).contains(&dpm) {
                    s.hours_per_day = hpd; s.month = month; s.day = day; s.time_of_day = t; s.time_speed = sp;
                    s.flags |= VALID_TIME;
                }
            }
        }
        let sky = rd::<usize>(map.landscape_mgr_ptr)
            .and_then(|lm| rd::<usize>(lm + map.landscape_off))
            .and_then(|ls| rd::<usize>(ls + map.sky_off));
        if let Some(sky) = sky {
            match rd::<usize>(sky) {
                Some(vt) if vt == map.sky_vtable => {
                    if let (Some(ph), Some(x), Some(y), Some(z)) = (rd::<f32>(sky + 0x14), rd::<f32>(sky + 0x18), rd::<f32>(sky + 0x1c), rd::<f32>(sky + 0x20)) {
                        if finite(ph) && finite(x) && finite(y) && finite(z) {
                            s.sky_phase = ph; s.sky_dir = [x, y, z];
                            s.flags |= VALID_SKY;
                        }
                    }
                }
                Some(vt) if vt != 0 => {
                    if !WARNED_SKY.swap(true, Ordering::Relaxed) {
                        crate::log!("GameState: the object where the sky should be has vtable {vt:#x}, not the sky's {:#x} - sky reading off", map.sky_vtable);
                    }
                }
                _ => {}
            }
        }
    }
    s
}

/// For JC2FX (and any other DLL): fills `*out` (up to `size` bytes) and returns the number of bytes written.
#[no_mangle]
pub unsafe extern "C" fn jc2mod_get_state(out: *mut Jc2State, size: u32) -> u32 {
    if out.is_null() { return 0; }
    let s = read();
    let n = (size as usize).min(core::mem::size_of::<Jc2State>());
    core::ptr::copy_nonoverlapping(&s as *const Jc2State as *const u8, out as *mut u8, n);
    n as u32
}

fn describe(s: &Jc2State) -> String {
    let mut o = String::new();
    if s.flags & VALID_TIME != 0 {
        let h = s.time_of_day.floor();
        o += &format!("time {:02}:{:02} (day {}, month {}, speed {:.2}, {} h/day)", h as i32, ((s.time_of_day - h) * 60.0) as i32, s.day, s.month, s.time_speed, s.hours_per_day);
    } else { o += "time not readable yet"; }
    if s.flags & VALID_SKY != 0 {
        let [x, y, z] = s.sky_dir;
        let az = z.atan2(x).to_degrees();
        o += &format!("; sky phase {:.3}, sky direction ({x:.3}, {y:.3}, {z:.3}) = heading {az:.1} deg", s.sky_phase);
    } else { o += "; sky not readable yet"; }
    o
}

pub fn install(cfg: &Config, map: &'static Map) {
    if !cfg.flag("GameState", true) { crate::log!("GameState: off in JC2Mod.ini"); return; }
    let _ = ADDRS.set(Addrs { world_time_ptr: map.world_time_ptr, landscape_mgr_ptr: map.landscape_mgr_ptr,
                              landscape_off: map.landscape_off, sky_off: map.sky_off, sky_vtable: map.sky_vtable });
    start(cfg, "address map");
}

/// Unknown build: find the same instructions by their bytes and take the addresses out of them. Every match of a
/// pattern must give the same address, else that part stays off. Read-only.
pub fn install_scanned(cfg: &Config) {
    if !cfg.flag("GameState", true) { crate::log!("GameState: off in JC2Mod.ini"); return; }
    use crate::gamebuild::{find, code_u32};
    let one = |what: &str, pat: &str, at: usize| -> Option<usize> {
        let hits = find(pat);
        let vals: Vec<usize> = hits.iter().map(|h| code_u32(h + at)).collect();
        match vals.first() {
            Some(&v) if vals.iter().all(|&x| x == v) => Some(v),
            _ => { crate::log!("GameState: {what} not found in this build ({} matches)", hits.len()); None }
        }
    };
    let wt = one("the world clock", "8b 0d ?? ?? ?? ?? f3 0f 10 41 20 f3 0f 2c c0", 2);   // Lua GetTimeOfDay
    let lm = one("the landscape manager", "a1 ?? ?? ?? ?? 85 c0 74 ?? 8b 40 2c 85 c0 74 ?? 8b 80 cc 04 00 00", 1);
    let vt = one("the sky class", "c7 07 ?? ?? ?? ?? 89 5f 24 89 5f 28", 2);            // sky constructor
    let so = one("the sky slot", "8d 8e ?? ?? 00 00 e8 ?? ?? ?? ?? 8d 8e cc 03 00 00", 2).map(|o| o + 8);
    let Some(wt) = wt else { crate::log!("GameState: off (the world clock was not found)"); return; };
    let (lm, vt, so) = (lm.unwrap_or(0), vt.unwrap_or(1), so.unwrap_or(0));
    let _ = ADDRS.set(Addrs { world_time_ptr: wt, landscape_mgr_ptr: lm, landscape_off: 0x2c, sky_off: so, sky_vtable: vt });
    crate::log!("GameState: addresses found by pattern search - world clock {wt:#x}, landscape {lm:#x}, sky class {vt:#x}, sky slot +{so:#x}");
    start(cfg, "pattern search");
}

fn start(cfg: &Config, how: &str) {
    let every = cfg.float("GameStateLogSeconds", 30.0).max(2.0);
    crate::log!("GameState: on ({how}; time of day + sky read-only; JC2FX gets them through jc2mod_get_state); log every {every:.0} s");
    std::thread::spawn(move || {
        let (mut last_flags, mut since) = (0u32, 0f32);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            since += 1.0;
            let s = read();
            // log at once when something becomes (un)readable, otherwise every `every` seconds
            if s.flags != last_flags || (s.flags != 0 && since >= every) {
                crate::log!("GameState: {}", describe(&s));
                last_flags = s.flags; since = 0.0;
            }
        }
    });
}

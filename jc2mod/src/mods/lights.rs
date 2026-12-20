//! Lights: reads every active light from the game's light manager (lamps, headlights, flares, fires) - position,
//! colour, range - read-only, and hands them to JC2FX through `jc2mod_get_lights` so its ray-traced lighting can
//! use every light source, not just the sun and sky.
//!
//! Layout (from the disassembly; checked by code signatures before anything is read):
//!   CLightManager* at 0x11907c4: light pointers at +0x9ac (array of up to 1024), live count at +0x19ac
//!   light (0x74 bytes): +0x00 on, +0x02 type, +0x18 colour R G B intensity, +0x38 position x y z,
//!                       +0x58 +0x5c +0x60 attenuation (near, range, falloff)
use crate::config::Config;
use crate::map::Map;
use std::sync::OnceLock;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Jc2Light {
    pub pos: [f32; 3],
    pub range: f32,
    pub color: [f32; 3],
    pub intensity: f32,
    pub kind: u32,
    pub index: u32,
    pub atten: [f32; 2],
}
pub const MAX: usize = 1024;

struct Addrs { mgr: usize, list: usize, count: usize }
static ADDRS: OnceLock<Addrs> = OnceLock::new();

unsafe fn rd<T: Copy>(a: usize) -> Option<T> {
    if a < 0x10000 || !crate::iat::readable(a, core::mem::size_of::<T>()) { return None; }
    Some(core::ptr::read_volatile(a as *const T))
}
fn ok(v: f32, lim: f32) -> bool { v.is_finite() && v.abs() <= lim }

/// Reads the live lights into `out`; returns how many were written.
pub fn read(out: &mut [Jc2Light]) -> usize {
    let Some(a) = ADDRS.get() else { return 0 };
    let mut n = 0;
    unsafe {
        let Some(mgr) = rd::<usize>(a.mgr) else { return 0 };
        let Some(count) = rd::<i32>(mgr + a.count) else { return 0 };
        let count = count.clamp(0, MAX as i32) as usize;
        if count == 0 || !crate::iat::readable(mgr + a.list, count * 4) { return 0; }
        for i in 0..count {
            if n >= out.len() { break; }
            let Some(l) = rd::<usize>(mgr + a.list + i * 4) else { continue };
            if l == 0 || !crate::iat::readable(l, 0x74) { continue; }
            let on = core::ptr::read_volatile(l as *const u8);
            if on == 0 { continue; }
            let f = |o: usize| core::ptr::read_volatile((l + o) as *const f32);
            let li = Jc2Light {
                pos: [f(0x38), f(0x3c), f(0x40)],
                range: f(0x50),          // the radius the game's own light culling uses (sub_970120)
                color: [f(0x18), f(0x1c), f(0x20)],
                intensity: f(0x24),
                kind: core::ptr::read_volatile((l + 2) as *const u16) as u32,
                index: i as u32,
                atten: [f(0x5c), f(0x60)], // linear, quadratic (setter 0x957450: +0x58 constant, +0x5c linear, +0x60 quadratic)
            };
            if !li.pos.iter().all(|&v| ok(v, 20000.0)) || !li.color.iter().all(|&v| ok(v, 1000.0)) || !ok(li.range, 10000.0) { continue; }
            out[n] = li; n += 1;
        }
    }
    n
}

/// For JC2FX: fills up to `max` lights, returns the number written.
#[no_mangle]
pub unsafe extern "C" fn jc2mod_get_lights(out: *mut Jc2Light, max: u32) -> u32 {
    if out.is_null() || max == 0 { return 0; }
    let s = core::slice::from_raw_parts_mut(out, (max as usize).min(MAX));
    read(s) as u32
}

pub fn install(cfg: &Config, map: &'static Map) {
    if !cfg.flag("Lights", true) { crate::log!("Lights: off in JC2Mod.ini"); return; }
    // own signatures: the create function's list store and count increment
    let sig: [(usize, &[u8]); 2] = [(0x0094_92b0, &[0x89, 0x9c, 0xb7, 0xac, 0x09, 0x00, 0x00]), (0x0094_9267, &[0x8d, 0x87, 0xac, 0x19, 0x00, 0x00])];
    let good = sig.iter().all(|(a, b)| crate::iat::readable(*a, b.len()) && unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } == *b);
    if !good { crate::log!("Lights: the light manager code is not where this build's map says - light reading off"); return; }
    let _ = ADDRS.set(Addrs { mgr: map.light_mgr_ptr, list: map.light_list_off, count: map.light_count_off });
    let every = cfg.float("LightsLogSeconds", 30.0).max(5.0);
    crate::log!("Lights: on (every active game light - position, colour, range - read-only; JC2FX gets them through jc2mod_get_lights); log every {every:.0} s");
    std::thread::spawn(move || {
        let mut buf = vec![Jc2Light::default(); MAX];
        loop {
            std::thread::sleep(std::time::Duration::from_secs_f32(every));
            let n = read(&mut buf);
            if n == 0 { continue; }
            let mut kinds = std::collections::BTreeMap::new();
            for l in &buf[..n] { *kinds.entry(l.kind).or_insert(0u32) += 1; }
            let ks: Vec<String> = kinds.iter().map(|(k, c)| format!("type {k}: {c}")).collect();
            crate::log!("Lights: {n} active ({})", ks.join(", "));
            for l in buf[..n].iter().take(4) {
                crate::log!("  light #{}: type {} at ({:.1}, {:.1}, {:.1}), colour ({:.2}, {:.2}, {:.2}) x{:.2}, range {:.1}, atten ({:.2}, {:.2})",
                            l.index, l.kind, l.pos[0], l.pos[1], l.pos[2], l.color[0], l.color[1], l.color[2], l.intensity, l.range, l.atten[0], l.atten[1]);
            }
        }
    });
}

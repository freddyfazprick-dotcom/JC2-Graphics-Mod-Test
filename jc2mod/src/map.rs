//! Address map: what each game function we use is, per game build. Every entry was found by our own analysis of the
//! exe and carries the exact bytes expected at that address, so a wrong build or a wrong address is refused at runtime.
use crate::gamebuild::Build;
use crate::hook::Target;

pub struct Map {
    /// Game method behind the Lua call `Game:SkipTitleScreenLogos()` (thiscall, one argument: `bool *out`).
    /// It reads a one-shot flag, writes it to *out and clears it. The title-screen script skips the
    /// Eidos/Avalanche/legal screens when *out is true.
    pub skip_title_logos: Target,
    /// The game's paged file reader (JustCause2.exe+0xdc7c0) caches the FILE* it last read in this global and runs
    /// under the file-system lock whose CRITICAL_SECTION* is stored at `file_lock_ptr`. The close path
    /// (JustCause2.exe+0xd1e90) calls fclose BEFORE taking that lock, then clears the cache: the race.
    pub file_cache: usize,
    pub file_lock_ptr: usize,
    /// The main loop (JustCause2.exe+0x21b80) calls the game tick (0x512a0), which quits when the game object's quit
    /// byte is set: `game = *(0x11922fc)`, quit byte at `game + 0x5c` (read by 0x476e60: mov al,[ecx+0x5c]; ret).
    pub game_ptr: usize,
    pub quit_byte_offset: usize,
    /// The main loop also ends when app_state == 1 and app_flag != 0 (JustCause2.exe+0x21cdf).
    pub app_state: usize,
    pub app_flag: usize,
    /// CWorldTime* (singleton): +0x0c hours per day (i32), +0x10 days per month (i32), +0x18 month, +0x1c day,
    /// +0x20 time of day in hours (f32), +0x24 time speed (f32). Read by the Lua GetTimeOfDay (0xa2dc40).
    pub world_time_ptr: usize,
    /// Sky: CLandscapeManager* (0x1191c48) -> +0x2c landscape -> +0x3c0 CRenderBlockSkyGradient*, whose vtable is
    /// `sky_vtable`. Its draw (0xa44d40) reads +0x14 (time of day 0..1, x16 = gradient row) and +0x18/+0x20 (the
    /// horizontal direction the sky dome is turned to).
    pub landscape_mgr_ptr: usize,
    pub landscape_off: usize,
    pub sky_off: usize,
    pub sky_vtable: usize,
    /// Code bytes at fixed addresses that every address above relies on. Steam's copy protection re-stamps the exe per
    /// user (Custom Executable Generation), which changes the .text fingerprint without moving any code: if every
    /// signature still matches, the layout is the same and this map is safe to use.
    pub signatures: &'static [(&'static str, usize, &'static [u8])],
    /// CLightManager* (0x11907c4): light pointers at +0x9ac (up to 1024), live count at +0x19ac (create: 0x949250).
    /// Light (0x74 bytes, ctor 0x9692b0): +0 on, +2 type, +0x18 colour RGBA (0x932990), +0x38 position (0x946e70),
    /// +0x58/+0x5c/+0x60 attenuation (0x957450).
    pub light_mgr_ptr: usize,
    pub light_list_off: usize,
    pub light_count_off: usize,
}

static STEAM_2026_12: Map = Map {
    skip_title_logos: Target {
        name: "Game::SkipTitleScreenLogos",
        addr: 0x0056_3270,
        expect: &[0x55, 0x8B, 0xEC, 0x53, 0xBB, 0x01, 0x00, 0x00, 0x00], // push ebp; mov ebp,esp; push ebx; mov ebx,1
        steal: 9,
    },
    file_cache: 0x0108_1b6c,
    file_lock_ptr: 0x0129_db88,
    game_ptr: 0x0119_22fc,
    quit_byte_offset: 0x5c,
    app_state: 0x0119_2324,
    app_flag: 0x0119_273d,
    world_time_ptr: 0x0119_1154,
    landscape_mgr_ptr: 0x0119_1c48,
    landscape_off: 0x2c,
    sky_off: 0x3c0,
    sky_vtable: 0x00f0_f11c,
    signatures: &[
        ("file cache", 0x004d_1ec9, &[0x3b, 0x05, 0x6c, 0x1b, 0x08, 0x01, 0x75, 0x10, 0x83, 0x7e, 0x08, 0xff]),
        ("file lock", 0x004d_1eb2, &[0xa1, 0x88, 0xdb, 0x29, 0x01, 0x85, 0xc0, 0x74, 0x30]),
        ("game object", 0x0041_b4f6, &[0xb9, 0xfc, 0x22, 0x19, 0x01]),
        ("app state", 0x0042_1cdf, &[0x83, 0x3d, 0x24, 0x23, 0x19, 0x01, 0x01, 0x75, 0x09, 0x80, 0x3d, 0x3d, 0x27, 0x19, 0x01, 0x00]),
        ("world time", 0x00a2_dcf8, &[0x8b, 0x0d, 0x54, 0x11, 0x19, 0x01, 0xf3, 0x0f, 0x10, 0x41, 0x20]),
        ("landscape", 0x0050_21da, &[0xa1, 0x48, 0x1c, 0x19, 0x01, 0x85, 0xc0, 0x74, 0x2a, 0x8b, 0x40, 0x2c]),
        ("sky class", 0x00a4_a248, &[0xc7, 0x07, 0x1c, 0xf1, 0xf0, 0x00, 0x89, 0x5f, 0x24, 0x89, 0x5f, 0x28]),
        ("sky slot", 0x00a5_1806, &[0x8d, 0x8e, 0xb8, 0x03, 0x00, 0x00]),
        ("title logos", 0x0056_3270, &[0x55, 0x8b, 0xec, 0x53, 0xbb, 0x01, 0x00, 0x00, 0x00]),
    ],
    light_mgr_ptr: 0x0119_07c4,
    light_list_off: 0x9ac,
    light_count_off: 0x19ac,
};

pub fn for_build(b: &Build) -> Option<&'static Map> {
    match b.text_fnv {
        0x2ba4f8a1_2fac3349 => Some(&STEAM_2026_12),
        _ => None,
    }
}

/// For an exe with an unknown fingerprint: is it the 2026-12 layout re-stamped by Steam? Checks every signature.
/// Returns the map when all match, and the names of the ones that did not.
pub fn by_layout() -> (Option<&'static Map>, Vec<&'static str>) {
    let m = &STEAM_2026_12;
    let Some((lo, n)) = crate::gamebuild::text_range() else { return (None, vec!["no code section"]) };
    let bad: Vec<&str> = m.signatures.iter().filter(|(_, a, b)| {
        *a < lo || a + b.len() > lo + n || unsafe { core::slice::from_raw_parts(*a as *const u8, b.len()) } != *b
    }).map(|s| s.0).collect();
    (if bad.is_empty() { Some(m) } else { None }, bad)
}

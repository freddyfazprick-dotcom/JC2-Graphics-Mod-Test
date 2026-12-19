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
    /// The game's assertion handler: assert(expr, function, file, line), cdecl. Compiled to a bare `ret` in the release
    /// build, but still called (20,934 call sites) - only when a check FAILS - with the failed condition's text.
    pub assert_fn: Target,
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
    assert_fn: Target { name: "assert handler", addr: 0x0067_7ff0, expect: &[0xC3, 0xCC, 0xCC, 0xCC, 0xCC], steal: 5 },
};

pub fn for_build(b: &Build) -> Option<&'static Map> {
    match b.text_fnv {
        0x2ba4f8a1_2fac3349 => Some(&STEAM_2026_12),
        _ => None,
    }
}

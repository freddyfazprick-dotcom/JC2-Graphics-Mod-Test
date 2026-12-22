//! RemasterCheck: at start-up, says in JC2Mod.log which pieces of the remaster the game is actually using, so "the
//! HD/PBR/POM isn't showing" can be answered from the log: which DX10_Shaders_F.shader_bundle is in the game folder
//! (the game reads it from there, never from the dropzone), whether a bundle was put somewhere the game ignores, and
//! whether Steam put back the archive index files that JC2Pack edited. Read-only; runs on its own thread.
use std::path::Path;

/// (size, FNV-1a 64 of the whole file, what it is)
const BUNDLES: &[(u64, u64, &str)] = &[
    (7582748, 0xb5dc6f35267dc839, "VANILLA (the original game file) - no remaster lighting, PBR or POM"),
    (19753068, 0xeb7e771276c1378f, "Engine Remaster v10"),
    (19814984, 0x3259af97278ca17a, "Engine Remaster v11"),
    (20478788, 0x55980fe8fb06c63d, "Engine Remaster v12"),
    (20478788, 0x61e211f29cd808b2, "Engine Remaster v13"),
    (20630064, 0x2212c5f5df9a86ff, "Engine Remaster v14 (latest: PBR and relief on props, walls and facades too)"),
    (12550572, 0xd7bb787bc6ee55fc, "fallback v1 (minimal) - no PBR/POM"),
    (13241116, 0x9baafc5295770dee, "fallback v2 - no PBR/POM"),
    (13686460, 0x6f381c7e29685c11, "fallback v3 - no PBR/POM"),
    (13686460, 0x599aa7c138544681, "fallback v4 - no PBR/POM"),
    (13711804, 0xcc6d080b6e93906e, "fallback v5 (no POM) - no PBR/POM"),
    (13903580, 0x7c074056916f2c24, "fallback v6 - no building PBR/POM"),
    (13964412, 0xd398af5dc180d77d, "fallback v7 - no building PBR/POM"),
    (14541100, 0x3c226f5423d8afd9, "fallback v8 - no building PBR/POM"),
    (14547896, 0x121348de4d00e596, "fallback v9 (before building POM and PBR) - no building PBR/POM"),
    (19764564, 0xacd0fec949585d16, "TEST bundle 'POM height view' (diagnostic colours, not for play)"),
    (13903580, 0x4ee973021ea62087, "TEST bundle 'POM visibility test' (not for play)"),
];

fn fnv64(p: &Path) -> Option<(u64, u64)> {
    let b = std::fs::read(p).ok()?;
    let mut h = 0xcbf29ce484222325u64;
    for &x in &b { h = (h ^ x as u64).wrapping_mul(0x100000001b3); }
    Some((b.len() as u64, h))
}

/// Bob Jenkins lookup3 hashlittle (initval 0): Avalanche's file-name hash.
fn hashlittle(k: &[u8]) -> u32 {
    let rot = |x: u32, n: u32| x.rotate_left(n);
    let init = 0xdeadbeefu32.wrapping_add(k.len() as u32);
    let (mut a, mut b, mut c) = (init, init, init);
    let w = |s: &[u8], i: usize| -> u32 { let mut v = 0u32; for j in 0..4 { if i + j < s.len() { v |= (s[i + j] as u32) << (8 * j); } } v };
    let mut i = 0; let mut len = k.len();
    while len > 12 {
        a = a.wrapping_add(w(k, i)); b = b.wrapping_add(w(k, i + 4)); c = c.wrapping_add(w(k, i + 8));
        a = a.wrapping_sub(c); a ^= rot(c, 4);  c = c.wrapping_add(b);
        b = b.wrapping_sub(a); b ^= rot(a, 6);  a = a.wrapping_add(c);
        c = c.wrapping_sub(b); c ^= rot(b, 8);  b = b.wrapping_add(a);
        a = a.wrapping_sub(c); a ^= rot(c, 16); c = c.wrapping_add(b);
        b = b.wrapping_sub(a); b ^= rot(a, 19); a = a.wrapping_add(c);
        c = c.wrapping_sub(b); c ^= rot(b, 4);  b = b.wrapping_add(a);
        len -= 12; i += 12;
    }
    if len == 0 { return c; }
    let t = &k[i..];
    a = a.wrapping_add(w(t, 0)); b = b.wrapping_add(w(t, 4)); c = c.wrapping_add(w(t, 8));
    c ^= b; c = c.wrapping_sub(rot(b, 14));
    a ^= c; a = a.wrapping_sub(rot(c, 11));
    b ^= a; b = b.wrapping_sub(rot(a, 25));
    c ^= b; c = c.wrapping_sub(rot(b, 16));
    a ^= c; a = a.wrapping_sub(rot(c, 4));
    b ^= a; b = b.wrapping_sub(rot(a, 14));
    c ^= b; c = c.wrapping_sub(rot(b, 24));
    c
}

fn check(game: &Path) {
    // 1. the shader bundle the game loads
    let sb = game.join("DX10_Shaders_F.shader_bundle");
    match fnv64(&sb) {
        Some((len, h)) => match BUNDLES.iter().find(|b| b.0 == len && b.1 == h) {
            Some(b) => crate::log!("RemasterCheck: shader bundle in the game folder = {}", b.2),
            None => crate::log!("RemasterCheck: shader bundle in the game folder is not one I know ({len} bytes, hash {h:016x})"),
        },
        None => crate::log!("RemasterCheck: no DX10_Shaders_F.shader_bundle in the game folder!"),
    }
    for d in ["dropzone", "dropzone_packed", "dropzone_off"] {
        let p = game.join(d);
        let Ok(rd) = std::fs::read_dir(&p) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.ends_with(".shader_bundle") {
                crate::log!("RemasterCheck: {d}\\{n} - the game NEVER reads shader bundles from {d}: it must be in the game folder itself");
            }
        }
    }
    // 2. JC2Pack: did Steam put back pc0-pc4.tab?
    let man = game.join("JC2Pack").join("manifest.txt");
    if let Ok(text) = std::fs::read_to_string(&man) {
        let packed: std::collections::HashSet<u32> = text.lines()
            .filter_map(|l| l.strip_prefix("file pc")).filter_map(|r| r.split_whitespace().nth(1))
            .map(|n| hashlittle(n.to_lowercase().as_bytes())).collect();
        let mut back = 0usize;
        for i in 0..5 {
            let Ok(b) = std::fs::read(game.join("archives_win32").join(format!("pc{i}.tab"))) else { continue };
            for e in b.get(4..).unwrap_or(&[]).chunks_exact(12) {
                if packed.contains(&u32::from_le_bytes([e[0], e[1], e[2], e[3]])) { back += 1; }
            }
        }
        if back > 0 {
            crate::log!("RemasterCheck: Steam put back the game's archive index ({back} replaced files point to the ORIGINAL files again) - run PACK.bat");
        } else {
            crate::log!("RemasterCheck: JC2Pack archives in use ({} files)", packed.len());
        }
    }
}

pub fn start() {
    let game = crate::module_dir();
    std::thread::spawn(move || check(&game));
}

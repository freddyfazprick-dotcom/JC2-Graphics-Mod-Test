//! TextureGuard: an unreadable texture no longer ends the game.
//!
//! JC2 asks D3DX10GetImageInfoFromMemory what a texture file holds and never looks at whether that worked. For bytes
//! that are not a readable image it then goes on with whatever was on the stack and asks Direct3D for a texture of, say,
//! 280 million pixels: "Fatal DirectX error! Code: 17 ... E_INVALIDARG", and the game closes. (CTexture::vf20 0x9619d0
//! and 0x9666d6 are the only callers.) The call goes through the exe's delay-import table, which is ordinary data, so
//! it can be answered here without touching the game's code. When it fails, the game is told the texture is a 4x4 one:
//! it shows as a plain colour, and the log says what was wrong with the bytes.
use core::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress, LoadLibraryA};

const FUNC: &str = "D3DX10GetImageInfoFromMemory";
type GetInfo = unsafe extern "system" fn(*const u8, usize, *mut c_void, *mut [u32; 9], *mut i32) -> i32;

static ORIG: AtomicUsize = AtomicUsize::new(0);
static BAD: AtomicU32 = AtomicU32::new(0);

/// D3DX10_IMAGE_INFO of a 4x4 DXT1 texture: width, height, depth, array size, mips, misc flags, DXGI_FORMAT_BC1_UNORM,
/// D3D10_RESOURCE_DIMENSION_TEXTURE2D, D3DX10_IFF_DDS. The game reads its 8 bytes of pixels from the file's own data.
const PLACEHOLDER: [u32; 9] = [4, 4, 1, 1, 1, 0, 71, 3, 4];

fn original() -> Option<GetInfo> {
    let mut f = ORIG.load(Ordering::Acquire);
    if f == 0 {      // not resolved yet: the game had not called it when the hook went in
        let m = unsafe { LoadLibraryA(c"d3dx10_42.dll".as_ptr() as *const u8) };
        if m.is_null() { return None; }
        f = unsafe { GetProcAddress(m, c"D3DX10GetImageInfoFromMemory".as_ptr() as *const u8) }.map(|f| f as usize).unwrap_or(0);
        if f == 0 { return None; }
        ORIG.store(f, Ordering::Release);
    }
    Some(unsafe { core::mem::transmute::<usize, GetInfo>(f) })
}

fn describe(data: *const u8, size: usize) -> String {
    if data.is_null() || !crate::iat::readable(data as usize, size.clamp(1, 128)) { return "no readable data".into(); }
    let b = unsafe { core::slice::from_raw_parts(data, size.min(128)) };
    if b.len() == 128 && b.starts_with(b"DDS ") {
        let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        return format!("a DDS header saying {}x{}, {} mips, format {}", u(16), u(12), u(28), String::from_utf8_lossy(&b[84..88]).escape_debug());
    }
    let head: Vec<String> = b.iter().take(16).map(|x| format!("{x:02x}")).collect();
    format!("not a DDS file (starts with {})", head.join(" "))
}

unsafe extern "system" fn h_info(data: *const u8, size: usize, pump: *mut c_void, info: *mut [u32; 9], result: *mut i32) -> i32 {
    let hr = match original() { Some(f) => f(data, size, pump, info, result), None => -1 };
    if hr >= 0 || info.is_null() { return hr; }
    let n = BAD.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 40 {
        crate::log!("TextureGuard: unreadable texture #{n}: {size} bytes, {} (error {hr:#010x}) - using a 4x4 placeholder; without this the game closes with \"Fatal DirectX error! Code: 17\"", describe(data, size));
        crate::flight::event(format!("TextureGuard: unreadable texture, {size} bytes"));
    }
    *info = PLACEHOLDER;
    0
}

/// The exe's delay-import slot for `func`: IMAGE_DELAYLOAD_DESCRIPTOR = attributes, dll name, module, IAT, names, ...
unsafe fn delay_slot(exe: usize, dll: &str, func: &str) -> Option<*mut usize> {
    let rd = |a: usize| if crate::iat::readable(a, 4) { Some(core::ptr::read_unaligned(a as *const u32) as usize) } else { None };
    let text = |a: usize| -> Option<String> {
        if !crate::iat::readable(a, 1) { return None; }
        let mut v = Vec::new();
        while v.len() < 128 { let p = a + v.len(); if !crate::iat::readable(p, 1) { return None; } let c = *(p as *const u8); if c == 0 { break; } v.push(c); }
        String::from_utf8(v).ok()
    };
    let nt = exe + rd(exe + 0x3c)?;
    let dir = rd(nt + 0x78 + 13 * 8)?;                      // data directory 13: delay imports
    if dir == 0 { return None; }
    for i in 0..64 {
        let d = exe + dir + i * 32;
        let (attrs, name) = (rd(d)?, rd(d + 4)?);
        if name == 0 { return None; }
        let base = if attrs & 1 != 0 { exe } else { 0 };    // RVAs, or plain addresses in very old linkers' output
        if !text(base + name)?.eq_ignore_ascii_case(dll) { continue; }
        let (iat, names) = (base + rd(d + 12)?, base + rd(d + 16)?);
        for k in 0..1024 {
            let t = rd(names + k * 4)?;
            if t == 0 { return None; }
            if t & 0x8000_0000 == 0 && text(base + t + 2)? == func { return Some((iat + k * 4) as *mut usize); }
        }
    }
    None
}

pub fn install(cfg: &crate::config::Config) {
    if !cfg.flag("TextureGuard", true) { crate::log!("TextureGuard: off in JC2Mod.ini"); return; }
    unsafe {
        let exe = GetModuleHandleA(core::ptr::null()) as usize;
        let Some(slot) = delay_slot(exe, "d3dx10_42.dll", FUNC) else { crate::log!("TextureGuard: {FUNC} not found in the exe's delay imports - off"); return; };
        // already resolved by the game: that value is the real function; before that, it is a stub inside the exe
        let real = GetModuleHandleA(c"d3dx10_42.dll".as_ptr() as *const u8);
        if !real.is_null() { if let Some(f) = GetProcAddress(real, c"D3DX10GetImageInfoFromMemory".as_ptr() as *const u8) { ORIG.store(f as usize, Ordering::Release); } }
        let mut prot = 0u32;
        use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_READWRITE};
        if VirtualProtect(slot as *const c_void, 4, PAGE_READWRITE, &mut prot) == 0 { crate::log!("TextureGuard: the import table is not writable - off"); return; }
        core::ptr::write_volatile(slot, h_info as *const () as usize);
        VirtualProtect(slot as *const c_void, 4, prot, &mut prot);
    }
    crate::log!("TextureGuard: on (an unreadable texture becomes a placeholder instead of \"Fatal DirectX error! Code: 17\")");
}

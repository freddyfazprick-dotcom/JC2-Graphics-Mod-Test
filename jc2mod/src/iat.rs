//! Import-table hooks: redirect a module's calls to a Windows API function (e.g. KERNEL32!ReadFile) by rewriting that
//! module's import address table entry. Build-independent: it uses names, not game addresses. A function imported by number
//! (as the game does with WS2_32) is written "#52".
use core::ffi::c_void;
use windows_sys::Win32::System::Diagnostics::Debug::IMAGE_NT_HEADERS32;
use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_READWRITE};
use windows_sys::Win32::System::SystemServices::{IMAGE_DOS_HEADER, IMAGE_IMPORT_DESCRIPTOR};

/// Replaces the import. `orig` receives the previous function pointer BEFORE the table entry is switched, so a game
/// thread calling the import at that moment already finds a valid original. Returns it if found and replaced.
pub unsafe fn hook_into(module: usize, dll: &str, func: &str, new: usize, orig: *mut usize) -> Option<usize> {
    hook_impl(module, dll, func, new, orig)
}
/// Returns the previous function pointer if the import was found and replaced.
pub unsafe fn hook(module: usize, dll: &str, func: &str, new: usize) -> Option<usize> {
    hook_impl(module, dll, func, new, core::ptr::null_mut())
}
unsafe fn hook_impl(module: usize, dll: &str, func: &str, new: usize, out_orig: *mut usize) -> Option<usize> {
    if module == 0 || !readable(module, 0x400) { return None; }
    let dos = &*(module as *const IMAGE_DOS_HEADER);
    if dos.e_magic != 0x5A4D { return None; }
    let nt_at = module + dos.e_lfanew as usize;
    if !readable(nt_at, core::mem::size_of::<IMAGE_NT_HEADERS32>()) { return None; }
    let nt = &*(nt_at as *const IMAGE_NT_HEADERS32);
    if nt.Signature != 0x4550 { return None; }
    let dir = nt.OptionalHeader.DataDirectory[1];
    if dir.VirtualAddress == 0 || dir.Size == 0 { return None; }
    let image_end = module + nt.OptionalHeader.SizeOfImage as usize;
    let inside = |a: usize, n: usize| a >= module && a + n <= image_end && readable(a, n);
    let ordinal: Option<u16> = func.strip_prefix('#').and_then(|n| n.parse().ok());
    // the real function, to match imports whose names are not available (bound or name-less import tables)
    let target = {
        let mut dn: Vec<u8> = dll.bytes().collect(); dn.push(0);
        let m = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(dn.as_ptr());
        let mut fnm: Vec<u8> = func.bytes().collect(); fnm.push(0);
        let fp = match ordinal { Some(o) => o as usize as *const u8, None => fnm.as_ptr() };
        if m.is_null() { 0 } else { windows_sys::Win32::System::LibraryLoader::GetProcAddress(m, fp).map(|f| f as usize).unwrap_or(0) }
    };
    let mut d = (module + dir.VirtualAddress as usize) as *const IMAGE_IMPORT_DESCRIPTOR;
    for _ in 0..1024 {
        if !inside(d as usize, core::mem::size_of::<IMAGE_IMPORT_DESCRIPTOR>()) || (*d).Name == 0 { break; }
        let name_at = module + (*d).Name as usize;
        if inside(name_at, 1) && cstr_bounded(name_at, image_end).eq_ignore_ascii_case(dll) {
            let orig = (*d).Anonymous.OriginalFirstThunk;
            let mut slots = (module + (*d).FirstThunk as usize) as *mut usize;
            let mut names = if orig != 0 { (module + orig as usize) as *const u32 } else { core::ptr::null() };
            for _ in 0..8192 {
                if !inside(slots as usize, 4) || *slots == 0 { break; }
                let by_name = !names.is_null() && inside(names as usize, 4) && *names != 0 && *names & 0x8000_0000 == 0 && {
                    let nm = module + *names as usize + 2;
                    inside(nm, 1) && cstr_bounded(nm, image_end) == func
                };
                let by_ordinal = ordinal.is_some_and(|o| !names.is_null() && inside(names as usize, 4) && *names & 0x8000_0000 != 0 && *names as u16 == o);
                let by_addr = target != 0 && *slots == target;
                if by_name || by_ordinal || by_addr {
                    let old = *slots; let mut prot = 0u32;
                    if old == new { return Some(old); }
                    if !out_orig.is_null() && core::ptr::read_volatile(out_orig) == 0 { core::ptr::write_volatile(out_orig, old); }
                    if VirtualProtect(slots as *const c_void, 4, PAGE_READWRITE, &mut prot) == 0 { return None; }
                    core::ptr::write_volatile(slots, new);
                    VirtualProtect(slots as *const c_void, 4, prot, &mut prot);
                    return Some(old);
                }
                slots = slots.add(1);
                if !names.is_null() { names = names.add(1); }
            }
        }
        d = d.add(1);
    }
    None
}

/// Copies `out.len()` bytes from `addr`; false (never a crash) if any of them is not readable. One quick system call:
/// use this for anything that runs every frame. (`readable` asks for the whole region's state, which takes longer the
/// bigger the region is.)
pub fn copy(addr: usize, out: &mut [u8]) -> bool {
    use windows_sys::Win32::System::{Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess};
    let mut got = 0usize;
    addr >= 0x10000 && unsafe { ReadProcessMemory(GetCurrentProcess(), addr as *const c_void, out.as_mut_ptr() as *mut c_void, out.len(), &mut got) } != 0 && got == out.len()
}
/// One plain value from `addr`, or None if it is not readable.
pub fn get<T: Copy>(addr: usize) -> Option<T> {
    let mut v = core::mem::MaybeUninit::<T>::uninit();
    copy(addr, unsafe { core::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, core::mem::size_of::<T>()) }).then(|| unsafe { v.assume_init() })
}

/// Writes one plain value; false (never a crash) if the memory is gone. Only for the game's own data on its heap.
pub fn poke<T: Copy>(addr: usize, v: T) -> bool {
    use windows_sys::Win32::System::{Diagnostics::Debug::WriteProcessMemory, Threading::GetCurrentProcess};
    let mut put = 0usize;
    addr >= 0x10000 && unsafe { WriteProcessMemory(GetCurrentProcess(), addr as *const c_void, &v as *const T as *const c_void, core::mem::size_of::<T>(), &mut put) } != 0 && put == core::mem::size_of::<T>()
}

/// True if [p, p+n) is committed, readable memory.
pub fn readable(p: usize, n: usize) -> bool {
    unsafe {
        let mut a = p; let end = p.saturating_add(n);
        while a < end {
            let mut mb: windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION = core::mem::zeroed();
            if windows_sys::Win32::System::Memory::VirtualQuery(a as *const c_void, &mut mb, core::mem::size_of_val(&mb)) == 0 { return false; }
            if mb.State != 0x1000 || mb.Protect & 0x01 != 0 || mb.Protect & 0x100 != 0 { return false; }   // committed, not NOACCESS / GUARD
            a = mb.BaseAddress as usize + mb.RegionSize;
        }
        true
    }
}
unsafe fn cstr_bounded(p: usize, end: usize) -> String {
    let mut n = 0; while p + n < end && n < 256 && *((p + n) as *const u8) != 0 { n += 1; }
    String::from_utf8_lossy(core::slice::from_raw_parts(p as *const u8, n)).into_owned()
}

/// Hook one import in every module of the process (except JC2Mod itself). Returns how many modules were patched.
pub unsafe fn hook_all_modules(dll: &str, func: &str, new: usize, out_orig: *mut usize) -> usize {
    use windows_sys::Win32::System::ProcessStatus::EnumProcessModules;
    let mut mods = [core::ptr::null_mut(); 512]; let mut need = 0u32;
    if EnumProcessModules(windows_sys::Win32::System::Threading::GetCurrentProcess(), mods.as_mut_ptr(), core::mem::size_of_val(&mods) as u32, &mut need) == 0 { return 0; }
    let n = (need as usize / core::mem::size_of::<usize>()).min(512);
    let me = windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(b"JC2Mod.dll\0".as_ptr());
    let mut hooked = 0;
    for &m in &mods[..n] { if m != me && hook_into(m as usize, dll, func, new, out_orig).is_some() { hooked += 1; } }
    hooked
}

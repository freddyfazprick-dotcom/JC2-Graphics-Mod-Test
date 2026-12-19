//! Import-table hooks: redirect a module's calls to a Windows API function (e.g. KERNEL32!ReadFile) by rewriting that
//! module's import address table entry. Build-independent: it uses names, not game addresses.
use core::ffi::c_void;
use windows_sys::Win32::System::Diagnostics::Debug::IMAGE_NT_HEADERS32;
use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_READWRITE};
use windows_sys::Win32::System::SystemServices::{IMAGE_DOS_HEADER, IMAGE_IMPORT_DESCRIPTOR};

/// Returns the previous function pointer if the import was found and replaced.
pub unsafe fn hook(module: usize, dll: &str, func: &str, new: usize) -> Option<usize> {
    if module == 0 { return None; }
    let dos = &*(module as *const IMAGE_DOS_HEADER);
    let nt = &*((module + dos.e_lfanew as usize) as *const IMAGE_NT_HEADERS32);
    let dir = nt.OptionalHeader.DataDirectory[1];
    if dir.VirtualAddress == 0 { return None; }
    let mut d = (module + dir.VirtualAddress as usize) as *const IMAGE_IMPORT_DESCRIPTOR;
    while (*d).Name != 0 {
        let name = cstr(module + (*d).Name as usize);
        if name.eq_ignore_ascii_case(dll) {
            let orig = (*d).Anonymous.OriginalFirstThunk;
            let mut names = (module + if orig != 0 { orig } else { (*d).FirstThunk } as usize) as *const u32;
            let mut slots = (module + (*d).FirstThunk as usize) as *mut usize;
            while *names != 0 {
                if *names & 0x8000_0000 == 0 && cstr(module + *names as usize + 2) == func {
                    let old = *slots; let mut prot = 0u32;
                    VirtualProtect(slots as *const c_void, 4, PAGE_READWRITE, &mut prot);
                    *slots = new;
                    VirtualProtect(slots as *const c_void, 4, prot, &mut prot);
                    return Some(old);
                }
                names = names.add(1); slots = slots.add(1);
            }
        }
        d = d.add(1);
    }
    None
}

unsafe fn cstr(p: usize) -> &'static str {
    let mut n = 0; while *((p + n) as *const u8) != 0 { n += 1; }
    core::str::from_utf8(core::slice::from_raw_parts(p as *const u8, n)).unwrap_or("")
}

//! Identify the running JustCause2.exe build from a fingerprint of its code section (.text), so hooks are only ever
//! placed on a build whose addresses were mapped. A Steam update that changes the code gives a new fingerprint and
//! JC2Mod then installs nothing.
use windows_sys::Win32::System::Diagnostics::Debug::{IMAGE_NT_HEADERS32, IMAGE_SECTION_HEADER};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::IMAGE_DOS_HEADER;

pub struct Build { pub text_fnv: u64, pub text_size: u32, pub laa: bool, pub name: Option<&'static str> }

/// Known builds: (fingerprint of .text, description)
const KNOWN: &[(u64, &str)] = &[(0x2ba4f8a1_2fac3349, "Steam 2026-12 (signed exe)")];

impl Build {
    pub fn describe(&self) -> String {
        format!("{} (.text {:#x} bytes, fingerprint {:016x}, 4 GB flag {})", self.name.unwrap_or("UNKNOWN build"),
                self.text_size, self.text_fnv, if self.laa { "on" } else { "OFF" })
    }
}

pub fn identify() -> Build {
    unsafe {
        let base = GetModuleHandleW(core::ptr::null()) as usize;
        let dos = &*(base as *const IMAGE_DOS_HEADER);
        let nt = &*((base + dos.e_lfanew as usize) as *const IMAGE_NT_HEADERS32);
        let laa = nt.FileHeader.Characteristics & 0x20 != 0;
        let first = (base + dos.e_lfanew as usize + 24 + nt.FileHeader.SizeOfOptionalHeader as usize) as *const IMAGE_SECTION_HEADER;
        let mut fnv = 0xcbf29ce484222325u64; let mut size = 0;
        for i in 0..nt.FileHeader.NumberOfSections as usize {
            let s = &*first.add(i);
            if &s.Name[..5] == b".text" {
                size = s.Misc.VirtualSize;
                let p = core::slice::from_raw_parts((base + s.VirtualAddress as usize) as *const u8, size as usize);
                for &b in p { fnv = (fnv ^ b as u64).wrapping_mul(0x100000001b3); }
                break;
            }
        }
        let name = KNOWN.iter().find(|k| k.0 == fnv).map(|k| k.1);
        Build { text_fnv: fnv, text_size: size, laa, name }
    }
}

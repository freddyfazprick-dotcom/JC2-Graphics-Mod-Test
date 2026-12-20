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

/// The running exe's code section: (start, length).
pub fn text_range() -> Option<(usize, usize)> {
    unsafe {
        let base = GetModuleHandleW(core::ptr::null()) as usize;
        let dos = &*(base as *const IMAGE_DOS_HEADER);
        let nt = &*((base + dos.e_lfanew as usize) as *const IMAGE_NT_HEADERS32);
        let first = (base + dos.e_lfanew as usize + 24 + nt.FileHeader.SizeOfOptionalHeader as usize) as *const IMAGE_SECTION_HEADER;
        for i in 0..nt.FileHeader.NumberOfSections as usize {
            let s = &*first.add(i);
            if &s.Name[..5] == b".text" { return Some((base + s.VirtualAddress as usize, s.Misc.VirtualSize as usize)); }
        }
        None
    }
}

/// Every address in the exe's code where `pat` ("8b 0d ?? ?? ?? ?? f3 0f", ?? = any byte) occurs. Read-only.
pub fn find(pat: &str) -> Vec<usize> {
    let p: Vec<Option<u8>> = pat.split_whitespace().map(|t| if t == "??" { None } else { u8::from_str_radix(t, 16).ok() }).collect();
    let Some((lo, n)) = text_range() else { return vec![] };
    if p.is_empty() || n < p.len() { return vec![]; }
    let text = unsafe { core::slice::from_raw_parts(lo as *const u8, n) };
    let first = p.iter().position(|b| b.is_some()).unwrap_or(0);
    let fb = p[first];
    let mut out = vec![];
    for i in 0..=n - p.len() {
        if let Some(b) = fb { if text[i + first] != b { continue; } }
        if p.iter().enumerate().all(|(k, b)| b.map_or(true, |b| text[i + k] == b)) { out.push(lo + i); if out.len() > 16 { break; } }
    }
    out
}

/// The u32 stored at `at` in the exe's code (an address operand of a matched instruction).
pub fn code_u32(at: usize) -> usize { unsafe { core::ptr::read_unaligned(at as *const u32) as usize } }

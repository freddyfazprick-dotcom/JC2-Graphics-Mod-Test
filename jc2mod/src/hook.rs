//! Inline function hooks for 32-bit x86.
//!
//! A hook overwrites the first bytes of a game function with `jmp detour`. The overwritten instructions are copied to
//! a trampoline followed by `jmp target+stolen`, so the detour can still call the original. The address map supplies,
//! for each target, the exact bytes expected there and how many whole instructions to steal (checked offline with a
//! disassembler to contain no relative branches), so nothing is ever patched on a build or location it wasn't mapped for.
//! While bytes are written, every other thread of the game is suspended.
use core::ffi::c_void;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
use windows_sys::Win32::System::Memory::{VirtualAlloc, VirtualProtect, MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME};

pub struct Target { pub name: &'static str, pub addr: usize, pub expect: &'static [u8], pub steal: usize }

/// The Steam version of JustCause2.exe is protected by Steam's copy protection (CEG). It checks the game's own code in
/// memory while the game runs, and if any byte has changed it quits the game silently from a worker thread
/// (ExitProcess with the marker 0x8000dead on the stack). So patching the exe's code is refused unless the user turns
/// AllowCodePatches on (for a test). Hooks in other DLLs, and import-table hooks, are not affected.
pub static ALLOW_EXE_PATCHES: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
unsafe fn in_exe(addr: usize) -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    let base = GetModuleHandleW(core::ptr::null()) as usize;
    if base == 0 || *(base as *const u16) != 0x5A4D { return false; }
    let pe = base + *((base + 0x3c) as *const u32) as usize;
    let size = *((pe + 0x50) as *const u32) as usize; // SizeOfImage
    addr >= base && addr < base + size
}

/// Suspends every other thread of the process for the lifetime of the guard.
struct Frozen(Vec<windows_sys::Win32::Foundation::HANDLE>);
impl Frozen {
    unsafe fn all_others() -> Frozen {
        // capacity reserved up front: nothing may allocate once a thread is suspended (it might hold the heap lock)
        let mut v = Vec::with_capacity(512);
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE { return Frozen(v); }
        let (pid, me) = (GetCurrentProcessId(), GetCurrentThreadId());
        let mut te: THREADENTRY32 = core::mem::zeroed(); te.dwSize = core::mem::size_of::<THREADENTRY32>() as u32;
        let mut ok = Thread32First(snap, &mut te);
        while ok != 0 {
            if te.th32OwnerProcessID == pid && te.th32ThreadID != me && v.len() < v.capacity() {
                let h = OpenThread(THREAD_SUSPEND_RESUME, 0, te.th32ThreadID);
                if !h.is_null() { if SuspendThread(h) != u32::MAX { v.push(h) } else { CloseHandle(h); } }
            }
            ok = Thread32Next(snap, &mut te);
        }
        CloseHandle(snap);
        Frozen(v)
    }
}
impl Drop for Frozen {
    fn drop(&mut self) { for &h in &self.0 { unsafe { ResumeThread(h); CloseHandle(h); } } }
}

unsafe fn write_code(at: usize, bytes: &[u8]) -> bool {
    let mut old = 0u32;
    if VirtualProtect(at as *const c_void, bytes.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 { return false; }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
    VirtualProtect(at as *const c_void, bytes.len(), old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), at as *const c_void, bytes.len());
    true
}

fn jmp(from: usize, to: usize) -> [u8; 5] {
    let rel = (to as isize - (from as isize + 5)) as i32;
    let r = rel.to_le_bytes(); [0xE9, r[0], r[1], r[2], r[3]]
}

/// Installs `detour` on `t`. Returns the trampoline (call it to run the original function).
pub unsafe fn install(t: &Target, detour: usize) -> Result<usize, String> {
    if t.steal < 5 || t.expect.len() < t.steal { return Err(format!("{}: bad map entry", t.name)); }
    if in_exe(t.addr) && !ALLOW_EXE_PATCHES.load(core::sync::atomic::Ordering::Relaxed) {
        return Err(format!("{}: not hooked - it would change the game's own code, which Steam's copy protection detects and answers by quitting the game (AllowCodePatches=1 to force, for a test)", t.name));
    }
    let have = core::slice::from_raw_parts(t.addr as *const u8, t.expect.len());
    if have != t.expect {
        return Err(format!("{}: bytes at {:#x} are {:02x?}, expected {:02x?} - not hooked", t.name, t.addr, have, t.expect));
    }
    let tramp = VirtualAlloc(core::ptr::null(), t.steal + 5, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
    if tramp == 0 { return Err(format!("{}: no memory for the trampoline", t.name)); }
    core::ptr::copy_nonoverlapping(t.addr as *const u8, tramp as *mut u8, t.steal);
    core::ptr::copy_nonoverlapping(jmp(tramp + t.steal, t.addr + t.steal).as_ptr(), (tramp + t.steal) as *mut u8, 5);
    let mut patch = vec![0x90u8; t.steal];
    patch[..5].copy_from_slice(&jmp(t.addr, detour));
    let frozen = Frozen::all_others();
    let ok = write_code(t.addr, &patch);
    drop(frozen);
    if !ok { return Err(format!("{}: could not write code", t.name)); }
    Ok(tramp)
}

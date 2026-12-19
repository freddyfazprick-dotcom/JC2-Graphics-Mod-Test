//! NoCUDA: stop JC2's CUDA features (GPU water simulation and the CUDA bokeh filter) from ever running.
//!
//! The nvwgf2um.dll+0xb1c51b crash dumps have the crashing driver thread inside CUDA work (cufft.dll, the FFT library
//! JC2's GPU water uses); JC2's 2010 CUDA/Direct3D 10 interop is a known crash on current NVIDIA drivers.
//!
//! Where to block it matters. JC2 also uses CUDA's answers to CHOOSE the graphics adapter (on an Optimus laptop it
//! picks the card that has a CUDA device), so CUDA's device queries must keep working - JC2Mod 0.3 blocked those and
//! the game then picked the wrong adapter and crashed. JC2 starts CUDA work only through one function, which binds the
//! game's Direct3D 10 device to CUDA (cudaD3D10SetDirect3DDevice) and returns whether that worked; both of its callers
//! skip the CUDA feature when it fails. That call is the one answered with "no device". Import-table hook: any build.
use core::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

const CUDA_ERROR_NO_DEVICE: i32 = 38;            // cudaErrorNoDevice in the CUDA 2.x/3.x runtime JC2 ships
static ASKED: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn no_interop(_device: *mut c_void) -> i32 {
    if ASKED.fetch_add(1, Ordering::Relaxed) == 0 {
        crate::log!("NoCUDA: the game tried to start CUDA on its Direct3D device - refused (GPU water and CUDA bokeh stay off)");
    }
    CUDA_ERROR_NO_DEVICE
}

pub fn install(cfg: &crate::config::Config) {
    if !cfg.flag("NoCUDA", true) { crate::log!("NoCUDA: off in JC2Mod.ini (CUDA water/bokeh allowed)"); return; }
    let exe = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) } as usize;
    let a = unsafe { crate::iat::hook(exe, "cudart.dll", "cudaD3D10SetDirect3DDevice", no_interop as *const () as usize) };
    crate::log!("NoCUDA: cudaD3D10SetDirect3DDevice {}", if a.is_some() { "hooked" } else { "NOT found" });
}

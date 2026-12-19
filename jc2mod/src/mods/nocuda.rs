//! NoCUDA: stop JC2's CUDA features (GPU water simulation and the CUDA bokeh filter) from ever starting.
//!
//! Every recent crash dump (nvwgf2um.dll+0xb1c51b) has the crashing driver thread inside CUDA work (cufft.dll, the
//! FFT library JC2's GPU water uses), and JC2's 2010 CUDA/Direct3D 10 interop is a well-known crash on current NVIDIA
//! drivers. When the game picks its graphics adapter it asks CUDA for the device behind it (cudaD3D10GetDevice) and its
//! properties (cudaGetDeviceProperties); with both answering "no CUDA device", the game scores CUDA as unavailable and
//! uses its normal water and depth of field. Import-table hooks: works on any build of the exe.
use core::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

const CUDA_ERROR_NO_DEVICE: i32 = 38;            // cudaErrorNoDevice in the CUDA 2.x/3.x runtime JC2 ships
static ASKED: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn no_device(_dev: *mut i32, _adapter: *mut c_void) -> i32 {
    if ASKED.fetch_add(1, Ordering::Relaxed) == 0 { crate::log!("NoCUDA: the game asked for its CUDA device - answered 'none' (GPU water and CUDA bokeh stay off)"); }
    CUDA_ERROR_NO_DEVICE
}
unsafe extern "C" fn no_props(_props: *mut c_void, _dev: i32) -> i32 { CUDA_ERROR_NO_DEVICE }

pub fn install(cfg: &crate::config::Config) {
    if !cfg.flag("NoCUDA", true) { crate::log!("NoCUDA: off in JC2Mod.ini (CUDA water/bokeh allowed)"); return; }
    let exe = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(core::ptr::null()) } as usize;
    let a = unsafe { crate::iat::hook(exe, "cudart.dll", "cudaD3D10GetDevice", no_device as *const () as usize) };
    let b = unsafe { crate::iat::hook(exe, "cudart.dll", "cudaGetDeviceProperties", no_props as *const () as usize) };
    crate::log!("NoCUDA: cudaD3D10GetDevice {}, cudaGetDeviceProperties {}", if a.is_some() { "hooked" } else { "NOT found" }, if b.is_some() { "hooked" } else { "NOT found" });
}

# Vulkan via DXVK
JC2 renders through Vulkan with [DXVK](https://github.com/doitsujin/dxvk) (zlib licence; binaries are not stored in
this repo - take the 32-bit `x32` DLLs from a DXVK release). Layout in the game folder:
- `d3d10core.dll`, `d3d11.dll` (DXVK x32) next to `JustCause2.exe`
- `dxvk\dxgi.dll` (DXVK x32): JC2FX (our `dxgi.dll`) loads it instead of Windows' DXGI when `Vulkan=1`
- `dxvk.conf` (this folder): restricts DXVK to the NVIDIA GPU on Optimus laptops

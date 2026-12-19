# JC2 Remaster: Simulated Path Tracing, Shader Patches & PBR Textures

Three layers that stack on top of the JC2 Enhanced Edition pack, tuned for a
**GTX 1650 Ti laptop (4 GB) at 1080p**:

| Layer | What it does | Where |
|---|---|---|
| 1. ReShade path tracing | Screen-space ray-traced bounce light (GI), AO and reflections, accumulated over frames and denoised | `ReShade/` |
| 2. Game shader patches | Edits JC2's own DX10 shaders: higher-quality HBAO and wider, sun-like PCSS soft shadows | `GameShaders/` |
| 3. Texture remaster | PBR-style albedo and normals (3a), or terrain rebuilt from real CC0 photoscans (3b) | `Textures/` |

Everything can be removed by deleting the files you copied. Back up your `dropzone` folder first.

---

## 0. Laptop setup (important on a 1650 Ti)

1. **Force the NVIDIA GPU.** By default your laptop may run JC2 on the Intel UHD chip.
   NVIDIA Control Panel → Manage 3D settings → Program settings → add `JustCause2.exe` →
   *High-performance NVIDIA processor*. (Or Windows Settings → Display → Graphics → JustCause2.exe → High performance.)
2. Plug in the charger and set Windows power mode to *Best performance*.
3. In JC2's launcher choose **DirectX 10**, 1920×1080. Suggested: textures High, shadows High,
   SSAO **on** (this is the HBAO that layer 2 improves), anisotropic 16x.
   Turn **anti-aliasing off** if ReShade's depth view stays blank (MSAA can hide the depth buffer).
   The CUDA extras (GPU water simulation, Bokeh) cost a lot on a laptop; turn them off first if FPS is low.

## 1. ReShade simulated path tracing

1. Install **ReShade 6.x** (reshade.me). Pick `JustCause2.exe`, API **Direct3D 10/11/12**. Effect packages are optional.
2. Copy `ReShade/reshade-shaders/Shaders/JC2_PathTracing.fx` into the game's `reshade-shaders/Shaders/` folder.
3. Copy the `.ini` files from `ReShade/Presets/` next to `JustCause2.exe`.
4. In game press **Home**, pick a preset:
   * `..._GTX1650Ti_Balanced.ini`: start here (2 rays × 12 steps, reflections on).
   * `..._GTX1650Ti_Quality.ini`: 3 rays × 14 steps, for when you have FPS to spare.
   * `..._GTX1650Ti_Performance.ini`: on battery or in heavy scenes. No reflections, shorter range.
5. **Check depth:** set *Debug view → Depth*. Near objects should be dark and far ones bright.
   If it's blank: in ReShade's *Add-ons* tab, open *Generic Depth* and tick *Copy depth buffer before clear operations*, or pick another buffer in the list.
6. **Calibrate:** with *Debug view → Ambient occlusion*, adjust *Camera near plane (depth scale)* until the
   dark contact shadow under a car is about tyre-sized. Then match *Vertical field of view* to the game.
7. When happy, tick **Performance Mode** on ReShade's Home tab. It bakes the settings in and runs faster.

Put `JC2 Simulated Path Tracing` **first** in the technique list, before colour grading, bloom, DOF and sharpening.

**How it works:** the depth buffer is turned into positions and normals. Cosine-weighted rays are marched through it at half
resolution. Hits pick up bounce light from an HDR copy of the frame, which includes last frame's bounce light, so you get
multiple bounces over time. Near hits give AO. One glossy GGX ray per pixel handles reflections. The results are accumulated
over frames (with variance clipping against ghosting), cleaned up by an edge-aware à-trous denoiser, and upsampled
with depth awareness. Pixels past the fade distance aren't traced at all, which saves a lot on JC2's huge views.

**Depth details found by disassembling the game:** JC2 uses a *reversed* depth buffer with an infinite far plane
(near = 1.0, sky = 0.0). The soft-particle shader confirms it. `PT_DEPTH_MODE=1` converts that to real distances
(`distance = near / depth`), so ray lengths and AO radius are roughly in metres.

**Limits:** it only sees what is on screen. Things behind the camera or off-screen can't bounce light or show up
in reflections, and the screen edges get less bounce light. It's the same family of technique as other "RTGI" shaders,
not hardware ray tracing. HUD elements can pick up some AO; ReShade's `UIMask.fx` fixes that.

| `PT_QUALITY` | Rays × steps | Reflection steps | Res | Suggested GPUs |
|---|---|---|---|---|
| 0 Low | 1 × 8 | 12 | half | GTX 650–950 |
| 1 Medium | 2 × 10 | 16 | half | GTX 960–1050 Ti |
| 2 High | 3 × 14 | 24 | half | GTX 970/1060/**1650 Ti** |
| 3 Ultra | 4 × 18 | 32 | half | GTX 1070/1080/1660 |
| 4 Insane | 6 × 24 | 48 | full | 1080 Ti / RTX |

Any single value can be overridden (`PT_RAYS`, `PT_STEPS`, `PT_REFL_STEPS`, `PT_RES_DIV`, `PT_REFLECTIONS`).

## 2. Game shader patches (experimental)

`GameShaders/<variant>/DX10_Shaders_F.shader_bundle` is your own shader bundle with these changes:

* **HBAO** (`hbao_main`): more sampling directions and more steps per direction. Smoother, less blotchy AO.
* **PCSS soft shadows** (206 material shaders): JC2 already estimates the distance to whatever casts a shadow;
  the patch widens the penumbra that estimate produces. Shadows stay sharp at contact and soften with distance,
  like a real sun.

| Variant | HBAO directions | HBAO steps | Penumbra |
|---|---|---|---|
| `GTX1650Ti-Balanced` | ×1.5 | ×1.25 | ×1.4 |
| `Ultra` | ×2 | ×2 | ×1.6 |

**Install:** copy the bundle into `Just Cause 2/dropzone/`. **Uninstall:** delete it.
If nothing changes in game, JC2 isn't picking the bundle up from `dropzone`. Repack it into the archive you extracted it from instead.

Safety: SM4 bytecode has no jump addresses, so inserting instructions is structurally safe. Every patched shader
gets a correct DXBC checksum, and the 692 untouched shaders stay byte-identical. I couldn't run the game here, so
**test it yourself**. If a surface turns black or the game crashes on load, delete the file.
These bundles contain Avalanche's shader code: keep them for personal use and share the patcher, not the bundle.

Make your own mix:
```
python Tools/jc2_shaderpatch.py DX10_Shaders_F.shader_bundle out/DX10_Shaders_F.shader_bundle --hbao-dirs 1.5 --hbao-steps 1.5 --pcss 1.3
```

## 3. Texture remaster

### 3a. PBR remaster (AI-upscale based)

`Textures/PBR-Remaster/dropzone/`: drop these into `Just Cause 2/dropzone/` *after* the AI-upscale textures (overwrite).

* `diffuseatlas_0/1_dif`: terrain material atlases (8×4 tiles). Baked large-scale shading removed per tile,
  micro detail restored, and colours clamped to physically valid albedo (2–90 % linear).
* `normalatlas_0/1`: terrain normals (stored as X/Y only, like the originals). Fine relief brought out
  without flattening big rock shapes; mipmaps are renormalised.
* `detail_asphalt_dif`, `base_atlas_dif`, `base_dirtroad_atlas_dif`: roads.

All tiles stay seamless (every filter wraps around its own tile). Files keep the original size, block format and
full mip chain. See `Textures/Previews/`. They're built from the *Original Textures – AI Upscale* pack, so credit
its author if you publish them.

JC2 isn't a PBR engine: it has no roughness or metalness slots, so "PBR" here means physically valid albedo
and better normals, plus physically based lighting from layers 1 and 2.

```
python Tools/jc2tex.py batch  "<AI upscale>/dropzone" out_dropzone
python Tools/jc2tex.py albedo in.dds out.dds --tiles 8x4 --delight 0.6 --detail 0.35
python Tools/jc2tex.py normal in.dds out.dds --tiles 8x4 --rg --strength 1.15 --detail 0.35
python Tools/jc2tex.py height2normal photo.png out_nrm.dds --strength 2
```
Needs Python 3.9+ with `pip install numpy pillow` (Pillow 11 or newer).

### 3b. Photoscan remake (terrain), alternative to 3a for the four atlas files

`Textures/Photoscan-Remaster/dropzone/`: `diffuseatlas_0/1_dif` + `normalatlas_0/1`, rebuilt from **real CC0
photoscans from Poly Haven** (see `CREDITS.txt`). For each of the 64 terrain tiles the closest scanned material is
picked (Lab colour, contrast, texture coarseness). It is colour-graded onto the original tile and keeps the
original's large-scale layout (patches, colour variation), so JC2's look survives, while the fine detail and the
**normal map** come from the real scan. Six tiles had no close match in the library and stay as they were.
Which scan went where is listed in `photoscan_sources.json`.

Install it *instead of* the same four files from 3a (keep 3a's road textures). The diffuse and normal tiles were measured to
correspond one-to-one, and the normals use JC2's convention (X/Y in R/G, Y+ up).

```
python Tools/jc2photoscan.py fetch  work                                   # downloads ~145 CC0 scans (1k, ~120 MB)
python Tools/jc2photoscan.py build  work "<AI upscale>/dropzone" out --structure 1.0 --color 0.85
```
`--structure 0` uses the pure photo layout, `--color 0` keeps the photos' own colours, and `--tile 1024` builds
8K atlases from the 2k scans (heavier on VRAM).

## Tools (for further modding)

| File | Purpose |
|---|---|
| `jc2bundle.py` | Read, write and extract `*.shader_bundle` (ADF "ShaderLibrary": names hashed with lookup3) |
| `dxbc.py` | DXBC container, checksum (verified against all game shaders) and SM4 disassembler |
| `sm4patch.py` | Instruction-level SM4 editor/assembler (re-encodes the game's bytecode bit-exact) |
| `jc2_shaderpatch.py` | The HBAO/PCSS patcher above |
| `jc2tex.py` | DDS texture remaster pipeline with DXT1/3/5 encoding and correct mipmaps |
| `jc2photoscan.py` | Photoscan matcher/rebuilder for the terrain atlases (Poly Haven, CC0) |

```
python Tools/jc2bundle.py extract DX10_Shaders_F.shader_bundle dump      # 168 VS + 731 PS as .dxbc
python Tools/dxbc.py dump/fs/hbao_main.dxbc                               # readable disassembly
```

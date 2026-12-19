# Just Cause 2: Clean Remaster

A remaster built **only from the base game's own files** plus original work. No other mods, no injectors, no overlays.
Tuned for a **GTX 1650 Ti laptop at 1080p**. Your game archives are never modified: everything is a `dropzone` override
or a replacement shader file with a backup, so removing them restores the vanilla game.

| Part | What it is |
|---|---|
| **Engine Remaster v6** | **549 of JC2's 731 pixel shaders rewritten** around real-world light: highlight tone curve, multi-bounce AO, energy-conserving specular, Rayleigh/Mie atmosphere with a gentle sun glow (half the glow of v3), **physically based water**: Schlick Fresnel with water's real F0 = 0.02 (refractive index 1.333), so water is clear when you look down and a mirror at grazing angles, and **terrain parallax occlusion mapping with self-shadowing**: 10 cm of real relief from photoscan height maps on all 15 near and mid terrain shaders, traced toward JC2's own sun (every injected instruction verified against a reference), sun-side skylight, better HBAO, sun-sized soft shadows, and **character lighting** (skin, hair, clothing) |
| Textures | **Every texture worth remastering**, all colour-locked to vanilla JC2 (median ΔE 0.57): 1,369 colour textures AI-upscaled ×2 (Real-ESRGAN); 180 large textures (1024–4096 px) AI re-detailed at the **same** resolution, so no extra video memory; 598 normal maps rebuilt or enhanced; 278 material and AO maps resized to match; both environment cube maps (all 6 faces). About 140 tiny textures (under 32 px) stay vanilla, as there's nothing to gain at that size |
| HUD & menus *(optional)* | 487 HUD, menu and icon textures AI-upscaled ×2 (no mipmaps added, like the originals) |
| JC2FX *(experimental)* | Custom ENB-style DirectX 10 injector written for this pack (`Experimental - JC2FX (custom ENB)`): ray-traced GI + AO, glossy reflections, temporal denoise, sharpening, vignette. Needs in-game AA off; its README has the test steps |
| Gameplay *(optional)* | **JC4 Feel:** grapple range 90 → 120 m and pull ×1.6, tethers last twice as long, Rico health 400 → 600 with faster recovery, higher jump, faster reloads and tighter aim |
| **Real Life (all-in-one)** *(recommended gameplay)* | `Gameplay - Real Life (all-in-one)`: JC4 Feel + Realistic Weapons + Infinite Ammo fused, **elite military AI** (fire-team loadouts, doctrinal ranges, marksmanship), Earth gravity, measured surface friction (ice, snow, sand, gravel...), real wildlife flight, natural contrast |
| Realistic weapons *(optional)* | `Gameplay - Realistic Weapons`: every gun uses its real cartridge's muzzle velocity (projectile travel time), range, tracer practice, reload time and recoil energy |
| Infinite ammo *(optional)* | `Gameplay - Infinite Ammo`: the game's own unlimited-ammo flag on every gun |
| Crash fix | `FIX - crashes (4GB memory patch)`: your own JustCause2.exe with the large-address-aware flag (1 byte), so the game can use 4 GB |
| Terrain/data fix | `FIX - snowy terrain (run once)`: removes world-data files an earlier version wrongly upscaled |
| Photoscan materials | 76 tileable world materials rebuilt from CC0 Poly Haven photoscans, structure-matched over 8 orientations. 34 are full replacements (scan colour-locked to JC2's palette, with the scan's own normal map); the rest are hybrids that keep JC2's layout (plank gaps, seams) with the scan's photographic detail. Roofing keeps its original look |
| PBR albedo | 820 world colour textures checked against measured real-world reflectance (3 % charcoal to 90 % fresh snow); out-of-range texels softly brought in, glass/eyes/decals/screens excluded |
| Terrain | All 64 terrain tiles remade from **real CC0 photoscans** (Poly Haven) with scanned normal maps, colour-locked to vanilla (median ΔE 0.68) |

---

## Install

1. **Start from a clean, working vanilla game** (Steam, with DLCs). It must launch before you add anything.
2. **Textures:** copy everything inside `Install/` into the game folder (where `JustCause2.exe` is) and allow overwrites.
   This adds the remastered terrain, roads and world textures to `dropzone/`.
3. **Engine Remaster:**
   1. In the game folder, rename `DX10_Shaders_F.shader_bundle` to `DX10_Shaders_F.shader_bundle.bak`.
   2. Copy `Engine Remaster v6/DX10_Shaders_F.shader_bundle` into the game folder.
   3. If anything looks wrong, try the versions in `Engine fallbacks/`. v2 has no character lighting; v1 has only the tone
      curve, AO and shadows. Whichever one works tells us which wave the problem is in.
4. **Optional, HUD and menus:** copy `Optional - HUD and menu textures/dropzone/*` into `dropzone/`.
   If any HUD element looks the wrong size, delete those files again.
5. **Optional, JC4 Feel gameplay:** copy `Gameplay - JC4 Feel/dropzone/*` into `dropzone/`.
   `gameplay_changes.json` lists every value changed (old → new). The grapple range is an informed reading of an unnamed
   value (8100 = 90²), so if grappling behaves oddly, delete `grapplingparams.bin` first.
6. **Game settings:** Shadows **High** (for the soft shadows), **SSAO on** (for the HBAO upgrade).
7. **Laptop GPU:** NVIDIA Control Panel → Manage 3D settings → Program settings → `JustCause2.exe` →
   *High-performance NVIDIA processor*.

### Engine Remaster v6: what changes
JC2 keeps its shaders in `DX10_Shaders_F.shader_bundle` in the game folder. This file is a rewritten version, and the game
runs the new code itself. Every change is modelled on how light behaves in reality:

| Real-world behaviour | Change | Shaders | What you'll see |
|---|---|---|---|
| Eyes and cameras compress bright light, they don't clip it | Highlight roll-off tone curve and natural grade | 15 (every final-image variant) | Skies, sun and explosions keep detail instead of turning flat white. Shadows and mid-tones unchanged |
| Light bounces into occluded areas | Multi-bounce ambient occlusion (Jimenez 2016) | 350 | Shaded corners, alleys and areas under trees keep coloured bounce light instead of grey mud |
| Glossy surfaces concentrate reflected light, rough ones spread it | Energy-conserving Blinn-Phong specular `(n+8)` | 323 | Wet paint, metal and glass get tight, bright highlights; concrete and bark get dull, broad ones |
| Air scatters blue light more than red (Rayleigh) | Spectral fog extinction | 108 | Distance takes on a natural blue aerial perspective |
| Haze scatters sunlight forward (Mie) | Sun glow in the fog, from JC2's real sun direction and colour | 108 | Air glows golden when you look toward the sun, especially at sunrise and sunset |
| The sky is brighter on the sun's side | Sun-side skylight bias on JC2's sky/ground ambient | 389 | Shadowed surfaces facing the sun pick up a little more warm skylight |
| Contact AO from nearby geometry | JC2's HBAO with more directions and steps (needs SSAO on) | 1 | Smoother contact darkening |
| The sun is a disk, not a point | Wider contact-hardening (PCSS) penumbra (needs Shadows: High) | 206 | Shadows sharp at the base, softer with distance |
| Skin, hair and cloth reflect and occlude light differently from walls | **Character lighting:** bounce-light occlusion tuned for skin/cloth albedo, energy-conserving skin and hair highlights, sun-side skylight on characters | 52 + 40 | People no longer look flatter and more "2010" than the world around them: softer shading in clothing folds and under arms, natural skin sheen |

Crash or black surfaces: restore the `.bak`, try the fallbacks, and tell me which area looked wrong.

### One-minute test: should the building/object textures go in too?
1,895 of the remastered textures (mostly buildings, objects, vehicles and characters) only exist *inside* JC2's bundle files, and it
isn't certain the game lets a loose `dropzone` file replace them.
1. Copy the two files from `Test - does dropzone override bundle textures/dropzone/` into `dropzone/`.
2. Launch and look around outdoors: distant generic objects turn **bright magenta** if it works.
3. **Delete the two test files again.**
   * **Magenta appeared:** copy everything from `Bundle Textures (after the test)/dropzone/` into `dropzone/`.
   * **No magenta:** tell me, and I'll build repacked bundle files instead (same textures).

## Where the lighting techniques come from
All shader code is original, written from published research. No leaked or proprietary code is used.

| Technique | Published by |
|---|---|
| Multi-bounce, albedo-aware ambient occlusion | Jimenez et al. 2016, "Practical Real-Time Strategies for Accurate Indirect Occlusion" |
| Highlight shoulder tone curve | standard filmic tone-mapping practice (Hable; Narkowicz), calibrated so JC2's mid-tones are unchanged |
| Contact-hardening soft shadows (PCSS) | Fernando 2005, NVIDIA |
| Normalised Blinn-Phong specular | Akenine-Möller et al., *Real-Time Rendering*; Hoffman, SIGGRAPH PBR course |
| Rayleigh and Mie scattering (Henyey-Greenstein-style sun lobe) | Nishita 1993; Hillaire 2020 (Frostbite/UE sky) |
| Horizon-based ambient occlusion (HBAO) | Bavoil & Sainz 2008, NVIDIA (JC2's own implementation, given more samples) |

## Limits
* Models, animations and audio are unchanged. Material maps (`_mpm`) keep their original values, because their channels
  drive JC2's own specular and changing them blindly could break lighting.
* The remastered textures and shader file are derived from Avalanche's originals: fine for your own use, but please don't upload them.
  The tools and the photoscan work can be shared.

## Uninstall
Delete the files this pack added to `dropzone/` (textures and the `.bin` gameplay files), then delete the new `DX10_Shaders_F.shader_bundle` and rename
`DX10_Shaders_F.shader_bundle.bak` back.

## Tools
`Tools/` holds the full toolchain:
* JC2 archive and bundle extraction
* shader-bundle unpack and repack
* DXBC disassembler and checksum
* SM4 assembler and patcher
* the engine remaster builder
* ESRGAN upscaler (pure numpy)
* texture finishing, and the photoscan matcher

Run any of them with `--help`.

## Credits
Real-ESRGAN (Xintao Wang et al., BSD-3) · Poly Haven photoscans (CC0) · Gibbed's JC2 file lists (zlib licence) ·
everything else written for this pack (MIT).

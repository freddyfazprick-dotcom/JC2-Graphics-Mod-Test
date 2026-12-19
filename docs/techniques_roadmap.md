# Rendering techniques: status in this remaster

Target: Just Cause 2 (Direct3D 10, shader model 4), GTX 1650 Ti 4 GB (Turing TU117: no RT cores, no tensor cores).
Two places to change the image:
- **Engine Remaster**: JC2's own pixel shaders, patched in their compiled bytecode. Material-level work goes here.
- **JC2FX**: our dxgi.dll. It runs screen-space passes after the frame, using the depth buffer and the camera/sun data it reads from the game.

## Already in the game

| Technique | Where | Notes |
|---|---|---|
| PBR (GGX specular, energy-conserving diffuse) | Engine v10–v13 | general, lambert (buildings/props), carpaint, terrain |
| Normal maps | Engine + textures | flat tangent-space fix (v13); generated normals where JC2 had none |
| Parallax occlusion mapping (with self-shadowing) | Engine v13 + DXT5 height maps | Update 27 shows it is live (27% of parallax draws). Update 28 bakes height maps into every container |
| Detail / micro-normals | Engine v10 generated normals | a close-range tiling micro-normal layer is planned (below) |
| Screen-space ray-traced GI with temporal accumulation | JC2FX | hybrid world-space cache planned (below) |
| GTAO (ground-truth AO) + bent normals | JC2FX v4.32 | Jimenez et al. 2016 horizon integral, 2 slices x 6 steps per side at half res, 16-frame accumulation; bent normals drive cone-based specular occlusion. `GTAO=0` returns to ray-counted AO |
| Frame budget (Fox Engine style) | JC2FX v4.31 | GPU timestamps + frame time; GI rays step down only when frames miss `TargetFPS` and it helps |
| SSR | JC2FX | strength 0.15 since v4.20 |
| Volumetric sun shafts, aerial perspective | JC2FX | uses the real sun direction from v4.21 |
| ACES and AgX colour management | JC2FX v4.21 | `ToneMapper=2` (ACES, AP1 working space) or `3` (AgX); `1` = stable colour (default) |
| Physical sun colour | JC2FX v4.21 | Rayleigh + aerosol transmittance at 3 wavelengths, from the sun's elevation |

## Next, in this order

1. **SSS for skin**: pre-integrated skin diffusion (wrap lighting + red-shifted scattering profile) in the skinned-character shader; also thin-object transmission for ears and fingers.
2. **Clear coat / dual specular**: a second GGX lobe (roughness 0.03, F0 0.04) over the carpaint base lobe.
3. **Sheen / fuzz**: a Charlie sheen lobe for cloth on characters (clothing texture sets).
4. **Anisotropy**: anisotropic GGX for hair and brushed metal (Kajiya-Kay-style highlight shift on hair cards).
5. **PCSS soft shadows**: JC2's shadow sampling, inside its own shaders, gets a blocker search and variable PCF kernel, so contact-hard / distance-soft shadows.
7. **Micro-normals**: a tiling detail normal blended in under ~8 m for terrain, rock, concrete and fabric.
8. **ReSTIR-style resampling for screen-space GI and emissive light**: reservoirs per pixel, temporal + spatial reuse, so lamps, fires and neon light their surroundings with far less noise.
9. **Hybrid GI (Lumen/DDGI idea)**: a world-space irradiance probe grid around the camera, fed by the screen-space GI hits and kept between frames. Off-screen bounce light then survives turning the camera.
10. **Water caustics**: an analytic caustic pattern projected along the sun direction onto geometry below the water surface.
11. **Thin-film interference**: only where a surface really has it (puddle oil sheen, soap, coated glass) – needs a material flag, so it comes after the per-material work.
13. **Physical sky and aerial perspective (Hillaire 2020 / Bruneton 2008 models)**: transmittance and multiple-scattering tables computed from Earth's real Rayleigh, Mie and ozone coefficients, driven by the sun direction JC2FX now reads. Used first for aerial perspective (haze colour by distance and sun angle); the sky itself is drawn by JC2 together with its clouds, so it is blended over JC2's sky gradient, never replacing the clouds.
14. **Gobos / light cookies**: a projected pattern for JC2's spotlights (searchlights, car headlights, street lamps), patched into the engine's spotlight shader.
15. **IES-like light profiles**: JC2's spot and point lights get a measured-style angular falloff curve (no real IES data exists for JC2's lights).

## Partly possible

- **Spectral rendering**: the sun and sky colour come from 3 wavelengths (done). Full spectral rendering of every surface is not possible in JC2's RGB pipeline.
- **Measured BRDF / BTF**: no measured data exists for JC2's materials. Material parameters are fitted to published measurements instead (roughness/F0 tables for concrete, asphalt, paint, skin, fabric).

## Not possible on this engine and laptop (and why)

| Technique | Why not |
|---|---|
| True displacement & tessellation | Direct3D 10 has no hull/domain shader stages; JC2 cannot run tessellation without replacing its renderer with a D3D11 one. POM is the D3D10 equivalent |
| Hardware ray/path tracing, BDPT, photon mapping | No ray-tracing API in D3D10 and no RT cores on a GTX 1650 Ti. BDPT and photon mapping are offline (film) algorithms; they need the whole scene in a ray-traceable structure, which an injected DLL does not have |
| 3D Gaussian Splatting / NeRF | These render captured real-world scenes; JC2's world is meshes and textures. Using them would mean replacing the game's world |
| Neural texture compression / neural shaders | Need tensor cores and D3D12 cooperative vectors; the 1650 Ti has neither, and D3D10 cannot run them |
| Light linking / shadow linking | An artist feature of offline renderers: lists of which lights affect which objects. JC2 has no such lists and its lights are placed by the game; there is nothing to link |
| 4D facial capture / wrinkle maps | Need scanned performance data and a facial rig; JC2's faces have neither. Wrinkle maps could be faked only for animated expressions JC2 doesn't have |

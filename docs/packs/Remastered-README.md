# Just Cause 2 Remastered

One merged, all-in-one remaster in the spirit of ImmersiveSA, built for a **GTX 1650 Ti laptop at 1080p**:

* **Base:** *Just Cause 2: Definitive Edition* mod pack (gameplay, LOD, HD textures, skies, effects, police, AI).
* **+ Enhanced Edition:** everything it adds that DE doesn't already have in equal or better quality.
* **+ This remaster:**

| Layer | What you get |
|---|---|
| Lighting | **Simulated path tracing**: ray-traced bounce light, contact AO and reflections (ReShade) |
| Atmosphere & mood | **ImmersiveJC2**: humid tropical air, light shafts, sun glow, and mood grading that follows the sky (clear / overcast / night) |
| Terrain | **Real CC0 photoscans** (Poly Haven) remade into JC2's terrain atlases, colour-locked to JC2's palette |
| Roads | PBR-style asphalt and dirt roads |
| Engine shaders | *(optional, experimental)* better HBAO and sun-like soft shadows patched into JC2's own shaders |

---

## Install (about 5 minutes)

1. **Back up** your Just Cause 2 folder (at least `dropzone`, `ReShadePreset.ini` and `ReShade.ini`).
2. **Install the Definitive Edition first**, exactly as its readme says:
   copy everything from `JC2 - DE` into the game folder, set Steam launch options to
   `/fovfactor=1.2 /frameratecap=60`, and turn **anti-aliasing OFF** in the game's advanced display settings.
3. **Copy everything inside `Install/` into the game folder** and allow overwrites. This adds:
   * 8 textures in `dropzone/` (terrain photoscans, roads, challenge flag),
   * `reshade-shaders/Shaders/JC2_PathTracing.fx` and `ImmersiveJC2.fx`,
   * `ReShadePreset.ini`, the new default preset (*GTX 1650 Ti Balanced*). DE's original is kept as a backup in `ReShade Presets/`.
4. **Laptop GPU:** NVIDIA Control Panel → Manage 3D settings → Program settings → `JustCause2.exe` →
   *High-performance NVIDIA processor*. Plug in the charger.
5. Start the game. ReShade (already installed by DE) loads the new preset.

Optional, recommended once the above works: **step 6, engine shader patches**. Copy
`Optional/Experimental - Game Shader Patches/GTX1650Ti-Balanced/dropzone/DX10_Shaders_F.shader_bundle` into `dropzone/`.
If the game crashes on load or a surface turns black, delete that one file.

### What changed versus DE's own ReShade setup
| DE had | Remastered uses | Why |
|---|---|---|
| MXAO (quality 6) | Path-traced AO + bounce light | More physically correct, and much cheaper than MXAO at quality 6 on a 1650 Ti |
| qUINT RTGI (installed, switched off) | Same: path tracing replaces it | |
| ReVeil (strips fog) | ImmersiveJC2 atmosphere | The ImmersiveSA look *adds* believable air instead of removing it |
| SMAA, CAS | Kept, with DE's own settings | |

Effect order: `SMAA → JC2 Simulated Path Tracing → ImmersiveJC2 → CAS`.

## First-run calibration (2 minutes, in game, press Home)

1. *JC2 Simulated Path Tracing → Debug view → Depth*: near is dark, far is bright. DE's ReShade settings already use
   reversed depth, which matches what the game's shaders show.
2. *Debug view → Ambient occlusion*: adjust **Camera near plane** until the dark patch under a car is tyre-sized.
   Copy the same value into ImmersiveJC2's **Camera near plane**.
3. **Vertical field of view**: the presets assume 70 (DE's `/fovfactor=1.2`). If contact shadows look offset from
   objects, nudge it until they line up.
4. Set *Debug view* back to *Off* in both effects, then tick **Performance Mode** on ReShade's Home tab.

## Presets (in `Install/ReShade Presets/`)

| Preset | Path tracing | Light shafts | Use when |
|---|---|---|---|
| `ReShadePreset.ini` (Balanced, default) | 2 rays × 12 steps + reflections | 24 samples | normal play, plugged in |
| `GTX1650Ti Quality` | 3 rays × 14 steps + reflections | 32 samples | screenshots, lighter areas |
| `GTX1650Ti Performance` | 2 rays × 10 steps, no reflections | off | battery, dense city or jungle fights |

## ImmersiveJC2: the look

Written from scratch for JC2; no ImmersiveSA or ENB code is used, only the design goals
(grounded colours, denser atmosphere, mood per condition). The sky is read every frame to work out the conditions:

* **Clear day:** slightly warm, a touch more contrast and saturation. Panau's tropical sun.
* **Overcast / rain:** brighter, flatter and cooler, with gentler colours.
* **Night:** cool moonlight, lower saturation.

Transitions blend over a few seconds. Neutral grade values leave JC2's colours exactly as they are (the tone curve
round-trips the image unchanged), so the colour palette stays JC2's own. *Filmic highlight roll-off* (0.2) only softens the brightest highlights.

## Terrain photoscans: colour-corrected for JC2

All 64 terrain tiles were matched to the closest of ~145 CC0 ground, rock, sand, snow and asphalt scans. Each tile keeps
the original's large-scale layout and colour variation, takes its fine detail and **normal map** from the
real scan, and is then **colour-locked** to the original JC2 tile: median ΔE 0.77, max 2.7 (below about 2–3 a
difference is hard to see; most of what's left is DXT compression). Six tiles had no close match and keep DE's
version. The tile-by-tile mapping and credits are in `Credits/`.
Prefer no photoscans? Use `Optional/Alternative Terrain - PBR (no photoscans)` instead.

## Optional folder

* `Experimental - Game Shader Patches/`: `GTX1650Ti-Balanced` (HBAO ×1.5 directions, ×1.25 steps, penumbra ×1.4)
  and `Ultra` (×2, ×2, ×1.6). Built from JC2's own bundle, which DE doesn't change.
  Keep them private: they contain Avalanche's shader code.
* `From Enhanced Edition/`: EE's gameplay and texture options (FPS camera, Improved AI, Police mod,
  No Grass, Real Roads, sky variants). **DE already contains its own police mod and AI changes**, so only use
  these if you know you want them; they overwrite DE's versions.

## Performance notes (GTX 1650 Ti, 4 GB)

* Biggest cost: path tracing (≈2–4 ms with Balanced at 1080p; estimated, not measured). ImmersiveJC2 is cheap: bloom
  and shafts run at quarter resolution or less.
* Pixels beyond the effect fade distance aren't traced, so wide vistas cost less than dense jungle.
* If you're under your target FPS, use the Performance preset first, then turn off CUDA water and Bokeh in game.

## Uninstall

Delete the 8 files this pack added to `dropzone/` (plus the shader bundle if you used it) and restore the
backed-up `ReShadePreset.ini` from `ReShade Presets/`.

## Credits

* Definitive Edition and Enhanced Edition mod packs: their respective authors.
* Terrain photoscans: Poly Haven (CC0), see `Credits/`.
* Original Textures AI Upscale: its author (the PBR road textures are based on it).
* ImmersiveSA by ReeveMods: style inspiration only, no code used.
* Path tracing, ImmersiveJC2, shader patches and tools: written for this pack (MIT).

## Tools

`Tools/` holds the full toolchain: shader-bundle unpack and repack, DXBC disassembler and checksum,
SM4 patcher, DDS remaster, and the photoscan matcher. Run any of them with `--help`.

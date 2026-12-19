# JC2 Graphics Mod Test

Source code for a personal Just Cause 2 remaster (Steam, DX10, 32-bit). It has three parts:

- **JC2FX** (`jc2fx/`): a custom post-processing renderer loaded as `dxgi.dll`. It adds screen-space GI, reflections, AO, aerial perspective, eye glare and adaptation, sun shafts and anti-aliasing. It also writes a diagnostic log (`JC2FX.log`) with draw, depth and shader statistics.
- **Engine remaster tools** (`tools/`): Python tools that read and patch JC2's own data:
  - archives: `.tab/.arc`, SARC containers
  - property files, including the PCBB format
  - the DX10 shader bundle: SM4 assembler and disassembler, plus patch waves for POM, GGX, generated normals, fog and adaptation
  - textures (DDS / BC1 / BC3), the light_info format, vehicles, weapons and AI teams
- **Tests** (`tools/tests/`):
  - a bit-accurate SM4 interpreter (`sm4interp.py`), used to check every patched game shader against the original before release
  - the patch scripts used between JC2FX versions

## Not in this repository

This repository is public. Files that come from Just Cause 2, or are made by modifying JC2 files, are left out because they can't be redistributed:

- shader bundles
- dropzone data (`.bin`, `.blz`, `.ee` ...)
- textures based on game textures
- the patched `JustCause2.exe`

Build output (`dxgi.dll`, `.pdb`) is also left out. The tools rebuild everything from your own copy of the game.

## Layout

| Path | Contents |
|---|---|
| `jc2mod/` | JC2Mod: Rust hook framework (build check, address map, hook engine, mods) - see jc2mod/README.md |
| `jc2fx/` | `jc2fx.c`, `jc2fx_effects.hlsl` (source), `jc2fx_effects.h` (compiled shader bytecode, generated from the HLSL), `dxgi.def`, `JC2FX.ini`, README |
| `jc2fx/history/` | earlier versions (v1 to v4.6) |
| `tools/` | format readers and writers, plus the remaster and patch tools |
| `tools/tests/` | SM4 interpreter, shader equivalence tests, inventory and extraction scripts |
| `reshade-legacy/` | the original ReShade shaders. Retired, because ReShade crashed the game. |
| `docs/` | pack READMEs, change logs (`changes.json`, `what_changed.json`), photoscan credits |
| `previews/` | renders from the synthetic test scene and before/after comparisons |

## Building JC2FX

```bash
zig cc -target x86-windows-gnu -shared -O2 -Wall -Wextra -Wno-unused-parameter -o dxgi.dll jc2fx.c dxgi.def
```

To install, copy `dxgi.dll` and `JC2FX.ini` next to `JustCause2.exe`.

## Credits

The photoscan materials come from Poly Haven and ambientCG (CC0). Sources are listed in `docs/photoscan_sources.json`.

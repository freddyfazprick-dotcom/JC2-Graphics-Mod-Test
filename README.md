# JC2 Graphics Mod Test

Source code for a personal Just Cause 2 remaster (Steam, DX10, 32-bit).

**JC2FX moved.** The graphics renderer (`dxgi.dll`) now lives in the [path tracing project](https://github.com/freddyfazprick-dotcom/JC2PathTracing-NoRTX_RemixFork/tree/main/jc2fx), with its
history. This repository keeps the rest:

- **JC2Mod** (`jc2mod/`): a Rust hook framework with the gameplay mods. JC2FX asks it for the game's lights and time.
- **JC2Launch** (`jc2launch/`): starts the game with 4 GB of address space, and writes a report from outside when the
  game freezes (`hangwatch.h`). Copies each session's logs to `JC2-Logs\<date and time>\` (`sessionlogs.h`); old logs
  erase themselves at every start.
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
| `tools/` | format readers and writers, plus the remaster and patch tools |
| `tools/tests/` | SM4 interpreter, shader equivalence tests, inventory and extraction scripts |
| `reshade-legacy/` | the original ReShade shaders. Retired, because ReShade crashed the game. |
| `docs/` | pack READMEs, change logs (`changes.json`, `what_changed.json`), photoscan credits |
| `previews/` | renders from the synthetic test scene and before/after comparisons |

## Credits

The photoscan materials come from Poly Haven and ambientCG (CC0). Sources are listed in `docs/photoscan_sources.json`.

Some movements are made from motion capture data obtained from mocap.cs.cmu.edu. The database was created with funding from NSF EIA-0196217.

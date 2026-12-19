# JC2Mod

A hook-based modding framework for an installed copy of Just Cause 2, written in Rust. It changes what the game's own
code does at runtime; it contains none of the game's code or data.

- **Build check**: the exe's code section is fingerprinted (FNV-1a 64 of `.text`). Hooks are only installed on a
  build listed in `src/map.rs`; any other build runs unmodified and the log says so.
- **Address map** (`src/map.rs`): every game function used, with its address and the exact bytes expected there.
  A mismatch refuses that hook.
- **Hook engine** (`src/hook.rs`): inline `jmp` hooks with trampolines; all other threads are suspended while code is
  written.
- **Mods** (`src/mods/`): one file per feature, each switched in `JC2Mod.ini`.
- Log: `JC2Mod.log` next to the DLL.

## Mods
| Mod | What it does | Hook |
|---|---|---|
| ErrorSweep | failed game assertions (handler at 0x677ff0 is a bare `ret` in release but still called with expr/function/file/line), OutputDebugString from every module, all first-chance exceptions, module inventory | inline hook on the assert handler; import tables `OutputDebugStringA/W` in every module; vectored handler |
| Flight recorder | heartbeat every HeartbeatSeconds (address space used/free, largest free block, handles) and the last 512 events (file opens, deferred closes, CrtGuard hits, faults, hangs), saved as `_events.txt` with every dump | none |
| CrashDumps | a dump for every unhandled crash, TerminateProcess, JC2Mod panic and hang (window "Not Responding" for HangSeconds); normal quits are only logged | unhandled-exception filter kept in front of the game's; import tables: `SetUnhandledExceptionFilter`, `TerminateProcess`, `ExitProcess`; `JC2Mod_enable_windows_dumps.reg` adds Windows' own dumps for fail-fast crashes |
| FileRaceFix | JC2 reads files another of its threads already closed: read-only files are closed DeferSeconds late, inside the game's file lock (clearing its cached FILE*); write files close at once | import tables `MSVCR80!fclose` (exe, MSVCP80); map: cache 0x1081b6c, lock 0x129db88 |
| CrtGuard | the game's MSVCR80 returns an error instead of terminating on an invalid parameter (JC2 freads a FILE another thread just closed) | `MSVCR80!_set_invalid_parameter_handler` |
| NoCUDA | stops JC2's CUDA GPU water / bokeh (crashes on current NVIDIA drivers) | import table: `cudart!cudaD3D10SetDirect3DDevice` answers "no device" (device queries stay intact: JC2 uses them to pick the adapter) |
| SkipLogos | straight to the title screen | `Game::SkipTitleScreenLogos` (0x563270): always answers yes |
| BootProfile | times every file read until the title screen; writes `JC2Mod_boot.txt` and `JC2Mod_prefetch.txt` | import tables of the exe, MSVCR80, MSVCP80: `CreateFileA/W`, `ReadFile(Ex)`, `MapViewOfFile` |
| Prefetch | reads the learned start-up byte ranges ahead in a background thread | none (own reads) |

## Building (Linux, no MinGW needed)
Needs Rust with the `i686-pc-windows-gnu` target and zig (used as the linker through `tools/zigcc-i686.sh`; set `ZIG`
to its path).
```
rustup target add i686-pc-windows-gnu
cargo build --release      # -> target/i686-pc-windows-gnu/release/jc2mod.dll (ship as JC2Mod.dll)
```

## Roadmap
1. Loader, build check, hook engine, first hook (done: SkipLogos)
2. Live in-game panel (Dear ImGui over D3D10)
3. Engine map: ammo, AI senses, heat (alert) timers
4. Real infinite ammo; MGSV-style alert phases
5. Lua script loader (the game's own Lua state)
6. Wind and drag on projectiles
